use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use plunder_domain::{Command, HeaderWindow, MessageKey};
use plunder_ipc::{self as ipc, Operation};
use std::{io, os::unix::process::CommandExt, pin::Pin, process::Stdio, time::Duration};
use tokio::sync::{mpsc, watch};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "Rust" {
        fn parse_profile_settings(source: &QString) -> QString;
        fn patch_profile_settings(source: &QString, changes: &QString) -> QString;
    }

    impl cxx_qt::Threading for Mailbox {}

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, disconnected)]
        #[qproperty(bool, restarting)]
        #[qproperty(QString, server_info)]
        #[qproperty(bool, draft_checks_enabled)]
        #[qproperty(QString, background_mail)]
        #[qproperty(QString, agenda)]
        #[qproperty(QString, preferences)]
        type Mailbox = super::Backend;

        #[qinvokable]
        fn start(self: Pin<&mut Self>);
        #[qinvokable]
        fn check_updates(&self, mode: u32);
        #[qsignal]
        fn update_result(self: Pin<&mut Self>, mode: u32, payload: QString);
        #[qinvokable]
        fn checkpoint(&self, payload: &QString) -> bool;
        #[qinvokable]
        fn outbox(&self, payload: &QString) -> bool;
        #[qsignal]
        fn pending_result(self: Pin<&mut Self>, payload: QString);
        #[qinvokable]
        fn configure(&self, payload: &QString) -> bool;
        #[qinvokable]
        fn revise(&self, payload: &QString) -> bool;
        #[qinvokable]
        fn remind(&self, payload: &QString) -> bool;
        #[qinvokable]
        fn check_draft(&self, payload: &QString) -> bool;
        #[qsignal]
        fn draft_checked(self: Pin<&mut Self>, payload: QString);
        #[qinvokable]
        fn dispatch(&self, payload: &QString) -> bool;
        #[qinvokable]
        fn bulk(&self, payload: &QString) -> bool;
        #[qsignal]
        fn bulk_finished(self: Pin<&mut Self>, accepted: bool, changed: u32, revision: u32);
        #[qinvokable]
        fn edit(&self, payload: &QString) -> bool;
        #[qsignal]
        fn edited(self: Pin<&mut Self>, token: u32, accepted: bool, revision: u32, movement: u32);
        #[qinvokable]
        fn shutdown(&self) -> bool;
        #[qinvokable]
        fn restart_server(self: Pin<&mut Self>) -> bool;
        #[qinvokable]
        fn check_mail(&self) -> bool;
        #[qinvokable]
        fn notification_response(&self, token: &QString, dismissed: bool) -> bool;
        #[qsignal]
        fn activated_mail(self: Pin<&mut Self>, payload: QString);
        #[qinvokable]
        fn stop_mail(&self, run: u32) -> bool;
        #[qinvokable]
        fn fetch(&self, token: u32, key: &QString);
        #[qinvokable]
        fn search(&self, token: u32, query: &QString);
        #[qinvokable]
        fn viewport(&self, token: u32, payload: &QString);
        #[qsignal]
        #[cxx_name = "windowReady"]
        fn window_ready(self: Pin<&mut Self>, token: u32, payload: QString);
        #[qsignal]
        fn headers(self: Pin<&mut Self>, payload: QString);
        #[qsignal]
        fn detail(self: Pin<&mut Self>, token: u32, payload: QString);
        #[qsignal]
        fn hits(self: Pin<&mut Self>, token: u32, payload: QString);
        #[qsignal]
        fn applied(self: Pin<&mut Self>, action: QString, revision: u32);
        #[qsignal]
        fn rejected(self: Pin<&mut Self>, action: QString);
        #[qsignal]
        fn stopped(self: Pin<&mut Self>);
    }
}

#[derive(Default)]
pub struct Backend {
    details: Option<watch::Sender<Option<(u32, MessageKey)>>>,
    windows: Option<watch::Sender<Option<(u32, HeaderWindow)>>>,
    searches: Option<watch::Sender<(u32, String)>>,
    disconnected: bool,
    restarting: bool,
    server_info: QString,
    server_pid: Option<u32>,
    draft_checks_enabled: bool,
    background_mail: QString,
    agenda: QString,
    preferences: QString,
    session: i64,
    commands: Option<mpsc::Sender<Operation>>,
}

struct Connection {
    stream: tokio::net::UnixStream,
    pid: Option<u32>,
    info: String,
}

