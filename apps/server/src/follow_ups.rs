//! One serial consumer for the reviewed Work example. Outstanding work lives
//! in the encrypted journal across worker and service restarts.
use super::Service;
use plunder_ipc::{FollowUps, Reply};
use plunder_store::FollowUpJob;
use rquickjs::{Context, Function, Runtime};
use serde_json::{Value, json};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Worker {
    pub wake: Notify,
    paused: AtomicBool,
}

fn valid_time(time: i64) -> bool {
    // After the sample clock and within the four-digit calendar.
    (1_798_454_700_001..253_402_300_800_000).contains(&time)
}

impl Service {
    pub fn watch_update(&self) -> io::Result<Value> {
        let store = self.mailbox()?;
        let mut update = store.latest().clone();
        let mut prefs = store.follow_up_preferences()?;
        let paused = self.worker.paused.load(Ordering::Relaxed);
        prefs["paused"] = json!(paused);
        if !paused && prefs["enabled"] == true {
            update["followUpsEnabled"] = prefs["options"]["action"].clone();
            if prefs["options"]["sidebar"] == true {
                update["agenda"] = json!(store.agenda()?);
            }
        }
        update["followUpPreferences"] = prefs;
        Ok(update)
    }

    pub fn follow_ups(&self, action: FollowUps) -> io::Result<Reply> {
        let mut store = self.mailbox()?;
        match action {
            FollowUps::Status => (),
            FollowUps::Configure {
                version,
                key,
                value,
            } => {
                if !store.configure_follow_ups(version, &key, value)? {
                    return Ok(Err("Follow-ups settings changed or unavailable".into()));
                }
                if key == "enabled" || key == "clear" {
                    self.worker.paused.store(false, Ordering::Relaxed);
                    self.worker.wake.notify_one();
                }
                self.changes.send_replace(());
            }
            FollowUps::Edit { version, time } => {
                if self.worker.paused.load(Ordering::Relaxed)
                    || time.is_some_and(|t| !valid_time(t))
                    || !store.edit_reminder(&version, time)?
                {
                    return Ok(Err("Reminder unavailable or changed".into()));
                }
                self.worker.wake.notify_one();
            }
            FollowUps::EnableWork | FollowUps::DisableWork => {
                store.enable_follow_ups(matches!(action, FollowUps::EnableWork))?;
                self.worker.paused.store(false, Ordering::Relaxed);
                self.changes.send_replace(());
                self.worker.wake.notify_one();
            }
            FollowUps::Remind(key) | FollowUps::Schedule { key, .. } => {
                let reminder = match action {
                    FollowUps::Schedule { time, cancel, .. } => {
                        if !valid_time(time) {
                            return Ok(Err("choose a future reminder time".into()));
                        }
                        Some((time, cancel))
                    }
                    _ => None,
                };
                if self.worker.paused.load(Ordering::Relaxed) {
                    return Ok(Err(
                        "Follow-ups paused. Run follow-ups enable work to retry".into(),
                    ));
                }
                if key.account_id.as_str() != "work" || key.id != 1 {
                    return Ok(Err("the sample reminder requires work:1".into()));
                }
                if reminder.is_some() && store.follow_up_preferences()?["options"]["action"] != true
                {
                    return Ok(Err("Follow-ups message action hidden".into()));
                }
                if !store.remind(key, reminder)? {
                    return Ok(Err("enable Follow-ups for Work first".into()));
                }
                self.worker.wake.notify_one();
            }
        }
        let mut status = store.follow_up_status()?;
        status["paused"] = json!(self.worker.paused.load(Ordering::Relaxed));
        Ok(Ok(status))
    }

