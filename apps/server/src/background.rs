//! The service owns the timer and one low-priority provider child. Never
//! forward account names, mail or provider diagnostics to mailbox watchers.
use super::*;
use chrono::Timelike;
use serde_json::Value;
use std::{path::Path, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

pub struct Background {
    pub activations: Arc<notifications::Activations>,
    pub stamp: u64,
    pub replaceable: bool,
    pub state: watch::Sender<Value>,
    pub wake: Notify,
    cancel: watch::Sender<u32>,
}

fn unlocked(dir: &Path) -> bool {
    matches!(dir.join("desktop.locked").symlink_metadata(), Err(e) if e.kind()==io::ErrorKind::NotFound)
}

pub(super) fn alert_policy(dir: &Path, hour: u32) -> Option<bool> {
    if !unlocked(dir) {
        return None;
    }
    let options = match fs::read_to_string(dir.join("settings.toml")) {
        Ok(text) => {
            let settings = ipc::settings::parse(&text)?;
            match settings.get("notifications") {
                Some(options) => options.clone(),
                None => return Some(true),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // The desktop migrates all legacy sections together on its first save.
            match fs::read(dir.join("notifications.json")) {
                Ok(bytes) => serde_json::from_slice::<Value>(&bytes).ok()?,
                Err(e) => return (e.kind() == io::ErrorKind::NotFound).then_some(true),
            }
        }
        Err(_) => return None,
    };
    (options["enabled"] == true
        && (options["quiet"] == false || (options["quiet"] == true && (7..22).contains(&hour))))
    .then(|| options.get("details").is_none_or(|v| v == true))
}

impl Background {
    pub fn new(enabled: bool, replaceable: bool) -> io::Result<Self> {
        Ok(Self {
            activations: Default::default(),
            stamp: ipc::build_stamp(&std::env::current_exe()?)?,
            replaceable,
            state: watch::channel(if enabled {
                json!({"run":0})
            } else {
                Value::Null
            })
            .0,
            wake: Notify::new(),
            cancel: watch::channel(0).0,
        })
    }

    pub fn cancel(&self, run: u32) {
        let state = self.state.borrow();
        if state["running"] == true && state["run"] == run {
            self.cancel.send_replace(run);
        }
    }

    pub async fn run(&self, dir: &Path, notify: &notifications::Notifier) {
        if self.state.borrow().is_null() {
            return;
        }
        let mut run = 0u32;
        loop {
            if plunder_live::has_connected_mail(dir) && unlocked(dir) {
                run = run.wrapping_add(1);
                if let Ok(exe) = std::env::current_exe() {
                    let mut command = Command::new(exe);
                    command
                        .args(["provider", "tick", "--background"])
                        .env("PLUNDER_DESKTOP_PROGRESS", "1")
                        .env("PLUNDER_RUNTIME_DIR", dir);
                    // Leave missed deadlines unclaimed while delivery is muted.
                    if std::env::var_os("PLUNDER_RUNTIME_DIR").is_none()
                        && alert_policy(dir, chrono::Local::now().hour()).is_some()
                    {
                        command.env("PLUNDER_REMINDER_ALERTS", "1");
                    } else {
                        command.env_remove("PLUNDER_REMINDER_ALERTS");
                    }
                    let result = self.execute(dir, run, command, notify).await;
                    if self.state.borrow()["running"] == true {
                        self.state
                            .send_replace(json!({"run":run,"failed":!matches!(result, Ok(true))}));
                    }
                }
            }
            // A new connection or changed policy can bring a deadline forward.
            // Coalesce simultaneous requests from multiple windows.
            tokio::select! {
                _ = sleep(Duration::from_secs(60)) => (),
                _ = self.wake.notified() => sleep(Duration::from_millis(250)).await,
            }
        }
    }

    async fn execute(
        &self,
        dir: &Path,
        run: u32,
        mut command: Command,
        notify: &notifications::Notifier,
    ) -> io::Result<bool> {
        let mut cancel = self.cancel.subscribe();
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut headers = 0u64;
        let mut page = 0u64;
        let mut notified = false;
        let mut reminded = false;
        let mut check = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                _ = check.tick() => if !unlocked(dir) { break; },
                _ = cancel.changed() => if *cancel.borrow()==run { break; },
                line = lines.next_line() => {
                    let Some(line)=line? else {return Ok(child.wait().await?.success())};
                    let Ok(row)=serde_json::from_str::<Value>(&line) else {continue};
                    if row["remindersDue"]==true {
                        if !reminded && alert_policy(dir,chrono::Local::now().hour()).is_some(){
                            notify(notifications::Notice::reminder());
                            reminded=true;
                        }
                        continue;
                    }
                    if let Some(count)=row["headers"].as_u64() {
                        headers += count;
                        page += 1;
                        if !notified && row["alerts"].as_u64().unwrap_or(0)>0 {
                            notified=true;
                            if let Some(notice) = notifications::Notice::from_progress(&row["notification"]).permitted(dir) {
                                notify(notice);
                            }
                        }
                    } else if row["started"]!=true {continue}
                    let mut update=json!({"run":run,"running":true,"headers":headers,"page":page});
                    // Resolve the opaque connection locally. Never broadcast aliases or notification previews.
                    if let Some(id)=row["generation"].as_str().filter(|s|s.len()==32 && s.bytes().all(|c|c.is_ascii_hexdigit())) {
                        update["generation"]=json!(id);
                        for key in ["checked","estimate","minutes"] {
                            if let Some(n)=row[key].as_u64(){update[key]=json!(n);}
                        }
                    }
                    self.state.send_replace(update);
                }
            }
        }
        child.kill().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn alerts(dir: &Path, hour: u32) -> bool {
        alert_policy(dir, hour).is_some()
    }

    #[test]
    fn profile_settings_override_legacy_alerts_and_fail_closed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::write(
            dir.join("notifications.json"),
            br#"{"enabled":false,"quiet":false}"#,
        )
        .unwrap();
        let path = dir.join("settings.toml");
        fs::write(
            &path,
            "[notifications]\nenabled = true\nquiet = true\ndetails = false",
        )
        .unwrap();
        assert_eq!(alert_policy(dir, 12), Some(false));
        assert_eq!(alert_policy(dir, 23), None);
        fs::write(&path, "[broken").unwrap();
        assert_eq!(alert_policy(dir, 12), None);
    }

    #[test]
    fn lock_and_quiet_hours_gate_generic_alerts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(alert_policy(dir, 23), Some(true));
        let settings = dir.join("notifications.json");
        fs::write(&settings, br#"{"enabled":true,"quiet":true}"#).unwrap();
        for hour in 0..24 {
            assert_eq!(alerts(dir, hour), (7..22).contains(&hour));
        }
        fs::write(
            &settings,
            br#"{"enabled":true,"quiet":false,"details":false}"#,
        )
        .unwrap();
        assert_eq!(alert_policy(dir, 12), Some(false));
        fs::write(&settings, b"invalid").unwrap();
        assert!(!alerts(dir, 12));
        fs::write(&settings, br#"{"enabled":false,"quiet":false}"#).unwrap();
        assert!(!alerts(dir, 12));
        fs::remove_file(settings).unwrap();
        fs::write(dir.join("desktop.locked"), b"").unwrap();
        assert!(!alerts(dir, 12));
    }

    #[tokio::test]
    async fn reminders_are_generic_and_independent_of_mail_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let jobs = Background::new(true, true).unwrap();
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let notices = captured.clone();
        let notify: notifications::Notifier =
            Box::new(move |notice| notices.lock().unwrap().push(notice));
        for enabled in [false, true] {
            fs::write(
                tmp.path().join("notifications.json"),
                json!({"enabled":enabled,"quiet":false,"details":false}).to_string(),
            )
            .unwrap();
            let mut command = Command::new("/bin/sh");
            command.args([
                "-c",
                r#"echo '{"remindersDue":true,"account":"hidden"}'
                echo '{"headers":2,"alerts":1,"account":"hidden","generation":"0123456789abcdef0123456789abcdef","checked":80,"estimate":400,"minutes":2}'
                echo '{"remindersDue":true}'"#,
            ]);
            assert!(jobs.execute(tmp.path(), 1, command, &notify).await.unwrap());
            assert_eq!(
                *jobs.state.borrow(),
                json!({"run":1,"running":true,"headers":2,"page":1,"generation":"0123456789abcdef0123456789abcdef","checked":80,"estimate":400,"minutes":2})
            );
            if !enabled {
                assert!(captured.lock().unwrap().is_empty());
            }
        }
        let notices = captured.lock().unwrap();
        assert_eq!(
            *notices,
            [
                notifications::Notice::reminder(),
                notifications::Notice::from_progress(&Value::Null)
                    .permitted(tmp.path())
                    .unwrap()
            ]
        );
        assert_eq!(
            notices[0].lines(),
            ("Plunder", "Follow-ups due. Open Follow-ups to review them.")
        );
    }

    #[tokio::test]
    async fn progress_without_a_window_is_private_and_cancel_is_scoped() {
        let tmp = tempfile::tempdir().unwrap();
        let jobs = Background::new(true, true).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let captured = count.clone();
        let notify: notifications::Notifier = Box::new(move |notice| {
            assert_eq!(notice.lines(), ("Maya", "Field notes"));
            captured.fetch_add(1, Ordering::SeqCst);
        });
        for run in [1, 2] {
            let mut command = Command::new("/bin/sh");
            command.args([
                "-c",
                r#"echo '{"started":true}'
                echo '{"account":"synthetic","headers":5,"alerts":1,"notification":{"sender":"Maya","subject":"Field notes"}}'
                echo '{"headers":4,"alerts":2}'
                exec sleep 30"#,
            ]);
            let mut observer = jobs.state.subscribe();
            let observe = async {
                observer
                    .wait_for(|s| s["run"] == run && s["page"] == 2)
                    .await
                    .unwrap();
                assert_eq!(
                    *observer.borrow(),
                    json!({"run":run,"running":true,"headers":9,"page":2})
                );
                jobs.cancel(run - 1);
                if run == 1 {
                    jobs.cancel(run)
                } else {
                    fs::write(tmp.path().join("desktop.locked"), b"").unwrap();
                }
            };
            let job = jobs.execute(tmp.path(), run, command, &notify);
            let (result, ()) =
                timeout(Duration::from_secs(4), async { tokio::join!(job, observe) })
                    .await
                    .unwrap();
            assert!(result.unwrap());
            assert_eq!(count.load(Ordering::SeqCst), run as usize);
        }
    }
}
