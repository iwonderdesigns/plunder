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
        assert_eq!(version(&store.database), 2);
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
            assert_eq!(version(&store.database), 2);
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
        "PRAGMA user_version=3",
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
