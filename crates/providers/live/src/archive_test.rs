//! Only run against the disposable loopback server in scripts/test-delivery.py.
use super::*;

#[test]
#[ignore = "requires disposable Stalwart via scripts/test-delivery.py --archive-only"]
fn controlled_archive() {
    let config = Config::Imap {
        host: "127.0.0.1".into(),
        port: std::env::var("PLUNDER_LAB_IMAP").unwrap().parse().unwrap(),
        user: "sender@example.org".into(),
    };
    let password = Zeroizing::new(std::env::var("PLUNDER_LAB_PASSWORD").unwrap());
    let (Session::Imap(mut client, ..), identity) = Session::login(&config, &password).unwrap()
    else {
        unreachable!()
    };
    client.append("INBOX",b"From: sender@example.org\r\nTo: sender@example.org\r\nSubject: Archive proof\r\nContent-Type: text/plain\r\n\r\nSynthetic archive body\r\n").finish().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let open = || {
        let mut p =
            Profile::open_keyed(&tmp.path().join("test.sqlite"), String::new(), &[7; 32]).unwrap();
        p.test_password = Some(password.clone());
        p
    };
    let p = open();
    p.db.execute(
        "INSERT INTO accounts VALUES('lab',?,?,'connected')",
        params![serde_json::to_string(&config).unwrap(), identity],
    )
    .unwrap();
    p.access("lab", true).unwrap();
    // The desktop can discover the Archive role without importing any mail.
    p.command(&["discover-archive", "lab", &p.generation("lab").unwrap()])
        .unwrap();
    assert_eq!(p.archive_help("lab").unwrap(), None);
    assert_eq!(p.browse("*", 0, "inbox", "", false).unwrap()["total"], 0);
    assert_eq!(client.examine("INBOX").unwrap().exists, 1);
    p.sync("lab", None).unwrap();
    let row = |p: &Profile, folder: &str| {
        let page = p.browse("*", 0, folder, "", false).unwrap();
        assert_eq!(page["total"], 1);
        let row = page["headers"][0].clone();
        assert_eq!(row["subject"], "Archive proof");
        assert_eq!(row["canArchive"], true);
        row
    };
    let change = |p: &Profile, mail: &Value, action: &str| {
        p.edit(
            "lab",
            &json!({"generation":p.generation("lab").unwrap(),"action":action,"ids":[mail["id"]]}),
        )
        .unwrap();
    };
    let inbox = row(&p, "inbox");
    p.local_label(
        "lab",
        &json!({"id":inbox["id"],"generation":inbox["generation"],"label":"Studio"}),
    )
    .unwrap();
    change(&p, &inbox, "archive");
    let archived = row(&p, "archive");
    assert_eq!(archived["label"], "Studio");
    assert_ne!(archived["id"], inbox["id"]);
    assert_eq!(client.examine("INBOX").unwrap().exists, 0);
    assert_eq!(client.examine("Archive").unwrap().exists, 1);
    drop(p);
    let p = open();
    p.sync("lab", None).unwrap();
    assert_eq!(row(&p, "archive")["id"], archived["id"]);
    let body = p
        .part_bytes("lab", archived["id"].as_str().unwrap(), 0, false)
        .unwrap();
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("Synthetic archive body")
    );
    change(&p, &archived, "star");
    assert_eq!(row(&p, "archive")["starred"], true);
    change(&p, &archived, "inbox");
    assert_eq!(row(&p, "inbox")["starred"], true);
    p.sync("lab", None).unwrap();
    assert_eq!(row(&p, "inbox")["label"], "Studio");
    assert_eq!(p.browse("*", 0, "archive", "", false).unwrap()["total"], 0);
    assert_eq!(client.examine("INBOX").unwrap().exists, 1);
    assert_eq!(client.examine("Archive").unwrap().exists, 0);
    // A different client moves the message while Plunder has read-only access.
    // Sync must also discover moves that have no local COPYUID receipt.
    p.access("lab", false).unwrap();
    client.select("INBOX").unwrap();
    client.uid_mv("1:*", "Archive").unwrap();
    p.sync("lab", None).unwrap();
    let page = p.browse("*", 0, "archive", "", false).unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["headers"][0]["writable"], false);
    assert_eq!(p.browse("*", 0, "inbox", "", false).unwrap()["total"], 0);
    p.access("lab", true).unwrap();
    p.sync("lab", None).unwrap();
    let rediscovered = row(&p, "archive");
    change(&p, &rediscovered, "inbox");
    assert_eq!(client.examine("INBOX").unwrap().exists, 1);
    assert_eq!(client.examine("Archive").unwrap().exists, 0);
}

