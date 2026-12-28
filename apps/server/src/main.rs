//! Local sample mailbox. The process owns state independently of any window.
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
    mailbox: Mutex<Store>,
    changes: watch::Sender<()>,
    stop: Notify,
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

impl Service {
    fn mailbox(&self) -> io::Result<std::sync::MutexGuard<'_, Store>> {
        self.mailbox
            .lock()
            .map_err(|_| io::Error::other("mailbox unavailable"))
    }

    fn apply(&self, command: Command, session: Option<i64>) -> Reply {
        let mut state = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
        state.apply_for(command, session)?;
        self.changes.send_replace(());
        Ok(
            json!({"updated":true, "moveRevision": state.latest()["moveRevision"], "revision":state.latest()["revision"]}),
        )
    }

    async fn serve(&self, mut stream: UnixStream) -> io::Result<()> {
        ipc::check_peer(&stream)?;
        let request: Request = timeout(DEADLINE, ipc::read(&mut stream)).await??;
        if request.version != VERSION {
            return send(&mut stream, Err("incompatible protocol version".into())).await;
        }
        let response = match request.operation {
            Operation::Status => {
                let state = self.mailbox()?;
                Ok(
                    json!({"version": VERSION, "mode": "sample", "running": true,
                    "pid": std::process::id(), "subscribers": self.changes.receiver_count(),
                    "revision": state.latest()["revision"], "unread": state.unified_unread()}),
                )
            }
            Operation::ReceiveSample => {
                let mut state = self.mailbox()?;
                state
                    .receive(plunder_fake::reply())
                    .map(|received| {
                        if received {
                            self.changes.send_replace(());
                        }
                        json!({"received":received, "revision":state.latest()["revision"]})
                    })
                    .map_err(String::from)
            }
            Operation::Page { offset, query } => Ok(self.mailbox()?.page(offset, query.as_deref())),
            Operation::Detail { target } => {
                let mut result = self.mailbox()?.detail(target).map_err(String::from);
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
            Operation::Apply { command } => self.apply(command, None),
            Operation::SaveDraft { session, command } => self.apply(command, Some(session)),
            Operation::Checkpoint { session, draft } => self
                .mailbox()?
                .checkpoint(session, draft)
                .map(|_| json!({"updated": true}))
                .map_err(String::from),
            Operation::Shutdown => {
                send(&mut stream, Ok(json!({"stopped":true}))).await?;
                self.stop.notify_one();
                return Ok(());
            }
            Operation::Watch { session } => {
                let _recovery = RecoverOnDisconnect(self, session);
                let mut changes = self.changes.subscribe();
                let mut disconnect = [0_u8; 1];
                loop {
                    let update = self.mailbox()?.latest().clone();
                    send(&mut stream, Ok(update)).await?;
                    tokio::select! {
                        _ = stream.read(&mut disconnect) => return Ok(()),
                        _ = changes.changed() => {}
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--help" | "-h") => {
            println!(
                "plunderd — run the encrypted Plunder sample service in the foreground.\nSet PLUNDER_RUNTIME_DIR for an isolated instance. Stop with plunder shutdown."
            );
            return Ok(());
        }
        Some(_) => return Err(io::Error::other("usage: plunderd")),
        None => {}
    }
    let path = ipc::socket_path()?;
    // Hold the lock until after the socket is removed. A stale socket can then
    // be reclaimed after a crash without unlinking a running service.
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    lock.try_lock()
        .map_err(|_| io::Error::other("Plunder service already running"))?;
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if !meta.file_type().is_socket() {
            return Err(io::Error::other("refusing to replace a non-socket"));
        }
        fs::remove_file(&path)?;
    }
    let dir = path.parent().expect("absolute socket path");
    let messages = plunder_fake::messages();
    let mailbox = if std::env::var("PLUNDER_DISPOSABLE_SAMPLE").as_deref() == Ok("1")
        && std::env::var_os("PLUNDER_RUNTIME_DIR").is_some()
        && !dir.join("mail.sqlite").try_exists()?
    {
        Store::disposable(messages, plunder_fake::NOW, ipc::MAX_PAYLOAD)?
    } else {
        Store::open(dir, messages, plunder_fake::NOW, ipc::MAX_PAYLOAD)?
    };
    let listener = UnixListener::bind(&path)?;
    let _cleanup = Socket(path.clone());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let service = Arc::new(Service {
        mailbox: Mutex::new(mailbox),
        changes: watch::channel(()).0,
        stop: Notify::new(),
    });
    let slots = Arc::new(Semaphore::new(32));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    println!("Plunder sample service ready");
    loop {
        tokio::select! {
            _ = term.recv() => break,
            _ = tokio::signal::ctrl_c() => break,
            _ = service.stop.notified() => break,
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
                tokio::spawn(async move {
                    let _slot = slot;
                    if let Err(error) = service.serve(stream).await {
                        eprintln!("Plunder IPC request failed ({:?})", error.kind());
                    }
                });
            }
        }
    }
    Ok(())
}
