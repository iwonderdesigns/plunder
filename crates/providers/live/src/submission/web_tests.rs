//! Single-use HTTP fixtures. No provider discovery, real tokens or keyring.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

fn request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut lines = reader.by_ref().lines();
    let first = lines.next().unwrap().unwrap();
    let mut length = 0;
    let mut authorized = false;
    for line in lines {
        let line = line.unwrap();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        if name.eq_ignore_ascii_case("authorization") {
            authorized = value.trim() == "Bearer synthetic";
        }
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse::<usize>().unwrap();
        }
    }
    assert!(authorized && length < 65536);
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).unwrap();
    (first, bytes)
}

fn serve<T>(
    mut reply: impl FnMut(&str, &[u8]) -> Option<(u16, Value)> + Send,
    exercise: impl FnOnce(std::net::SocketAddr) -> T,
) -> T {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::scope(|scope| {
        let (end, stop) = std::sync::mpsc::channel::<()>();
        listener.set_nonblocking(true).unwrap();
        scope.spawn(move || loop {
            let mut stream = match listener.accept() {
                Ok((socket, _)) => socket,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    let wait = stop.recv_timeout(Duration::from_millis(1));
                    if !matches!(wait, Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
                        break;
                    }
                    continue;
                }
                Err(e) => panic!("{e}"),
            };
            stream.set_nonblocking(false).unwrap();
            let (line, bytes) = request(&mut stream);
            if let Some((code, value)) = reply(&line, &bytes) {
                let (mime,body)=if let Some(raw)=value["fixtureMultipart"].as_str(){
                    ("multipart/mixed; boundary=fixture",raw.to_owned())
                }else{("application/json",value.to_string())};
                write!(
                    stream,
                    "HTTP/1.1 {code} Fixture\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ).unwrap();
            }
        });
        let result = exercise(addr);
        drop(end);
        result
    })
}

fn call(bytes: &[u8]) -> (String, Value) {
    let v: Value = serde_json::from_slice(bytes).unwrap();
    let call = &v["methodCalls"][0];
    assert_eq!(call[1]["accountId"], "lab");
    assert_eq!(call[2], "p");
    (call[0].as_str().unwrap().into(), call[1].clone())
}

fn jmap(method: &str, mut args: Value) -> Option<(u16, Value)> {
    args["accountId"] = json!("lab");
    Some((200, json!({"methodResponses":[[method,args,"p"]]})))
}

fn folders() -> Value {
    json!({"list":[{"id":"s","role":"sent","myRights":{"mayAddItems":true}},
        {"id":"d","role":"drafts","myRights":{"mayAddItems":true}}]})
}

#[test]
fn sent_lookup_requires_one_total_match() {
    let result = serve(
        |_, bytes| {
            let (method, _) = call(bytes);
            let args = match method.as_str() {
                "Mailbox/get" => folders(),
                "Email/query" => json!({"ids":["m"],"total":2}),
                "Email/get" => {
                    json!({"list":[{"id":"m","mailboxIds":{"s":true},"messageId":["test@plunder.invalid"]}]})
                }
                _ => panic!("unexpected call"),
            };
            jmap(&method, args)
        },
        |addr| auth::loopback_session(addr, false).find_sent("<test@plunder.invalid>"),
    );
    assert_eq!(result, Ok(None));
}

fn seed(p: &Profile, gmail: bool, dir: &Path) -> Value {
    let config = if gmail {
        Config::Gmail
    } else {
        Config::Jmap {
            basic_user: None,
            host: "lab.invalid".into(),
        }
    };
    p.db.execute(
        "INSERT INTO accounts VALUES('a',?,'lab','connected')",
        [json!(config).to_string()],
    )
    .unwrap();
    p.access("a", true).unwrap();
    p.db.execute(
        "INSERT INTO senders VALUES('a','sender@example.invalid',NULL,NULL)",
        [],
    )
    .unwrap();
    let mut v = json!({"id":"draft","revision":0,"generation":p.generation("a").unwrap(),
        "action":"queue","sender":"sender@example.invalid","content":{"recipient":"to@example.invalid",
        "cc":"cc@example.invalid","bcc":"blind@example.invalid","subject":"Résumé","body":"Hello, 世界","format":"plain"}});
    let path = dir.join("fixture.bin");
    std::fs::write(&path, [0, 255, 42, 127]).unwrap();
    v["action"] = json!("attach");
    v["path"] = json!(path);
    let file = p.draft("a", &v).unwrap()["added"].clone();
    std::fs::remove_file(path).unwrap();
    v["content"]["files"] = json!([file]);
    v["revision"] = json!(1);
    v["action"] = json!("queue");
    p.draft("a", &v).unwrap();
    v["revision"] = json!(2);
    v["action"] = json!("dispatch");
    v["now"] = json!(true);
    v
}

