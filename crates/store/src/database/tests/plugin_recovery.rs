use super::*;
use plunder_domain::{Folder, Outbox, Simulation};
use plunder_mail::Message;
use serde_json::json;

fn arrival(store: &mut Store, provider: &str) {
    assert!(
        store
            .receive(Message {
                provider_id: Some(provider.into()),
                subject: BODY.into(),
                ..Default::default()
            })
            .unwrap()
    );
}

#[test]
fn abrupt_exit_before_and_after_ack() {
    const CHILD: &str = "PLUNDER_TEST_ACK_CHILD";
    if let Some(dir) = std::env::var_os(CHILD) {
        let mut store = open(Path::new(&dir), 7).unwrap();
        let job = store.follow_up_job().unwrap().unwrap();
        let items = json!([{"account":"work","done":false,"title":BODY}]);
        if std::env::var_os("PLUNDER_TEST_COMMIT_ACK").is_some() {
            store.finish_follow_up(job.id, &items).unwrap();
        } else {
            let tx = store.database.connection.transaction().unwrap();
            crate::follow_ups::stage_finish(&tx, job.id, &items).unwrap();
            tx.cache_flush().unwrap();
            // Exit while the transaction is live, before Drop can roll back.
            std::process::exit(42);
        }
        // Skip every destructor, including SQLite close/rollback.
        std::process::exit(42);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    arrival(&mut store, "one");
    let first = store.follow_up_job().unwrap().unwrap().id;
    arrival(&mut store, "two");
    drop(store);
    for committed in [false, true] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "database::tests::plugin_recovery::abrupt_exit_before_and_after_ack",
            ])
            .env(CHILD, dir.path())
            .env_remove("PLUNDER_TEST_COMMIT_ACK");
        if committed {
            child.env("PLUNDER_TEST_COMMIT_ACK", "1");
        }
        assert_eq!(child.status().unwrap().code(), Some(42));
        if !committed {
            assert!(dir.path().join("mail.sqlite-journal").is_file());
        }
        for file in dir.path().read_dir().unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            assert!(!bytes.windows(BODY.len()).any(|w| w == BODY.as_bytes()));
        }
        let mut store = open(dir.path(), 7).unwrap();
        let job = store.follow_up_job().unwrap().unwrap();
        assert_eq!(job.id, first + i64::from(committed));
        let before = store.follow_up_status().unwrap();
        assert_eq!(before["delivered"], u32::from(committed));
        assert_eq!(before["active"], u32::from(committed));
        // Out-of-order results and late duplicates cannot overwrite state.
        store
            .finish_follow_up(first + i64::from(!committed), &json!([]))
            .unwrap();
        assert_eq!(store.follow_up_status().unwrap(), before);
        if committed {
            // Simulate recovery of an already acknowledged journal prefix.
            store
                .database
                .connection
                .execute(
                    "INSERT INTO follow_up_events(id,received,header) VALUES(?1,1,?2)",
                    (first, b"{}".as_slice()),
                )
                .unwrap();
        }
    }
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.follow_up_status().unwrap()["pending"], 1);
    assert_eq!(store.follow_up_job().unwrap().unwrap().id, first + 1);
}

#[test]
fn retry_budget_survives_restart_and_revocation_fences_stale_failures() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    arrival(&mut store, "bad");
    let id = store.follow_up_job().unwrap().unwrap().id;
    drop(store);
    for attempt in 1..=3 {
        let store = open(dir.path(), 7).unwrap();
        assert_eq!(store.follow_up_job().unwrap().unwrap().id, id);
        assert_eq!(store.fail_follow_up(id).unwrap(), attempt == 3);
    }
    let mut store = open(dir.path(), 7).unwrap();
    assert!(store.follow_ups_paused().unwrap());
    assert!(store.follow_up_job().unwrap().is_none());
    arrival(&mut store, "later");
    assert_eq!(store.follow_up_status().unwrap()["pending"], 2);
    store.enable_follow_ups(true).unwrap();
    assert_eq!(store.follow_up_job().unwrap().unwrap().id, id);
    store.enable_follow_ups(false).unwrap();
    store.enable_follow_ups(true).unwrap();
    arrival(&mut store, "new");
    for _ in 0..3 {
        assert!(!store.fail_follow_up(id).unwrap());
    }
    assert!(store.follow_up_job().unwrap().unwrap().id > id);
}

