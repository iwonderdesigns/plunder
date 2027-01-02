//! Exercise previous layouts on disk through the same SQLCipher connection
//! and profile lock as production. Fixtures use no real credentials or mail.
use super::*;
use serde_json::json;

fn raw(dir: &Path) -> Database {
    Database::with_key(dir, |_| Ok(Zeroizing::new(vec![7; 32]))).unwrap()
}

fn version(db: &Database) -> u32 {
    db.connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

// Keep the old DDL independent of the implementation under test.
fn legacy(dir: &Path) -> Database {
    let db = raw(dir);
    db.connection.execute_batch(
        "CREATE TABLE mailbox (id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL, data BLOB NOT NULL);
         CREATE TABLE recovery (session INTEGER PRIMARY KEY, draft BLOB NOT NULL);
         PRAGMA user_version=1;",
    ).unwrap();
    let mut mailbox = Mailbox::new(vec![], SampleTime::default());
    mailbox.apply(save()).unwrap();
    db.connection
        .execute(
            "INSERT INTO mailbox VALUES(1,1,?1)",
            [serde_json::to_vec(&mailbox).unwrap()],
        )
        .unwrap();
    db.checkpoint(42, Some(serde_json::to_vec(&save()).unwrap()))
        .unwrap();
    db
}

fn assert_original(db: &Database) {
    assert_eq!(version(db), 1);
    let state: (u32, u32) = db.connection.query_row(
        "SELECT revision, (SELECT count(*) FROM sqlite_schema WHERE name LIKE 'follow_up_%') FROM mailbox",
        [], |r| Ok((r.get(0)?,r.get(1)?))
    ).unwrap();
    assert_eq!(state, (1, 0));
    assert_eq!(
        db.read(42).unwrap().unwrap(),
        serde_json::to_vec(&save()).unwrap()
    );
}

fn assert_recovered(dir: &Path) {
    for _ in 0..2 {
        let store = open(dir, 7).unwrap();
        assert_eq!(version(&store.database), migrations::CURRENT);
        assert_eq!(store.latest()["revision"], 2);
        assert_eq!(store.detail(TARGET).unwrap()["body"], BODY);
        assert_eq!(
            store.detail(MessageKey { id: 2, ..TARGET }).unwrap()["body"],
            BODY
        );
        assert!(store.database.read(42).unwrap().is_none());
        assert_eq!(store.follow_up_preferences().unwrap()["enabled"], false);
    }
}

#[test]
fn upgrade_preserves_worker_queue_and_optional_settings() {
    for configured in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let db = legacy(dir.path());
        db.connection.execute_batch(
            "CREATE TABLE follow_up_work (id INTEGER PRIMARY KEY CHECK(id=1), items BLOB NOT NULL, delivered INTEGER NOT NULL);
             CREATE TABLE follow_up_events (id INTEGER PRIMARY KEY AUTOINCREMENT, received INTEGER NOT NULL, header BLOB NOT NULL);",
        ).unwrap();
        let items = json!([{"account":"work","thread":"1","done":false,"time":1798470000000_i64}]);
        let header = json!({"account":"work","id":"1","subject":"Synthetic work"});
        db.connection
            .execute(
                "INSERT INTO follow_up_work VALUES(1,?1,4)",
                [serde_json::to_vec(&items).unwrap()],
            )
            .unwrap();
        db.connection
            .execute(
                "INSERT INTO follow_up_events VALUES(13,0,?1)",
                [serde_json::to_vec(&header).unwrap()],
            )
            .unwrap();
        if configured {
            db.connection.execute_batch(
                "CREATE TABLE follow_up_preferences (id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, options BLOB NOT NULL);"
            ).unwrap();
            let prefs = json!({"time":"14:30","cancel":false,"action":true,"sidebar":false,"automatic":true});
            db.connection
                .execute(
                    "INSERT INTO follow_up_preferences VALUES(1,8,?1)",
                    [serde_json::to_vec(&prefs).unwrap()],
                )
                .unwrap();
        }
        drop(db);
        for _ in 0..2 {
            let store = open(dir.path(), 7).unwrap();
            assert_eq!(version(&store.database), migrations::CURRENT);
            let job = store.follow_up_job().unwrap().unwrap();
            assert_eq!(job.id, 13);
            assert_eq!(job.items, items);
            assert_eq!(job.header, header);
            assert_eq!(store.follow_up_status().unwrap()["delivered"], 4);
            let prefs = store.follow_up_preferences().unwrap();
            assert_eq!(prefs["enabled"], true);
            assert_eq!(prefs["version"], if configured { 8 } else { 0 });
            assert_eq!(prefs["options"]["sidebar"], !configured);
            assert_eq!(store.latest()["revision"], 2);
        }
    }
}

