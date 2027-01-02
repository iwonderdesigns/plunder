//! Local sample mailbox. The process owns state independently of any window.
mod background;
const CLIENTS: usize = 32;
mod draft_tools;
mod extraction;
mod follow_ups;
mod notifications;
mod plugin_worker;
mod subject_check;

use plunder_ipc::{self as ipc, Command, DEADLINE, Operation, Reply, Request, VERSION};
use plunder_store::Store;
use serde_json::json;
use std::{
    fs, io,
    os::unix::fs::{FileTypeExt, PermissionsExt},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::AsyncReadExt;
use tokio::{
    net::{UnixListener, UnixStream},
    sync::{Notify, Semaphore, watch},
    time::{sleep, timeout},
};

struct Socket(PathBuf);
impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Service {
    mailbox: Arc<Mutex<Store>>,
    changes: watch::Sender<()>,
    stop: Notify,
    new_mail: notifications::Notifier,
    worker: follow_ups::Worker,
}

// A crashed editor can leave the daemon running. Promote its last recovery
// copy when the subscription ends. On daemon failure startup does the same.
struct RecoverOnDisconnect<'a>(&'a Service, i64);
impl Drop for RecoverOnDisconnect<'_> {
    fn drop(&mut self) {
        match self
            .0
            .mailbox()
            .and_then(|mut store| store.recover(self.1).map_err(io::Error::other))
        {
            Ok(true) => {
                self.0.changes.send_replace(());
            }
            Ok(false) => (),
            Err(_) => eprintln!("Could not restore draft. Recovery copy retained."),
        }
    }
}

fn millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

impl Service {
    fn maintain(&self) -> io::Result<()> {
        let mut store = self.mailbox()?;
        store.expire_notifications(millis())?;
        if store.wake_due(millis()).map_err(io::Error::other)? {
            self.changes.send_replace(());
        }
        for account in [ipc::AccountId::Work, ipc::AccountId::Personal] {
            if store.has_retention(account)? {
                let revision = store.latest()["revision"].clone();
                store.offline(
                    account,
                    ipc::Offline::Status,
                    &plunder_fake::messages(),
                    millis(),
                )?;
                if store.latest()["revision"] != revision {
                    self.changes.send_replace(());
                }
            }
        }
        Ok(())
    }