    pub async fn run_follow_ups(self: Arc<Self>) {
        let mut failures = 0;
        loop {
            if self.worker.paused.load(Ordering::Relaxed) {
                self.worker.wake.notified().await;
                continue;
            }
            match self.next_follow_up().await {
                Ok(false) => self.worker.wake.notified().await,
                Ok(true) => failures = 0,
                Err(_) => {
                    failures += 1;
                    if failures >= 3 {
                        self.worker.paused.store(true, Ordering::Relaxed);
                        self.changes.send_replace(());
                        failures = 0;
                        eprintln!("Follow-ups paused after three failures");
                    } else {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }
    }

    async fn next_follow_up(&self) -> io::Result<bool> {
        let Some(job) = self.mailbox()?.follow_up_job()? else {
            return Ok(false);
        };
        let id = job.id;
        // Release the store before running any plugin code. Never wait for the
        // worker in receive_sample, subscription handling or desktop shutdown.
        let items = tokio::task::spawn_blocking(move || execute(job))
            .await
            .map_err(|_| io::Error::other("worker unavailable"))?
            .ok_or_else(|| io::Error::other("invalid worker result"))?;
        self.mailbox()?.finish_follow_up(id, &items)?;
        self.changes.send_replace(());
        Ok(true)
    }
}

const SOURCE: &str = concat!(
    include_str!("../../../plugins/follow-ups/bundle.js"),
    "\n",
    include_str!("follow_ups.js"),
);

fn execute(job: FollowUpJob) -> Option<Value> {
    if job.header["account"] != "work" {
        return None;
    }
    let input = if let Some(edit) = job.header.get("edit") {
        json!({"items":job.items,"edit":edit,"settings":job.header["settings"]})
    } else {
        let mail = plunder_fake::follow_up_headers(&job.header)?;
        json!({"mail":mail,"items":job.items,"received":job.received,"reminder":job.header["reminder"],"settings":job.header["settings"]})
    }.to_string();
    let runtime = Runtime::new().ok()?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_millis(250);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).ok()?;
    let output = context
        .with(|ctx| {
            let run: Function = ctx.eval(SOURCE)?;
            run.call::<_, String>((input,))
        })
        .ok()?;
    if output.len() > 65536 {
        return None;
    }
    let items: Value = serde_json::from_str(&output).ok()?;
    if items
        .as_array()?
        .iter()
        .any(|item| item["account"] != "work" || !item["done"].is_boolean())
    {
        return None;
    }
    Some(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(received: bool) -> FollowUpJob {
        FollowUpJob {
            id: 1,
            received,
            header: json!({"account":"work","id":if received {"16"} else {"1"},
                "from":"maya@example.invalid","subject":"A \"quote\" and `code`",
                "providerId":if received {Some("sample-winter-proofs-reply")} else {None}}),
            items: json!([]),
        }
    }

    #[test]
    fn reviewed_action_and_hook_run_in_fresh_contexts() {
        let scheduled = execute(event(false)).unwrap();
        assert_eq!(scheduled[0]["done"], false);
        assert_eq!(scheduled[0]["title"], "A \"quote\" and `code`");
        let mut unrelated = event(true);
        unrelated.header["from"] = json!("other@example.invalid");
        unrelated.items = scheduled.clone();
        assert_eq!(execute(unrelated).unwrap(), scheduled);
        let mut reply = event(true);
        reply.items = scheduled;
        let completed = execute(reply).unwrap();
        assert_eq!(completed[0]["done"], true);
        assert_eq!(completed.as_array().unwrap().len(), 1);
    }

    #[test]
    fn selected_time_and_opt_out_survive_a_reply() {
        let messages = plunder_fake::messages();
        let key = messages
            .iter()
            .find(|m| m.key.id == 1 && m.key.account_id.as_str() == "work")
            .unwrap()
            .key;
        let store =
            plunder_store::Store::disposable(messages, plunder_fake::NOW, plunder_ipc::MAX_PAYLOAD)
                .unwrap();
        let service = Service {
            mailbox: std::sync::Mutex::new(store),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|| {}),
            worker: Worker::default(),
        };
        let schedule = |time| {
            service
                .follow_ups(FollowUps::Schedule {
                    key,
                    time,
                    cancel: false,
                })
                .unwrap()
        };
        let later = 1_798_470_000_000;
        assert!(schedule(later).is_err());
        service.follow_ups(FollowUps::EnableWork).unwrap().unwrap();
        assert!(schedule(1_798_454_700_000).is_err());
        schedule(later).unwrap();
        let action = service.mailbox().unwrap().follow_up_job().unwrap().unwrap();
        let scheduled = execute(action).unwrap();
        assert_eq!(scheduled[0]["time"], later);
        assert_eq!(scheduled[0]["cancel"], false);
        let mut reply = event(true);
        reply.header["from"] = scheduled[0]["contact"].clone();
        reply.items = scheduled.clone();
        assert_eq!(execute(reply).unwrap(), scheduled);
    }

    #[test]
    fn worker_uses_the_defaults_captured_when_queued() {
        let mut job = event(false);
        job.header["settings"] =
            json!({"time":"14:30","cancel":false,"action":true,"sidebar":false,"automatic":false});
        let items = execute(job).unwrap();
        assert_eq!(items[0]["time"], 1_798_554_600_000_i64);
        assert_eq!(items[0]["cancel"], false);
    }

    #[tokio::test]
    async fn agenda_rejects_stale_and_revoked_actions() {
        let messages = plunder_fake::messages();
        let key = messages
            .iter()
            .find(|m| m.key.account_id.as_str() == "work" && m.key.id == 1)
            .unwrap()
            .key;
        let store =
            plunder_store::Store::disposable(messages, plunder_fake::NOW, plunder_ipc::MAX_PAYLOAD)
                .unwrap();
        let service = Service {
            mailbox: std::sync::Mutex::new(store),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|| {}),
            worker: Worker::default(),
        };
        let run = |op| service.follow_ups(op).unwrap();
        run(FollowUps::EnableWork).unwrap();
        run(FollowUps::Remind(key)).unwrap();
        assert!(service.next_follow_up().await.unwrap());
        let row = service.watch_update().unwrap()["agenda"]["row"].clone();
        assert_eq!(row.as_object().unwrap().len(), 3);
        let version = row["version"].as_str().unwrap();
        let complete = || {
            run(FollowUps::Edit {
                version: version.into(),
                time: None,
            })
        };
        run(FollowUps::Edit {
            version: version.into(),
            time: Some(1_798_470_000_000),
        })
        .unwrap();
        assert!(complete().is_err());
        assert!(service.next_follow_up().await.unwrap());
        assert!(complete().is_err());
        let updated = service.watch_update().unwrap()["agenda"]["row"].clone();
        assert_eq!(updated["done"], false);
        assert_eq!(updated["time"], 1_798_470_000_000_i64);
        run(FollowUps::DisableWork).unwrap();
        assert!(service.watch_update().unwrap().get("agenda").is_none());
        run(FollowUps::EnableWork).unwrap();
        run(FollowUps::Remind(key)).unwrap();
        assert!(service.next_follow_up().await.unwrap());
        assert!(complete().is_err());
    }

    #[tokio::test]
    async fn pending_work_resumes_and_bad_input_pauses_only_the_plugin() {
        let mut store = plunder_store::Store::disposable(
            plunder_fake::messages(),
            plunder_fake::NOW,
            plunder_ipc::MAX_PAYLOAD,
        )
        .unwrap();
        store.enable_follow_ups(true).unwrap();
        let mut unknown = plunder_fake::reply();
        unknown.provider_id = Some("unmapped".into());
        store.receive(unknown).unwrap();
        let service = Arc::new(Service {
            mailbox: std::sync::Mutex::new(store),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|| {}),
            worker: Worker::default(),
        });
        let task = tokio::spawn(service.clone().run_follow_ups());
        tokio::time::timeout(Duration::from_secs(3), async {
            while !service.worker.paused.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(service.receive_sample().unwrap()["received"], true);
        assert_eq!(
            service.follow_ups(FollowUps::Status).unwrap().unwrap()["pending"],
            2
        );
        service.follow_ups(FollowUps::DisableWork).unwrap().unwrap();
        let clean = service.follow_ups(FollowUps::EnableWork).unwrap().unwrap();
        assert_eq!(clean["pending"], 0);
        assert_eq!(clean["paused"], false);
        task.abort();
    }

    #[test]
    fn other_accounts_are_rejected() {
        let mut job = event(true);
        job.header["account"] = json!("personal");
        assert!(execute(job).is_none());
    }
}