#[test]
fn failed_ack_rolls_back_effect_and_preserves_queue_on_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    arrival(&mut store, "legacy");
    let id = store.follow_up_job().unwrap().unwrap().id;
    store
        .database
        .connection
        .execute_batch(concat!(drop_local_search!(), "DROP TABLE offline; DROP TABLE body_access; DROP TABLE follow_up_progress; PRAGMA user_version=7;"))
        .unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER reject_ack BEFORE UPDATE ON follow_up_progress
         BEGIN SELECT RAISE(ABORT,'test'); END;",
        )
        .unwrap();
    assert!(store.finish_follow_up(id, &json!([{"done":true}])).is_err());
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.follow_up_status().unwrap()["delivered"], 0);
    assert_eq!(store.follow_up_job().unwrap().unwrap().id, id);
    store
        .database
        .connection
        .execute_batch("DROP TABLE follow_up_progress")
        .unwrap();
    drop(store);
    assert!(open(dir.path(), 7).is_err());
}

#[test]
fn only_granted_work_acceptance_queues_one_frozen_header() {
    let dir = tempfile::tempdir().unwrap();
    let draft = |account_id| Message {
        key: MessageKey { account_id, id: 1 },
        address: "fixture@example.invalid".into(),
        folder: Folder::Drafts,
        body: BODY.into(),
        preview: BODY.into(),
        ..Default::default()
    };
    let mut store = paging::seeded(
        dir.path(),
        vec![draft(AccountId::Work), draft(AccountId::Personal)],
    );
    store.enable_follow_ups(true).unwrap();
    assert!(
        store
            .configure_follow_ups(1, "automatic", json!(true))
            .unwrap()
    );
    for account_id in [AccountId::Personal, AccountId::Work] {
        let result = store
            .outbox(
                Outbox::Queue {
                    scheduled: None,
                    allow_missing: false,
                    target: MessageKey { account_id, id: 1 },
                    revision: 0,
                    simulation: Simulation::LostReply,
                },
                0,
            )
            .unwrap();
        let id = result["operation"].as_str().unwrap();
        store.dispatch_due(10000).unwrap();
        assert!(store.follow_up_job().unwrap().is_none());
        for _ in 0..2 {
            store.outbox(Outbox::Check(id.into()), 0).unwrap();
        }
        if account_id == AccountId::Personal {
            assert!(store.follow_up_job().unwrap().is_none());
        } else {
            let pending = store.follow_up_job().unwrap().unwrap();
            assert_eq!(pending.header["sent"], id);
            assert!(!store.fail_follow_up(pending.id).unwrap());
            drop(store);
            store = open(dir.path(), 7).unwrap();
            let replay = store.follow_up_job().unwrap().unwrap();
            assert_eq!(replay.id, pending.id);
            assert_eq!(replay.header, pending.header);
            assert_eq!(replay.items, pending.items);
        }
    }
    assert!(
        store
            .configure_follow_ups(2, "automatic", json!(false))
            .unwrap()
    );
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let job = store.follow_up_job().unwrap().unwrap();
    assert!(!job.header.to_string().contains(BODY));
    assert_eq!(job.header["settings"]["automatic"], true);
    assert!(job.header["sent"].is_string());
    assert!(store.finish_follow_up(job.id, &json!([])).unwrap());
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let receipt = job.header["sent"].as_str().unwrap();
    store.outbox(Outbox::Check(receipt.into()), 0).unwrap();
    assert!(!store.finish_follow_up(job.id, &json!([])).unwrap());
    assert!(store.follow_up_job().unwrap().is_none());
    assert_eq!(store.follow_up_status().unwrap()["delivered"], 0);
}

