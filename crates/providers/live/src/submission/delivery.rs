//! Invoked only by scripts/test-delivery.py against disposable local mailboxes.
use super::*;

const SENDER: &str = "sender@example.invalid";
const HOST: &str = "127.0.0.1";

fn port(key: &str) -> u16 {
    std::env::var(key).unwrap().parse().unwrap()
}

#[test]
#[ignore = "requires disposable Stalwart via scripts/test-delivery.py"]
fn controlled() {
    for config in [
        Config::Imap {
            host: HOST.into(),
            port: port("PLUNDER_LAB_IMAP"),
            user: SENDER.into(),
        },
        Config::Jmap {
            host: format!("localhost:{}", port("PLUNDER_LAB_HTTP")),
            basic_user: Some(SENDER.into()),
        },
    ] {
        let password = Zeroizing::new(std::env::var("PLUNDER_LAB_PASSWORD").unwrap());
        let (_, identity) = Session::login(&config, &password).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let open = || {
            let mut p =
                Profile::open_keyed(&tmp.path().join("lab.sqlite"), String::new(), &[9; 32])
                    .unwrap();
            p.test_password = Some(password.clone());
            p.subject_check = built_guard;
            p
        };
        let p = open();
        p.db.execute(
            "INSERT INTO accounts VALUES('lab',?,?,'connected')",
            params![serde_json::to_string(&config).unwrap(), identity],
        )
        .unwrap();
        p.access("lab", true).unwrap();
        let smtp = matches!(config, Config::Imap { .. });
        p.db.execute(
            "INSERT INTO senders VALUES('lab',?,?,?)",
            params![SENDER, smtp.then_some(HOST), smtp.then_some(SENDER)],
        )
        .unwrap();
        p.ticket("lab").unwrap().login().unwrap();
    }
}
