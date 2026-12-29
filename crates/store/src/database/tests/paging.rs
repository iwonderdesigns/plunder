use super::*;
use plunder_mail::Message;
use std::time::{Duration, Instant};

pub(super) fn fixture(work: u32, personal: u32) -> Vec<Message> {
    let mut rows = Vec::new();
    for id in 1..=work {
        for account_id in [AccountId::Work, AccountId::Personal] {
            if account_id == AccountId::Personal && id > personal {
                continue;
            }
            rows.push(Message {
                key: MessageKey { account_id, id },
                provider_id: Some(format!("shared-{id}")),
                account: account_id.name().into(),
                sender: "Sample sender".into(),
                address: "sender@example.invalid".into(),
                subject: format!("Synthetic note {id}"),
                body: format!("Private fixture body {id}"),
                preview: "Sample excerpt".into(),
                unread: id % 3 == 0,
                ..Message::default()
            });
        }
    }
    rows
}

pub(super) fn seeded(dir: &Path, rows: Vec<Message>) -> Store {
    let db = Database::with_key(dir, |_| Ok(Zeroizing::new(vec![7; 32]))).unwrap();
    Store::load(db, rows, SampleTime::default(), 65536).unwrap()
}

pub(super) fn report(name: &str, mut samples: Vec<Duration>) {
    samples.sort();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    eprintln!(
        "{name} n={} median={:?} p95={:?}",
        samples.len(),
        percentile(50),
        percentile(95)
    );
}

#[test]
#[ignore = "release benchmark with 100,000 Work messages and 32 Personal messages"]
fn encrypted_paging_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(100_000, 32);
    let start = Instant::now();
    let store = seeded(dir.path(), input);
    eprintln!("seed {:?}", start.elapsed());
    drop(store);
    let mut startup = Vec::new();
    let mut first = Vec::new();
    let mut deep = Vec::new();
    let mut warm = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        let store = open(dir.path(), 7).unwrap();
        startup.push(start.elapsed());
        let start = Instant::now();
        let page = store.page(0, None).unwrap();
        first.push(start.elapsed());
        assert_eq!(page["messages"][1]["accountId"], "personal");
        let start = Instant::now();
        let last = store.page(100_024, None).unwrap();
        deep.push(start.elapsed());
        assert_eq!(last["messages"][7]["id"], 100_000);
        assert!(last["next"].is_null());
        let start = Instant::now();
        let again = store.page(100_024, None).unwrap();
        warm.push(start.elapsed());
        assert_eq!(again, last);
    }
    report("reopen", startup);
    report("first page", first);
    report("deep page", deep);
    report("repeated deep page", warm);
}

#[test]
fn pages_preserve_scoped_keys_and_order_across_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path(), fixture(17, 9));
    let verify = |store: &Store| {
        let mut offset = 0;
        let mut headers = Vec::new();
        loop {
            let page = store.page(offset, None).unwrap();
            assert_eq!(page["revision"], store.latest()["revision"]);
            assert!(page.get("index").is_none() && page.get("header").is_none());
            assert_eq!(page["unread"], store.unified_unread());
            headers.extend(page["messages"].as_array().unwrap().iter().cloned());
            let Some(next) = page["next"].as_u64() else {
                break;
            };
            assert_eq!(next as usize, offset + crate::PAGE_SIZE);
            offset = next as usize;
        }
        assert_eq!(
            headers,
            store
                .mailbox
                .messages()
                .iter()
                .map(crate::header)
                .collect::<Vec<_>>()
        );
    };
    verify(&store);
    let selected = MessageKey { id: 4, ..TARGET };
    store.apply(Command::Star { target: selected }).unwrap();
    store
        .receive(Message {
            provider_id: Some("new".into()),
            ..Message::default()
        })
        .unwrap();
    // Personal 4 crossed the page boundary. Work 4 remains unstarred.
    assert_eq!(
        store.page(0, None).unwrap()["messages"][7]["starred"],
        false
    );
    let moved = store.page(8, None).unwrap();
    assert_eq!(moved["messages"][0]["starred"], true);
    assert_eq!(moved["messages"][0]["accountId"], "personal");
    assert_eq!(moved["messages"][0]["id"], 4);
    verify(&store);
    store.apply(save()).unwrap();
    verify(&store);
    drop(store);
    verify(&open(dir.path(), 7).unwrap());
}

#[test]
fn upgrade_and_header_changes_commit_with_their_messages() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path(), fixture(8, 3));
    let expected = store.page(0, None).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "DROP TABLE work.search; DROP TABLE personal.search;
             DROP TABLE work.headers; DROP TABLE personal.headers; PRAGMA user_version=4;",
        )
        .unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert_eq!(store.page(0, None).unwrap(), expected);
    store
        .database
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER reject_header BEFORE UPDATE ON personal.headers
         BEGIN SELECT RAISE(ABORT,'write failed'); END;",
        )
        .unwrap();
    assert!(store.apply(Command::Star { target: TARGET }).is_err());
    assert_eq!(store.page(0, None).unwrap(), expected);
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.detail(TARGET).unwrap()["starred"], false);
    assert_eq!(store.page(0, None).unwrap(), expected);
    store
        .database
        .connection
        .execute_batch("DELETE FROM personal.headers WHERE id=1")
        .unwrap();
    assert!(store.page(0, None).is_err());
    drop(store);
    assert!(open(dir.path(), 7).is_err());
}
