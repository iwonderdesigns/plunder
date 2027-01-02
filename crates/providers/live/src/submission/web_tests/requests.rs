//! Request counts cover complete sync and edit paths, including HTTP framing.
use super::*;

fn account(p: &Profile, gmail: bool) {
    let config = if gmail {
        Config::Gmail
    } else {
        Config::Jmap {
            host: "lab.invalid".into(),
            basic_user: None,
        }
    };
    p.db.execute(
        "INSERT INTO accounts VALUES('a',?,'lab','connected')",
        [json!(config).to_string()],
    )
    .unwrap();
    p.db.execute_batch(
        r#"INSERT INTO accounts VALUES('b','"Gmail"','other','connected');
        INSERT INTO progress(a,state) VALUES('a','{"since":10}');"#,
    )
    .unwrap();
    p.access("a", true).unwrap();
}

#[test]
fn forty_headers_idle_and_bulk_edit() {
    for gmail in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let open = || Profile::open_keyed(&path, String::new(), &[3; 32]).unwrap();
        let mut p = open();
        account(&p, gmail);
        p.pool.enabled = true;
        let ids = (1..=40).map(|i| i.to_string()).collect::<Vec<_>>();
        let mut edited = false;
        let mut requests = 0;
        let mut overlap = false;
        let mut interrupt = || {
            assert!(!overlap, "discarded the entire page");
            let other = open();
            for account in ["a", "b"] {
                assert_eq!(
                    other.edit(
                        account,
                        &json!({"generation":"old","action":"star","ids":["1"]})
                    ),
                    Err(Error::Stale)
                );
            }
            overlap = true;
        };
        let counts = std::sync::atomic::AtomicUsize::new(0);
        let count = || counts.load(std::sync::atomic::Ordering::SeqCst);
        serve(
            |line, bytes| {
                requests += 1;
                counts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if gmail {
                    let uri = line.split_whitespace().nth(1).unwrap();
                    let path = uri.split('?').next().unwrap();

                    let result = match path {
                        "/profile" => json!({"emailAddress":"lab","historyId":"42"}),
                        "/messages" => {
                            json!({"messages":ids.iter().map(|id|json!({"id":id})).collect::<Vec<_>>()})
                        }
                        "/history" => {
                            assert!(uri.contains("startHistoryId=42"));
                            json!({"historyId":"42"})
                        }
                        "/messages/batchModify" => {
                            assert!(!edited);
                            let v: Value = serde_json::from_slice(bytes).unwrap();
                            assert_eq!(v, json!({"ids":ids,"addLabelIds":["STARRED"]}));
                            edited = true;
                            json!({})
                        }
                        "/batch/gmail/v1" => {
                            let request = std::str::from_utf8(bytes).unwrap();
                            let lines = request
                                .lines()
                                .filter(|l| l.starts_with("GET "))
                                .collect::<Vec<_>>();
                            assert_eq!(lines.len(), 10);
                            if requests == 6 {
                                interrupt()
                            }
                            let mut response = String::new();
                            for (index, line) in lines.iter().enumerate() {
                                let id =
                                    line.split('?').next().unwrap().rsplit('/').next().unwrap();
                                let v = json!({"id":id,"internalDate":"12000","labelIds":if edited{vec!["INBOX","STARRED"]}else{vec!["INBOX"]}});
                                response.push_str(&format!("--fixture\r\nContent-Type: application/http\r\nContent-ID: <response-item{index}>\r\n\r\nHTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{v}\r\n"));
                            }
                            response.push_str("--fixture--\r\n");
                            json!({"fixtureMultipart":response})
                        }
                        _ => panic!("unexpected method"),
                    };
                    return Some((200, result));
                }
                let (m, v) = call(bytes);
                let frame: Value = serde_json::from_slice(bytes).unwrap();
                let pair = |mut first: Value, mut second: Value| {
                    first["accountId"] = json!("lab");
                    second["accountId"] = json!("lab");
                    assert_eq!(frame["methodCalls"][1][0], "Email/get");
                    assert_eq!(frame["methodCalls"][1][2], "g");
                    Some((
                        200,
                        json!({"methodResponses":[[m,first,"p"],["Email/get",second,"g"]]}),
                    ))
                };
                match m.as_str() {
                    "Mailbox/get" => pair(
                        json!({"list":[{"role":"inbox","id":"box"}]}),
                        json!({"state":"s"}),
                    ),
                    "Email/query" => {
                        assert_eq!(
                            frame["methodCalls"][1][1]["#ids"],
                            json!({"resultOf":"p","name":"Email/query","path":"/ids"})
                        );
                        interrupt();
                        let list=ids.iter().map(|id|json!({"id":id,"receivedAt":"1970-01-01T00:00:12Z","mailboxIds":{"box":true},"keywords":{}})).collect::<Vec<_>>();
                        pair(
                            json!({"ids":ids,"total":40}),
                            json!({"list":list,"notFound":[],"state":"later"}),
                        )
                    }
                    "Email/changes" => {
                        assert_eq!(v["sinceState"], "s");
                        jmap(
                            &m,
                            json!({"created":[],"updated":[],"destroyed":[],"newState":"s","hasMoreChanges":false}),
                        )
                    }
                    "Email/get" => {
                        assert_eq!(v["ids"], json!(ids));
                        let list=ids.iter().map(|id|json!({"id":id,"mailboxIds":{"box":true},"keywords":{"$flagged":edited}})).collect::<Vec<_>>();
                        jmap(&m, json!({"state":"s","list":list}))
                    }
                    "Email/set" => {
                        assert_eq!(v["ifInState"], "s");
                        assert_eq!(v["update"].as_object().unwrap().len(), 40);
                        edited = true;
                        jmap(&m, json!({"updated":v["update"]}))
                    }
                    _ => panic!("unexpected method"),
                }
            },
            |addr| {
                p.test_web = Some(addr);
                if gmail {
                    p.online("a", connections::Operation::Download, |s| {
                        let Session::Gmail(w) = s else { unreachable!() };
                        assert_eq!(w.gmail_identity()?, "lab");
                        Ok(())
                    })
                    .unwrap();
                }
                let start = count();
                p.sync("a", None).unwrap();
                let first = count();
                assert_eq!(first - start, if gmail { 6 } else { 3 });
                assert_eq!(p.headers("a", 0).unwrap()["total"], 40);
                p.sync("a", None).unwrap();
                assert_eq!(count() - first, 1);
                let start = count();
                p.edit("a",&json!({"generation":p.generation("a").unwrap(),"action":"star","batch":"one","ids":ids})).unwrap();
                assert_eq!(count() - start, if gmail { 9 } else { 3 });
                assert_eq!(
                    p.undo_targets("a").unwrap().unwrap()["ids"]
                        .as_array()
                        .unwrap()
                        .len(),
                    40
                );
                println!(
                    "gmail={gmail} import={} idle=1 bulk={}",
                    first - usize::from(gmail),
                    count() - start
                );
            },
        );
        assert!(edited && overlap);
    }
}

