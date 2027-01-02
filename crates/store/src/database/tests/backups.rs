use super::*;
use plunder_mail::{Attachment, Message};
use std::{fs, os::unix::fs::PermissionsExt};

const KEY: &[u8] = &[7; 32];
const PART: Attachment = Attachment {
    message: MessageKey {
        account_id: AccountId::Work,
        id: 1,
    },
    revision: 0,
    part: 1,
    size: 24,
};
const DATA: &[u8] = b"private attachment bytes";

fn snapshot(dir: &Path, file: &Path) -> io::Result<()> {
    backup::snapshot(dir, file, KEY, SampleTime::default(), 65536)
}

fn restore(file: &Path, target: &Path, key: &[u8]) -> io::Result<()> {
    backup::restore(file, target, key, SampleTime::default(), 65536, |_| Ok(()))
}

#[test]
fn consistent_snapshot_includes_checkpoints_and_requires_fresh_grant() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("backup");
    let target = dir.path().join("restored");
    let mut store = open(dir.path(), 7).unwrap();
    store.enable_follow_ups(true).unwrap();
    store
        .receive(Message {
            key: PART.message,
            provider_id: Some("provider".into()),
            attachment: "example".into(),
            ..Message::default()
        })
        .unwrap();
    store.cache_attachment(PART, DATA).unwrap();
    store.checkpoint(17, Some(save())).unwrap();
    let alert = store
        .save_notification(&serde_json::json!({"followUps":true}), None, 0)
        .unwrap();
    assert!(snapshot(dir.path(), &archive).is_err());
    assert!(!archive.exists());
    drop(store);
    snapshot(dir.path(), &archive).unwrap();
    assert!(snapshot(dir.path(), &archive).is_err());
    let bytes = fs::read(&archive).unwrap();
    for value in [DATA, BODY.as_bytes(), b"SQLite format 3", KEY] {
        assert!(!bytes.windows(value.len()).any(|w| w == value));
    }
    assert_eq!(
        fs::metadata(&archive).unwrap().permissions().mode() & 0o077,
        0
    );
    let db = Database::with_key(dir.path(), |_| Ok(Zeroizing::new(KEY.to_vec()))).unwrap();
    assert!(db.read(17).unwrap().is_some());
    drop(db);
    let mut live = open(dir.path(), 7).unwrap();
    live.evict_attachment(PART).unwrap();
    live.enable_follow_ups(false).unwrap();
    restore(&archive, &target, KEY).unwrap();
    assert!(restore(&archive, &target, KEY).is_err());
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o077,
        0
    );
    let mut restored = open(&target, 7).unwrap();
    assert_eq!(restored.take_notification(&alert, 1).unwrap(), None);
    assert!(live.take_notification(&alert, 1).unwrap().is_some());
    assert_eq!(restored.detail(TARGET).unwrap()["body"], BODY);
    assert_eq!(restored.cached_attachment(PART).unwrap().unwrap(), DATA);
    assert_eq!(restored.follow_up_preferences().unwrap()["enabled"], false);
    assert!(restored.follow_up_job().unwrap().is_none());
    restored.enable_follow_ups(true).unwrap();
    assert!(restored.follow_up_job().unwrap().is_some());
    assert!(live.cached_attachment(PART).unwrap().is_none());
}

#[test]
fn invalid_or_interrupted_restore_never_publishes_a_profile() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("backup");
    let target = dir.path().join("new");
    drop(open(dir.path(), 7).unwrap());
    snapshot(dir.path(), &file).unwrap();
    assert!(restore(&file, &target, &[8; 32]).is_err());
    assert!(!target.exists());
    assert!(
        backup::restore(&file, &target, KEY, SampleTime::default(), 65536, |_| Err(
            io::Error::other("credential failure")
        ))
        .is_err()
    );
    assert!(!target.exists());
    let original = fs::read(&file).unwrap();
    let mut corrupt = original.clone();
    corrupt[250] ^= 1;
    let mut extra = original.clone();
    extra.push(0);
    for data in [
        &corrupt[..],
        &extra,
        &original[..original.len() / 2],
        &original[..original.len() - 1],
    ] {
        fs::write(&file, data).unwrap();
        assert!(restore(&file, &target, KEY).is_err());
        assert!(!target.exists());
    }
    fs::write(&file, original).unwrap();
    restore(&file, &target, KEY).unwrap();
    open(&target, 7).unwrap();
}