#[test]
fn interrupted_upgrade_rolls_back_before_retry() {
    const ENV: &str = "PLUNDER_TEST_INTERRUPTED_UPGRADE";
    if let Some(path) = std::env::var_os(ENV) {
        let mut db = raw(Path::new(&path));
        let tx = db.connection.transaction().unwrap();
        migrations::upgrade(&tx, false, &Mailbox::new(vec![], SampleTime::default())).unwrap();
        tx.execute("DELETE FROM recovery", []).unwrap();
        tx.cache_flush().unwrap();
        // Bypass all Rust and SQLite destructors, leaving a hot journal.
        std::process::exit(42);
    }
    let dir = tempfile::tempdir().unwrap();
    drop(legacy(dir.path()));
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "database::tests::upgrades::interrupted_upgrade_rolls_back_before_retry",
        ])
        .env(ENV, dir.path())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(42));
    assert!(dir.path().join("mail.sqlite-journal").is_file());
    for file in dir.path().read_dir().unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(BODY.len()).any(|w| w == BODY.as_bytes()));
    }
    assert_original(&raw(dir.path()));
    assert_recovered(dir.path());
}

#[test]
fn page_limit_rolls_back_schema_and_recovery() {
    let dir = tempfile::tempdir().unwrap();
    drop(legacy(dir.path()));
    let db = raw(dir.path());
    // Force SQLITE_FULL without filling the developer's disk.
    let pages: u32 = db
        .connection
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    db.connection
        .pragma_update(None, "max_page_count", pages + 1)
        .unwrap();
    let error = Store::load(db, vec![], SampleTime::default(), 65536)
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    assert_original(&raw(dir.path()));
    assert_recovered(dir.path());
}

#[test]
fn bad_second_checkpoint_leaves_both_copies_and_schema_intact() {
    let dir = tempfile::tempdir().unwrap();
    let db = legacy(dir.path());
    let bad = serde_json::to_vec(&Command::Trash { target: TARGET }).unwrap();
    db.checkpoint(43, Some(bad.clone())).unwrap();
    drop(db);
    assert!(open(dir.path(), 7).is_err());
    let db = raw(dir.path());
    assert_original(&db);
    assert_eq!(db.read(43).unwrap(), Some(bad));
    db.checkpoint(43, None).unwrap();
    drop(db);
    assert_recovered(dir.path());
}

#[test]
fn unknown_or_incomplete_profiles_are_never_reseeded() {
    for sql in [
        "PRAGMA user_version=0",
        "PRAGMA user_version=999",
        "CREATE TABLE follow_up_work(id INTEGER PRIMARY KEY)",
        "PRAGMA user_version=2",
        "UPDATE mailbox SET data=x'00'",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let db = legacy(dir.path());
        db.connection.execute_batch(sql).unwrap();
        drop(db);
        let path = dir.path().join("mail.sqlite");
        let before = std::fs::read(&path).unwrap();
        assert!(open(dir.path(), 7).is_err(), "{sql}");
        assert_eq!(before, std::fs::read(&path).unwrap(), "{sql}");
    }
}