fn seeded(gmail: bool) -> Profile {
    let p = Profile::init(Connection::open_in_memory().unwrap(), String::new()).unwrap();
    account(&p, gmail);
    for id in ["one", "two"] {
        p.db.execute(
            "INSERT INTO headers VALUES('a',?,12,'sender','subject',1,'[]')",
            [id],
        )
        .unwrap();
    }
    p
}

#[test]
fn jmap_partial_failure_and_lost_ack_preserve_individual_receipts() {
    for lost in [false, true] {
        let mut p = seeded(false);
        let mut writes = 0;
        serve(
            |_, bytes| {
                let (method, v) = call(bytes);
                match method.as_str() {
                    "Email/get" => {
                        let list=v["ids"].as_array().unwrap().iter().map(|id|json!({"id":id,"mailboxIds":{"box":true},"keywords":{"$flagged":writes==1 && id=="one"}})).collect::<Vec<_>>();
                        jmap(&method, json!({"state":"s","list":list}))
                    }
                    "Email/set" => {
                        writes += 1;
                        if lost {
                            None
                        } else {
                            jmap(
                                &method,
                                json!({"updated":{"one":null},"notUpdated":{"two":{"type":"forbidden"}}}),
                            )
                        }
                    }
                    _ => panic!(),
                }
            },
            |addr| {
                p.test_web = Some(addr);
                let result=p.edit("a",&json!({"generation":p.generation("a").unwrap(),"action":"star","batch":"batch","ids":["one","two"]}));
                let pending = || {
                    p.db.query_row("SELECT count(*) FROM pending_edits", [], |r| {
                        r.get::<_, usize>(0)
                    })
                    .unwrap()
                };
                if lost {
                    assert_eq!(result, Err(Error::Offline));
                    assert_eq!(pending(), 2);
                    p.reconcile_edits("a", &mut auth::loopback_session(addr, false))
                        .unwrap();
                    assert!(p.undo_targets("a").unwrap().is_none());
                } else {
                    assert_eq!(result, Err(Error::Stale));
                    assert_eq!(p.undo_targets("a").unwrap().unwrap()["ids"], json!(["one"]));
                }
                assert_eq!(pending(), 0);
                assert_eq!(
                    p.db.query_row("SELECT id FROM stars", [], |r| r.get::<_, String>(0))
                        .unwrap(),
                    "one"
                );
            },
        );
        assert_eq!(writes, 1);
    }
}

