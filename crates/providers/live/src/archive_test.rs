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