#[test]
fn split_v2_preserves_scoped_ids_order_and_draft_recovery() {
    use plunder_mail::Message;
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let db = legacy(dir.path());
    let work = MessageKey {
        account_id: AccountId::Work,
        id: 1,
    };
    let fixture = |key: MessageKey| Message {
        key,
        account: key.account_id.name().into(),
        provider_id: Some("same-remote-id".into()),
        body: format!("{} synthetic body", key.account_id.as_str()),
        unread: true,
        ..Default::default()
    };
    let mut mailbox = Mailbox::new(vec![fixture(TARGET), fixture(work)], SampleTime::default());
    mailbox.apply(Command::Archive { target: work }).unwrap();
    db.connection
        .execute(
            "UPDATE mailbox SET data=?1",
            [serde_json::to_vec(&mailbox).unwrap()],
        )
        .unwrap();
    db.connection.execute_batch(
        "CREATE TABLE follow_up_work (id INTEGER PRIMARY KEY CHECK(id=1), items BLOB NOT NULL, delivered INTEGER NOT NULL);
         CREATE TABLE follow_up_events (id INTEGER PRIMARY KEY AUTOINCREMENT, received INTEGER NOT NULL, header BLOB NOT NULL);
         CREATE TABLE follow_up_preferences (id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, options BLOB NOT NULL);
         PRAGMA user_version=2;"
    ).unwrap();
    let options =
        json!({"time":"09:00","cancel":true,"automatic":false,"action":true,"sidebar":true});
    db.connection
        .execute(
            "INSERT INTO follow_up_preferences VALUES(1,0,?1)",
            [serde_json::to_vec(&options).unwrap()],
        )
        .unwrap();
    let mut other = save();
    if let Command::Save { account, body, .. } = &mut other {
        *account = AccountId::Work;
        *body = "second synthetic checkpoint".into();
    }
    db.checkpoint(43, Some(serde_json::to_vec(&other).unwrap()))
        .unwrap();
    drop(db);
    let bytes = |name: &str| fs::read(dir.path().join(name)).unwrap();
    let old = bytes("mail.sqlite");
    let mut store = open(dir.path(), 7).unwrap();
    assert!(old == bytes("mail.before-v3.sqlite"));
    let keys = |store: &Store| {
        store
            .mailbox
            .messages()
            .iter()
            .map(|m| m.key)
            .collect::<Vec<_>>()
    };
    let expected = vec![
        MessageKey { id: 2, ..work },
        MessageKey { id: 2, ..TARGET },
        TARGET,
        work,
    ];
    assert_eq!(keys(&store), expected);
    assert_eq!(store.unified_unread(), 1);
    assert_eq!(
        store.detail(expected[0]).unwrap()["body"],
        "second synthetic checkpoint"
    );
    assert_eq!(store.detail(expected[1]).unwrap()["body"], BODY);
    assert_eq!(
        store.detail(TARGET).unwrap()["body"],
        "personal synthetic body"
    );
    assert_eq!(store.detail(work).unwrap()["body"], "work synthetic body");
    assert_eq!(
        store.page(0, Some("synthetic body")).unwrap()["messages"],
        json!([TARGET, work])
    );
    let data: Vec<u8> = store
        .database
        .connection
        .query_row("SELECT data FROM mailbox", [], |r| r.get(0))
        .unwrap();
    assert!(
        serde_json::from_slice::<Mailbox>(&data)
            .unwrap()
            .messages()
            .is_empty()
    );
    let personal = |s: &Store| {
        s.database
            .connection
            .query_row("SELECT data FROM personal_messages WHERE id=1", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .unwrap()
    };
    let before = personal(&store);
    store.apply(Command::Undo { revision: Some(1) }).unwrap();
    store.apply(Command::Star { target: work }).unwrap();
    store
        .apply(Command::Account {
            account: AccountId::Work,
            change: AccountChange::Name("Office".into()),
        })
        .unwrap();
    assert_eq!(store.unified_unread(), 2);
    assert_eq!(before, personal(&store));
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert_eq!(keys(&store), expected);
    assert_eq!(store.detail(work).unwrap()["account"], "Office");
    assert_eq!(store.detail(work).unwrap()["starred"], true);
    assert_eq!(store.detail(TARGET).unwrap()["starred"], false);
    assert!(!store.receive(fixture(work)).unwrap());
    assert!(!store.receive(fixture(TARGET)).unwrap());
    for name in ["mail.sqlite", "mail.before-v3.sqlite"] {
        let file = bytes(name);
        assert!(!file.starts_with(b"SQLite format"));
        assert!(!file.windows(9).any(|w| w == b"synthetic"));
        assert_eq!(
            fs::metadata(dir.path().join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
    }
}

// Reconstruct the on-disk account layout emitted by versions 3–13.
pub(super) fn split_fixture(store: &Store, dir: &Path) {
    let db = &store.database.connection;
    for name in ["work", "personal"] {
        let file = dir.join(format!("{name}.sqlite"));
        std::fs::File::create_new(&file).unwrap();
        let key = format!("x'{}'", "07".repeat(32));
        db.execute(
            &format!("ATTACH DATABASE ? AS {name} KEY ?"),
            (file.to_str().unwrap(), key),
        )
        .unwrap();
        for table in [
            "document_text",
            "attachment_cache",
            "headers",
            "messages",
            "identity",
        ] {
            db.execute_batch(&format!("CREATE TABLE {name}.{table} AS SELECT * FROM {name}_{table}; DROP TABLE {name}_{table};")).unwrap();
        }
        db.execute_batch(&format!(
            "DROP TABLE {name}_search; PRAGMA {name}.user_version=1; DETACH DATABASE {name};"
        ))
        .unwrap();
    }
    db.execute_batch(
        "ALTER TABLE sample_after_send RENAME TO after_send;
         ALTER TABLE sample_smart_folders RENAME TO smart_folders; PRAGMA user_version=13;",
    )
    .unwrap();
}

#[test]
fn missing_swapped_or_stale_account_file_cannot_reset_the_profile() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("personal.sqlite");
    let mut store = open(dir.path(), 7).unwrap();
    store.apply(save()).unwrap();
    let other = tempfile::tempdir().unwrap();
    let mut stale_store = open(other.path(), 7).unwrap();
    stale_store.apply(save()).unwrap();
    split_fixture(&stale_store, other.path());
    let stale = fs::read(other.path().join("personal.sqlite")).unwrap();
    store.apply(Command::Star { target: TARGET }).unwrap();
    split_fixture(&store, dir.path());
    drop(store);
    let good = dir.path().join("original");
    fs::rename(&path, &good).unwrap();
    assert!(open(dir.path(), 7).is_err());
    assert!(!path.exists());
    fs::copy(dir.path().join("work.sqlite"), &path).unwrap();
    assert!(open(dir.path(), 7).is_err());
    fs::write(&path, stale).unwrap();
    assert!(open(dir.path(), 7).is_err());
    fs::rename(good, &path).unwrap();
    assert_eq!(
        open(dir.path(), 7).unwrap().detail(TARGET).unwrap()["starred"],
        true
    );
    assert!(!path.exists());
    assert!(!dir.path().join("work.sqlite").exists());
    assert_eq!(
        open(dir.path(), 7).unwrap().detail(TARGET).unwrap()["body"],
        BODY
    );
}

#[test]
fn failed_account_write_preserves_revision_and_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.checkpoint(55, Some(save())).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER reject_draft BEFORE INSERT ON personal_messages
         BEGIN SELECT RAISE(ABORT,'test'); END;",
        )
        .unwrap();
    assert!(store.apply_for(save(), Some(55)).is_err());
    assert_eq!(store.latest()["revision"], 0);
    assert!(store.database.read(55).unwrap().is_some());
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    assert_eq!(store.latest()["revision"], 1);
    assert_eq!(store.detail(TARGET).unwrap()["body"], BODY);
}

