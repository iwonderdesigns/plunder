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
    tls_cases(None);
}

#[test]
#[ignore = "requires built plunderd, Python 3, OpenSSL and loopback sockets"]
fn guarded_smtp_delivery() {
    let mut p = sync::fixtures::profile();
    let mut v = seed(&p);
    v["content"]["subject"] = json!("   ");
    p.manage(
        "lab",
        &json!({"action":"subject-check","generation":v["generation"],
        "required":true,"permissions":["mail.headers","send.cancel"]}),
    )
    .unwrap();
    p.draft("lab", &v).unwrap();
    v["action"] = json!("dispatch");
    v["revision"] = json!(1);
    v["now"] = json!(true);
    p.guards.insert(Plugin::Subject, built_guard);
    let result = p.submit_with_smtp("lab", "draft", &v, |_, _| {
        panic!("cancellation reached SMTP credentials")
    });
    assert_eq!(result.unwrap()["submission"], "subject-required");
    tls_cases(Some(built_guard));
}

fn tls_cases(guard: Option<fn(&str) -> Option<bool>>) {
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
        if guard.is_some() {
            p.manage(
                "lab",
                &json!({"action":"subject-check","generation":v["generation"],
                "required":true,"permissions":["mail.headers","send.cancel"]}),
            )
            .unwrap();
            p.manage(
                "lab",
                &json!({"action":"send-guard","plugin":Plugin::Placeholders.id(),
                "generation":v["generation"],"expectedApproval":null,"required":true,
                "permissions":Plugin::Placeholders.permissions()}),
            )
            .unwrap();
        }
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
        let mut p = open();
        if let Some(check) = guard {
            p.guards.insert(Plugin::Subject, check);
            p.guards.insert(Plugin::Placeholders, built_placeholders);
        }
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
            if guard.is_some() {
                let last:String=p.db.query_row("SELECT outcome FROM subject_decisions WHERE a='lab' ORDER BY seq DESC LIMIT 1",[],|r|r.get(0)).unwrap();
                assert_eq!(last,"allow");
                assert_eq!(p.guard_summary("lab").unwrap()[1]["lastDecision"]["outcome"],"allow");
            }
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
        assert_events(&p, "lab", &mid, i64::from(accepted));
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
                assert_events(&p, "lab", &mid, 0);
                assert_eq!(check(&mid).unwrap()["submission"], "accepted");
                assert_eq!(check(&mid), Err(Error::Stale));
                assert_events(&p, "lab", &mid, 1);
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

fn enable_filing(p: &Profile, enabled: bool) -> Result<()> {
    p.manage(
        "lab",
        &json!({"action":"imap-filing","generation":p.generation("lab")?, "sender":"lab@example.invalid","enabled":enabled}),
    )
}

fn accepted_copy(p: &Profile, v: &Value, recovered: bool) -> String {
    p.draft("lab", v).unwrap();
    let mid: String =
        p.db.query_row(
            "SELECT mid FROM submissions WHERE id=?",
            [v["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    p.dispatch_once("lab", v["id"].as_str().unwrap(), 1, || {
        Ok(if recovered {
            "sent-42-7".into()
        } else {
            mid.clone()
        })
    })
    .unwrap();
    mid
}

fn due(p: &Profile) {
    assert_eq!(p.db.execute("UPDATE sent_jobs SET due=0", []).unwrap(), 1);
}

#[test]
fn filing_requires_consent_and_never_backfills_or_replays_recovered_mail() {
    use imap_sent::fixture::*;
    let p = sync::fixtures::profile();
    let mut v = seed(&p);
    accepted_copy(&p, &v, false);
    assert!(p.filing_status("lab").unwrap().is_null());
    assert_eq!(p.manage("lab",&json!({"action":"imap-filing","generation":v["generation"],"enabled":true,"sender":"old@example.invalid"})),Err(Error::Stale));
    enable_filing(&p, true).unwrap();
    v["id"] = json!("recovered");
    accepted_copy(&p, &v, true);
    assert_eq!(p.filing_status("lab").unwrap()["pending"], 0);
    v["id"] = json!("fresh");
    accepted_copy(&p, &v, false);
    assert_eq!(p.filing_status("lab").unwrap()["pending"], 1);
    enable_filing(&p, false).unwrap();
    enable_filing(&p, true).unwrap();
    let (mut client, wire) = session("", "");
    p.file_sent("lab", &mut client).unwrap();
    assert!(!String::from_utf8_lossy(&wire.borrow()).contains("LIST"));
    assert_eq!(p.filing_status("lab").unwrap()["pending"], 0);
    assert_eq!(p.browse("lab", 0, "sent", "", false).unwrap()["total"], 3);
    assert_eq!(
        p.manage(
            "lab",
            &json!({"action":"imap-filing","generation":"old","enabled":true})
        ),
        Err(Error::Stale)
    );
}

#[test]
fn existing_delayed_or_ambiguous_sent_copies_never_append() {
    use imap_sent::fixture::*;
    for mode in [
        "present",
        "delayed",
        "ambiguous",
        "different",
        "missing",
        "draft",
    ] {
        let p = sync::fixtures::profile();
        let v = seed(&p);
        enable_filing(&p, true).unwrap();
        let mid = accepted_copy(&p, &v, false);
        let (ids, reply) = match mode {
            "present" => ("7", found(&mid, "")),
            "delayed" => ("", String::new()),
            "different" => ("7", found("<other@example.invalid>", "")),
            "draft" => ("7", found(&mid, r"\Draft")),
            "missing" => ("missing", String::new()),
            _ => ("7 8", String::new()),
        };
        let (mut client, wire) = session(ids, &reply);
        p.file_sent("lab", &mut client).unwrap();
        assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        if mode != "present" {
            due(&p);
            let (mut client, wire) = if mode == "delayed" {
                session("7", &found(&mid, ""))
            } else {
                session("", "")
            };
            p.file_sent("lab", &mut client).unwrap();
            assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        }
        let expected = i64::from(!matches!(mode, "present" | "delayed"));
        assert_eq!(
            p.filing_status("lab").unwrap(),
            json!({"pending":expected,"unconfirmed":expected})
        );
        assert_eq!(p.browse("lab", 0, "sent", "", false).unwrap()["total"], 1);
    }
}

#[test]
fn append_once_after_two_empty_searches_and_reconcile_lost_reply_on_restart() {
    use imap_sent::fixture::*;
    for lost in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let open = || {
            Profile::open_keyed(&tmp.path().join("readonly.sqlite"), String::new(), &[7; 32])
                .unwrap()
        };
        let p = open();
        let v = seed(&p);
        enable_filing(&p, true).unwrap();
        let mid = accepted_copy(&p, &v, false);
        let raw: Vec<u8> =
            p.db.query_row("SELECT raw FROM smtp_copies", [], |r| r.get(0))
                .unwrap();
        let (mut client, wire) = session("", "");
        p.file_sent("lab", &mut client).unwrap();
        assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        let (mut client, wire) = session("", "");
        p.file_sent("lab", &mut client).unwrap();
        assert!(!String::from_utf8_lossy(&wire.borrow()).contains("LIST"));
        drop(p);
        let p = open();
        due(&p);
        let result = loopback_append(&p, &mid, &raw, lost);
        assert_eq!(result, if lost { Err(Error::Offline) } else { Ok(()) });
        drop(p);
        let p = open();
        if lost {
            assert_eq!(p.filing_status("lab").unwrap()["unconfirmed"], 1);
            due(&p);
            let (mut client, wire) = session("", "");
            p.file_sent("lab", &mut client).unwrap();
            assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
            due(&p);
            let (mut client, wire) = session("7", &found(&mid, ""));
            p.file_sent("lab", &mut client).unwrap();
            assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        }
        assert_events(&p, "lab", &mid, 1);
        assert_eq!(p.filing_status("lab").unwrap()["pending"], 0);
        assert_eq!(p.browse("lab", 0, "sent", "", false).unwrap()["total"], 1);
    }
}

// Deliberately drop the connection only after consuming the entire literal.
// The client must wait for the continuation before sending any MIME bytes.
fn loopback_append(p: &Profile, mid: &str, raw: &[u8], lost: bool) -> Result<()> {
    use std::{
        io::{BufRead, BufReader, Write},
        net::{TcpListener, TcpStream},
        time::Duration,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    for endpoint in [&stream, &peer] {
        endpoint
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        endpoint
            .set_write_timeout(Some(Duration::from_secs(4)))
            .unwrap();
    }
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let mut server = BufReader::new(peer);
            fn command(s: &mut BufReader<TcpStream>, reply: &str) -> String {
                s.get_mut().write_all(reply.as_bytes()).unwrap();
                let mut line = String::new();
                s.read_line(&mut line).unwrap();
                line
            }
            assert!(command(&mut server, "* OK ready\r\n").starts_with("a1 LOGIN "));
            assert!(command(&mut server, "a1 OK login\r\n").starts_with("a2 LIST "));
            assert_eq!(
                command(
                    &mut server,
                    "* LIST (\\Sent) \"/\" \"Enviados\"\r\na2 OK list\r\n"
                ),
                "a3 EXAMINE \"Enviados\"\r\n"
            );
            assert_eq!(
                command(
                    &mut server,
                    "* OK [UIDVALIDITY 42] valid\r\na3 OK [READ-ONLY] examine\r\n"
                ),
                format!("a4 UID SEARCH HEADER Message-ID \"{mid}\"\r\n")
            );
            let append = command(&mut server, "* SEARCH\r\na4 OK search\r\n");
            assert!(append.starts_with("a5 APPEND \"Enviados\" (\\Seen) "));
            assert!(append.ends_with(&format!("{{{}}}\r\n", raw.len())));
            assert!(server.buffer().is_empty());
            server.get_mut().write_all(b"+ ready\r\n").unwrap();
            let mut literal = vec![0; raw.len() + 2];
            server.read_exact(&mut literal).unwrap();
            assert_eq!(literal, [raw, b"\r\n"].concat());
            assert!(!String::from_utf8_lossy(&literal).contains("blind@example.invalid"));
            if !lost {
                server
                    .get_mut()
                    .write_all(b"a5 OK [APPENDUID 42 7] saved\r\n")
                    .unwrap();
            }
        });
        let mut client = imap::Client::new(stream);
        client.read_greeting().unwrap();
        let mut client = client.login("fixture", "test").map_err(|_| ()).unwrap();
        p.file_sent("lab", &mut client)
    })
}