fn verify_mime(raw: &[u8], mid: &str, gmail: bool) {
    use mailparse::MailHeaderMap;
    let msg = mailparse::parse_mail(raw).unwrap();
    for (name, value) in [
        ("Message-ID", mid),
        ("Subject", "Résumé"),
        ("From", "sender@example.invalid"),
        ("To", "to@example.invalid"),
        ("Cc", "cc@example.invalid"),
    ] {
        assert_eq!(msg.headers.get_first_value(name).as_deref(), Some(value));
    }
    // Gmail reads its envelope from the MIME. JMAP has a separate envelope.
    assert_eq!(
        msg.headers.get_first_value("Bcc").as_deref(),
        gmail.then_some("blind@example.invalid")
    );
    assert_eq!(msg.subparts.len(), 2);
    assert_eq!(msg.subparts[0].get_body().unwrap().trim(), "Hello, 世界");
    assert_eq!(msg.subparts[1].get_body_raw().unwrap(), [0, 255, 42, 127]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Accept,
    Reject,
    Lost,
    Malformed,
    Setup,
    LostImport,
    ServerError,
}

fn exercise(gmail: bool, reply: Reply, expected: &str) {
    exercise_with_guard(
        gmail,
        reply,
        expected,
        |subject| {
            assert_eq!(subject, "Résumé");
            Some(true)
        },
        None,
    );
}

fn exercise_with_guard(
    gmail: bool,
    reply: Reply,
    expected: &str,
    guard: GuardCallback,
    second: Option<GuardCallback>,
) {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let tmp = tempfile::tempdir().unwrap();
    let open = || {
        Profile::open_keyed(&tmp.path().join("readonly.sqlite"), String::new(), &[7; 32]).unwrap()
    };
    let p = open();
    let mut input = seed(&p, gmail, tmp.path());
    p.manage(
        "a",
        &json!({"action":"subject-check","required":true,
        "generation":input["generation"],"permissions":["mail.headers","send.cancel"]}),
    )
    .unwrap();
    if second.is_some() {
        p.manage(
            "a",
            &json!({"action":"send-guard","plugin":Plugin::Placeholders.id(),
            "generation":input["generation"],"expectedApproval":null,"required":true,
            "permissions":Plugin::Placeholders.permissions()}),
        )
        .unwrap();
    }
    let mid: String =
        p.db.query_row("SELECT mid FROM submissions", [], |row| row.get(0))
            .unwrap();
    drop(p);
    let mut submits = 0;
    let mut imports = 0;
    let result = serve(
        |line, bytes| {
            if gmail {
                assert_eq!(line, "POST /messages/send HTTP/1.1");
                let v: Value = serde_json::from_slice(bytes).unwrap();
                let raw = URL_SAFE_NO_PAD.decode(v["raw"].as_str().unwrap()).unwrap();
                verify_mime(&raw, &mid, true);
                submits += 1;
                return match reply {
                    Reply::Accept => Some((200, json!({"id":"sent"}))),
                    Reply::Reject => Some((400, json!({"error":{"code":400}}))),
                    Reply::Lost => None,
                    Reply::Malformed => Some((200, json!({}))),
                    Reply::Setup | Reply::LostImport => unreachable!(),
                    Reply::ServerError => Some((503, json!({}))),
                };
            }
            if line == "POST /upload/lab HTTP/1.1" {
                verify_mime(bytes, &mid, false);
                return Some((201, json!({"accountId":"lab","blobId":"blob"})));
            }
            assert_eq!(line, "POST /api HTTP/1.1");
            let (method, args) = call(bytes);
            let result = match method.as_str() {
                "Identity/get" if reply == Reply::Setup => json!({"list":[]}),
                "Identity/get" => json!({"list":[{"id":"me","email":"sender@example.invalid"}]}),
                "Mailbox/get" => folders(),
                "Email/import" => {
                    imports += 1;
                    if reply == Reply::LostImport {
                        return None;
                    }
                    assert_eq!(args["emails"]["mail"]["blobId"], "blob");
                    assert_eq!(args["emails"]["mail"]["mailboxIds"], json!({"d":true}));
                    json!({"created":{"mail":{"id":"imported"}}})
                }
                "EmailSubmission/set" => {
                    submits += 1;
                    let send = &args["create"]["send"];
                    assert_eq!(send["identityId"], "me");
                    assert_eq!(send["emailId"], "imported");
                    assert_eq!(
                        send["envelope"]["mailFrom"]["email"],
                        "sender@example.invalid"
                    );
                    let mut recipients = send["envelope"]["rcptTo"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v["email"].as_str().unwrap())
                        .collect::<Vec<_>>();
                    recipients.sort_unstable();
                    assert_eq!(
                        recipients,
                        [
                            "blind@example.invalid",
                            "cc@example.invalid",
                            "to@example.invalid"
                        ]
                    );
                    assert_eq!(
                        args["onSuccessUpdateEmail"]["#send"],
                        json!({"mailboxIds/d":null,"mailboxIds/s":true,"keywords/$draft":null})
                    );
                    match reply {
                        Reply::Accept => json!({"created":{"send":{"id":"sent"}}}),
                        Reply::Reject => {
                            json!({"notCreated":{"send":{"type":"invalidRecipients"}}})
                        }
                        Reply::Malformed => {
                            json!({"created":{"send":{"id":"sent"}},"notCreated":{"send":{"type":"invalidRecipients"}}})
                        }
                        Reply::Lost => return None,
                        Reply::Setup | Reply::LostImport => unreachable!(),
                        Reply::ServerError => return Some((503, json!({}))),
                    }
                }
                _ => panic!("unexpected provider method"),
            };
            jmap(&method, result)
        },
        |addr| {
            let mut p = open();
            p.test_web = Some(addr);
            p.guards.insert(Plugin::Subject, guard);
            if let Some(check) = second {
                p.guards.insert(Plugin::Placeholders, check);
            }
            p.draft("a", &input)
        },
    );
    assert_eq!(
        submits,
        usize::from(!matches!(reply, Reply::Setup | Reply::LostImport))
    );
    assert_eq!(imports, usize::from(!gmail && reply != Reply::Setup));
    assert_eq!(result.unwrap()["submission"], expected, "{gmail} {reply:?}");
    let mut p = open();
    // A second dispatch after restart must fail before opening a connection.
    p.test_web = Some("127.0.0.1:0".parse().unwrap());
    assert_eq!(p.draft("a", &input), Err(Error::Stale));
    assert_events(&p, "a", &mid, i64::from(expected == "accepted"));
    if expected == "accepted" {
        assert_eq!(p.pending_count("a").unwrap(), 0);
        assert_eq!(p.draft_count("a").unwrap(), 0);
    } else {
        assert_eq!(
            p.submission_state("a", "draft").unwrap().as_deref(),
            Some(expected)
        );
        input["action"] = json!("undo-send");
        if expected == "uncertain" {
            assert_eq!(p.draft("a", &input), Err(Error::Stale));
            if reply == Reply::Lost {
                input["action"] = json!("check-send");
                verify_recovery(&mut p, gmail, &input, &mid);
            }
        } else {
            p.draft("a", &input).unwrap();
            input["action"] = json!("open");
            let draft = p.draft("a", &input).unwrap();
            assert_eq!(draft["content"]["body"], "Hello, 世界");
            assert_eq!(draft["content"]["files"], input["content"]["files"]);
        }
    }
}

#[test]
#[ignore = "requires the built plunderd worker"]
fn guarded_web_delivery() {
    for gmail in [true, false] {
        for (reply, outcome) in [
            (Reply::Accept, "accepted"),
            (Reply::Reject, "rejected"),
            (Reply::Lost, "uncertain"),
        ] {
            exercise_with_guard(gmail, reply, outcome, built_guard, Some(built_placeholders));
        }
        let dir = tempfile::tempdir().unwrap();
        let mut p =
            Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[7; 32]).unwrap();
        let mut v = seed(&p, gmail, dir.path());
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        p.manage(
            "a",
            &json!({"action":"subject-check","generation":v["generation"],"required":true,
            "permissions":["mail.headers","send.cancel"]}),
        )
        .unwrap();
        v["content"]["subject"] = json!("   ");
        v["action"] = json!("queue");
        p.draft("a", &v).unwrap();
        v["revision"] = json!(3);
        v["action"] = json!("dispatch");
        p.guards.insert(Plugin::Subject, built_guard);
        let result = serve(
            |_, _| panic!("canceled send reached provider"),
            |addr| {
                p.test_web = Some(addr);
                p.draft("a", &v)
            },
        );
        assert_eq!(result.unwrap()["submission"], "subject-required");
        assert_eq!(p.pending_count("a").unwrap(), 1);
    }
}