#[test]
#[ignore = "requires disposable Stalwart via scripts/test-delivery.py --benchmark-pool"]
fn benchmark_pool() {
    use std::time::Instant;
    let imap = Config::Imap {
        host: "127.0.0.1".into(),
        port: std::env::var("PLUNDER_LAB_IMAP").unwrap().parse().unwrap(),
        user: "sender@example.org".into(),
    };
    let password = Zeroizing::new(std::env::var("PLUNDER_LAB_PASSWORD").unwrap());
    let (Session::Imap(mut client, ..), _) = Session::login(&imap, &password).unwrap() else {
        unreachable!()
    };
    assert_eq!(client.examine("INBOX").unwrap().exists, 0);
    for n in 1..=4 {
        let message = format!(
            "From: sender@example.org\r\nTo: sender@example.org\r\nMessage-ID: <pool-{n}@example.org>\r\nSubject: Pool test {n}\r\n\r\nSynthetic body {n}\r\n"
        );
        client.append("INBOX", message.as_bytes()).finish().unwrap();
    }
    let jmap = Config::Jmap {
        host: format!("localhost:{}", std::env::var("PLUNDER_LAB_HTTP").unwrap()),
        basic_user: Some("sender@example.org".into()),
    };
    for (protocol, config) in [("imap", imap), ("jmap", jmap)] {
        let (mut setup, identity) = Session::login(&config, &password).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let open = || {
            let mut p = Profile::open_keyed(
                &dir.join("mail.sqlite"),
                dir.to_str().unwrap().to_owned(),
                &[7; 32],
            )
            .unwrap();
            p.test_password = Some(password.clone());
            p
        };
        let mut p = open();
        p.db.execute(
            "INSERT INTO accounts VALUES('lab',?,?,'connected')",
            params![serde_json::to_string(&config).unwrap(), identity],
        )
        .unwrap();
        p.access("lab", true).unwrap();
        setup.check_access().unwrap();
        p.db.execute(
            "INSERT INTO destinations VALUES('lab',?)",
            [json!(setup.destinations().unwrap()).to_string()],
        )
        .unwrap();
        drop(setup);
        p.sync("lab", None).unwrap();
        let generation = p.generation("lab").unwrap();
        let logins = || {
            std::fs::read_to_string(dir.join("connections.log"))
                .unwrap()
                .lines()
                .filter(|line| line.contains(r#""event":"login""#))
                .count()
        };
        for count in [1, 4] {
            for keep in [false, true] {
                let mut samples = Vec::new();
                let before = logins();
                p.pool = Default::default();
                for i in 0..12 {
                    // Hold profile setup constant. Only session retention changes.
                    if !keep {
                        p.pool = Default::default();
                    }
                    p.pool.enabled = true;
                    if count > 1 && p.pool.peer.borrow().is_none() {
                        p.pool.peer.replace(Some(Box::new(open())));
                    }
                    let (folder, action) = if i % 2 == 0 {
                        ("inbox", "archive")
                    } else {
                        ("archive", "inbox")
                    };
                    let page = p.browse("*", 0, folder, "", false).unwrap();
                    let ids: Vec<_> = page["headers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .take(count)
                        .map(|m| &m["id"])
                        .collect();
                    assert_eq!(ids.len(), count);
                    let change = json!({"action":action,"ids":ids,"generation":generation});
                    let start = Instant::now();
                    let result = p.edit("lab", &change).unwrap();
                    samples.push(start.elapsed().as_micros());
                    assert_eq!(result["updated"], count);
                    assert_eq!(
                        client.examine("INBOX").unwrap().exists as usize,
                        if i % 2 == 0 { 4 - count } else { 4 }
                    );
                }
                let sessions = logins() - before;
                let expected = if count == 4 && protocol == "imap" {
                    2
                } else {
                    1
                };
                assert_eq!(sessions, if keep { expected } else { 12 * expected });
                samples.sort_unstable();
                println!(
                    "POOL protocol={protocol} messages_per_batch={count} retained={keep} batches=12 logins={sessions} total_us={} median_us={}",
                    samples.iter().sum::<u128>(),
                    (samples[5] + samples[6]) / 2
                );
            }
        }
        // Outside the timing loop, verify the recorded command through an
        // independent IMAP session, including the JMAP run.
        let page = p.browse("*", 0, "inbox", "", false).unwrap();
        let ids: Vec<_> = page["headers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| &m["id"])
            .collect();
        assert_eq!(ids.len(), 4);
        let targets: Vec<_> = ids
            .iter()
            .map(|id| json!({"id":id,"previousLabel":""}))
            .collect();
        let mut replay = json!({"action":"macro-save","generation":generation,
            "macro":{"name":"File","source":"user","steps":["studio","star","read","archive"]},
            "ids":ids,"targets":targets,"approved":true,"approvedProvider":true});
        p.manage_macros("lab", &replay).unwrap();
        replay["action"] = json!("macro");
        assert_eq!(p.edit("lab", &replay).unwrap()["updated"], 4);
        assert_eq!(client.examine("INBOX").unwrap().exists, 0);
        assert_eq!(client.examine("Archive").unwrap().exists, 4);
        assert_eq!(client.uid_search("FLAGGED SEEN").unwrap().len(), 4);
        let archived = p.browse("*", 0, "archive", "", false).unwrap();
        let rows = archived["headers"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|m| m["label"] == "Studio"));
        let ids: Vec<_> = rows.iter().map(|m| &m["id"]).collect();
        for action in ["unstar", "unread", "inbox"] {
            p.edit(
                "lab",
                &json!({"action":action,"ids":ids,"generation":generation}),
            )
            .unwrap();
        }
        assert_eq!(client.examine("INBOX").unwrap().exists, 4);
        assert_eq!(client.uid_search("UNFLAGGED UNSEEN").unwrap().len(), 4);
        println!("MACRO protocol={protocol} reviewed=4 archived=4 restored=4");
    }
}
