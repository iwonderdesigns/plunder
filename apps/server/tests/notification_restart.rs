//! A private session bus and encrypted synthetic mailbox. No contact with
//! the user's notification service, mail, or OS credential store.
#![cfg(target_os = "linux")]

use dbus::{Message, blocking::Connection};
use plunder_ipc::{self as ipc, Operation};
use serde_json::json;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    process::{Child, Command},
    time::timeout,
};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

async fn start(home: &Path, address: &str) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_plunderd"))
        .arg("--password-stdin")
        .env("HOME", home)
        .env("DBUS_SESSION_BUS_ADDRESS", address)
        .env_remove("PLUNDER_RUNTIME_DIR")
        .env_remove("PLUNDER_DISPOSABLE_SAMPLE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"synthetic-only\n")
        .await
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert_eq!(
        lines.next_line().await.unwrap().unwrap(),
        "Plunder sample service ready"
    );
    child
}

async fn request(home: &Path, operation: Operation) -> UnixStream {
    let mut stream =
        UnixStream::connect(home.join(format!(".plunder/preview/mail-v{}.sock", ipc::VERSION)))
            .await
            .unwrap();
    ipc::write(
        &mut stream,
        &ipc::Request {
            version: ipc::VERSION,
            operation,
        },
    )
    .await
    .unwrap();
    stream
}

#[tokio::test]
async fn retained_alert_routes_after_a_crash_before_any_new_post() {
    timeout(Duration::from_secs(20), restart()).await.unwrap();
}

async fn restart() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let theme = home.join(".local/state/omarchy/current/theme");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("colors.toml"), "mode='dark'").unwrap();
    let mut daemon = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let address = BufReader::new(daemon.stdout.take().unwrap())
        .lines()
        .next_line()
        .await
        .unwrap()
        .unwrap();
    let bus = Connection::new_address(&address).unwrap();
    bus.request_name(SERVICE, false, false, true).unwrap();
    let mut service = start(home, &address).await;
    let messages = json!([{"account":"lab","generation":"v1","id":"one"},
                          {"account":"lab","generation":"v1","id":"two"}]);
    // Seeing the next Notify proves that the previous reply was processed
    // and committed before the crash, without a timing-dependent sleep.
    let mail =
        Operation::NotifyMail(json!({"sender":"Fiction","subject":"Notes","targets":messages}));
    for (id, op) in [(41u32, mail), (42, Operation::ReceiveSample)] {
        ipc::receive(&mut request(home, op).await).await.unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            assert!(
                std::time::Instant::now() < deadline,
                "missing Notify for {id}"
            );
            // A read can end partway through the notification's icon.
            let Some(message) = bus
                .channel()
                .blocking_pop_message(Duration::from_millis(100))
                .unwrap()
            else {
                continue;
            };
            if message.member().as_deref() == Some("Notify") {
                bus.channel()
                    .send(message.method_return().append1(id))
                    .unwrap();
                bus.channel().flush();
                break;
            }
        }
    }
    service.kill().await.unwrap();
    let mut service = start(home, &address).await;
    let mut desktop = request(
        home,
        Operation::Watch {
            session: 42,
            desktop: true,
        },
    )
    .await;
    let initial = ipc::receive(&mut desktop).await.unwrap();
    assert!(initial.get("activation").is_none());
    let mut interval = tokio::time::interval(Duration::from_millis(50));
    let response = ipc::receive(&mut desktop);
    tokio::pin!(response);
    let update = loop {
        tokio::select! {
            _ = interval.tick() => {
                bus.channel().send(Message::new_signal(PATH,SERVICE,"ActionInvoked").unwrap().append2(41u32,"default")).unwrap();
                bus.channel().flush();
            }
            event = &mut response => break event.unwrap(),
        }
    };
    while let Some(message) = bus
        .channel()
        .blocking_pop_message(Duration::from_millis(50))
        .unwrap()
    {
        assert_ne!(
            message.member().as_deref(),
            Some("Notify"),
            "unexpected repost"
        );
    }
    assert_eq!(update["activation"], json!({"messages":messages}));
    assert_eq!(initial["revision"], update["revision"]);
    service.kill().await.unwrap();
    daemon.kill().await.unwrap();
}