#[test]
fn gmail_and_jmap_accept_once() {
    for gmail in [true, false] {
        exercise(gmail, Reply::Accept, "accepted");
    }
}
#[test]
fn rejected_web_sends_are_editable() {
    for gmail in [true, false] {
        exercise(gmail, Reply::Reject, "rejected");
    }
    exercise(false, Reply::Setup, "blocked");
    exercise(false, Reply::LostImport, "blocked");
}
#[test]
fn ambiguous_web_sends_stay_pending() {
    for gmail in [true, false] {
        exercise(gmail, Reply::Lost, "uncertain");
        exercise(gmail, Reply::ServerError, "uncertain");
        exercise(gmail, Reply::Malformed, "uncertain");
    }
}

// Exercise the actual Check Sent command after an encrypted-profile restart.
// Only the final unambiguous response may retire the queued draft.
fn verify_recovery(p: &mut Profile, gmail: bool, input: &Value, mid: &str) {
    let bare = mid.trim_matches(['<', '>']);
    for scenario in ["other", "draft", "multiple", "exact"] {
        let observed = if scenario == "other" {
            "another@plunder.invalid"
        } else {
            bare
        };
        let result = serve(
            |line, bytes| {
                if gmail {
                    if line.starts_with("GET /messages?") {
                        let target = line.split_whitespace().nth(1).unwrap();
                        let (_, query) = target.split_once('?').unwrap();
                        let params = url::form_urlencoded::parse(query.as_bytes())
                            .into_owned()
                            .collect::<Vec<_>>();
                        assert_eq!(
                            params,
                            vec![("q".into(), format!("in:sent rfc822msgid:{bare}"))]
                        );
                        let mut response = json!({"messages":[{"id":"m"}]});
                        if scenario == "multiple" {
                            response["nextPageToken"] = json!("next");
                        }
                        return Some((200, response));
                    }
                    assert_eq!(
                        line,
                        "GET /messages/m?format=metadata&metadataHeaders=Message-ID HTTP/1.1"
                    );
                    let labels = if scenario == "draft" {
                        json!(["SENT", "DRAFT"])
                    } else {
                        json!(["SENT"])
                    };
                    return Some((
                        200,
                        json!({"id":"m","labelIds":labels,
                    "payload":{"headers":[{"name":"Message-ID","value":format!("<{observed}>")}]}}),
                    ));
                }
                let (method, args) = call(bytes);
                let result = match method.as_str() {
                    "Mailbox/get" => folders(),
                    "Email/query" => {
                        assert_eq!(
                            args["filter"],
                            json!({"inMailbox":"s","header":["Message-ID",bare]})
                        );
                        assert_eq!(args["calculateTotal"], true);
                        json!({"total":1,"ids":["m"]})
                    }
                    "Email/get" => {
                        assert_eq!(args["ids"], json!(["m"]));
                        let mut rows = vec![
                            json!({"id":"m","messageId":[observed],"mailboxIds":{"s":true},
                        "keywords":{"$draft":scenario=="draft"}}),
                        ];
                        if scenario == "multiple" {
                            rows.push(rows[0].clone());
                        }
                        json!({"list":rows})
                    }
                    _ => panic!("unexpected call during receipt lookup"),
                };
                jmap(&method, result)
            },
            |addr| {
                p.test_web = Some(addr);
                p.draft("a", input)
            },
        )
        .unwrap();
        let exact = scenario == "exact";
        assert_eq!(
            result["submission"],
            if exact { "accepted" } else { "uncertain" }
        );
        assert_eq!(p.pending_count("a").unwrap(), i64::from(!exact));
        assert_events(p, "a", mid, i64::from(exact));
    }
    assert_eq!(p.draft("a", input).unwrap()["alreadyConfirmed"], true);
    assert_events(p, "a", mid, 1);
    assert_eq!(
        p.db.query_row(
            "SELECT count(*) FROM receipts WHERE a='a' AND mid=? AND provider_id='m'",
            [mid],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn required_check_holds_across_restart_until_explicit_edit_and_resend() {
    for (gmail, scheduled) in [(true, false), (true, true), (false, false), (false, true)] {
        let tmp = tempfile::tempdir().unwrap();
        let open = || {
            Profile::open_keyed(&tmp.path().join("readonly.sqlite"), String::new(), &[7; 32])
                .unwrap()
        };
        let p = open();
        let mut v = seed(&p, gmail, tmp.path());
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        p.manage(
            "a",
            &json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers","send.cancel"]}),
        )
        .unwrap();
        v["action"] = json!("queue");
        if scheduled {
            v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 600);
        }
        p.draft("a", &v).unwrap();
        p.db.execute("UPDATE submissions SET due=0", []).unwrap();
        p.db.execute(
            "INSERT OR REPLACE INTO policies(a,rules,due) VALUES('a','{\"mode\":\"manual\"}',0)",
            [],
        )
        .unwrap();
        drop(p);

        let mut p = open();
        // The service returns no decision when its worker times out.
        p.guards.insert(Plugin::Subject, |subject| {
            assert_eq!(subject, "Résumé");
            None
        });
        p.test_web = Some("127.0.0.1:0".parse().unwrap());
        v["revision"] = json!(3);
        v["action"] = json!("dispatch");
        v["content"]["subject"] = json!("Untrusted replacement");
        if scheduled {
            assert_eq!(p.due_schedules().unwrap().len(), 1);
            p.background_tick().unwrap();
        } else {
            assert_eq!(p.draft("a", &v).unwrap()["submission"], "held");
        }
        drop(p);

        let mut p = open();
        p.guards.insert(Plugin::Subject, |subject| {
            assert_eq!(subject, "Reviewed");
            Some(true)
        });
        assert!(p.due_schedules().unwrap().is_empty());
        p.background_tick().unwrap();
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        for action in ["queue", "check-send", "save", "delete"] {
            v["action"] = json!(action);
            assert_eq!(p.draft("a", &v), Err(Error::Stale));
        }
        let events: i64 =
            p.db.query_row("SELECT count(*) FROM after_send", [], |r| r.get(0))
                .unwrap();
        assert_eq!(events, 0);
        v["action"] = json!("open");
        let saved = p.draft("a", &v).unwrap();
        assert_eq!(saved["submission"], "held");
        for field in ["body", "recipient", "cc", "bcc", "format"] {
            assert_eq!(saved["content"][field], v["content"][field]);
        }
        assert_eq!(saved["content"]["subject"], "Résumé");
        assert_eq!(saved["content"]["files"][0]["name"], "fixture.bin");
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        v["action"] = json!("queue");
        v["scheduleAt"] = Value::Null;
        v["content"]["subject"] = json!("Reviewed");
        let revision = p.draft("a", &v).unwrap()["revision"].as_i64().unwrap();
        assert_eq!(
            p.dispatch_once("a", "draft", revision, || Ok("accepted".into()))
                .unwrap()["submission"],
            "accepted"
        );
        assert_eq!(p.pending_count("a").unwrap(), 0);
        let events: (i64, i64) =
            p.db.query_row("SELECT count(*),max(revision) FROM after_send", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(events, (1, revision));
    }
}

#[test]
fn acceptance_survives_process_exit_as_one_unit() {
    const CHILD: &str = "PLUNDER_TEST_ACCEPTANCE_DIR";
    const COMMIT: &str = "PLUNDER_TEST_ACCEPTANCE_COMMIT";
    let open = |dir: &Path| {
        Profile::open_keyed(&dir.join("readonly.sqlite"), String::new(), &[7; 32]).unwrap()
    };
    if let Some(dir) = std::env::var_os(CHILD) {
        let p = open(Path::new(&dir));
        let tx = p.db.unchecked_transaction().unwrap();
        p.stage_accept(&tx, "a", "draft", 2, "receipt").unwrap();
        if std::env::var_os(COMMIT).is_some() {
            tx.commit().unwrap();
        } else {
            tx.cache_flush().unwrap();
        }
        // Skip the transaction and connection destructors.
        std::process::exit(42);
    }

    let dir = tempfile::tempdir().unwrap();
    let p = open(dir.path());
    let mut input = seed(&p, true, dir.path());
    let mid: String =
        p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
            .unwrap();
    p.dispatch_once("a", "draft", 2, || Err(Error::Offline))
        .unwrap();
    drop(p);

    for committed in [false, true] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "submission::web_tests::acceptance_survives_process_exit_as_one_unit",
            ])
            .env(CHILD, dir.path())
            .env_remove(COMMIT);
        if committed {
            child.env(COMMIT, "1");
        }
        assert_eq!(child.status().unwrap().code(), Some(42));
        let p = open(dir.path());
        let receipts: i64 =
            p.db.query_row("SELECT count(*) FROM receipts", [], |r| r.get(0))
                .unwrap();
        assert_eq!(receipts, i64::from(committed));
        assert_events(&p, "a", &mid, receipts);
        assert_eq!(p.pending_count("a").unwrap(), i64::from(!committed));
        assert_eq!(p.draft_count("a").unwrap(), i64::from(!committed));
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!("duplicate send")),
            Err(Error::Stale)
        );
        if !committed {
            input["action"] = json!("open");
            let saved = p.draft("a", &input).unwrap();
            assert_eq!(saved["submission"], "uncertain");
            assert_eq!(saved["content"]["files"][0]["name"], "fixture.bin");
            p.access("a", true).unwrap();
            assert_ne!(input["generation"], p.generation("a").unwrap());
        }
    }
    let p = open(dir.path());
    assert_eq!(
        p.reconcile_submission("a", "draft", 2, Some("receipt".into())),
        Err(Error::Stale)
    );
    assert_events(&p, "a", &mid, 1);
    let (revision, generation): (i64, String) =
        p.db.query_row(
            "SELECT revision,generation FROM after_send WHERE a='a' AND mid=?",
            [&mid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(revision, 2);
    assert_eq!(input["generation"], generation);
    p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
        .unwrap();
    assert_events(&p, "a", &mid, 0);
}

#[test]
fn upgrading_does_not_publish_historical_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        Profile::open_keyed(&dir.path().join("readonly.sqlite"), String::new(), &[7; 32]).unwrap()
    };
    let p = open();
    seed(&p, false, dir.path());
    p.dispatch_once("a", "draft", 2, || Ok("receipt".into()))
        .unwrap();
    // Model a profile from before the acceptance journal existed.
    p.db.execute("DROP TABLE after_send", []).unwrap();
    drop(p);
    let p = open();
    let mid: String =
        p.db.query_row("SELECT mid FROM receipts WHERE a='a'", [], |r| r.get(0))
            .unwrap();
    assert_events(&p, "a", &mid, 0);
}

