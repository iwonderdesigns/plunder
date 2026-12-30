//! Invoked only by scripts/test-delivery.py against disposable local mailboxes.
use super::*;

const SENDER: &str = "sender@example.org";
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

        let generation = p.generation("lab").unwrap();
        p.manage(
            "lab",
            &json!({"action":"subject-check","generation":generation,
"required":true,"permissions":["mail.headers","send.cancel"]}),
        )
        .unwrap();
        assert_eq!(
            p.send_setup_report("lab").unwrap()["readyForControlledTest"],
            true
        );
        let mut v = json!({"action":"queue","id":"draft","generation":generation,"revision":0,"sender":SENDER,
"content":{"format":"plain","recipient":"malformed","subject":"Cancel me","body":"Discard"}});
        assert_eq!(p.draft("lab", &v), Err(Error::Invalid));
        v["content"]["recipient"] = json!("recipient@example.org");
        p.draft("lab", &v).unwrap();
        v["revision"] = json!(1);
        v["action"] = json!("undo-send");
        p.draft("lab", &v).unwrap();
        v["action"] = json!("open");
        assert_eq!(p.draft("lab", &v).unwrap()["content"]["body"], "Discard");
        assert_eq!(p.pending_count("lab").unwrap(), 0);

        let adapter = if smtp { "smtp" } else { "jmap" };
        let marker = format!("{adapter}-{}", auth::random().unwrap());
        v["action"] = json!("queue");
        v["content"]["subject"] = json!(marker);
        v["content"]["body"] = json!("Synthetic delivery");
        p.draft("lab", &v).unwrap();
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
                .unwrap();
        v["action"] = json!("dispatch");
        v["revision"] = json!(2);
        v["now"] = json!(true);
        let result = p
            .submit_with_smtp("lab", "draft", &v, |host, user| {
                use lettre::transport::smtp::client::Certificate;
                let pem = std::fs::read(std::env::var("SSL_CERT_FILE").unwrap()).unwrap();
                let tls = TlsParameters::builder("localhost".into())
                    .add_root_certificate(Certificate::from_pem(&pem).unwrap())
                    .build()
                    .unwrap();
                connect_smtp((host, port("PLUNDER_LAB_SMTP")), &tls, user, &password)
            })
            .unwrap();
        assert_eq!(result["submission"], "accepted");
        drop(p);
        let p = open();
        assert_events(&p, "lab", &mid, 1);
        assert_eq!(p.pending_count("lab").unwrap(), 0);
        let copies: i64 =
            p.db.query_row(
                "SELECT count(*) FROM smtp_copies WHERE mid=?",
                [&mid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(copies, i64::from(smtp));
        let dir = std::path::PathBuf::from(std::env::var_os("PLUNDER_LAB_RESULTS").unwrap());
        std::fs::write(
            dir.join(format!("{adapter}.json")),
            json!([mid, marker]).to_string(),
        )
        .unwrap();
    }
}
