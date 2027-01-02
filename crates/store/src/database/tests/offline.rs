use super::*;
use AccountId::Work;
use paging::{fixture, seeded};
use plunder_domain::{Folder, Offline, Pin, Retention};

#[test]
fn overlapping_pins_expiry_and_refetch_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut rows = fixture(3, 1);
    rows[0].label = "Studio".into();
    rows[0].body = BODY.into();
    rows[2].folder = Folder::Drafts;
    let key = rows[0].key;
    let mut store = seeded(dir.path(), rows.clone());
    for pin in [
        Pin::Account,
        Pin::Message(1),
        Pin::Folder(Folder::Inbox),
        Pin::Label("Studio".into()),
        Pin::Label("Travel".into()),
    ] {
        store
            .offline(Work, Offline::Pin(pin, true), &rows, 0)
            .unwrap();
    }
    store
        .apply(Command::Label {
            target: key,
            label: "Travel".into(),
        })
        .unwrap();
    let status = store
        .offline(Work, Offline::Retain(Retention::Bytes(0)), &rows, 1)
        .unwrap();
    assert_eq!(status["overBudget"], true);
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    for pin in [
        Pin::Account,
        Pin::Message(1),
        Pin::Folder(Folder::Inbox),
        Pin::Label("Studio".into()),
    ] {
        store
            .offline(Work, Offline::Pin(pin, false), &rows, 2)
            .unwrap();
        assert_eq!(store.detail(key).unwrap()["body"], BODY);
    }
    store
        .offline(
            Work,
            Offline::Pin(Pin::Label("Travel".into()), false),
            &rows,
            3,
        )
        .unwrap();
    assert_eq!(store.detail(key).unwrap()["body"], "");
    assert_eq!(store.detail(rows[2].key).unwrap()["body"], rows[2].body);
    assert_eq!(store.detail(TARGET).unwrap()["body"], rows[1].body);
    assert!(
        store.page(0, Some(BODY)).unwrap()["messages"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        !store.page(0, Some("Synthetic note")).unwrap()["messages"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert!(store.read_body(key, &[], 4).is_err());
    assert_eq!(store.read_body(key, &rows, 5).unwrap()["body"], BODY);
    assert_eq!(store.detail(key).unwrap()["body"], "");
    store
        .offline(Work, Offline::Retain(Retention::Days(1)), &rows, 6)
        .unwrap();
    store.read_body(key, &rows, 7).unwrap();
    assert_eq!(store.page(0, Some(BODY)).unwrap()["messages"][0]["id"], 1);
    store
        .offline(Work, Offline::Status, &rows, 86_400_007)
        .unwrap();
    assert_eq!(store.detail(key).unwrap()["body"], "");
}

#[test]
fn lru_protects_nonreplaceable_mail_and_rolls_back_failed_eviction() {
    let dir = tempfile::tempdir().unwrap();
    let mut rows = fixture(3, 0);
    let mut store = seeded(dir.path(), rows.clone());
    rows[2].body = "different provider version".into();
    store.read_body(rows[1].key, &rows, 1).unwrap();
    store.read_body(rows[0].key, &rows, 2).unwrap();
    let limit = || Offline::Retain(Retention::Bytes(rows[0].body.len() as u64));
    store.database.connection.execute_batch("CREATE TEMP TRIGGER fail BEFORE UPDATE ON work_headers BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(store.offline(Work, limit(), &rows, 3).is_err());
    assert!(!store.has_retention(Work).unwrap());
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    store.offline(Work, limit(), &rows, 4).unwrap();
    assert_eq!(store.detail(rows[0].key).unwrap()["body"], rows[0].body);
    assert_eq!(store.detail(rows[1].key).unwrap()["body"], "");
    assert_ne!(store.detail(rows[2].key).unwrap()["body"], "");
}