    fn mailbox(&self) -> io::Result<std::sync::MutexGuard<'_, Store>> {
        self.mailbox
            .lock()
            .map_err(|_| io::Error::other("mailbox unavailable"))
    }

    fn outbox(&self, action: Option<ipc::Outbox>) -> Reply {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "system clock unavailable")?
            .as_millis() as i64;
        let mut store = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
        let revision = store.latest()["revision"].clone();
        let result = match action {
            Some(command) => store.outbox(command, now),
            None => store.dispatch_due(now).map(|_| serde_json::Value::Null),
        };
        if store.latest()["revision"] != revision {
            self.worker.wake.notify_one();
            self.changes.send_replace(());
        }
        result.map_err(String::from)
    }

    fn edit(&self, edit: ipc::MailEdit) -> Reply {
        let mut state = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
        if state.edit(edit)? {
            self.changes.send_replace(());
        }
        let latest = state.latest();
        Ok(json!({"revision": latest["revision"], "moveRevision": latest["moveRevision"]}))
    }

    fn apply(&self, command: Command, session: Option<i64>) -> Reply {
        let mut state = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
        state.apply_for(command, session)?;
        self.changes.send_replace(());
        Ok(
            json!({"updated":true, "moveRevision": state.latest()["moveRevision"], "revision":state.latest()["revision"]}),
        )
    }

    fn attachment(&self, target: ipc::MessageKey, action: ipc::AttachmentAction) -> Reply {
        use ipc::AttachmentAction::*;
        let part = plunder_fake::attachment(target).ok_or("attachment unavailable")?;
        let state = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
        let source = match action {
            Evict => {
                state.evict_attachment(part)?;
                None
            }
            Status => state.attachment_cached(part)?.then_some("cache"),
            Fetch => match state.cached_attachment(part)? {
                Some(_) => Some("cache"),
                None => {
                    let data =
                        plunder_fake::fetch_attachment(target).ok_or("attachment unavailable")?;
                    state.cache_attachment(part, data)?;
                    Some("provider")
                }
            },
        };
        Ok(json!({"cached":source.is_some(), "source":source, "bytes":part.size}))
    }

    fn receive_sample(&self) -> Reply {
        let reply = plunder_fake::reply();
        let sender = reply.sender.clone();
        let subject = reply.subject.clone();
        let (target, revision) = {
            let mut state = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
            let target = state.receive_target(reply)?;
            (target, state.latest()["revision"].clone())
        };
        let received = target.is_some();
        if let Some(key) = target {
            self.changes.send_replace(());
            self.worker.wake.notify_one();
            (self.new_mail)(notifications::Notice::sample(sender, subject, key));
        }
        Ok(json!({"received":received, "revision":revision}))
    }

    async fn serve(
        &self,
        mut stream: UnixStream,
        jobs: &background::Background,
        slots: &Semaphore,
    ) -> io::Result<()> {
        ipc::check_peer(&stream)?;
        let request: Request = timeout(DEADLINE, ipc::read(&mut stream)).await??;
        if request.version != VERSION {
            return send(&mut stream, Err("incompatible protocol version".into())).await;
        }
        let response = match request.operation {
            Operation::Status => {
                let state = self.mailbox()?;
                Ok(
                    json!({"version": VERSION, "appVersion": env!("CARGO_PKG_VERSION"), "mode": "sample", "running": true, "supportsBulk":true,"supportsFollowUps":true,"supportsAttachments":true,"supportsOutbox":true,"supportsOffline":true,"supportsLocalSearch":true,
                    "buildStamp": jobs.stamp, "replaceable": jobs.replaceable,
                    "backgroundMail": !jobs.state.borrow().is_null(), "pid": std::process::id(), "subscribers": self.changes.receiver_count(),
                    "revision": state.latest()["revision"], "unread": state.unified_unread()}),
                )
            }
            Operation::Search(request) => {
                self.mailbox()?.local_search(request).map_err(String::from)
            }
            Operation::Offline(account, action) => {
                let mut state = self.mailbox()?;
                let revision = state.latest()["revision"].clone();
                let result = state
                    .offline(account, action, &plunder_fake::messages(), millis())
                    .map_err(|e| e.to_string());
                if state.latest()["revision"] != revision {
                    self.changes.send_replace(());
                }
                result
            }
            Operation::DraftReview {
                target,
                action,
                file,
            } => self.draft_review(target, action, file).await,
            Operation::Outbox(action) => self.outbox(Some(action)),
            Operation::Attachment { target, action } => self.attachment(target, action),
            Operation::FollowUps(action) => self.follow_ups(action)?,
            Operation::ReceiveSample => self.receive_sample(),
            Operation::Window(request) => self.mailbox()?.window(request).map_err(String::from),
            Operation::Page { offset, query } => self
                .mailbox()?
                .page(offset, query.as_deref())
                .map_err(String::from),
            Operation::Detail { target } => {
                let mut result = {
                    let mut state = self.mailbox()?;
                    let revision = state.latest()["revision"].clone();
                    let result = state
                        .read_body(target, &plunder_fake::messages(), millis())
                        .map_err(String::from);
                    if state.latest()["revision"] != revision {
                        self.changes.send_replace(());
                    }
                    result
                };
                if let Ok(detail) = &mut result {
                    plunder_fake::enrich_detail(target, detail);
                }
                let delay = plunder_fake::detail_delay(target);
                if !delay.is_zero() {
                    // Abandoned reads must not occupy a server slot for the delay.
                    let mut disconnect = [0_u8; 1];
                    tokio::select! {
                        _ = stream.read(&mut disconnect) => return Ok(()),
                        _ = sleep(delay) => {}
                    }
                }
                result
            }
            Operation::ImportDraft { original, body } => {
                let mut store = self.mailbox()?;
                let before = store.latest()["revision"].clone();
                store
                    .import_draft(original, body)
                    .map(|key| {
                        if store.latest()["revision"] != before {
                            self.changes.send_replace(());
                        }
                        json!(key)
                    })
                    .map_err(String::from)
            }
            Operation::Organize(key, change) => self
                .mailbox()?
                .organize(key, change)
                .map(|()| {
                    self.changes.send_replace(());
                    json!({"updated":true})
                })
                .map_err(String::from),
            Operation::Compose(account, request) => self
                .mailbox()?
                .compose_as(account, *request)
                .map(|key| {
                    self.changes.send_replace(());
                    json!(key)
                })
                .map_err(String::from),
            Operation::PreviewBulk { targets, action } => self
                .mailbox()?
                .preview_bulk(&targets, action)
                .map_err(String::from),
            Operation::Bulk {
                base,
                targets,
                action,
            } => {
                let mut state = self.mailbox()?;
                state
                    .bulk(base, &targets, action)
                    .map(|changed| {
                        if changed != 0 {
                            self.changes.send_replace(());
                        }
                        json!({"changed": changed, "revision": state.latest()["revision"]})
                    })
                    .map_err(String::from)
            }
            Operation::Edit(edit) => {
                // Deterministic races for the disposable Qt fixture only.
                if std::env::var("PLUNDER_DISPOSABLE_SAMPLE").as_deref() == Ok("1")
                    && let Some(ms) = std::env::var("PLUNDER_FAKE_EDIT_DELAY_MS")
                        .ok()
                        .and_then(|s| s.parse::<u64>().ok())
                {
                    sleep(Duration::from_millis(ms.min(2000))).await;
                }
                self.edit(edit)
            }
            Operation::Apply { command } => self.apply(command, None),
            Operation::SaveDraft { session, command } => self.apply(command, Some(session)),
            Operation::Checkpoint { session, draft } => self
                .mailbox()?
                .checkpoint(session, draft)
                .map(|_| json!({"updated": true}))
                .map_err(String::from),
            Operation::CheckMail => {
                jobs.wake.notify_one();
                Ok(json!(true))
            }
            Operation::StopMail { run } => {
                jobs.cancel(run);
                Ok(json!(true))
            }
            Operation::Retire { pid } => {
                // Recheck at the service, after the desktop's status probe.
                let remaining = slots.try_acquire_many((CLIENTS - 1) as u32);
                if pid != std::process::id()
                    || !jobs.replaceable
                    || remaining.is_err()
                    || jobs.state.borrow()["running"] == true
                {
                    return send(&mut stream, Ok(json!({"stopped":false}))).await;
                }
                slots.close();
                let reply = send(&mut stream, Ok(json!({"stopped":true}))).await;
                self.stop.notify_one();
                return reply;
            }
            Operation::Shutdown => {
                send(&mut stream, Ok(json!({"stopped":true}))).await?;
                self.stop.notify_one();
                return Ok(());
            }
            Operation::NotificationConnections(active) => {
                self.mailbox()?.reconcile_notifications(&active)?;
                Ok(json!({}))
            }
            Operation::NotifyMail(info) => {
                (self.new_mail)(notifications::Notice::from_progress(&info));
                Ok(json!({}))
            }
            Operation::NotificationResponse { token, dismissed } => {
                #[cfg(target_os = "macos")]
                {
                    let target = self.mailbox()?.take_notification(&token, millis())?;
                    if !dismissed && let Some(target) = target {
                        jobs.activations.open(target, None);
                    }
                }
                #[cfg(not(target_os = "macos"))]
                let _ = (token, dismissed);
                Ok(json!({}))
            }
            Operation::Watch { session, desktop } => {
                let mut activation = desktop.then(|| jobs.activations.subscribe());
                let _recovery = RecoverOnDisconnect(self, session);
                let mut changes = self.changes.subscribe();
                let mut progress = jobs.state.subscribe();
                let mut disconnect = [0_u8; 1];
                loop {
                    let mut update = self.watch_update()?;
                    update["backgroundMail"] = progress.borrow_and_update().clone();
                    if let Some(receiver) = &mut activation {
                        receiver.mark_unchanged();
                        if let Some(target) = jobs.activations.take() {
                            update["activation"] = target;
                        }
                    }
                    send(&mut stream, Ok(update)).await?;
                    tokio::select! {
                        _ = stream.read(&mut disconnect) => return Ok(()),
                        _ = changes.changed() => {}
                        _ = progress.changed() => {}
                        _ = async { activation.as_mut().unwrap().changed().await }, if desktop => {}
                    }
                }
            }
        };
        send(&mut stream, response).await
    }
}