#[test]
fn crash_during_required_check_never_releases_a_schedule() {
    const CHILD: &str = "PLUNDER_TEST_GUARD_EXIT";
    let open = |dir: &Path| {
        Profile::open_keyed(&dir.join("readonly.sqlite"), String::new(), &[7; 32]).unwrap()
    };
    if let Some(dir) = std::env::var_os(CHILD) {
        let mut p = open(Path::new(&dir));
        p.guards.insert(Plugin::Subject, |_| std::process::exit(42));
        p.dispatch_once("a", "draft", 2, || panic!("unexpected transport"))
            .unwrap();
        panic!("guard did not run");
    }
    let dir = tempfile::tempdir().unwrap();
    let p = open(dir.path());
    let mut v = seed(&p, true, dir.path());
    p.manage(
        "a",
        &json!({"action":"subject-check","generation":v["generation"],
        "required":true,"permissions":["mail.headers","send.cancel"]}),
    )
    .unwrap();
    p.db.execute("UPDATE submissions SET state='scheduled',due=0", [])
        .unwrap();
    assert_eq!(p.due_schedules().unwrap().len(), 1);
    drop(p);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "submission::web_tests::crash_during_required_check_never_releases_a_schedule",
        ])
        .env(CHILD, dir.path())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(42));
    let mut p = open(dir.path());
    p.guards
        .insert(Plugin::Subject, |_| panic!("automatic guard replay"));
    assert!(p.due_schedules().unwrap().is_empty());
    assert_eq!(
        p.dispatch_once("a", "draft", 2, || panic!()),
        Err(Error::Stale)
    );
    let pending = p
        .draft("*", &json!({"action":"list","pending":true}))
        .unwrap();
    assert_eq!(pending["headers"][0]["submission"], "held");
    v["action"] = json!("open");
    let draft = p.draft("a", &v).unwrap();
    assert_eq!(draft["submission"], "held");
    assert_eq!(draft["content"]["body"], "Hello, 世界");
    v["action"] = json!("undo-send");
    p.draft("a", &v).unwrap();
    assert_eq!(p.pending_count("a").unwrap(), 0);
}

