use super::*;
use serde_json::json;

const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;

#[test]
fn upgrade_and_reopen_keep_destinations_private_scoped_and_single_use() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let store = open(dir.path(), 7).unwrap();
    store
        .database
        .connection
        .execute_batch("DROP TABLE notifications; PRAGMA user_version=12;")
        .unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let sample = json!({"sample":{"accountId":"work", "id":16}});
    let target = json!({"messages":[{"account":"lab","generation":"v1","id":BODY}]});
    let first = store
        .save_notification(&sample, Some("bus/owner/1"), 10)
        .unwrap();
    let second = store.save_notification(&target, None, 11).unwrap();
    let due = store
        .save_notification(&json!({"followUps":true}), None, 12)
        .unwrap();
    drop(store);

    let bytes = std::fs::read(dir.path().join("mail.sqlite")).unwrap();
    for needle in [BODY, &first, &second] {
        assert!(!bytes.windows(needle.len()).any(|s| s == needle.as_bytes()));
    }
    assert_eq!(
        open(other.path(), 7)
            .unwrap()
            .take_notification(&second, 20)
            .unwrap(),
        None
    );
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(
        store.linux_notifications(20).unwrap(),
        vec![("bus/owner/1".into(), first.clone())]
    );
    assert_eq!(store.take_notification(&first, 20).unwrap(), Some(sample));
    assert_eq!(
        store.take_notification(&second, WEEK + 10).unwrap(),
        Some(target)
    );
    assert_eq!(store.take_notification(&due, WEEK + 12).unwrap(), None);
    store.expire_notifications(WEEK + 12).unwrap();
    assert_eq!(store.latest()["revision"], 0);
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    for token in [first, second, due] {
        assert_eq!(store.take_notification(&token, 30).unwrap(), None);
    }
}

#[test]
fn replaced_ids_and_removed_connections_never_retarget_mail() {
    let mut store = Store::disposable(vec![], SampleTime::default(), 65536).unwrap();
    let a = json!({"account":"a","generation":"old","id":"same"});
    let b = json!({"account":"b","generation":"new","id":"same"});
    let old = store
        .save_notification(&json!({"messages":[a]}), Some("bus/owner/4"), 10)
        .unwrap();
    let both = store
        .save_notification(&json!({"messages":[a,b]}), Some("bus/owner/4"), 11)
        .unwrap();
    let single = store
        .save_notification(&json!({"messages":[a]}), None, 11)
        .unwrap();
    let reminder = store
        .save_notification(&json!({"followUps":true}), None, 11)
        .unwrap();
    store
        .reconcile_notifications(&[("a".into(), "new".into()), ("b".into(), "new".into())])
        .unwrap();
    assert_eq!(store.take_notification(&old, 20).unwrap(), None);
    assert_eq!(store.take_notification(&single, 20).unwrap(), None);
    assert_eq!(
        store.take_notification(&both, 20).unwrap(),
        Some(json!({"messages":[b],"batch":true}))
    );
    assert_eq!(
        store.take_notification(&reminder, 20).unwrap(),
        Some(json!({"followUps":true}))
    );
}

#[test]
fn missing_dismissals_cannot_grow_the_registry_indefinitely() {
    let mut store = Store::disposable(vec![], SampleTime::default(), 65536).unwrap();
    let target = json!({"followUps":true});
    let first = store.save_notification(&target, None, 0).unwrap();
    let second = store.save_notification(&target, None, 0).unwrap();
    for _ in 2..1025 {
        store.save_notification(&target, None, 0).unwrap();
    }
    assert_eq!(store.take_notification(&first, 1).unwrap(), None);
    assert_eq!(store.take_notification(&second, 1).unwrap(), Some(target));
}