#[test]
fn obsolete_scope_holds_jobs_and_preserves_the_queue_for_explicit_review() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    arrival(&mut store, "approved");
    let id = store.follow_up_job().unwrap().unwrap().id;
    store
        .database
        .connection
        .execute("UPDATE follow_up_work SET scope='obsolete'", [])
        .unwrap();
    assert!(store.follow_up_job().unwrap().is_none());
    assert!(!store.finish_follow_up(id, &json!([])).unwrap());
    assert!(!store.fail_follow_up(id).unwrap());
    assert_eq!(store.follow_up_preferences().unwrap()["enabled"], false);
    arrival(&mut store, "unapproved");
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert!(store.follow_up_job().unwrap().is_none());
    assert_eq!(store.follow_up_status().unwrap()["enabled"], false);
    store.enable_follow_ups(true).unwrap();
    assert_eq!(store.follow_up_status().unwrap()["pending"], 1);
    assert_eq!(store.follow_up_job().unwrap().unwrap().id, id);
    assert!(store.finish_follow_up(id, &json!([])).unwrap());
}

#[test]
fn older_settings_cannot_release_dormant_work_and_removal_discards_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    arrival(&mut store, "old");
    let version = store.follow_up_preferences().unwrap()["version"]
        .as_u64()
        .unwrap();
    let id = store.follow_up_job().unwrap().unwrap().id;
    store
        .database
        .connection
        .execute("UPDATE follow_up_work SET scope='old'", [])
        .unwrap();
    drop(store);

    let mut store = open(dir.path(), 7).unwrap();
    assert!(
        !store
            .configure_follow_ups(version, "enabled", json!(true))
            .unwrap()
    );
    assert!(store.follow_up_job().unwrap().is_none());
    assert!(
        store
            .configure_follow_ups(version + 1, "enabled", json!(false))
            .unwrap()
    );
    drop(store);

    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    assert!(store.follow_up_job().unwrap().is_none());
    assert!(!store.finish_follow_up(id, &json!([])).unwrap());
    arrival(&mut store, "fresh");
    assert!(store.follow_up_job().unwrap().unwrap().id > id);
}

#[test]
fn paused_work_does_not_block_personal_or_consume_its_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    let personal = AccountId::Personal;
    store.enable_follow_ups(true).unwrap();
    store.enable_follow_ups_for(personal, true).unwrap();
    arrival(&mut store, "work-event");
    let work = store.follow_up_job().unwrap().unwrap();
    for _ in 0..3 {
        store.fail_follow_up(work.id).unwrap();
    }
    assert!(
        store
            .receive(Message {
                key: TARGET,
                provider_id: Some("personal-event".into()),
                ..Default::default()
            })
            .unwrap()
    );
    let next = store.follow_up_job().unwrap().unwrap();
    assert_eq!(next.account, personal);
    assert_eq!(next.header["account"], "personal");
    assert!(
        store
            .finish_follow_up(next.id, &json!([{"done":false}]))
            .unwrap()
    );
    drop(store);

    let mut store = open(dir.path(), 7).unwrap();
    assert!(store.follow_ups_paused().unwrap());
    assert!(!store.follow_ups_paused_for(personal).unwrap());
    assert_eq!(store.follow_up_status().unwrap()["pending"], 1);
    assert_eq!(
        store.follow_up_status_for(personal).unwrap()["delivered"],
        1
    );
    store.enable_follow_ups(true).unwrap();
    assert_eq!(store.follow_up_job().unwrap().unwrap().id, work.id);
    store.enable_follow_ups(false).unwrap();
    assert!(!store.finish_follow_up(work.id, &json!([])).unwrap());
    assert_eq!(store.follow_up_status_for(personal).unwrap()["active"], 1);
}
