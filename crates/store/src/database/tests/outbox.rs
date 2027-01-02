use super::*;
use plunder_domain::{DraftOriginal, Folder, Outbox, Simulation};
use plunder_mail::Message;

fn seed(dir: &Path) -> Store {
    paging::seeded(
        dir,
        vec![Message {
            key: TARGET,
            folder: Folder::Drafts,
            address: "fixture@example.invalid".into(),
            body: BODY.into(),
            ..Default::default()
        }],
    )
}

fn queue(simulation: Simulation) -> Outbox {
    Outbox::Queue {
        scheduled: None,
        allow_missing: false,
        target: TARGET,
        revision: 0,
        simulation,
    }
}

fn start(store: &mut Store, simulation: Simulation) -> String {
    let result = store.outbox(queue(simulation), 0).unwrap();
    assert_eq!(result["dueMs"], 10000);
    assert!(!result.to_string().contains(BODY));
    result["operation"].as_str().unwrap().into()
}

#[test]
fn restart_before_dispatch_locks_revision_until_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seed(dir.path());
    let id = start(&mut store, Simulation::Accept);
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    store.dispatch_due(9999).unwrap();
    assert!(store.outbox(queue(Simulation::Accept), 0).is_err());
    let edit = || Command::Save {
        format: None,
        target: Some(TARGET),
        account: TARGET.account_id,
        original: Some(DraftOriginal {
            address: "fixture@example.invalid".into(),
            subject: String::new(),
            body: BODY.into(),
        }),
        recipient: "new@example.invalid".into(),
        subject: String::new(),
        body: "new".into(),
    };
    store.checkpoint(17, Some(save())).unwrap();
    assert!(store.apply_for(edit(), Some(17)).is_err());
    assert!(store.database.read(17).unwrap().is_some());
    assert!(store.apply(Command::Trash { target: TARGET }).is_err());
    assert_eq!(
        store.outbox(Outbox::Cancel(id.clone()), 9999).unwrap()["attempts"],
        0
    );
    store.dispatch_due(12000).unwrap();
    assert!(store.outbox(Outbox::Now(id), 12000).is_err());
    store.apply_for(edit(), Some(17)).unwrap();
    assert!(store.outbox(queue(Simulation::Accept), 0).is_err());
    assert_eq!(store.detail(TARGET).unwrap()["body"], "new");
}

#[test]
fn lost_reply_and_failed_acceptance_reconcile_exactly_once() {
    for simulation in [Simulation::LostReply, Simulation::Accept] {
        let dir = tempfile::tempdir().unwrap();
        let mut store = seed(dir.path());
        let id = start(&mut store, simulation);
        store.database.connection.execute_batch(
            "CREATE TEMP TRIGGER fail BEFORE UPDATE ON personal_headers BEGIN SELECT RAISE(ABORT,'test'); END;"
        ).unwrap();
        assert_eq!(
            store.dispatch_due(10000).is_err(),
            matches!(simulation, Simulation::Accept)
        );
        assert_eq!(store.revision, 0);
        assert_eq!(
            store.outbox(Outbox::List, 0).unwrap()[0]["state"],
            "uncertain"
        );
        drop(store);
        let mut store = open(dir.path(), 7).unwrap();
        store.dispatch_due(99999).unwrap();
        assert!(store.outbox(Outbox::Now(id.clone()), 0).is_err());
        assert!(store.outbox(Outbox::Cancel(id.clone()), 0).is_err());
        for _ in 0..2 {
            let status = store.outbox(Outbox::Check(id.clone()), 0).unwrap();
            assert_eq!(status["attempts"], 1);
            assert_eq!(status["state"], "accepted");
        }
        drop(store);
        let mut store = open(dir.path(), 7).unwrap();
        assert_eq!(store.revision, 1);
        assert_eq!(store.detail(TARGET).unwrap()["folder"], "sent");
        assert_eq!(
            store
                .database
                .connection
                .query_row("SELECT count(*) FROM sample_after_send", [], |r| r
                    .get::<_, u32>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            store.outbox(Outbox::List, 0).unwrap(),
            serde_json::json!([])
        );
    }
}

#[test]
fn interrupted_dispatch_without_receipt_never_retries() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seed(dir.path());
    let id = start(&mut store, Simulation::Accept);
    store
        .database
        .connection
        .execute("UPDATE outbox SET state='dispatching',attempts=1", [])
        .unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    store.dispatch_due(99999).unwrap();
    let status = store.outbox(Outbox::Check(id.clone()), 0).unwrap();
    assert_eq!(status["state"], "uncertain");
    assert_eq!(status["attempts"], 1);
    assert!(store.outbox(Outbox::Now(id), 0).is_err());
    assert!(store.outbox(queue(Simulation::Accept), 0).is_err());
}

