use super::{
    paging::{fixture, report, seeded},
    *,
};
use plunder_mail::Message;
use std::time::Instant;

#[test]
#[ignore = "release search benchmark with 100,000 Work messages and 32 Personal messages"]
fn encrypted_search_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(100_000, 32);
    let start = Instant::now();
    let store = seeded(dir.path(), input);
    eprintln!("seed with search {:?}", start.elapsed());
    drop(store);
    let mut startup = Vec::new();
    let mut first = Vec::new();
    let mut warm = Vec::new();
    let mut sparse = Vec::new();
    let mut second = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        let store = open(dir.path(), 7).unwrap();
        startup.push(start.elapsed());
        let start = Instant::now();
        let page = store.page(0, Some("fixture body")).unwrap();
        first.push(start.elapsed());
        assert_eq!(page["messages"].as_array().unwrap().len(), 50);
        assert_eq!(page["messages"][1]["accountId"], "personal");
        let start = Instant::now();
        let again = store.page(0, Some("fixture body")).unwrap();
        warm.push(start.elapsed());
        assert_eq!(page, again);
        let cursor = page["next"].as_u64().unwrap() as usize;
        let start = Instant::now();
        let next = store.page(cursor, Some("fixture body")).unwrap();
        second.push(start.elapsed());
        assert_eq!(next["messages"][0]["id"], 26);
        let start = Instant::now();
        let last = store.page(0, Some("body 100000")).unwrap();
        sparse.push(start.elapsed());
        assert_eq!(last["messages"][0]["id"], 100_000);
        assert!(last["next"].is_null());
    }
    report("reopen with search", startup);
    report("first search", first);
    report("repeated search", warm);
    report("second page", second);
    report("single hit", sparse);
}

#[test]
fn search_merges_only_matching_keys_and_restarts_at_new_revision() {
    let dir = tempfile::tempdir().unwrap();
    let mut rows = fixture(111, 83);
    for m in &mut rows {
        if m.key.id % 3 != 0 {
            m.label = "Indexed".into();
        }
    }
    let mut store = seeded(dir.path(), rows);
    let verify = |store: &Store| {
        let mut found = vec![];
        let mut cursor = 0;
        loop {
            let page = store.page(cursor, Some("NDEX")).unwrap();
            assert_eq!(page["revision"], store.latest()["revision"]);
            assert!(page.get("header").is_none());
            let hits = page["messages"].as_array().unwrap();
            assert!(hits.len() <= 50);
            found.extend(hits.iter().cloned());
            let Some(next) = page["next"].as_u64() else {
                break;
            };
            assert_eq!(hits.len(), 50);
            assert!(next as usize > cursor);
            cursor = next as usize;
        }
        let expected: Vec<_> = store
            .mailbox
            .messages()
            .iter()
            .filter(|m| m.label == "Indexed")
            .map(|m| serde_json::json!(m.key))
            .collect();
        assert_eq!(found, expected);
    };
    verify(&store);
    let first = store.page(0, Some("Indexed")).unwrap();
    store
        .receive(Message {
            provider_id: Some("delivery".into()),
            label: "Indexed".into(),
            ..Message::default()
        })
        .unwrap();
    let stale = store
        .page(first["next"].as_u64().unwrap() as usize, Some("Indexed"))
        .unwrap();
    assert_ne!(first["revision"], stale["revision"]);
    store
        .apply(Command::Label {
            target: TARGET,
            label: "replaced".into(),
        })
        .unwrap();
    store.apply(Command::Read { target: TARGET }).unwrap();
    verify(&store);
    drop(store);
    verify(&open(dir.path(), 7).unwrap());
}

#[test]
fn search_treats_unicode_and_fts_syntax_as_literal_mail_text() {
    let mut input = fixture(2, 1);
    input[1].subject = "CAFÉ 🌵 \"OR\" *".into();
    input[1].body = "abc XYZ ha\0ha".into();
    input[1].attachment = "Résumé.pdf".into();
    let store = Store::disposable(input, SampleTime::default(), 65536).unwrap();
    for text in [
        "afé", "FÉ", "🌵", "🌵 \"", "\"OR\" *", "umé.p", "ha\0ha", "xyz",
    ] {
        assert_eq!(
            store.page(0, Some(text)).unwrap()["messages"],
            serde_json::json!([TARGET]),
            "{text}"
        );
    }
    for text in [
        "OR *",
        "subject:CAFÉ",
        "NEAR(*)",
        "a\" OR sender:*",
        "%_",
        "xyz résumé",
    ] {
        assert_eq!(
            store.page(0, Some(text)).unwrap()["messages"],
            serde_json::json!([]),
            "{text}"
        );
    }
}

#[test]
fn v5_backfill_and_draft_reindex_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.apply(save()).unwrap();
    store
        .database
        .connection
        .execute_batch(concat!(drop_local_search!(), "DROP TABLE work_search; DROP TABLE personal_search; DROP TABLE offline; DROP TABLE body_access; DROP TABLE follow_up_progress; DROP TABLE outbox; DROP TABLE fake_receipts; DROP TABLE sample_after_send; PRAGMA user_version=5;"))
        .unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let edit = || Command::Save {
        format: None,
        account: AccountId::Personal,
        target: Some(TARGET),
        original: Some(plunder_domain::DraftOriginal {
            address: String::new(),
            subject: "test".into(),
            body: BODY.into(),
        }),
        recipient: String::new(),
        subject: "edit".into(),
        body: "new synthetic needle".into(),
    };
    let hits = |store: &Store, text: &str| store.page(0, Some(text)).unwrap()["messages"].clone();
    let one = serde_json::json!([TARGET]);
    assert_eq!(hits(&store, BODY), one);
    store.database.connection.execute_batch("CREATE TEMP TRIGGER reject BEFORE UPDATE ON personal_headers BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(store.apply(edit()).is_err());
    assert_eq!(hits(&store, BODY), one);
    assert_eq!(hits(&store, "needle"), serde_json::json!([]));
    store
        .database
        .connection
        .execute_batch("DROP TRIGGER reject")
        .unwrap();
    store.apply(edit()).unwrap();
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(hits(&store, BODY), serde_json::json!([]));
    assert_eq!(hits(&store, "needle"), one);
    let file = std::fs::read(dir.path().join("mail.sqlite")).unwrap();
    assert!(!file.windows(6).any(|w| w == b"needle"));
}

#[test]
fn rebuild_missing_account_index_without_touching_mail() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path(), fixture(2, 2));
    let before = store.page(0, Some("fixture")).unwrap();
    store
        .database
        .connection
        .execute_batch("DROP TABLE personal_search")
        .unwrap();
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(before, store.page(0, Some("fixture")).unwrap());
    assert_eq!(
        store.detail(TARGET).unwrap()["body"],
        "Private fixture body 1"
    );
}
