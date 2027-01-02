use super::*;
use plunder_mail::{Attachment, Message};

const WORK: Attachment = Attachment {
    message: MessageKey {
        account_id: AccountId::Work,
        id: 1,
    },
    revision: 0,
    part: 1,
    size: 24,
};
const PERSONAL: Attachment = Attachment {
    message: TARGET,
    ..WORK
};
const DATA: &[u8] = b"private attachment bytes";

fn seeded(dir: &Path) -> Store {
    let db = Database::with_key(dir, |_| Ok(Zeroizing::new(vec![7; 32]))).unwrap();
    let rows = [WORK, PERSONAL].map(|part| Message {
        key: part.message,
        attachment: "../../mail.sqlite".into(),
        ..Message::default()
    });
    Store::load(db, rows.into(), SampleTime::default(), 65536).unwrap()
}

#[test]
fn scoped_cache_survives_restart_and_eviction_preserves_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path());
    assert_eq!(store.cached_attachment(WORK).unwrap(), None);
    store.cache_attachment(WORK, DATA).unwrap();
    assert_eq!(store.cached_attachment(PERSONAL).unwrap(), None);
    store.cache_attachment(PERSONAL, &[9; 24]).unwrap();
    store
        .apply(Command::Archive {
            target: WORK.message,
        })
        .unwrap();
    store.checkpoint(5, Some(save())).unwrap();
    store.evict_attachment(WORK).unwrap();
    store.evict_attachment(WORK).unwrap();
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.cached_attachment(WORK).unwrap(), None);
    assert_eq!(store.cached_attachment(PERSONAL).unwrap().unwrap(), [9; 24]);
    let draft = store
        .mailbox
        .messages()
        .iter()
        .find(|m| m.body == BODY)
        .unwrap();
    assert!(
        store
            .evict_attachment(Attachment {
                message: draft.key,
                ..PERSONAL
            })
            .is_err()
    );
    assert_eq!(
        store.detail(WORK.message).unwrap()["attachment"],
        "../../mail.sqlite"
    );
}

#[test]
fn failed_replacement_rolls_back_and_stale_parts_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path());
    assert_eq!(DATA.len(), WORK.size);
    assert!(store.cache_attachment(WORK, b"short").is_err());
    assert!(
        store
            .cache_attachment(
                Attachment {
                    revision: 1,
                    ..WORK
                },
                DATA
            )
            .is_err()
    );
    store.cache_attachment(WORK, DATA).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER fail AFTER UPDATE ON work_attachment_cache
         BEGIN SELECT RAISE(ABORT,'write failed'); END;",
        )
        .unwrap();
    assert!(store.cache_attachment(WORK, &[0; 24]).is_err());
    drop(store);
    let bytes = std::fs::read(dir.path().join("mail.sqlite")).unwrap();
    assert!(!bytes.windows(DATA.len()).any(|w| w == DATA));
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.cached_attachment(WORK).unwrap().unwrap(), DATA);
}

#[test]
fn v3_upgrade_creates_both_caches_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path());
    store
        .database
        .connection
        .execute_batch(concat!(drop_local_search!(), "DROP TABLE work_search; DROP TABLE personal_search;
             DROP TABLE work_headers; DROP TABLE personal_headers; DROP TABLE work_attachment_cache; DROP TABLE offline; DROP TABLE body_access; DROP TABLE follow_up_progress; DROP TABLE outbox; DROP TABLE fake_receipts; DROP TABLE sample_after_send; PRAGMA user_version=3;"))
        .unwrap();
    drop(store);
    assert!(open(dir.path(), 7).is_err());
    let db = Database::with_key(dir.path(), |_| Ok(Zeroizing::new(vec![7; 32]))).unwrap();
    assert_eq!(
        db.connection
            .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        3
    );
    db.connection
        .execute_batch("DROP TABLE personal_attachment_cache")
        .unwrap();
    drop(db);
    let store = open(dir.path(), 7).unwrap();
    for part in [WORK, PERSONAL] {
        assert_eq!(store.cached_attachment(part).unwrap(), None);
    }
}