#[test]
fn restored_queue_requires_review() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seed(dir.path());
    let id = start(&mut store, Simulation::Accept);
    drop(store);
    let file = dir.path().join("backup");
    let target = dir.path().join("restored");
    backup::snapshot(dir.path(), &file, &[7; 32], SampleTime::default(), 65536).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    for text in [id.as_str(), BODY, "fixture@example.invalid"] {
        assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()));
    }
    backup::restore(
        &file,
        &target,
        &[7; 32],
        SampleTime::default(),
        65536,
        |_| Ok(()),
    )
    .unwrap();
    let mut store = open(&target, 7).unwrap();
    store.dispatch_due(99999).unwrap();
    let status = store.outbox(Outbox::Check(id.clone()), 0).unwrap();
    assert_eq!(status["state"], "held");
    assert_eq!(status["attempts"], 0);
    assert!(store.outbox(Outbox::Now(id), 0).is_err());
}

#[test]
fn interrupted_v6_upgrade_rolls_back_and_missing_queue_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let store = seed(dir.path());
    store
        .database
        .connection
        .execute_batch(
            concat!(drop_local_search!(), "DROP TABLE offline; DROP TABLE body_access; DROP TABLE follow_up_progress; DROP TABLE outbox; DROP TABLE fake_receipts; DROP TABLE sample_after_send;
         PRAGMA user_version=6; CREATE TABLE sample_after_send(conflict);"),
        )
        .unwrap();
    drop(store);
    assert!(open(dir.path(), 7).is_err());
    let db = Database::with_key(dir.path(), |_| Ok(Zeroizing::new(vec![7; 32]))).unwrap();
    assert_eq!(
        db.connection
            .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        6
    );
    db.connection
        .execute_batch("DROP TABLE sample_after_send")
        .unwrap();
    drop(db);
    let mut store = open(dir.path(), 7).unwrap();
    assert_eq!(store.detail(TARGET).unwrap()["body"], BODY);
    start(&mut store, Simulation::Accept);
    store
        .database
        .connection
        .execute_batch("DROP TABLE outbox")
        .unwrap();
    drop(store);
    assert!(open(dir.path(), 7).is_err());
}

