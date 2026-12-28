//! Local sample mailbox. The process owns state independently of any window.
use plunder_ipc::{self as ipc, Command, DEADLINE, Operation, Reply, Request, VERSION};
use plunder_store::MemoryStore;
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
    mailbox: Mutex<MemoryStore>,
    changes: watch::Sender<()>,
    stop: Notify,
}

impl Service {
    fn mailbox(&self) -> io::Result<std::sync::MutexGuard<'_, MemoryStore>> {
        self.mailbox
            .lock()
            .map_err(|_| io::Error::other("mailbox unavailable"))
    }

    fn apply(&self, command: Command) -> Reply {
        let mut state = self.mailbox.lock().map_err(|_| "mailbox unavailable")?;
        state.apply(command)?;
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
            Operation::Status => Ok(json!({"version": VERSION, "mode": "sample", "running": true})),
            Operation::Page { offset, query } => Ok(self.mailbox()?.page(offset, query.as_deref())),
            Operation::Detail { target } => {
                let result = self.mailbox()?.detail(target).map_err(String::from);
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
            Operation::Apply { command } => self.apply(command),
            Operation::Shutdown => {
                send(&mut stream, Ok(json!({"stopped":true}))).await?;
                self.stop.notify_one();
                return Ok(());
            }
            Operation::Watch => {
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
                "plunderd — run the in-memory Plunder sample service in the foreground.\nSet PLUNDER_RUNTIME_DIR for an isolated instance. Stop with plunder shutdown."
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
    let listener = UnixListener::bind(&path)?;
    let _cleanup = Socket(path.clone());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let service = Arc::new(Service {
        mailbox: Mutex::new(
            MemoryStore::new(
                plunder_fake::messages(),
                plunder_fake::NOW,
                ipc::MAX_PAYLOAD,
            )
            .map_err(io::Error::other)?,
        ),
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
                        // Usually out of file descriptors. Exiting would lose
                        // every draft, so wait for some to be released.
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