#[test]
fn sender_replacement_during_check_requires_review_after_restart() {
    for replace in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            Profile::open_keyed(&dir.path().join("readonly.sqlite"), String::new(), &[7; 32])
                .unwrap()
        };
        let p = open();
        let mut v = seed(&p, true, dir.path());
        p.manage(
            "a",
            &json!({"action":"subject-check","generation":v["generation"],
          "required":true,"permissions":["mail.headers","send.cancel"]}),
        )
        .unwrap();
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
                .unwrap();
        let result = p.claim("a", "draft", 2, &mid, |_, _| {
            let other = open();
            for address in ["other@example.invalid", "sender@example.invalid"] {
                let sql = if replace {
                    "INSERT OR REPLACE INTO senders VALUES('a',?,NULL,NULL)"
                } else {
                    "UPDATE senders SET address=? WHERE a='a'"
                };
                other.db.execute(sql, [address]).unwrap();
            }
            Some(true)
        });
        assert_eq!(result, Err(Error::Stale));
        drop(p);
        let mut p = open();
        v["action"] = json!("open");
        let draft = p.draft("a", &v).unwrap();
        assert_eq!(draft["submission"], "held");
        assert_eq!(draft["content"]["identity"], v["sender"]);
        assert_eq!(draft["content"]["files"], v["content"]["files"]);
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!("late transport")),
            Err(Error::Stale)
        );
        // Requeue under the restored sender. Only the reviewed revision may
        // reach transport and the durable acceptance journal.
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        v["action"] = json!("queue");
        v["content"] = draft["content"].clone();
        v["content"]["subject"] = json!("Reviewed sender");
        let revision = p.draft("a", &v).unwrap()["revision"].as_i64().unwrap();
        assert_eq!(revision, 3);
        p.guards.insert(Plugin::Subject, |subject| {
            assert_eq!(subject, "Reviewed sender");
            Some(true)
        });
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!("obsolete revision")),
            Err(Error::Stale)
        );
        assert_eq!(
            p.dispatch_once("a", "draft", revision, || Ok("accepted".into()))
                .unwrap()["submission"],
            "accepted"
        );
        drop(p);
        let p = open();
        assert_eq!(
            p.dispatch_once("a", "draft", revision, || panic!("duplicate")),
            Err(Error::Stale)
        );
        let events: (i64, i64) =
            p.db.query_row("SELECT count(*),max(revision) FROM after_send", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(events, (1, revision));
    }
}

#[test]
fn changing_an_alias_during_a_scheduled_check_only_holds_its_own_mail() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        Profile::open_keyed(&dir.path().join("readonly.sqlite"), String::new(), &[7; 32]).unwrap()
    };
    let p = open();
    let mut v = seed(&p, false, dir.path());
    let alias = "alias@example.invalid";
    p.db.execute("INSERT INTO sender_aliases VALUES('a',?)", [alias])
        .unwrap();
    p.manage(
        "a",
        &json!({"action":"subject-check","generation":v["generation"],
        "required":true,"permissions":["mail.headers","send.cancel"]}),
    )
    .unwrap();
    v["id"] = json!("later");
    v["revision"] = json!(0);
    v["content"]["files"] = json!([]);
    v["sender"] = json!(alias);
    v["action"] = json!("queue");
    v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
    p.draft("a", &v).unwrap();
    p.db.execute("UPDATE submissions SET due=0 WHERE id='later'", [])
        .unwrap();
    let mid: String =
        p.db.query_row("SELECT mid FROM submissions WHERE id='later'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let result = p.claim("a", "later", 1, &mid, |_, _| {
        open()
            .db
            .execute_batch(
                "UPDATE sender_aliases SET address='changed@example.invalid';
            UPDATE sender_aliases SET address='alias@example.invalid'",
            )
            .unwrap();
        Some(true)
    });
    assert_eq!(result, Err(Error::Stale));
    drop(p);
    let p = open();
    assert!(p.due_schedules().unwrap().is_empty());
    assert_eq!(
        p.submission_state("a", "later").unwrap().as_deref(),
        Some("held")
    );
    assert_eq!(
        p.submission_state("a", "draft").unwrap().as_deref(),
        Some("queued")
    );
}