#[test]
fn surviving_account_files_prevent_accidental_reinitialization() {
    let dir = tempfile::tempdir().unwrap();
    split_fixture(&open(dir.path(), 7).unwrap(), dir.path());
    let registry = dir.path().join("mail.sqlite");
    std::fs::rename(&registry, dir.path().join("detached")).unwrap();
    assert!(Database::with_key(dir.path(), |_| panic!("must not create a new key")).is_err());
    assert!(!registry.exists());
}

#[test]
fn editing_an_older_draft_preserves_its_identity_and_new_position() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.apply(save()).unwrap();
    store.apply(save()).unwrap();
    store
        .apply(Command::Save {
            format: None,
            account: AccountId::Personal,
            target: Some(TARGET),
            original: Some(plunder_domain::DraftOriginal {
                address: String::new(),
                subject: "test".into(),
                body: BODY.into(),
            }),
            recipient: String::new(),
            subject: "updated".into(),
            body: "edited text".into(),
        })
        .unwrap();
    drop(store);
    let store = open(dir.path(), 7).unwrap();
    let rows = store.mailbox.messages();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].key, TARGET);
    assert_eq!(rows[0].body, "edited text");
    assert_eq!(rows[1].body, BODY);
}

#[test]
fn provider_open_does_not_consume_checkpoints_or_block_sample_reads_during_sync() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = open(dir.path(), 7).unwrap();
    store.apply(save()).unwrap();
    store.checkpoint(91, Some(save())).unwrap();
    let mut provider = provider_connection(
        dir.path(),
        &[7; 32],
        || panic!("must not reseed"),
        SampleTime::default(),
        65536,
    )
    .unwrap();
    assert!(store.database.read(91).unwrap().is_some());
    provider
        .execute_batch("CREATE TABLE headers(subject TEXT)")
        .unwrap();
    let sync = provider.transaction().unwrap();
    sync.execute(
        "INSERT INTO headers VALUES('synthetic connected message')",
        [],
    )
    .unwrap();
    assert_eq!(
        store.page(0, Some("synthetic")).unwrap()["messages"],
        serde_json::json!([TARGET])
    );
    assert!(store.database.read(91).unwrap().is_some());
    sync.rollback().unwrap();
    store.apply(Command::Star { target: TARGET }).unwrap();
    assert_eq!(
        provider
            .query_row("SELECT revision FROM mailbox", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        2
    );
    assert!(store.database.read(91).unwrap().is_some());
}

#[test]
fn interrupted_cleanup_checks_the_source_before_retrying() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut store = open(dir, 7).unwrap();
    store.apply(save()).unwrap();
    split_fixture(&store, dir);
    drop(store);
    let mut db = raw(dir);
    let tx = db.connection.transaction().unwrap();
    Database::stage_load(
        &tx,
        false,
        &Mailbox::new(vec![], Default::default()),
        Default::default(),
        65536,
    )
    .unwrap();
    tx.commit().unwrap();
    drop(db);
    let old = dir.join("personal.sqlite");
    let saved = dir.join("original");
    std::fs::rename(&old, &saved).unwrap();
    std::fs::write(&old, b"replacement").unwrap();
    assert!(open(dir, 7).is_err());
    assert_eq!(std::fs::read(&old).unwrap(), b"replacement");
    std::fs::rename(saved, &old).unwrap();
    assert_eq!(open(dir, 7).unwrap().detail(TARGET).unwrap()["body"], BODY);
    assert!(!old.exists());
}