#[test]
#[ignore = "creates and removes two temporary OS credentials for synthetic profiles"]
fn platform_backup_restore() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().canonicalize().unwrap();
    let archive = dir.join("backup");
    let target = dir.join("new");
    let entries = [&dir, &target].map(|path| Database::credential(path).unwrap());
    for entry in &entries {
        assert!(matches!(entry.get(), Err(plunder_secrets::Error::NoEntry)));
    }
    let now = SampleTime::default();
    let result = (|| -> io::Result<_> {
        let store = Store::open(&dir, vec![], now, 65536)?;
        store
            .checkpoint(7, Some(save()))
            .map_err(io::Error::other)?;
        drop(store);
        Store::backup(&dir, &archive, now, 65536)?;
        Store::restore_backup(&dir, &archive, &target, now, 65536)?;
        Store::open(&target, vec![], now, 65536)
    })();
    for entry in entries {
        if let Err(e) = entry.delete() {
            assert!(matches!(e, plunder_secrets::Error::NoEntry));
        }
    }
    assert_eq!(result.unwrap().detail(TARGET).unwrap()["body"], BODY);
}

#[test]
fn scheduled_selection_preserves_pending_drafts_and_excludes_mail() {
    use crate::ArchivePlan;
    use plunder_domain::{Outbox, Simulation};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("source");
    fs::create_dir(&dir).unwrap();
    let now = SampleTime::default();
    let password = b"synthetic password";
    let mut store = Store::unlock(&dir, password, vec![], now, 65536).unwrap();
    let mut cmd = save();
    if let Command::Save { recipient, .. } = &mut cmd {
        *recipient = "fixture@example.invalid".into();
    }
    store.apply(cmd).unwrap();
    store.enable_follow_ups(true).unwrap();
    store
        .receive(Message {
            key: PART.message,
            provider_id: Some("fake".into()),
            body: "excluded inbox".into(),
            ..Default::default()
        })
        .unwrap();
    store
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
        .unwrap();
    store.checkpoint(4, Some(save())).unwrap();
    let plan = ArchivePlan::new(&dir, Some(password), "drafts").unwrap();
    assert!(plan.scheduled(&store, root.path(), 5, 0, now).unwrap());
    assert!(!plan.scheduled(&store, root.path(), 5, 299999, now).unwrap());
    assert!(plan.scheduled(&store, root.path(), 5, 300000, now).unwrap());
    assert!(store.database.read(4).unwrap().is_some());
    let archive = root
        .path()
        .read_dir()
        .unwrap()
        .flatten()
        .find(|f| f.file_name().to_string_lossy().ends_with("-5-0.backup"))
        .unwrap()
        .path();
    let target = root.path().join("restored");
    Store::restore_password(&dir, &archive, &target, password, now, 65536).unwrap();
    let mut restored = Store::unlock(&target, password, vec![], now, 65536).unwrap();
    assert_eq!(restored.mailbox.messages().len(), 2);
    assert!(restored.detail(PART.message).is_err());
    assert_eq!(restored.detail(TARGET).unwrap()["body"], BODY);
    assert_eq!(
        restored.outbox(Outbox::List, 0).unwrap()[0]["state"],
        "held"
    );
    assert_eq!(restored.follow_up_status().unwrap()["enabled"], false);
    drop(store);
    let selected = root.path().join("partial");
    ArchivePlan::new(&dir, Some(password), "mail,plugins")
        .unwrap()
        .save(&selected, now, 65536)
        .unwrap();
    let second = root.path().join("other");
    Store::restore_password(&dir, &selected, &second, password, now, 65536).unwrap();
    let mut other = Store::unlock(&second, password, vec![], now, 65536).unwrap();
    assert_eq!(other.mailbox.messages().len(), 1);
    assert_eq!(
        other.detail(PART.message).unwrap()["body"],
        "excluded inbox"
    );
    assert!(other.follow_up_job().unwrap().is_none());
    other.enable_follow_ups(true).unwrap();
    assert!(other.follow_up_job().unwrap().is_some());
}