#[test]
fn a_late_allow_cannot_override_undo_or_reapproval_from_another_window() {
    for revoke in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            Profile::open_keyed(&dir.path().join("readonly.sqlite"), String::new(), &[7; 32])
                .unwrap()
        };
        let p = open();
        let mut v = seed(&p, true, dir.path());
        let mut policy = json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers","send.cancel"]});
        p.manage("a", &policy).unwrap();
        let other = open();
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
                .unwrap();
        let result = p.claim("a", "draft", 2, &mid, |_, subject| {
            assert_eq!(subject, "Résumé");
            assert_eq!(
                other.claim("a", "draft", 2, &mid, |_, _| panic!("duplicate check")),
                Err(Error::Stale)
            );
            if revoke {
                policy["expectedApproval"] = json!(other.subject_status("a").unwrap().1);
                policy["required"] = json!(false);
                other.manage("a", &policy).unwrap();
                policy["expectedApproval"] = Value::Null;
                policy["required"] = json!(true);
                other.manage("a", &policy).unwrap();
            } else {
                v["action"] = json!("undo-send");
                other.draft("a", &v).unwrap();
            }
            Some(true)
        });
        assert_eq!(result, Err(Error::Stale));
        assert_eq!(
            p.submission_state("a", "draft").unwrap().as_deref(),
            revoke.then_some("held")
        );
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!("late send")),
            Err(Error::Stale)
        );
    }
}

#[test]
fn second_window_can_read_the_exact_reconciled_receipt_only() {
    for gmail in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let open =
            || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[8; 32]).unwrap();
        let first = open();
        let mut v = seed(&first, gmail, dir.path());
        first
            .dispatch_once("a", "draft", 2, || Err(Error::Offline))
            .unwrap();
        let second = open();
        v["action"] = json!("open");
        assert_eq!(second.draft("a", &v).unwrap()["submission"], "uncertain");
        first
            .reconcile_submission("a", "draft", 2, Some("receipt".into()))
            .unwrap();
        v["action"] = json!("check-send");
        assert_eq!(
            second.draft("a", &v).unwrap(),
            json!({"id":"draft","revision":2,"submission":"accepted","alreadyConfirmed":true})
        );
        for (field, value) in [
            ("revision", json!(1)),
            ("generation", json!("old")),
            ("id", json!("other")),
            ("action", json!("dispatch")),
            ("action", json!("undo-send")),
        ] {
            let mut stale = v.clone();
            stale[field] = value;
            assert_eq!(second.draft("a", &stale), Err(Error::Stale));
        }
        assert_eq!(second.pending_count("a").unwrap(), 0);
        assert_eq!(
            second
                .db
                .query_row("SELECT count(*) FROM after_send", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}

#[test]
fn local_acceptance_wins_over_a_late_empty_sent_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let open =
        || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[8; 32]).unwrap();
    let mut p = open();
    let mut v = seed(&p, true, dir.path());
    p.dispatch_once("a", "draft", 2, || Err(Error::Offline))
        .unwrap();
    v["action"] = json!("check-send");
    let mut requests = 0;
    let result = serve(
        |line, _| {
            assert!(line.starts_with("GET /messages?"));
            requests += 1;
            open()
                .reconcile_submission("a", "draft", 2, Some("exact".into()))
                .unwrap();
            Some((200, json!({"messages":[]})))
        },
        |addr| {
            p.test_web = Some(addr);
            p.draft("a", &v)
        },
    )
    .unwrap();
    assert_eq!(requests, 1);
    assert_eq!(result["submission"], "accepted");
    assert_eq!(result["alreadyConfirmed"], true);
    assert_eq!(p.pending_count("a").unwrap(), 0);
    assert_eq!(
        p.db.query_row("SELECT count(*) FROM after_send", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn sent_lookup_cannot_accept_after_authorization_changes() {
    for reapprove in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let open =
            || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[8; 32]).unwrap();
        let mut p = open();
        let mut v = seed(&p, true, dir.path());
        p.dispatch_once("a", "draft", 2, || Err(Error::Offline))
            .unwrap();
        v["action"] = json!("check-send");
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
                .unwrap();
        let result = serve(
            |line, _| {
                if line.starts_with("GET /messages?") {
                    return Some((200, json!({"messages":[{"id":"m"}]})));
                }
                assert!(line.starts_with("GET /messages/m?"));
                let other = open();
                other.access("a", reapprove).unwrap();
                if reapprove {
                    other
                        .db
                        .execute(
                            "INSERT INTO senders VALUES('a','sender@example.invalid',NULL,NULL)",
                            [],
                        )
                        .unwrap();
                }
                Some((
                    200,
                    json!({"id":"m","labelIds":["SENT"],"payload":{"headers":[{"name":"Message-ID","value":mid}]}}),
                ))
            },
            |addr| {
                p.test_web = Some(addr);
                p.draft("a", &v)
            },
        );
        assert_eq!(result, Err(Error::Stale));
        drop(p);
        let p = open();
        assert_events(&p, "a", &mid, 0);
        assert_eq!(p.pending_count("a").unwrap(), 1);
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        v["generation"] = json!(p.generation("a").unwrap());
        v["action"] = json!("open");
        let draft = p.draft("a", &v).unwrap();
        assert_eq!(draft["submission"], "uncertain");
        assert_eq!(draft["content"]["files"], v["content"]["files"]);
    }
}