#[test]
fn gmail_typed_history_and_pending_conflicts() {
    let mut p = seeded(true);
    p.db.execute(
        "UPDATE progress SET state=? WHERE a='a'",
        [json!({"since":10,"cursor":"42","incremental":true,"ready":true}).to_string()],
    )
    .unwrap();
    let mut requests = 0;
    serve(
        |line, _| {
            requests += 1;
            if line.starts_with("GET /history?") {
                return Some((
                    200,
                    json!({"historyId":"43","history":[
                        {"messages":[{"id":"one"}],"labelsAdded":[{"message":{"id":"one"},"labelIds":["STARRED"]}]},
                        {"messagesDeleted":[{"message":{"id":"two"}}]},
                        {"messagesAdded":[{"message":{"id":"other"}}],"messagesDeleted":[{"message":{"id":"other"}}]}
                    ]}),
                ));
            }
            assert!(line.starts_with("GET /messages/other?format=metadata"));
            Some((404, json!({})))
        },
        |addr| {
            p.test_web = Some(addr);
            p.sync("a", None).unwrap();
            assert_eq!(
                p.db.query_row("SELECT count(*) FROM headers", [], |r| r.get::<_, usize>(0))
                    .unwrap(),
                1
            );
            assert_eq!(
                p.db.query_row("SELECT id FROM stars", [], |r| r.get::<_, String>(0))
                    .unwrap(),
                "one"
            );
        },
    );
    assert_eq!(requests, 2);
}

#[test]
fn gmail_file_uses_private_reference_and_skips_message_discovery() {
    let mut p = seeded(true);
    let mut requests = 0;
    serve(
        |line, _| {
            requests += 1;
            if line.starts_with("GET /messages/one?format=full") {
                assert_eq!(requests, 1);
                return Some((
                    200,
                    json!({"id":"one","payload":{"parts":[
                {"mimeType":"text/plain","body":{"data":"aGk="}},
                {"filename":"test.txt","body":{"size":2,"attachmentId":"privateRef"}}]}}),
                ));
            }
            assert!(line.starts_with("GET /messages/one/attachments/privateRef "));
            Some((200, json!({"data":"aGk="})))
        },
        |addr| {
            p.test_web = Some(addr);
            for part in [0, 1, 1] {
                assert_eq!(p.part_bytes("a", "one", part, false).unwrap(), b"hi");
            }
            assert!(
                !p.db
                    .query_row("SELECT files FROM manifests", [], |r| r.get::<_, String>(0))
                    .unwrap()
                    .contains("privateRef")
            );
        },
    );
    assert_eq!(requests, 2);
}

#[test]
fn saved_views_yield_to_a_later_manual_unread() {
    let mut p = seeded(true);
    p.db.execute("INSERT INTO parts SELECT a,id,0,x'01' FROM headers", [])
        .unwrap();
    let generation = p.generation("a").unwrap();
    for id in ["one", "two", "one"] {
        p.record_view("a", &json!({"id":id,"generation":generation}), false)
            .unwrap();
    }
    let mut requests = Vec::new();
    serve(
        |line, _| {
            requests.push(line.to_owned());
            if line.starts_with("GET /messages/one?") {
                return Some((200, json!({"id":"one","labelIds":["UNREAD"]})));
            }
            if line.starts_with("GET /messages/two?") {
                return Some((200, json!({"id":"two","labelIds":["UNREAD"]})));
            }
            assert!(line.starts_with("POST /messages/two/modify "));
            Some((200, json!({"id":"two","labelIds":[]})))
        },
        |addr| {
            p.test_web = Some(addr);
            p.pool.enabled = true;
            p.edit(
                "a",
                &json!({"generation":generation,"ids":["one"],"action":"unread"}),
            )
            .unwrap();
            p.drain_views("a", &json!({"generation":generation}))
                .unwrap();
            assert_eq!(
                p.db.query_row("SELECT id FROM visible_headers WHERE unread", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
                "one"
            );
        },
    );
    assert_eq!(requests.len(), 3);
}

#[test]
fn jmap_body_prefetch_uses_one_bounded_get_and_matches_by_id() {
    let p = seeded(false);
    p.db.execute(
        "INSERT INTO inbox_bodies SELECT a,id,received,unixepoch()+60,NULL FROM headers",
        [],
    )
    .unwrap();
    let mut requests = 0;
    serve(
        |_, bytes| {
            requests += 1;
            let (method, args) = call(bytes);
            assert_eq!(args["ids"].as_array().unwrap().len(), 2);
            assert_eq!(args["maxBodyValueBytes"], plunder_mail::reader::MAX_SOURCE);
            let list = ["two", "one"].map(|id| {
                json!({"id":id,"attachments":[{"blobId":"private","name":"file","size":3}],
            "textBody":[{"type":"text/plain","partId":"t"}],"bodyValues":{"t":{"value":id}}})
            });
            jmap(&method, json!({"list":list,"notFound":[]}))
        },
        |addr| {
            p.prefetch_bodies("a", &mut auth::loopback_session(addr, false))
                .unwrap();
            for id in ["one", "two"] {
                assert_eq!(p.cached("a", id, 0).unwrap().unwrap(), id.as_bytes());
                assert_eq!(p.cached("a", id, 1).unwrap(), None);
            }
        },
    );
    assert_eq!(requests, 1);
}