async fn send(stream: &mut UnixStream, reply: Reply) -> io::Result<()> {
    timeout(DEADLINE, ipc::write(stream, &reply)).await?
}

// These jobs run in dedicated child processes. Leave foreground reads,
// writes and the long-lived service at their inherited priority.
fn background_job(args: &[PathBuf]) -> bool {
    match args {
        [flag] => flag.as_os_str() == "--extract-pdf",
        [group, action, ..] if group.as_os_str() == "provider" => {
            matches!(
                action.to_str(),
                Some("tick" | "poll" | "sync" | "discover-archive" | "viewed")
            )
        }
        _ => false,
    }
}

fn main() -> io::Result<()> {
    // Synchronous plugin children need no service runtime or reactor descriptors.
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if let [flag, rest @ ..] = args.as_slice()
        && flag.as_os_str() == plugin_worker::SUPERVISED
    {
        let worker = plugin_worker::Worker::parse(rest)
            .ok_or_else(|| io::Error::other("Invalid supervised plugin"))?;
        return plugin_worker::child(worker, true);
    }
    if let Some(worker) = plugin_worker::Worker::parse(&args) {
        return plugin_worker::child(worker, false);
    }
    #[cfg(target_os = "macos")]
    if plugin_worker::macos::is_helper()? {
        return Err(io::Error::other("Expected a plugin worker command"));
    }
    service_main(args)
}