async fn connect(session: i64, restart: Option<u32>) -> io::Result<Connection> {
    use io::ErrorKind::{ConnectionRefused, NotFound};
    let executable = std::env::current_exe()?.with_file_name("plunderd");
    let mut outcome = "";
    let status = if let Some(pid) = restart {
        // The prior watch and all in-flight reads have been dropped. A refusal
        // must reattach without a second, automatic attempt to stop the server.
        match ipc::retire_current(pid, &executable).await {
            Ok(true) => {
                outcome = "restarted";
                launch(&executable).await?
            }
            result => {
                outcome = if result.is_err() { "failed" } else { "busy" };
                ipc::call(Operation::Status).await?
            }
        }
    } else {
        match ipc::call(Operation::Status).await {
            Ok(status) if !ipc::retire_older(&status, &executable).await? => status,
            Ok(_) => launch(&executable).await?,
            Err(e) if matches!(e.kind(), NotFound | ConnectionRefused) => {
                launch(&executable).await?
            }
            Err(e) => return Err(e),
        }
    };
    let pid = status["pid"].as_u64().and_then(|v| u32::try_from(v).ok());
    let same_version = status["appVersion"] == env!("CARGO_PKG_VERSION");
    let same_build = status["buildStamp"]
        .as_u64()
        .zip(ipc::build_stamp(&executable).ok())
        .map(|(remote, local)| remote == local);
    if outcome == "restarted"
        && (pid == restart || pid.is_none() || !same_version || same_build != Some(true))
    {
        outcome = "failed";
    }
    let blocker = if pid.is_some() {
        ipc::restart_blocker(&status)
    } else {
        Some("unknown")
    };
    let info = serde_json::json!({
        "version": status["appVersion"], "desktop": env!("CARGO_PKG_VERSION"),
        "differentBuild": same_version && same_build == Some(false),
        "blocker": blocker,
        "outcome": outcome
    });
    Ok(Connection {
        stream: ipc::subscribe(session).await?,
        pid: pid.filter(|_| blocker.is_none()),
        info: info.to_string(),
    })
}

async fn launch(executable: &std::path::Path) -> io::Result<serde_json::Value> {
    use io::ErrorKind::{ConnectionRefused, NotFound};
    // Spawn only the adjacent, packaged service. Concurrent launches are
    // serialized by its lock. Closing a window leaves the service alive.
    let mut child = std::process::Command::new(executable)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    tokio::time::timeout(ipc::DEADLINE, async {
        loop {
            tokio::time::sleep(Duration::from_millis(30)).await;
            match ipc::call(Operation::Status).await {
                Err(e) if matches!(e.kind(), NotFound | ConnectionRefused) => continue,
                result => return result,
            }
        }
    })
    .await?
}

impl ffi::Mailbox {
    // Release discovery must never occupy the mailbox command queue.
    fn check_updates(&self, mode: u32) {
        use plunder_updates::Mode;
        let gui = self.qt_thread();
        std::thread::spawn(move || {
            let operation = match mode {
                1 => Mode::Scheduled,
                2 => Mode::Check,
                _ => Mode::Status,
            };
            let data = plunder_updates::status(operation)
                .map(|value| value.to_string())
                .unwrap_or_default();
            let _ = gui.queue(move |obj| obj.update_result(mode, QString::from(&data)));
        });
    }

