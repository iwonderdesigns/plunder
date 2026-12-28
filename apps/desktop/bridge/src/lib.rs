use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use plunder_domain::Command;
use plunder_ipc::{self as ipc, Operation};
use std::{io, os::unix::process::CommandExt, pin::Pin, process::Stdio, time::Duration};
use tokio::sync::mpsc;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    impl cxx_qt::Threading for Mailbox {}

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, snapshot)]
        #[qproperty(bool, disconnected)]
        type Mailbox = super::Backend;

        #[qinvokable]
        fn start(self: Pin<&mut Self>);
        #[qinvokable]
        fn dispatch(&self, id: u32, payload: &QString) -> bool;
        #[qinvokable]
        fn shutdown(&self) -> bool;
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
    snapshot: QString,
    disconnected: bool,
    commands: Option<mpsc::Sender<Operation>>,
}

async fn connect() -> io::Result<tokio::net::UnixStream> {
    use io::ErrorKind::{ConnectionRefused, NotFound};
    match ipc::subscribe().await {
        Err(e) if matches!(e.kind(), NotFound | ConnectionRefused) => {}
        result => return result,
    }
    // Spawn only the adjacent, packaged service. Concurrent launches are
    // serialized by its lock. Closing a window leaves the service alive.
    let mut child = std::process::Command::new(std::env::current_exe()?.with_file_name("plunderd"))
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
            match ipc::subscribe().await {
                Err(e) if matches!(e.kind(), NotFound | ConnectionRefused) => continue,
                result => return result,
            }
        }
    })
    .await?
}

impl ffi::Mailbox {
    fn start(mut self: Pin<&mut Self>) {
        if self.commands.as_ref().is_some_and(|tx| !tx.is_closed()) {
            return;
        }
        self.as_mut().set_disconnected(false);
        let gui = self.qt_thread();
        let (send, mut receive) = mpsc::channel(32);
        self.rust_mut().commands = Some(send);
        std::thread::spawn(move || {
            let run = async {
                let mut stream = connect().await?;
                // Keep reading snapshots independently from request replies.
                // Dropping the QObject closes receive and cancels the subscription.
                let snapshots = async {
                    loop {
                        let json = ipc::receive(&mut stream).await?.to_string();
                        if gui
                            .queue(move |obj| obj.set_snapshot(QString::from(&json)))
                            .is_err()
                        {
                            return Ok(());
                        }
                    }
                };
                let requests = async {
                    while let Some(op) = receive.recv().await {
                        let action = match &op {
                            Operation::Apply { command, .. } => match command {
                                Command::Save { .. } => "save",
                                Command::Archive => "archive",
                                Command::Restore => "restore",
                                Command::Trash => "trash",
                                Command::Undo { .. } => "undo",
                                _ => "",
                            },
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
                        if let Some(reply) = result {
                            if !action.is_empty() {
                                // A preview service started before an upgrade may
                                // still be running without revision-aware undo.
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
                    result = snapshots => result,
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
                    obj.as_mut().set_disconnected(true);
                    obj.set_snapshot(QString::default());
                });
            }
        });
    }

    fn dispatch(&self, id: u32, payload: &QString) -> bool {
        let Ok(command) = serde_json::from_str(&payload.to_string()) else {
            return false;
        };
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::Apply { id, command }).is_ok())
    }

    fn shutdown(&self) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|tx| tx.try_send(Operation::Shutdown).is_ok())
    }
}