#[test]
fn old_lookup_cannot_revoke_or_throttle_a_replacement_connection() {
    for code in [401, 429, 200] {
        let dir = tempfile::tempdir().unwrap();
        let open =
            || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[8; 32]).unwrap();
        let mut p = open();
        let mut v = seed(&p, true, dir.path());
        p.dispatch_once("a", "draft", 2, || Err(Error::Offline))
            .unwrap();
        v["action"] = json!("check-send");
        let result = serve(
            |line, _| {
                assert!(line.starts_with("GET /messages?"));
                let other = open();
                other.access("a", true).unwrap();
                other
                    .db
                    .execute("UPDATE accounts SET status='connected' WHERE alias='a'", [])
                    .unwrap();
                other
                    .db
                    .execute("UPDATE progress SET retry=0 WHERE a='a'", [])
                    .unwrap();
                Some((code, json!({"messages":[]})))
            },
            |addr| {
                p.test_web = Some(addr);
                p.draft("a", &v)
            },
        );
        assert_eq!(p.account("a").unwrap().unwrap().2, "connected");
        assert_eq!(
            p.db.query_row("SELECT retry FROM progress WHERE a='a'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(result, Err(Error::Stale));
        assert_eq!(p.pending_count("a").unwrap(), 1);
    }
}

#[test]
fn jmap_reapproval_requires_a_new_check_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let open =
        || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[8; 32]).unwrap();
    let mut p = open();
    let mut v = seed(&p, false, dir.path());
    p.dispatch_once("a", "draft", 2, || Err(Error::Offline))
        .unwrap();
    v["action"] = json!("check-send");
    let mid: String =
        p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
            .unwrap();
    let result = serve(
        |_, bytes| {
            let (method, _) = call(bytes);
            let response = match method.as_str() {
                "Mailbox/get" => folders(),
                "Email/query" => json!({"total":1,"ids":["m"]}),
                "Email/get" => {
                    let other = open();
                    other.access("a", true).unwrap();
                    other
                        .db
                        .execute(
                            "INSERT INTO senders VALUES('a','sender@example.invalid',NULL,NULL)",
                            [],
                        )
                        .unwrap();
                    json!({"list":[{"id":"m","messageId":[mid.trim_matches(['<','>'])],"mailboxIds":{"s":true},"keywords":{}}]})
                }
                _ => panic!("unexpected JMAP write"),
            };
            jmap(&method, response)
        },
        |addr| {
            p.test_web = Some(addr);
            p.draft("a", &v)
        },
    );
    assert_eq!(result, Err(Error::Stale));
    drop(p);
    let mut fresh = open();
    assert_events(&fresh, "a", &mid, 0);
    assert_eq!(fresh.draft("a", &v), Err(Error::Stale));
    let original = v["generation"].clone();
    v["generation"] = json!(fresh.generation("a").unwrap());
    assert_ne!(original, v["generation"]);
    verify_recovery(&mut fresh, false, &v, &mid);
    let recorded: String = fresh
        .db
        .query_row(
            "SELECT generation FROM after_send WHERE mid=?",
            [&mid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(original, recorded);
}

#[test]
fn obsolete_sender_probe_cannot_change_reauthorized_account() {
    for code in [200, 401, 429] {
        let dir = tempfile::tempdir().unwrap();
        let open =
            || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[7; 32]).unwrap();
        let mut p = open();
        let mut v = seed(&p, false, dir.path());
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        v["action"] = json!("sender");
        v["expectedSenders"] = json!(p.identities("a").unwrap());
        v["address"] = json!("sender@example.invalid");
        let result = serve(
            |_, bytes| {
                let (method, _) = call(bytes);
                assert_eq!(method, "Identity/get");
                let other = open();
                other.access("a", true).unwrap();
                other
                    .db
                    .execute(
                        "INSERT INTO senders VALUES('a','new@example.invalid',NULL,NULL)",
                        [],
                    )
                    .unwrap();
                if code != 200 {
                    return Some((code, json!({})));
                }
                jmap(
                    &method,
                    json!({"list":[{"id":"me","email":"sender@example.invalid"}]}),
                )
            },
            |addr| {
                p.test_web = Some(addr);
                p.manage("a", &v)
            },
        );
        assert_eq!(result, Err(Error::Stale));
        drop(p);
        let p = open();
        assert_eq!(p.identities("a").unwrap(), ["new@example.invalid"]);
        assert_eq!(p.account("a").unwrap().unwrap().2, "connected");
        assert_eq!(
            p.db.query_row("SELECT retry FROM progress WHERE a='a'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[test]
fn sender_change_stops_remaining_alias_probes() {
    let dir = tempfile::tempdir().unwrap();
    let open =
        || Profile::open_keyed(&dir.path().join("mail.db"), String::new(), &[9; 32]).unwrap();
    let mut p = open();
    let mut v = seed(&p, false, dir.path());
    v["action"] = json!("undo-send");
    p.draft("a", &v).unwrap();
    v["action"] = json!("sender");
    v["expectedSenders"] = json!(p.identities("a").unwrap());
    v["address"] = json!("sender@example.invalid,alias@example.invalid");
    let mut calls = 0;
    let result = serve(
        |_, bytes| {
            calls += 1;
            assert_eq!(calls, 1);
            let (method, _) = call(bytes);
            assert_eq!(method, "Identity/get");
            open()
                .db
                .execute(
                    "INSERT INTO sender_aliases VALUES('a','other@example.invalid')",
                    [],
                )
                .unwrap();
            jmap(
                &method,
                json!({"list":[{"id":"me","email":"sender@example.invalid"}]}),
            )
        },
        |addr| {
            p.test_web = Some(addr);
            p.manage("a", &v)
        },
    );
    assert_eq!(calls, 1);
    assert_eq!(result, Err(Error::Stale));
    assert_eq!(
        p.identities("a").unwrap(),
        ["sender@example.invalid", "other@example.invalid"]
    );
}

#[test]
fn mailbox_workers_reuse_authenticated_http_connections() {
    use crate::edits::{Action, MailEdits};
    for gmail in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut reader = crate::auth::loopback_session(listener.local_addr().unwrap(), gmail);
        let mut writer = reader.shared_http().unwrap();
        let task = std::thread::spawn(move || {
            let before = reader.flags("one").unwrap();
            writer.change("one", &Action::Star(true), &before).unwrap();
        });
        // Accept once. The second worker must reuse the first worker's
        // authenticated connection for the write.
        let (mut stream, _) = listener.accept().unwrap();
        drop(listener);
        for edit in [false, true] {
            let (line, bytes) = request(&mut stream);
            let value = if gmail {
                if edit {
                    assert!(line.starts_with("POST /messages/one/modify "));
                    assert_eq!(
                        serde_json::from_slice::<Value>(&bytes).unwrap(),
                        json!({"addLabelIds":["STARRED"]})
                    );
                } else {
                    assert!(line.starts_with("GET /messages/one?format=minimal "));
                }
                json!({"id":"one"})
            } else {
                let (method, args) = call(&bytes);
                let response = if edit {
                    assert_eq!(method, "Email/set");
                    assert_eq!(args["ifInState"], "s1");
                    assert_eq!(args["update"]["one"]["keywords/$flagged"], true);
                    json!({"updated":{"one":null}})
                } else {
                    assert_eq!(method, "Email/get");
                    json!({"state":"s1","list":[{"id":"one","keywords":{},"mailboxIds":{"inbox":true}}]})
                };
                jmap(&method, response).unwrap().1
            };
            let body = value.to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        }
        task.join().unwrap();
    }
}

#[test]
fn gmail_quota_during_sync_preserves_access_and_resumes_from_last_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let open = || Profile::open_keyed(&path, String::new(), &[3; 32]).unwrap();
    let mut p = open();
    p.db.execute_batch(
        r#"INSERT INTO accounts VALUES('a','"Gmail"','a','connected');
           INSERT INTO progress(a,state) VALUES('a','{"since":10}');"#,
    )
    .unwrap();
    p.access("a", true).unwrap();
    let generation = p.generation("a").unwrap();
    let mut limited = false;
    serve(
        |line, _| {
            if line.starts_with("GET /profile ") {
                assert!(!limited);
                return Some((200, json!({"historyId":"42"})));
            }
            if line.starts_with("GET /messages/one?") {
                return Some((
                    200,
                    json!({"id":"one","internalDate":"12000","labelIds":["INBOX"]}),
                ));
            }
            if line.starts_with("GET /history?") {
                assert!(line.contains("startHistoryId=42"));
                return Some((200, json!({"historyId":"43"})));
            }
            assert!(line.starts_with("GET /messages?"));
            if !line.contains("pageToken=next") {
                assert!(!limited);
                return Some((
                    200,
                    json!({"messages":[{"id":"one"}],"nextPageToken":"next"}),
                ));
            }
            if !limited {
                // Hold page two while a second client browses the committed inbox.
                let inbox = open().browse("a", 0, "inbox", "", false).unwrap();
                assert_eq!(inbox["headers"][0]["id"], "one");
                assert_eq!(inbox["headers"][0]["writable"], true);
                // An overlapping edit invalidates mail data, not the
                // provider's retry deadline. Do not retry this page yet.
                open()
                    .db
                    .execute("INSERT INTO sync_touched VALUES('a','one')", [])
                    .unwrap();
                limited = true;
                return Some((
                    403,
                    json!({"error":{"errors":[{"reason":"userRateLimitExceeded"}]}}),
                ));
            }
            Some((200, json!({"messages":[]})))
        },
        |addr| {
            p.test_web = Some(addr);
            assert_eq!(p.sync("a", None), Err(Error::Throttled(60)));
            let other = open();
            let page = other.headers("a", 0).unwrap();
            assert_eq!(page["status"], "throttled");
            assert_eq!(page["headers"][0]["writable"], true);
            assert_eq!(page["generation"], generation);
            assert!(matches!(other.ticket("a"), Err(Error::Throttled(_))));
            assert!(other.schedule_state("a").unwrap().1.is_some());
            other.db.execute("UPDATE progress SET retry=0", []).unwrap();
            p.sync("a", None).unwrap();
            assert_eq!(other.account("a").unwrap().unwrap().2, "connected");
            assert!(other.writable("a").unwrap());
            assert_eq!(other.generation("a").unwrap(), generation);
        },
    );
}

#[test]
fn gmail_expired_session_does_not_revoke_access_or_repeat_a_write() {
    let mut p = crate::sync::fixtures::profile();
    p.access("a", true).unwrap();
    p.pool.enabled = true;
    let mut requests = 0;
    serve(
        |line, _| {
            requests += 1;
            match requests {
                1 => assert!(line.starts_with("POST /messages/one/modify ")),
                2 => assert!(line.starts_with("GET /profile ")),
                _ => panic!("unexpected retry"),
            }
            Some((401, json!({"error":{"errors":[{"reason":"authError"}]}})))
        },
        |addr| {
            p.test_web = Some(addr);
            let edit = p.online("a", connections::Operation::Edit, |session| {
                let Session::Gmail(w) = session else {
                    unreachable!()
                };
                w.modify("one", "modify", json!({"addLabelIds":["STARRED"]}))
            });
            assert_eq!(edit, Err(Error::SessionExpired));
            assert!(p.writable("a").unwrap());
            // A fresh login must still pass the identity probe.
            let Session::Gmail(mut w) = p.ticket("a").unwrap().login().unwrap() else {
                unreachable!()
            };
            assert_eq!(w.gmail_identity(), Err(Error::Authorization));
        },
    );
    assert_eq!(requests, 2);
}

mod requests;