    fn start(mut self: Pin<&mut Self>) {
        if self.commands.as_ref().is_some_and(|tx| !tx.is_closed()) {
            return;
        }
        self.as_mut().set_disconnected(false);
        let mut random = [0u8; 8];
        if getrandom::fill(&mut random).is_err() {
            self.as_mut().set_disconnected(true);
            return;
        }
        let session = i64::from_le_bytes(random);
        self.as_mut().rust_mut().session = session;
        let gui = self.qt_thread();
        let (send, mut receive) = mpsc::channel(32);
        let (details, mut selection) = watch::channel(None);
        let (windows, mut viewport) = watch::channel(None);
        self.as_mut().rust_mut().windows = Some(windows);
        let (searches, mut queries) = watch::channel((0, String::new()));
        self.as_mut().rust_mut().details = Some(details);
        self.as_mut().rust_mut().searches = Some(searches);
        self.rust_mut().commands = Some(send);
        let mut restart = None;
        std::thread::spawn(move || loop {
            let mut next = None;
            let run = async {
                let Connection {
                    mut stream,
                    info,
                    pid,
                } = connect(session, restart).await?;
                // Subscribe before acknowledging a restart. A listening socket
                // alone is not evidence that this mailbox can be read.
                let mut first = Some(info);
                // Subscribe before paging. If updates coalesce, recover at a
                // coherent revision instead of applying a delta across a gap.
                let headers = async {
                    let mut revision = None;
                    loop {
                        let event = if first.is_some() {
                            tokio::time::timeout(ipc::DEADLINE, ipc::receive(&mut stream)).await??
                        } else {
                            ipc::receive(&mut stream).await?
                        };
                        // Grants can change without a mailbox revision.
                        let background = event["backgroundMail"].to_string();
                        let checks = event["draftChecksEnabled"] == true;
                        let agenda = event["followUpAgenda"].to_string();
                        let prefs = event["followUpAccounts"].to_string();
                        if gui
                            .queue(move |mut obj| {
                                obj.as_mut().set_background_mail(QString::from(&background));
                                obj.as_mut().set_preferences(QString::from(&prefs));
                                obj.as_mut().set_agenda(QString::from(&agenda));
                                obj.set_draft_checks_enabled(checks);
                            })
                            .is_err()
                        {
                            return Ok(());
                        }
                        // A click can arrive without a change to the mailbox revision.
                        if let Some(target) = event.get("activation") {
                            let target = target.to_string();
                            if gui
                                .queue(move |obj| obj.activated_mail(QString::from(&target)))
                                .is_err()
                            {
                                return Ok(());
                            }
                        }
                        let next = event["revision"]
                            .as_u64()
                            .ok_or_else(|| io::Error::other("invalid revision"))?;
                        if revision.is_some_and(|last| next <= last) {
                            continue;
                        }
                        let update = if event["windowed"] == true
                            || (event["reloadHeaders"] != true
                                && revision.is_some_and(|last| next == last + 1))
                        {
                            event
                        } else {
                            ipc::headers(None).await?
                        };
                        revision = update["revision"].as_u64();
                        let json = update.to_string();
                        let connected = first.take();
                        if gui
                            .queue(move |mut obj| {
                                obj.as_mut().headers(QString::from(&json));
                                if let Some(info) = connected {
                                    obj.as_mut().rust_mut().server_pid = pid;
                                    obj.as_mut().set_server_info(QString::from(&info));
                                    obj.set_restarting(false);
                                }
                            })
                            .is_err()
                        {
                            return Ok(());
                        }
                    }
                };
                // Bound concurrent reads separately from writes. A slow detail
                // must never hold up a new selection, a command or shutdown.
                let reads = async {
                    let mut pending = tokio::task::JoinSet::new();
                    loop {
                        tokio::select! {
                            changed = selection.changed() => {
                                if changed.is_err() { return Ok(()); }
                                let request = *selection.borrow_and_update();
                                if let Some((token, target)) = request {
                                    if pending.len() >= 2 {
                                        pending.abort_all();
                                    }
                                    pending.spawn(async move {
                                        (token, ipc::call(Operation::Detail { target }).await)
                                    });
                                }
                            }
                            Some(result) = pending.join_next(), if !pending.is_empty() => {
                                let Ok((token, result)) = result else { continue };
                                let json = result.map(|v| v.to_string()).unwrap_or_default();
                                if gui.queue(move |obj| obj.detail(token, QString::from(&json))).is_err() {
                                    return Ok(());
                                }
                            }
                        }
                    }
                };
                // Coalesce rapid scroll events. QML rejects replies overtaken
                // by a newer selection, filter, mailbox revision or reconnect.
                let windows = async {
                    while viewport.changed().await.is_ok() {
                        let request = viewport.borrow_and_update().clone();
                        let Some((token, request)) = request else {
                            continue;
                        };
                        let page = ipc::call(Operation::Window(request)).await?;
                        let json = page.to_string();
                        if gui
                            .queue(move |obj| obj.window_ready(token, QString::from(&json)))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(())
                };
                let searches = async {
                    while queries.changed().await.is_ok() {
                        let (token, query) = queries.borrow_and_update().clone();
                        let result = ipc::headers(Some(query)).await?;
                        let json = result.to_string();
                        if gui
                            .queue(move |obj| obj.hits(token, QString::from(&json)))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(())
                };
                let requests = async {
                    while let Some(op) = receive.recv().await {
                        let token = match &op {
                            Operation::Edit(edit) => Some(edit.token),
                            _ => None,
                        };
                        let action = match &op {
                            Operation::Edit(_) => "",
                            Operation::Bulk { .. } => "bulk",
                            Operation::DraftReview { .. } => "check",
                            Operation::Outbox(_) => "outbox",
                            Operation::Checkpoint { draft: Some(_), .. } => "checkpoint",
                            Operation::Checkpoint { draft: None, .. } => "clear",
                            Operation::SaveDraft { .. } => "save",
                            Operation::Apply { command, .. } => match command {
                                Command::Save { .. } => "save",
                                Command::Account { .. } => "account",
                                Command::Archive { .. } => "archive",
                                Command::Restore { .. } => "restore",
                                Command::Trash { .. } => "trash",
                                Command::Undo { .. } => "undo",
                                _ => "",
                            },
                            Operation::FollowUps(ipc::FollowUps::ConfigureAccount { .. }) => {
                                "configure"
                            }
                            Operation::FollowUps(ipc::FollowUps::EditAccount { .. }) => "revise",
                            Operation::FollowUps(_) => "remind",
                            Operation::NotificationResponse { .. }
                            | Operation::CheckMail
                            | Operation::StopMail { .. } => "",
                            Operation::Retire { pid } => {
                                // FIFO barrier: finish earlier writes, then end
                                // this subscription without emitting stopped().
                                next = Some(*pid);
                                break;
                            }
                            Operation::Shutdown => {
                                ipc::call(op).await?;
                                let _ = gui.queue(|obj| obj.stopped());
                                break;
                            }
                            _ => unreachable!(),
                        };
                        let result = match ipc::request(op).await {
                            Ok(reply) => reply.ok(),
                            Err(e) if e.kind() == io::ErrorKind::InvalidInput => None,
                            Err(e) => return Err(e),
                        };
                        if action == "bulk" {
                            let accepted = result.is_some();
                            let reply = result.unwrap_or_default();
                            let changed = reply["changed"].as_u64().unwrap_or_default() as u32;
                            let revision = reply["revision"].as_u64().unwrap_or_default() as u32;
                            if gui
                                .queue(move |obj| obj.bulk_finished(accepted, changed, revision))
                                .is_err()
                            {
                                break;
                            }
                        } else if action == "check" {
                            let data = result.unwrap_or_default().to_string();
                            if gui
                                .queue(move |obj| obj.draft_checked(QString::from(&data)))
                                .is_err()
                            {
                                break;
                            }
                        } else if action == "outbox" {
                            let data = result.unwrap_or_default().to_string();
                            if gui
                                .queue(move |obj| obj.pending_result(QString::from(&data)))
                                .is_err()
                            {
                                break;
                            }
                        } else if let Some(token) = token {
                            // A reply corresponds to exactly one queued request. Watch
                            // updates may arrive either before or after this signal.
                            let accepted = result.is_some();
                            let reply = result.unwrap_or_default();
                            let revision = reply["revision"].as_u64().unwrap_or_default() as u32;
                            let movement =
                                reply["moveRevision"].as_u64().unwrap_or_default() as u32;
                            if gui
                                .queue(move |obj| obj.edited(token, accepted, revision, movement))
                                .is_err()
                            {
                                break;
                            }
                        } else if let Some(reply) = result {
                            if !action.is_empty() {
                                let revision = reply["moveRevision"]
                                    .as_u64()
                                    .and_then(|n| u32::try_from(n).ok())
                                    .unwrap_or_default();
                                let _ = gui
                                    .queue(move |obj| obj.applied(QString::from(action), revision));
                            }
                        } else {
                            let _ = gui.queue(move |obj| obj.rejected(QString::from(action)));
                        }
                    }
                    Ok(())
                };
                tokio::select! {
                    biased;
                    result = requests => result,
                    result = headers => result,
                    result = reads => result,
                    result = windows => result,
                    result = searches => result,
                }
            };
            let result: io::Result<()> = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .and_then(|rt| rt.block_on(run));
            if let Err(error) = result {
                eprintln!("Plunder service connection failed: {error}");
                drop(receive);
                let _ = gui.queue(|mut obj| {
                    obj.as_mut().rust_mut().server_pid = None;
                    obj.as_mut().set_server_info(QString::default());
                    obj.as_mut().set_disconnected(true);
                    obj.set_restarting(false);
                });
                break;
            }
            if next.is_none() {
                break;
            }
            restart = next;
        });
    }

    fn fetch(&self, token: u32, key: &QString) {
        if let (Some(tx), Ok(target)) = (&self.details, serde_json::from_str(&key.to_string())) {
            tx.send_replace(Some((token, target)));
        }
    }

    fn viewport(&self, token: u32, payload: &QString) {
        if let (Some(tx), Ok(request)) = (&self.windows, serde_json::from_str(&payload.to_string()))
        {
            tx.send_replace(Some((token, request)));
        }
    }

    fn search(&self, token: u32, query: &QString) {
        if let Some(tx) = &self.searches {
            tx.send_replace((token, query.to_string()));
        }
    }

    fn checkpoint(&self, payload: &QString) -> bool {
        let Ok(draft) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        self.commands.as_ref().is_some_and(|tx| {
            tx.try_send(Operation::Checkpoint {
                session: self.session,
                draft,
            })
            .is_ok()
        })
    }

    fn outbox(&self, payload: &QString) -> bool {
        let Ok(action) = serde_json::from_str::<ipc::Outbox>(&payload.to_string()) else {
            return false;
        };
        // No desktop route to repeat an uncertain submission.
        if matches!(action, ipc::Outbox::RequeueWithDuplicateRisk(_)) {
            return false;
        }
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::Outbox(action)).is_ok())
    }