#[test]
fn changed_folder_or_uid_validity_stops_filing() {
    use imap_sent::fixture::*;
    for change in [
        "UPDATE sent_jobs SET epoch=91",
        "UPDATE sent_jobs SET folder='Old'",
    ] {
        let p = sync::fixtures::profile();
        let v = seed(&p);
        enable_filing(&p, true).unwrap();
        accepted_copy(&p, &v, false);
        p.file_sent("lab", &mut session("", "").0).unwrap();
        p.db.execute(change, []).unwrap();
        due(&p);
        let (mut client, wire) = session("", "");
        p.file_sent("lab", &mut client).unwrap();
        assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        assert_eq!(p.filing_status("lab").unwrap()["unconfirmed"], 1);
    }
}

#[test]
fn denied_append_does_not_fail_inbox_sync_or_resend_mail() {
    use imap_sent::fixture::*;
    for refusal in [
        "a5 NO permission denied\r\n",
        "+ ready\r\na5 NO quota exceeded\r\n",
    ] {
        let p = sync::fixtures::profile();
        let v = seed(&p);
        enable_filing(&p, true).unwrap();
        accepted_copy(&p, &v, false);
        p.file_sent("lab", &mut session("", "").0).unwrap();
        due(&p);
        let (mut client, wire) = session("", refusal);
        let result = p.file_sent("lab", &mut client);
        p.record("lab", &result).unwrap();
        assert_eq!(p.account("lab").unwrap().unwrap().2, "connected");
        assert_eq!(p.filing_status("lab").unwrap()["unconfirmed"], 1);
        assert!(String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        due(&p);
        let (mut client, wire) = session("", "");
        p.file_sent("lab", &mut client).unwrap();
        assert!(!String::from_utf8_lossy(&wire.borrow()).contains("APPEND"));
        assert_eq!(p.pending_count("lab").unwrap(), 0);
        assert_eq!(p.browse("lab", 0, "sent", "", false).unwrap()["total"], 1);
    }
}

#[test]
fn guard_timeout_precedes_smtp_credentials_and_requires_review() {
    let mut p = sync::fixtures::profile();
    let mut v = seed(&p);
    p.manage(
        "lab",
        &json!({"action":"subject-check","generation":v["generation"],
      "required":true,"permissions":["mail.headers","send.cancel"]}),
    )
    .unwrap();
    p.draft("lab", &v).unwrap();
    v["action"] = json!("dispatch");
    v["revision"] = json!(1);
    v["now"] = json!(true);
    p.guards.insert(Plugin::Subject, |s| {
        assert_eq!(s, "Résumé");
        None
    });
    let attempt = |profile: &Profile| {
        profile.submit_with_smtp("lab", "draft", &v, |_, _| {
            panic!("unexpected credential lookup")
        })
    };
    assert_eq!(attempt(&p).unwrap()["submission"], "held");
    p.guards.insert(Plugin::Subject, |_| Some(true));
    assert_eq!(attempt(&p), Err(Error::Stale));
    assert_eq!(
        p.submission_state("lab", "draft").unwrap().as_deref(),
        Some("held")
    );
    v["action"] = json!("undo-send");
    p.draft("lab", &v).unwrap();
    assert_eq!(p.submission_state("lab", "draft").unwrap(), None);
}
