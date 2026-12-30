use super::*;

fn seed(p: &Profile) -> Value {
    let config = json!({"Imap":{"host":"imap.example.invalid","port":993,"user":"lab"}});
    p.db.execute(
        "INSERT INTO accounts VALUES('lab',?,'lab@example.invalid','connected')",
        [config.to_string()],
    )
    .unwrap();
    p.access("lab", true).unwrap();
    p.db.execute(
        "INSERT INTO senders VALUES('lab','lab@example.invalid','smtp.example.invalid','lab')",
        [],
    )
    .unwrap();
    json!({"action":"queue","id":"draft","generation":p.generation("lab").unwrap(),"revision":0,"sender":"lab@example.invalid",
        "content":{"format":"plain","recipient":"To <to@example.invalid>","cc":"cc@example.invalid",
        "bcc":"blind@example.invalid","subject":"Résumé","body":"Hello, 世界\n.\n..Still here"}})
}

#[test]
fn offline_before_mail_holds_the_draft_for_review() {
    let p = sync::fixtures::profile();
    let mut v = seed(&p);
    p.draft("lab", &v).unwrap();
    v["revision"] = json!(1);
    v["action"] = json!("dispatch");
    v["now"] = json!(true);
    let result = p
        .submit_with_smtp("lab", "draft", &v, |_, _| Err(Error::Offline))
        .unwrap();
    assert_eq!(result["submission"], "blocked");
    assert_eq!(
        p.submit_with_smtp("lab", "draft", &v, |_, _| panic!("replayed")),
        Err(Error::Stale)
    );
    v["action"] = json!("undo-send");
    p.draft("lab", &v).unwrap();
    v["action"] = json!("open");
    assert_eq!(
        p.draft("lab", &v).unwrap()["content"]["body"],
        v["content"]["body"]
    );
}

#[test]
#[ignore = "requires Python 3, OpenSSL and loopback sockets"]
fn implicit_tls_delivery_and_restart() {
    use lettre::transport::smtp::client::Certificate;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    for (mode, expected) in [
        ("ok", "accepted"),
        ("auth", "blocked"),
        ("rcpt", "rejected"),
        ("data", "rejected"),
        ("lost", "uncertain"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let open =
            || Profile::open_keyed(&dir.join("readonly.sqlite"), String::new(), &[9; 32]).unwrap();
        let p = open();
        let mut v = seed(&p);
        let file = dir.join("sample.bin");
        std::fs::write(&file, (0..=255).collect::<Vec<u8>>()).unwrap();
        v["action"] = json!("attach");
        v["path"] = json!(file);
        let added = p.draft("lab", &v).unwrap()["added"].clone();
        std::fs::remove_file(file).unwrap();
        v["content"]["files"] = json!([added]);
        v["revision"] = json!(1);
        v["action"] = json!("queue");
        let scheduled = mode == "data";
        if scheduled {
            v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
        }
        p.draft("lab", &v).unwrap();
        if scheduled {
            p.db.execute("UPDATE submissions SET due=1", []).unwrap();
            assert_eq!(p.due_schedules().unwrap().len(), 1);
        }
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
                .unwrap();
        drop(p);
        let p = open();
        let mut server = Command::new("python3")
            .current_dir(dir)
            .args(["-I", "-c", include_str!("loopback_smtp.py"), mode, &mid])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut port = String::new();
        BufReader::new(server.stdout.take().unwrap())
            .read_line(&mut port)
            .unwrap();
        let port = port.trim().parse().unwrap();
        let cert = Certificate::from_pem(&std::fs::read(dir.join("cert.pem")).unwrap()).unwrap();
        let tls = TlsParameters::builder("localhost".into())
            .add_root_certificate(cert)
            .build()
            .unwrap();
        v["revision"] = json!(2);
        v["action"] = json!(if scheduled {
            "dispatch-scheduled"
        } else {
            "dispatch"
        });
        v["now"] = json!(!scheduled);
        let result = p.submit_with_smtp("lab", "draft", &v, |host, user| {
            assert_eq!(host, "smtp.example.invalid");
            connect_smtp(("127.0.0.1", port), &tls, user, "synthetic")
        });
        assert!(
            server.wait().unwrap().success(),
            "fixture failed for {mode}"
        );
        assert_eq!(result.unwrap()["submission"], expected, "{mode}");
        drop(p);
        let p = open();
        assert!(p.due_schedules().unwrap().is_empty());
        let accepted = expected == "accepted";
        assert_eq!(p.pending_count("lab").unwrap(), i64::from(!accepted));
        assert_eq!(
            p.browse("lab", 0, "sent", "", false).unwrap()["total"],
            i64::from(accepted)
        );
        assert!(
            p.submit_with_smtp("lab", "draft", &v, |_, _| panic!("duplicate SMTP attempt"))
                .is_err()
        );
        if !accepted {
            assert_eq!(
                p.submission_state("lab", "draft").unwrap().unwrap(),
                expected
            );
            v["action"] = json!("undo-send");
            if expected == "uncertain" {
                assert_eq!(p.draft("lab", &v), Err(Error::Stale));
                let check = |observed: &str| {
                    let found = auth::simulated_sent_lookup(&mid, observed).unwrap();
                    p.reconcile_submission("lab", "draft", 2, found)
                };
                assert_eq!(
                    check("<another@plunder.invalid>").unwrap()["submission"],
                    "uncertain"
                );
                assert_eq!(p.pending_count("lab").unwrap(), 1);
                assert_eq!(check(&mid).unwrap()["submission"], "accepted");
                assert_eq!(check(&mid), Err(Error::Stale));
                assert_eq!(p.pending_count("lab").unwrap(), 0);
                assert_eq!(p.browse("lab", 0, "sent", "", false).unwrap()["total"], 1);
            } else {
                p.draft("lab", &v).unwrap();
                v["action"] = json!("open");
                let draft = p.draft("lab", &v).unwrap();
                assert_eq!(draft["content"]["files"], v["content"]["files"]);
                assert_eq!(draft["content"]["body"], v["content"]["body"]);
            }
        }
    }
}