#[test]
fn guard_hold_and_invalid_cc_never_reach_the_transport() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seed(dir.path());
    let id = start(&mut store, Simulation::GuardHold);
    store.dispatch_due(10000).unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let status = store.outbox(Outbox::Check(id.clone()), 11000).unwrap();
    assert_eq!(status["guardHeld"], true);
    assert_eq!(status["attempts"], 0);
    assert!(store.outbox(Outbox::Now(id.clone()), 12000).is_err());
    store.outbox(Outbox::Cancel(id), 13000).unwrap();
    let request = serde_json::from_str(
        r#"{"to":"a@example.invalid","envelope":{"cc":["bad\ncc@example.invalid"]}}"#,
    )
    .unwrap();
    let target = store.compose(AccountId::Personal, request).unwrap();
    assert!(
        store
            .outbox(
                Outbox::Queue {
                    scheduled: None,
                    allow_missing: false,
                    target,
                    revision: 1,
                    simulation: Simulation::Accept
                },
                14000
            )
            .is_err()
    );
    for table in ["fake_receipts", "sample_after_send"] {
        let count: i64 = store
            .database
            .connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[test]
fn distinct_profiles_restore_pending_drafts_and_sender_choices_independently() {
    use plunder_domain::{AccountChange, Composition};
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut a = seed(first.path());
    let mut b = seed(second.path());
    a.apply(Command::Account {
        account: AccountId::Personal,
        change: AccountChange::DefaultSender,
    })
    .unwrap();
    let pending = start(&mut a, Simulation::Accept);
    a.checkpoint(44, Some(save())).unwrap();
    assert_eq!(
        b.compose_as(None, Composition::default())
            .unwrap()
            .account_id,
        AccountId::Work
    );
    assert_eq!(
        b.compose_as(
            None,
            Composition {
                reply_all: Some(TARGET),
                ..Default::default()
            }
        )
        .unwrap()
        .account_id,
        AccountId::Personal
    );
    assert!(b.outbox(Outbox::Now(pending.clone()), 1).is_err());
    assert!(!b.recover(44).unwrap());
    drop(a);
    let mut a = open(first.path(), 7).unwrap();
    assert_eq!(
        a.compose_as(None, Composition::default())
            .unwrap()
            .account_id,
        AccountId::Personal
    );
    assert_eq!(
        a.compose_as(
            Some(AccountId::Work),
            Composition {
                reply_all: Some(TARGET),
                ..Default::default()
            }
        )
        .unwrap()
        .account_id,
        AccountId::Work
    );
    assert_eq!(
        a.outbox(Outbox::Cancel(pending), 1).unwrap()["accountId"],
        "personal"
    );
    assert!(
        a.mailbox
            .messages()
            .iter()
            .any(|m| m.subject == "test" && m.key.account_id == AccountId::Personal)
    );
    assert!(
        b.outbox(Outbox::List, 1)
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn external_draft_roundtrip_rejects_late_edits_and_trashed_or_sent_targets() {
    let dir = tempfile::tempdir().unwrap();
    let store = seed(dir.path());
    let old = store.detail(TARGET).unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    store
        .import_draft(old.clone(), "Edited offline".into())
        .unwrap();
    assert!(store.import_draft(old, "Late".into()).is_err());
    let next = store.detail(TARGET).unwrap();
    assert_eq!(next["body"], "Edited offline");
    store.apply(Command::Trash { target: TARGET }).unwrap();
    assert!(store.import_draft(next, "Late".into()).is_err());
    store.apply(Command::Restore { target: TARGET }).unwrap();
    let final_version = store.detail(TARGET).unwrap();
    let id = store
        .outbox(
            Outbox::Queue {
                scheduled: None,
                allow_missing: false,
                target: TARGET,
                revision: 1,
                simulation: Simulation::Accept,
            },
            0,
        )
        .unwrap()["operation"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        store
            .import_draft(final_version.clone(), "Late".into())
            .is_err()
    );
    store.outbox(Outbox::Now(id), 1).unwrap();
    assert!(store.import_draft(final_version, "Late".into()).is_err());
    assert_eq!(store.detail(TARGET).unwrap()["folder"], "sent");
    assert_eq!(store.detail(TARGET).unwrap()["body"], "Edited offline");
}

#[test]
fn scheduled_send_and_identity_rules_are_frozen_at_queue_time() {
    use plunder_domain::{AccountChange, Composition, Sending};
    let dir = tempfile::tempdir().unwrap();
    let mut store = seed(dir.path());
    let settings = Sending {
        undo_seconds: 30,
        signature: "Alex".into(),
        signature_domain: "example.invalid".into(),
        template: "Hello {{recipient}}, {{body}}".into(),
        ..Default::default()
    };
    store
        .apply(Command::Account {
            account: AccountId::Personal,
            change: AccountChange::Sending(Box::new(settings)),
        })
        .unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert_eq!(store.mailbox.sending(AccountId::Work).undo_seconds, 10);
    let key = store
        .compose(
            AccountId::Personal,
            Composition {
                use_template: true,
                to: "b@example.invalid".into(),
                body: "attached".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        store.detail(key).unwrap()["body"],
        "Hello b@example.invalid, attached\n\n-- \nAlex"
    );
    let submit = |scheduled, allow_missing| Outbox::Queue {
        target: key,
        revision: 1,
        simulation: Simulation::Accept,
        scheduled,
        allow_missing,
    };
    assert!(store.outbox(submit(None, false), 1).is_err());
    let first = store.outbox(submit(None, true), 1).unwrap();
    assert_eq!(first["dueMs"], 30001);
    store
        .outbox(
            Outbox::Cancel(first["operation"].as_str().unwrap().into()),
            100,
        )
        .unwrap();
    store.dispatch_due(31000).unwrap();
    assert_eq!(store.detail(key).unwrap()["folder"], "drafts");
    let scheduled = store.outbox(submit(Some(90000), true), 32000).unwrap();
    store.dispatch_due(89999).unwrap();
    assert_eq!(store.detail(key).unwrap()["folder"], "drafts");
    let id = scheduled["operation"].as_str().unwrap().to_string();
    assert_eq!(
        store.outbox(Outbox::Now(id), 89999).unwrap()["state"],
        "accepted"
    );
    store.dispatch_due(90001).unwrap();
    let count: i64 = store
        .database
        .connection
        .query_row("SELECT COUNT(*) FROM sample_after_send", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}