#[test]
fn restore_requires_separate_choices_for_each_reminder_queue() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("backup");
    let target = dir.path().join("restored");
    let mut store = open(dir.path(), 7).unwrap();
    for account_id in [AccountId::Work, AccountId::Personal] {
        store.enable_follow_ups_for(account_id, true).unwrap();
        assert!(
            store
                .receive(Message {
                    key: MessageKey { account_id, id: 1 },
                    provider_id: Some("same".into()),
                    ..Default::default()
                })
                .unwrap()
        );
    }
    drop(store);
    snapshot(dir.path(), &file).unwrap();
    restore(&file, &target, KEY).unwrap();
    let mut restored = open(&target, 7).unwrap();
    assert!(restored.follow_up_job().unwrap().is_none());
    restored
        .enable_follow_ups_for(AccountId::Personal, true)
        .unwrap();
    let personal = restored.follow_up_job().unwrap().unwrap();
    assert_eq!(personal.account, AccountId::Personal);
    assert!(
        restored
            .finish_follow_up(personal.id, &serde_json::json!([]))
            .unwrap()
    );
    assert!(restored.follow_up_job().unwrap().is_none());
    restored.enable_follow_ups(true).unwrap();
    assert_eq!(
        restored.follow_up_job().unwrap().unwrap().account,
        AccountId::Work
    );
}

#[test]
fn even_full_sample_archives_exclude_connected_tables_and_sequences() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("archive");
    let target = dir.path().join("restore");
    let mut store = open(dir.path(), 7).unwrap();
    store.apply(save()).unwrap();
    store
        .database
        .connection
        .execute_batch(
            "CREATE TABLE account_secrets(a TEXT,secret TEXT);
        INSERT INTO account_secrets VALUES('team','private synthetic password');
        CREATE TABLE headers(seq INTEGER PRIMARY KEY AUTOINCREMENT,subject TEXT);
        INSERT INTO headers(subject) VALUES('private synthetic subject');",
        )
        .unwrap();
    drop(store);
    snapshot(dir.path(), &file).unwrap();
    restore(&file, &target, KEY).unwrap();
    let restored = open(&target, 7).unwrap();
    assert_eq!(restored.detail(TARGET).unwrap()["body"], BODY);
    let db = &restored.database.connection;
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('account_secrets','headers')",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_sequence WHERE name='headers'",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        0
    );
    assert!(!target.join("connected.profile").exists());
}

#[test]
fn three_file_archive_restores_to_one_database() {
    use super::super::backup::{LEGACY_FILES, LEGACY_MAGIC, authenticator, transfer};
    use super::upgrades::split_fixture;
    use hmac::Mac;
    use std::fs::File;
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let store = open(dir, 7).unwrap();
    store.checkpoint(19, Some(save())).unwrap();
    split_fixture(&store, dir);
    drop(store);
    let key = [7; 32];
    let file = dir.join("v1");
    let mut out = File::create_new(&file).unwrap();
    let mut mac = authenticator(&key, LEGACY_MAGIC);
    out.write_all(LEGACY_MAGIC).unwrap();
    for name in LEGACY_FILES {
        let mut input = File::open(dir.join(name)).unwrap();
        let size = input.metadata().unwrap().len();
        out.write_all(&size.to_le_bytes()).unwrap();
        transfer(&mut input, &mut out, size, &mut mac).unwrap();
    }
    out.write_all(&mac.finalize().into_bytes()).unwrap();
    drop(out);
    let target = dir.join("restored");
    restore(&file, &target, &key).unwrap();
    assert_eq!(
        open(&target, 7).unwrap().detail(TARGET).unwrap()["body"],
        BODY
    );
    assert!(!target.join("work.sqlite").exists());
    assert!(!target.join("personal.sqlite").exists());
}