#[tokio::main(flavor = "current_thread")]
async fn service_main(mut args: Vec<PathBuf>) -> io::Result<()> {
    const USAGE: &str = "Usage: plunderd [--password-stdin] | plunderd --check-send-guard | plunderd --check-send-guards | plunderd provider COMMAND | plunderd backup FILE [GROUPS] | plunderd restore FILE NEW_PROFILE | plunderd settings import|export|diff|sync FILE | plunderd --backup-every MINUTES DIR GROUPS [--sync-settings FILE]";
    if args.len() == 1 && args[0].as_os_str() == "--check-send-guards" {
        let verified = tokio::task::spawn_blocking(|| {
            subject_check::check(" ") == Some(false)
                && subject_check::check("{{date}}") == Some(true)
                && subject_check::placeholders("{{date}}") == Some(false)
                && subject_check::placeholders(" ") == Some(true)
        })
        .await
        .unwrap_or(false);
        if !verified {
            return Err(io::Error::other("Send guards unavailable"));
        }
        let guards = plunder_plugin_host::Plugin::SEND_GUARDS.map(|plugin| plugin.id());
        println!("{}", json!({"guards":guards,"verified":true}));
        return Ok(());
    }
    if args.len() == 1 && args[0].as_os_str() == "--check-send-guard" {
        // Exercise the actual blocking dispatch callback, subprocess and
        // watchdog with fixed probes, without opening any mailbox.
        let ready = tokio::task::spawn_blocking(|| {
            subject_check::check("Synthetic check") == Some(true)
                && subject_check::check(" \u{a0} ") == Some(false)
        })
        .await
        .unwrap_or(false);
        if !ready {
            return Err(io::Error::other("Required subject check unavailable"));
        }
        println!(
            "{}",
            json!({"guard":"plunder.blank-subject","verified":true})
        );
        return Ok(());
    }
    if background_job(&args) {
        // Scheduling is best effort. A restricted environment must still sync.
        let _ = rustix::process::nice(5);
    }
    if args.len() == 1 && args[0].as_os_str() == "--extract-pdf" {
        return extraction::pdf_child();
    }
    let password_mode = args
        .first()
        .is_some_and(|arg| arg.as_os_str() == "--password-stdin");
    if password_mode {
        args.remove(0);
    }
    let sync = if args.len() >= 2 && args[args.len() - 2].as_os_str() == "--sync-settings" {
        let path = args.pop();
        args.pop();
        path
    } else {
        None
    };
    let schedule = if let [flag, minutes, folder, groups] = args.as_slice()
        && flag.as_os_str() == "--backup-every"
    {
        let minutes = minutes
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
            .ok_or_else(|| io::Error::other(USAGE))?;
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(io::Error::other("expected absolute backup directory"));
        }
        let config = (
            minutes,
            folder.clone(),
            groups
                .to_str()
                .ok_or_else(|| io::Error::other(USAGE))?
                .to_string(),
        );
        args.clear();
        Some(config)
    } else {
        None
    };
    match args.as_slice() {
        [arg] if matches!(arg.to_str(), Some("--help" | "-h")) => {
            println!(
                "{USAGE}\nSet PLUNDER_RUNTIME_DIR to select the source profile. Quit Plunder before backup or restore. Restore needs the original profile key and a new directory."
            );
            return Ok(());
        }
        [arg] if matches!(arg.to_str(), Some("--version" | "-V")) => {
            println!("plunderd {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [] => {}
        [cmd, _, ..] if cmd.as_os_str() == "provider" && !password_mode => {}
        [cmd, _] if cmd.as_os_str() == "backup" => {}
        [cmd, _, _] if matches!(cmd.to_str(), Some("restore" | "backup" | "settings")) => {}
        _ => return Err(io::Error::other(USAGE)),
    }
    let path = ipc::socket_path()?;
    let provider = args.first().is_some_and(|a| a.as_os_str() == "provider");
    let lock;
    if !provider {
        let lock_path = path.with_extension("lock");
        // Hold the lock until after the socket is removed. A stale socket can then
        // be reclaimed after a crash without unlinking a running service.
        lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Plunder service already running"))?;
    }
    let dir = path.parent().expect("absolute socket path");
    if (!args.is_empty() || schedule.is_some() || sync.is_some())
        && std::env::var("PLUNDER_DISPOSABLE_SAMPLE").as_deref() == Ok("1")
    {
        return Err(io::Error::other(
            "this operation requires a persistent profile",
        ));
    }
    if provider {
        if !matches!(
            args[1].to_str(),
            Some(
                "draft"
                    | "tick"
                    | "check-send-setup"
                    | "manage"
                    | "sync"
                    | "poll"
                    | "disconnect"
                    | "remove"
                    | "reauthorize"
            )
        ) {
            return plunder_live::run(dir, &args[1..], None, None, &[], None);
        }
        let dir = dir.to_owned();
        return tokio::task::spawn_blocking(move || {
            use plunder_plugin_host::Plugin;
            plunder_live::run(
                &dir,
                &args[1..],
                Some(draft_tools::connected),
                Some(follow_ups::connected),
                &[
                    (Plugin::Subject, subject_check::check),
                    (Plugin::Placeholders, subject_check::placeholders),
                ],
                Some(notifications::forward),
            )
        })
        .await
        .map_err(|_| io::Error::other("Provider command failed"))?;
    }
    let secret = if password_mode {
        use std::io::{BufRead, IsTerminal, Read};
        if io::stdin().is_terminal() {
            return Err(io::Error::other(
                "pipe one password line from a password manager",
            ));
        }
        let mut secret = zeroize::Zeroizing::new(Vec::new());
        io::stdin()
            .lock()
            .take(4097)
            .read_until(b'\n', &mut secret)?;
        if secret.len() > 4096 {
            return Err(io::Error::other("password line too long"));
        }
        if secret.last() == Some(&b'\n') {
            secret.pop();
        }
        Some(secret)
    } else {
        None
    };
    let password = secret.as_ref().map(|s| s.as_slice());
    if !args.is_empty() && args[0].as_os_str() != "settings" {
        if args[0].as_os_str() == "restore" {
            if let Some(password) = password {
                Store::restore_password(
                    dir,
                    &args[1],
                    &args[2],
                    password,
                    plunder_fake::NOW,
                    ipc::MAX_PAYLOAD,
                )?;
            } else {
                Store::restore_backup(
                    dir,
                    &args[1],
                    &args[2],
                    plunder_fake::NOW,
                    ipc::MAX_PAYLOAD,
                )?;
            }
            println!("Restored a new profile. Enable Follow-ups again to resume saved reminders.");
        } else {
            let scope = if args.len() == 3 {
                args[2].to_str().ok_or_else(|| io::Error::other(USAGE))?
            } else {
                "all"
            };
            plunder_store::ArchivePlan::new(dir, password, scope)?.save(
                &args[1],
                plunder_fake::NOW,
                ipc::MAX_PAYLOAD,
            )?;
            println!("Encrypted backup saved. Keep the original profile key.");
        }
        return Ok(());
    }
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if !meta.file_type().is_socket() {
            return Err(io::Error::other("refusing to replace a non-socket"));
        }
        fs::remove_file(&path)?;
    }
    let messages = plunder_fake::messages();
    let mailbox = if let Some(password) = password {
        Store::unlock(dir, password, messages, plunder_fake::NOW, ipc::MAX_PAYLOAD)?
    } else if std::env::var("PLUNDER_DISPOSABLE_SAMPLE").as_deref() == Ok("1")
        && std::env::var_os("PLUNDER_RUNTIME_DIR").is_some()
        && !dir.join("mail.sqlite").try_exists()?
    {
        let mut messages = messages;
        if std::env::var("PLUNDER_LARGE_SAMPLE").as_deref() == Ok("1") {
            plunder_fake::extend_sample(&mut messages);
        }
        Store::disposable(messages, plunder_fake::NOW, ipc::MAX_PAYLOAD)?
    } else {
        Store::open(dir, messages, plunder_fake::NOW, ipc::MAX_PAYLOAD)?
    };
    if let [_, action, file] = args.as_slice() {
        println!(
            "{}",
            mailbox.portable(
                dir,
                action.to_str().ok_or_else(|| io::Error::other(USAGE))?,
                file
            )?
        );
        return Ok(());
    }
    let schedule = schedule
        .map(|(interval, folder, scope)| {
            plunder_store::ArchivePlan::new(dir, password, &scope)
                .map(|plan| (plan, interval, folder))
        })
        .transpose()?;
    drop(secret);
    let listener = UnixListener::bind(&path)?;
    let _cleanup = Socket(path.clone());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let persistent = !password_mode && std::env::var_os("PLUNDER_DISPOSABLE_SAMPLE").is_none();
    let jobs = Arc::new(background::Background::new(
        persistent,
        persistent
            && schedule.is_none()
            && sync.is_none()
            && std::env::var_os("PLUNDER_SAFE_MODE").is_none(),
    )?);
    let mailbox = Arc::new(Mutex::new(mailbox));
    let service = Arc::new(Service {
        mailbox: mailbox.clone(),
        changes: watch::channel(()).0,
        stop: Notify::new(),
        worker: follow_ups::Worker::default(),
        new_mail: notifications::for_profile(
            dir,
            std::env::var_os("PLUNDER_RUNTIME_DIR").is_some(),
            jobs.activations.clone(),
            mailbox,
        ),
    });
    let extractor = tokio::spawn(extraction::run(service.clone()));
    let worker = tokio::spawn(service.clone().run_follow_ups());
    let background = jobs.run(dir, &service.new_mail);
    tokio::pin!(background);
    let slots = Arc::new(Semaphore::new(CLIENTS));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut maintenance = tokio::time::interval(Duration::from_secs(60));
    let mut dispatch = tokio::time::interval(Duration::from_secs(1));
    dispatch.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    println!("Plunder sample service ready");
    loop {
        tokio::select! {
            _ = term.recv() => break,
            _ = tokio::signal::ctrl_c() => break,
            _ = service.stop.notified() => break,
            _ = &mut background, if persistent => unreachable!(),
            _ = maintenance.tick() => {
                if let Some(file)=&sync {
                    match service.mailbox()?.portable(dir,"sync",file) {
                        Ok("imported")=>{service.changes.send_replace(());}
                        Err(error)=>eprintln!("Settings sync stopped. {error}"),
                        _=>()
                    }
                }
                if let Some((plan,interval,folder))=&schedule {
                    let store=service.mailbox()?;
                    if plan.scheduled(&store,folder,*interval,millis(),plunder_fake::NOW).is_err(){
                        eprintln!("Scheduled backup failed");
                    }
                }
                if service.maintain().is_err(){eprintln!("Could not refresh offline bodies");}
            }
            _ = dispatch.tick() => {
                if service.outbox(None).is_err() {
                    eprintln!("Could not process sample outbox");
                }
            }
            connection = listener.accept() => {
                let stream = match connection {
                    Ok((stream, _)) => stream,
                    Err(error) => {
                        // Back off on transient failures such as descriptor exhaustion.
                        eprintln!("Plunder could not accept a connection: {error}");
                        sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
                let service = service.clone();
                let jobs = jobs.clone();
                let slots = slots.clone();
                tokio::spawn(async move {
                    let _slot = slot;
                    if let Err(error) = service.serve(stream, &jobs, &slots).await {
                        eprintln!("Plunder IPC request failed ({:?})", error.kind());
                    }
                });
            }
        }
    }
    extractor.abort();
    worker.abort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn only_background_workers_yield_cpu_priority() {
        let background = |args: &str| {
            background_job(
                &args
                    .split_whitespace()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            )
        };
        for args in [
            "provider sync lab --desktop",
            "provider discover-archive lab generation",
            "provider viewed lab",
            "provider poll",
            "provider poll --desktop",
            "provider tick",
            "provider tick --desktop",
            "--extract-pdf",
        ] {
            assert!(background(args), "{args}");
        }
        for args in [
            "",
            "provider desktop-read lab",
            "provider browse lab",
            "provider edit sync",
            "provider headers tick 0",
        ] {
            assert!(!background(args), "{args}");
        }
    }

    #[test]
    fn notification_click_can_be_claimed_by_only_one_desktop() {
        let activations = notifications::Activations::default();
        let first = activations.subscribe();
        let second = activations.subscribe();
        let target = json!({"followUps": true});

        activations.open(target.clone(), None);

        assert!(first.has_changed().unwrap());
        assert!(second.has_changed().unwrap());
        assert_eq!(activations.take(), Some(target));
        assert_eq!(activations.take(), None);
    }

    #[test]
    fn failed_delivery_stays_silent() {
        let service = Service {
            mailbox: Mutex::new(Store::disposable(vec![], plunder_fake::NOW, 1).unwrap()).into(),
            changes: watch::channel(()).0,
            stop: Notify::new(),
            worker: follow_ups::Worker::default(),
            new_mail: Box::new(|_| panic!("unexpected alert")),
        };
        let changes = service.changes.subscribe();
        assert!(service.receive_sample().is_err());
        assert!(!changes.has_changed().unwrap());
    }

    #[test]
    fn alert_once_without_clients_and_never_on_replay() {
        let alerts = Arc::new(AtomicUsize::new(0));
        let captured = alerts.clone();
        let mailbox = Store::disposable(
            plunder_fake::messages(),
            plunder_fake::NOW,
            ipc::MAX_PAYLOAD,
        )
        .unwrap();
        let service = Service {
            mailbox: Mutex::new(mailbox).into(),
            changes: watch::channel(()).0,
            stop: Notify::new(),
            worker: follow_ups::Worker::default(),
            new_mail: Box::new(move |notice| {
                assert_eq!(notice.lines(), ("Maya Chen", "Re: Winter field notes"));
                captured.fetch_add(1, Ordering::Relaxed);
            }),
        };
        assert_eq!(service.changes.receiver_count(), 0);
        assert_eq!(service.receive_sample().unwrap()["received"], true);
        assert_eq!(alerts.load(Ordering::Relaxed), 1);
        let _first = service.changes.subscribe();
        let _second = service.changes.subscribe();
        assert_eq!(service.receive_sample().unwrap()["received"], false);
        assert_eq!(alerts.load(Ordering::Relaxed), 1);
    }
}