    fn configure(&self, payload: &QString) -> bool {
        let Ok((account, version, key, value)) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        let op = Operation::FollowUps(ipc::FollowUps::ConfigureAccount {
            account,
            version,
            key,
            value,
        });
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(op).is_ok())
    }

    fn revise(&self, payload: &QString) -> bool {
        let Ok((account, version, time)) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        let op = Operation::FollowUps(ipc::FollowUps::EditAccount {
            account,
            version,
            time,
        });
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(op).is_ok())
    }

    fn check_draft(&self, payload: &QString) -> bool {
        let Ok(target) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        let op = Operation::DraftReview {
            target,
            action: ipc::DraftAction::Check,
            file: None,
        };
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(op).is_ok())
    }

    fn remind(&self, payload: &QString) -> bool {
        let Ok((key, time, cancel)) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        let op = Operation::FollowUps(ipc::FollowUps::Schedule { key, time, cancel });
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(op).is_ok())
    }

    fn bulk(&self, payload: &QString) -> bool {
        let Ok(op @ Operation::Bulk { .. }) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(op).is_ok())
    }

    fn edit(&self, payload: &QString) -> bool {
        let Ok(edit) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::Edit(edit)).is_ok())
    }

    fn dispatch(&self, payload: &QString) -> bool {
        let Ok(command) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        let op = match command {
            Command::Save { .. } => Operation::SaveDraft {
                session: self.session,
                command,
            },
            _ => Operation::Apply { command },
        };
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(op).is_ok())
    }

    fn notification_response(&self, token: &QString, dismissed: bool) -> bool {
        self.commands.as_ref().is_some_and(|tx| {
            tx.try_send(Operation::NotificationResponse {
                token: token.to_string(),
                dismissed,
            })
            .is_ok()
        })
    }

    fn check_mail(&self) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::CheckMail).is_ok())
    }

    fn stop_mail(&self, run: u32) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::StopMail { run }).is_ok())
    }

    fn restart_server(mut self: Pin<&mut Self>) -> bool {
        let Some(pid) = self.server_pid else {
            return false;
        };
        if self.restarting
            || !self
                .commands
                .as_ref()
                .is_some_and(|tx| tx.try_send(Operation::Retire { pid }).is_ok())
        {
            return false;
        }
        self.as_mut().set_restarting(true);
        true
    }

    fn shutdown(&self) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::Shutdown).is_ok())
    }
}

fn parse_profile_settings(source: &QString) -> QString {
    ipc::settings::parse(&source.to_string())
        .map(|data| QString::from(&data.to_string()))
        .unwrap_or_default()
}

fn patch_profile_settings(source: &QString, changes: &QString) -> QString {
    serde_json::from_str(&changes.to_string())
        .ok()
        .and_then(|patch| ipc::settings::patch(&source.to_string(), &patch))
        .map(|text| QString::from(&text))
        .unwrap_or_default()
}
