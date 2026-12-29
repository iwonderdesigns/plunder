use super::paging::{fixture, seeded};
use super::*;
use plunder_domain::{EditChange, Folder, MailEdit};
use serde_json::json;

fn intent(change: EditChange) -> MailEdit {
    MailEdit {
        token: 1,
        base: 0,
        target: TARGET,
        content_revision: 0,
        change,
    }
}

#[test]
fn reconcile_against_newer_commits() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path(), fixture(2, 2));
    store.apply(Command::Star { target: TARGET }).unwrap();
    assert!(!store.edit(intent(EditChange::Starred(true))).unwrap());
    assert_eq!(store.revision, 1);
    assert!(store.edit(intent(EditChange::Unread(true))).unwrap());
    let label = |name: &str| {
        intent(EditChange::Label {
            from: String::new(),
            to: name.into(),
        })
    };
    assert!(store.edit(label("Studio")).unwrap());
    assert!(store.edit(label("Personal")).is_err());
    store.apply(Command::Trash { target: TARGET }).unwrap();
    let before = store.latest().clone();
    assert!(
        store
            .edit(intent(EditChange::Move {
                from: Folder::Inbox,
                to: Folder::Archive
            }))
            .is_err()
    );
    assert!(
        store
            .edit(MailEdit {
                content_revision: 1,
                ..intent(EditChange::Starred(false))
            })
            .is_err()
    );
    assert_eq!(store.latest(), &before);
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    let row = store.detail(TARGET).unwrap();
    assert_eq!(row["starred"], true);
    assert_eq!(row["unread"], true);
    assert_eq!(row["folder"], "trash");
    assert_eq!(row["label"], "Studio");
}

#[test]
fn failed_edit_leaves_no_revision_or_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path(), fixture(2, 2));
    let before = store.page(0, None).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER reject_edit BEFORE UPDATE ON personal.headers
         BEGIN SELECT RAISE(ABORT,'test'); END;",
        )
        .unwrap();
    assert!(
        store
            .edit(intent(EditChange::Move {
                from: Folder::Inbox,
                to: Folder::Archive
            }))
            .is_err()
    );
    assert_eq!(store.page(0, None).unwrap(), before);
    drop(store);
    assert_eq!(open(dir.path(), 7).unwrap().page(0, None).unwrap(), before);
}

#[test]
fn bulk_commit_and_undo_survive_restart_and_reject_stale_clients() {
    use plunder_domain::BulkAction::*;
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path(), fixture(2, 2));
    let keys = [
        MessageKey {
            account_id: AccountId::Work,
            id: 1,
        },
        TARGET,
    ];
    assert_eq!(store.bulk(0, &keys, Trash), Ok(2));
    assert_eq!(store.latest()["reloadHeaders"], true);
    assert!(store.bulk(0, &keys, Archive).is_err());
    assert_eq!(store.bulk(1, &keys, Trash), Ok(0));
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    for key in keys {
        assert_eq!(store.detail(key).unwrap()["folder"], "trash");
    }
    assert!(store.apply(Command::Undo { revision: Some(0) }).is_err());
    store.apply(Command::Undo { revision: Some(1) }).unwrap();
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.revision, 2);
    for key in keys {
        assert_eq!(store.detail(key).unwrap()["folder"], "inbox");
    }
}

#[test]
fn second_account_failure_rolls_back_the_whole_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path(), fixture(2, 2));
    let keys = [
        MessageKey {
            account_id: AccountId::Work,
            id: 1,
        },
        TARGET,
    ];
    let before = store.page(0, None).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER reject_batch BEFORE UPDATE ON personal.headers
        BEGIN SELECT RAISE(ABORT,'test'); END;",
        )
        .unwrap();
    assert!(
        store
            .bulk(0, &keys, plunder_domain::BulkAction::Archive)
            .is_err()
    );
    assert_eq!(store.page(0, None).unwrap(), before);
    drop(store);
    assert_eq!(open(dir.path(), 7).unwrap().page(0, None).unwrap(), before);
}

#[test]
fn rich_draft_and_reply_all_preserve_recipients_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seeded(dir.path(), fixture(2, 2));
    let save = |v| serde_json::from_value(v).unwrap();
    let key = store.compose(AccountId::Work,save(json!({"to":"a@example.invalid","subject":"Notes","body":"Hello","signature":"Alex","envelope":{"cc":["b@example.invalid"],"files":[{"name":"note.txt","bytes":[42]}]}}))).unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let row = store.detail(key).unwrap();
    assert_eq!(row["envelope"]["files"][0]["bytes"][0], 42);
    assert_eq!(row["envelope"]["format"], "rich");
    let reply=store.compose(AccountId::Work,save(json!({"replyAll":key,"body":"Thanks","envelope":{"format":"markdown","cc":["a@example.invalid"]}}))).unwrap();
    let row = store.detail(reply).unwrap();
    assert_eq!(row["subject"], "Re: Notes");
    assert_eq!(row["envelope"]["cc"], json!(["b@example.invalid"]));
    assert!(row["body"].as_str().unwrap().contains("> Alex"));
    let fwd = store
        .compose(
            AccountId::Work,
            save(json!({"forward":reply,"envelope":{"format":"plain"}})),
        )
        .unwrap();
    assert_eq!(store.detail(fwd).unwrap()["subject"], "Fwd: Re: Notes");
}
