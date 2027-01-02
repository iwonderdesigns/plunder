//! The encrypted profile holds both sample accounts and connected mail.
//! The profile lock spans protocol versions, including key creation and recovery.
mod backup;
mod headers;
mod migrations;
mod offline;
mod password;
mod records;
mod search;
pub(crate) mod selection;
use plunder_core::Mailbox;
use plunder_mail::SampleTime;
use plunder_secrets::{Secret, Service};
use rusqlite::Connection;
use std::{fs::File, io, os::unix::fs::OpenOptionsExt, path::Path};
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
pub(super) struct MessageChange {
    pub index: usize,
    pub insert: bool,
    pub arrival: bool,
}

// A concurrent process launch can briefly duplicate the file descriptor.
// Explicitly release the lock after SQLite closes, even if another handle lives.
struct ProfileLock(File);

impl Drop for ProfileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(super) struct Database {
    pub(super) connection: Connection,
    fresh: bool,
    _lock: Option<ProfileLock>,
}

pub(super) fn unavailable(_: impl std::fmt::Debug) -> io::Error {
    io::Error::other("cannot access encrypted mailbox")
}

fn storage_error(error: rusqlite::Error) -> io::Error {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
        io::Error::new(
            io::ErrorKind::StorageFull,
            "insufficient space for encrypted mailbox",
        )
    } else {
        unavailable(error)
    }
}

impl Database {
    pub(super) fn disposable() -> io::Result<Self> {
        let connection = Connection::open_in_memory().map_err(unavailable)?;
        records::attach(&connection, None)?;
        Ok(Self {
            connection,
            fresh: true,
            _lock: None,
        })
    }

    pub(super) fn open(dir: &Path) -> io::Result<Self> {
        if dir.join("password.salt").try_exists()? {
            return Err(io::Error::other("start this profile with --password-stdin"));
        }
        Self::with_key(dir, |fresh| Self::profile_key(dir, fresh))
    }

    fn credential(profile: &Path) -> io::Result<Secret> {
        let account = profile
            .to_str()
            .ok_or_else(|| io::Error::other("invalid profile path"))?;
        Secret::new(Service::Mailbox, account).map_err(unavailable)
    }

    fn profile_key(dir: &Path, fresh: bool) -> io::Result<Zeroizing<Vec<u8>>> {
        plunder_secrets::profile_key(dir, fresh)
    }

    fn with_key(
        dir: &Path,
        key_for: impl FnOnce(bool) -> io::Result<Zeroizing<Vec<u8>>>,
    ) -> io::Result<Self> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(dir.join("mailbox.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("mailbox already open"))?;
        let lock = ProfileLock(lock);
        let path = dir.join("mail.sqlite");
        let fresh = !path.try_exists()?;
        if fresh {
            // A lost registry must not cause a new credential or empty profile
            // to be created over surviving account files.
            for file in [
                "work.sqlite",
                "personal.sqlite",
                "mail.before-v3.sqlite",
                "connected.profile",
            ] {
                if dir.join(file).try_exists()? {
                    return Err(io::Error::other("missing mailbox registry"));
                }
            }
        }
        let key = key_for(fresh)?;
        if fresh {
            File::options()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&path)?;
        } else {
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || meta.len() == 0 {
                return Err(io::Error::other("invalid mailbox file"));
            }
        }
        let (connection, raw) = Self::connect(&path, &key)?;
        records::attach(&connection, Some((dir, &raw)))?;
        Ok(Self {
            connection,
            fresh,
            _lock: Some(lock),
        })
    }

    fn connect(path: &Path, key: &[u8]) -> io::Result<(Connection, Zeroizing<String>)> {
        if key.len() != 32 || !path.symlink_metadata()?.is_file() {
            return Err(unavailable(()));
        }
        let connection =
            Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(unavailable)?;
        // SQLCipher raw key syntax. Never interpolate message data into SQL.
        use std::fmt::Write;
        let mut raw = Zeroizing::new(String::with_capacity(67));
        raw.push_str("x'");
        for byte in key {
            write!(&mut *raw, "{byte:02x}").unwrap();
        }
        raw.push('\'');
        connection
            .pragma_update(None, "key", raw.as_str())
            .map_err(unavailable)?;
        // Vanilla SQLite silently ignores unknown pragmas. Fail before writing.
        connection
            .query_row("PRAGMA cipher_version", [], |r| r.get::<_, String>(0))
            .map_err(unavailable)?;
        connection
            .execute_batch(
                "PRAGMA temp_store=MEMORY; PRAGMA synchronous=FULL; PRAGMA fullfsync=ON;",
            )
            .map_err(unavailable)?;
        Ok((connection, raw))
    }

    pub(super) fn load_or_seed(
        &mut self,
        initial: &Mailbox,
        now: SampleTime,
        max_bytes: usize,
    ) -> io::Result<(u32, Mailbox)> {
        let tx = self.connection.transaction().map_err(storage_error)?;
        let state = Self::stage_load(&tx, self.fresh, initial, now, max_bytes)?;
        tx.commit().map_err(storage_error)?;
        records::retire_files(&self.connection)?;
        self.fresh = false;
        Ok(state)
    }

    fn stage_load(
        tx: &rusqlite::Transaction<'_>,
        fresh: bool,
        initial: &Mailbox,
        now: SampleTime,
        max_bytes: usize,
    ) -> io::Result<(u32, Mailbox)> {
        migrations::upgrade(tx, fresh, initial)?;
        tx.execute(
            "UPDATE outbox SET state='uncertain' WHERE state='dispatching'",
            [],
        )
        .map_err(storage_error)?;
        let (previous, bytes, count): (u32, Vec<u8>, usize) = tx
            .query_row(
                "SELECT revision, data, record_count FROM mailbox WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(storage_error)?;
        let mut mailbox: Mailbox = serde_json::from_slice(&bytes).map_err(unavailable)?;
        mailbox
            .restore_messages(records::read(tx, count, previous)?)
            .map_err(io::Error::other)?;
        mailbox.set_sample_time(now);

        // At startup the profile lock excludes active editors. Stage every
        // checkpoint before consuming any, even on a current-schema reopen.
        let mut revision = previous;
        {
            let mut stmt = tx
                .prepare("SELECT draft FROM recovery ORDER BY session")
                .map_err(storage_error)?;
            let drafts = stmt
                .query_map([], |r| r.get::<_, Vec<u8>>(0))
                .map_err(storage_error)?;
            for draft in drafts {
                let command = super::recovery_command(&draft.map_err(storage_error)?)
                    .map_err(io::Error::other)?;
                mailbox.apply(command).map_err(io::Error::other)?;
                revision = revision
                    .checked_add(1)
                    .ok_or_else(|| io::Error::other("revision exhausted"))?;
                records::write(tx, &mailbox.messages()[0], true, true, revision)?;
            }
        }
        for row in mailbox.messages() {
            super::check_size(row, max_bytes).map_err(io::Error::other)?;
        }
        if revision != previous {
            let updated = tx
                .execute(
                    "UPDATE mailbox SET revision=?1, record_count=?2 WHERE id=1",
                    (revision, mailbox.messages().len()),
                )
                .map_err(storage_error)?;
            let consumed = tx
                .execute("DELETE FROM recovery", [])
                .map_err(storage_error)?;
            if updated != 1 || consumed != (revision - previous) as usize {
                return Err(io::Error::other("incomplete draft recovery"));
            }
        }
        Ok((revision, mailbox))
    }

    pub(super) fn read(&self, session: i64) -> io::Result<Option<Vec<u8>>> {
        use rusqlite::OptionalExtension;
        self.connection
            .query_row(
                "SELECT draft FROM recovery WHERE session=?1",
                [session],
                |row| row.get(0),
            )
            .optional()
            .map_err(unavailable)
    }

    pub(super) fn checkpoint(&self, session: i64, draft: Option<Vec<u8>>) -> io::Result<()> {
        if let Some(data) = draft {
            self.connection.execute(
                "INSERT OR REPLACE INTO recovery VALUES (?1, ?2)",
                (session, data),
            )
        } else {
            self.connection
                .execute("DELETE FROM recovery WHERE session=?1", [session])
        }
        .map_err(unavailable)?;
        Ok(())
    }

    pub(super) fn commit(
        &mut self,
        revision: u32,
        mailbox: &Mailbox,
        session: Option<i64>,
        changed: &[MessageChange],
        accepted: Option<&str>,
    ) -> io::Result<()> {
        let tx = self.connection.transaction().map_err(unavailable)?;
        let count = tx
            .execute(
                "UPDATE mailbox SET revision=?1, data=?2, record_count=?4 WHERE id=1 AND revision=?3",
                (
                    revision,
                    serde_json::to_vec(&mailbox.metadata()).map_err(unavailable)?,
                    revision - 1,
                    mailbox.messages().len(),
                ),
            )
            .map_err(unavailable)?;
        if count != 1 {
            return Err(io::Error::other("mailbox revision mismatch"));
        }
        for change in changed {
            let row = &mailbox.messages()[change.index];
            super::outbox::guard_write(&tx, row, accepted)?;
            records::write(&tx, row, change.insert, change.index == 0, revision)?;
            if let Some(operation) = accepted {
                super::follow_ups::enqueue_sent(&tx, row, operation)?;
            }
            if change.arrival {
                super::follow_ups::enqueue(&tx, row, true, None)?;
            }
        }
        if let Some(id) = session {
            tx.execute("DELETE FROM recovery WHERE session=?1", [id])
                .map_err(unavailable)?;
        }
        tx.commit().map_err(unavailable)
    }
}

/// Bind deferred cleanup to the actual file imported. A restored or modified
/// source must survive a retry after a crash between commit and unlink.
pub fn migration_source(path: &Path) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    let m = path.symlink_metadata()?;
    if !m.is_file() || m.len() == 0 {
        return Err(io::Error::other("invalid migration source"));
    }
    Ok(format!(
        "{}:{}:{}:{}:{}",
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec()
    ))
}

/// Provider helpers share SQLite, but never take the running service's
/// mailbox lock or replay checkpoints on an already current profile.
pub fn provider_connection(
    dir: &Path,
    key: &[u8],
    initial: fn() -> Vec<plunder_mail::Message>,
    now: SampleTime,
    limit: usize,
) -> io::Result<Connection> {
    let path = dir.join("mail.sqlite");
    if path.try_exists()? {
        let (db, _) = Database::connect(&path, key)?;
        let version: u32 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(storage_error)?;
        if version == migrations::CURRENT {
            return Ok(db);
        }
    }
    let mut db = Database::with_key(dir, |_| Ok(Zeroizing::new(key.to_vec())))?;
    db.load_or_seed(&Mailbox::new(initial(), now), now, limit)?;
    Ok(db.connection)
}

#[cfg(test)]
mod tests {
    macro_rules! drop_local_search {
        () => {
            "DROP TABLE notifications; ALTER TABLE follow_up_events DROP COLUMN account;
        DELETE FROM follow_up_preferences WHERE id=2;
        ALTER TABLE follow_up_work DROP COLUMN scope;
        DROP TABLE search_history; DROP TABLE sample_smart_folders; DROP TABLE search_options;
        DROP TRIGGER work_replace_document; DROP TRIGGER personal_replace_document;
        DROP TABLE work_document_text; DROP TABLE personal_document_text;"
        };
    }
    mod attachments;
    mod backups;
    mod edits;
    mod local_search;
    mod notifications;
    mod offline;
    mod outbox;
    mod paging;
    mod plugin_recovery;
    mod search;
    mod upgrades;
    use super::*;
    use crate::Store;
    use plunder_domain::{AccountChange, AccountId, Command, MessageKey};
    use plunder_mail::SampleTime;

    const BODY: &str = "synthetic restart canary 549";
    const TARGET: MessageKey = MessageKey {
        account_id: AccountId::Personal,
        id: 1,
    };

    fn open(dir: &Path, byte: u8) -> io::Result<Store> {
        let db = Database::with_key(dir, |_| Ok(Zeroizing::new(vec![byte; 32])))?;
        Store::load(db, vec![], SampleTime::default(), 65536)
    }

    fn save() -> Command {
        Command::Save {
            format: None,
            account: AccountId::Personal,
            target: None,
            original: None,
            recipient: String::new(),
            subject: "test".into(),
            body: BODY.into(),
        }
    }

    #[test]
    #[ignore = "creates and deletes a temporary OS credential for a synthetic profile"]
    fn platform_key_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().canonicalize().unwrap();
        let entry = Database::credential(&profile).unwrap();
        assert!(matches!(entry.get(), Err(plunder_secrets::Error::NoEntry)));
        let reopen = || Store::open(&profile, vec![], SampleTime::default(), 65536);
        let store = reopen().unwrap();
        store.checkpoint(1, Some(save())).unwrap();
        drop(store);
        let restored = reopen();
        entry.delete().unwrap();
        assert_eq!(restored.unwrap().detail(TARGET).unwrap()["body"], BODY);
        assert!(reopen().is_err());
        assert!(matches!(entry.get(), Err(plunder_secrets::Error::NoEntry)));
    }

    #[test]
    fn recover_after_abrupt_exit() {
        const ENV: &str = "PLUNDER_STORE_TEST_CHILD_DIR";
        if let Some(dir) = std::env::var_os(ENV) {
            let mut store = open(Path::new(&dir), 7).unwrap();
            store
                .apply(Command::Account {
                    account: AccountId::Personal,
                    change: AccountChange::DefaultSender,
                })
                .unwrap();
            store.apply(save()).unwrap();
            store.checkpoint(42, Some(save())).unwrap();
            // No destructors or graceful SQLite close.
            std::process::exit(0);
        }
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "database::tests::recover_after_abrupt_exit"])
            .env(ENV, dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        for file in dir.path().read_dir().unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            assert!(!bytes.starts_with(b"SQLite format"));
            assert!(!bytes.windows(BODY.len()).any(|w| w == BODY.as_bytes()));
        }
        assert!(open(dir.path(), 9).is_err());
        let store = open(dir.path(), 7).unwrap();
        assert!(open(dir.path(), 7).is_err());
        assert_eq!(store.detail(TARGET).unwrap()["body"], BODY);
        assert_eq!(store.latest()["defaultSender"], "personal");
        assert_eq!(store.latest()["revision"], 3);
        let copy = MessageKey { id: 2, ..TARGET };
        assert_eq!(store.detail(copy).unwrap()["body"], BODY);
        drop(store);
        assert_eq!(open(dir.path(), 7).unwrap().latest()["revision"], 3);
    }

    #[test]
    fn discard_and_save_clear_only_their_own_recovery_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open(dir.path(), 7).unwrap();
        for session in 1..=3 {
            store.checkpoint(session, Some(save())).unwrap();
        }
        store.checkpoint(1, None).unwrap();
        store.apply_for(save(), Some(2)).unwrap();
        assert!(!store.recover(1).unwrap());
        assert!(!store.recover(2).unwrap());
        assert!(store.recover(3).unwrap());
        drop(store);
        assert_eq!(open(dir.path(), 7).unwrap().latest()["revision"], 2);
    }

    #[test]
    fn delivery_is_deduplicated_after_reopening_the_profile() {
        let dir = tempfile::tempdir().unwrap();
        let delivery = || plunder_mail::Message {
            provider_id: Some("sample-delivery".into()),
            unread: true,
            ..Default::default()
        };
        let mut store = open(dir.path(), 7).unwrap();
        assert!(store.receive(delivery()).unwrap());
        assert_eq!(store.latest()["index"], 0);
        assert!(store.latest()["header"].get("body").is_none());
        drop(store);
        let mut restored = open(dir.path(), 7).unwrap();
        assert!(!restored.receive(delivery()).unwrap());
        assert_eq!(restored.latest()["revision"], 1);
        assert_eq!(restored.unified_unread(), 1);
    }

    #[test]
    fn follow_up_settings_survive_restart_and_reject_stale_edits() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let mut store = open(dir.path(), 7).unwrap();
        assert!(
            !store
                .configure_follow_ups(0, "sidebar", json!(false))
                .unwrap()
        );
        assert!(
            store
                .configure_follow_ups(0, "enabled", json!(true))
                .unwrap()
        );
        assert!(
            store
                .configure_follow_ups(1, "time", json!("14:30"))
                .unwrap()
        );
        assert!(
            store
                .configure_follow_ups(2, "automatic", json!(true))
                .unwrap()
        );
        assert!(
            store
                .configure_follow_ups(3, "cancel", json!(false))
                .unwrap()
        );
        let mail = plunder_mail::Message {
            provider_id: Some("sample".into()),
            ..Default::default()
        };
        assert!(store.receive(mail).unwrap());
        assert!(
            store
                .configure_follow_ups(4, "sidebar", json!(false))
                .unwrap()
        );
        drop(store);
        let mut store = open(dir.path(), 7).unwrap();
        let prefs = store.follow_up_preferences().unwrap();
        assert_eq!(
            prefs["options"],
            json!({"time":"14:30","automatic":true,"action":true,"sidebar":false,"cancel":false})
        );
        let old = store.follow_up_job().unwrap().unwrap();
        assert_eq!(old.header["settings"]["sidebar"], true);
        assert!(
            !store
                .configure_follow_ups(4, "enabled", json!(false))
                .unwrap()
        );
        for bad in ["24:00", "12:31", "1:30", "00:90", "+1:00"] {
            assert!(!store.configure_follow_ups(5, "time", json!(bad)).unwrap());
        }
        assert!(store.configure_follow_ups(5, "clear", json!(true)).unwrap());
        store
            .finish_follow_up(old.id, &json!([{"account":"work","done":false}]))
            .unwrap();
        assert_eq!(store.follow_up_status().unwrap()["active"], 0);
        assert!(store.follow_up_job().unwrap().is_none());
        assert_eq!(
            store.follow_up_preferences().unwrap()["options"],
            prefs["options"]
        );
    }

    #[test]
    fn event_and_effect_failures_roll_back_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open(dir.path(), 7).unwrap();
        store.enable_follow_ups(true).unwrap();
        let delivery = plunder_mail::Message {
            provider_id: Some("sample".into()),
            ..Default::default()
        };
        store
            .database
            .connection
            .execute_batch(
                "CREATE TEMP TRIGGER reject_event BEFORE INSERT ON follow_up_events
             BEGIN SELECT RAISE(ABORT,'test'); END;",
            )
            .unwrap();
        assert!(store.receive(delivery.clone()).is_err());
        assert_eq!(store.latest()["revision"], 0);
        store
            .database
            .connection
            .execute_batch(
                "DROP TRIGGER reject_event;
             CREATE TEMP TRIGGER reject_effect BEFORE UPDATE ON follow_up_work
             BEGIN SELECT RAISE(ABORT,'test'); END;",
            )
            .unwrap();
        assert!(store.receive(delivery).unwrap());
        let id = store.follow_up_job().unwrap().unwrap().id;
        assert!(store.finish_follow_up(id, &serde_json::json!([])).is_err());
        drop(store);
        let restored = open(dir.path(), 7).unwrap();
        assert_eq!(restored.follow_up_job().unwrap().unwrap().id, id);
        assert_eq!(restored.follow_up_status().unwrap()["delivered"], 0);
    }

    #[test]
    fn shutdown_releases_lock_even_with_a_duplicated_descriptor() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path(), 7).unwrap();
        let _duplicate = store
            .database
            ._lock
            .as_ref()
            .unwrap()
            .0
            .try_clone()
            .unwrap();
        assert!(open(dir.path(), 7).is_err());
        drop(store);
        open(dir.path(), 7).unwrap();
    }

    #[test]
    fn durable_work_delivery_and_acknowledgement() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open(dir.path(), 7).unwrap();
        store.enable_follow_ups(true).unwrap();
        let mut row = plunder_mail::Message {
            provider_id: Some("sample".into()),
            body: BODY.into(),
            preview: BODY.into(),
            ..Default::default()
        };
        row.key.account_id = AccountId::Personal;
        assert!(store.receive(row.clone()).unwrap());
        assert!(store.follow_up_job().unwrap().is_none());
        row.key.account_id = AccountId::Work;
        assert!(store.receive(row.clone()).unwrap());
        let first = store.follow_up_job().unwrap().unwrap();
        assert!(!first.header.to_string().contains(BODY));
        drop(store);
        let mut store = open(dir.path(), 7).unwrap();
        assert_eq!(store.follow_up_job().unwrap().unwrap().id, first.id);
        assert!(!store.receive(row.clone()).unwrap());
        let items = serde_json::json!([{"account":"work","done":true}]);
        assert!(store.finish_follow_up(first.id, &items).unwrap());
        assert!(
            !store
                .finish_follow_up(first.id, &serde_json::json!([]))
                .unwrap()
        );
        drop(store);
        let mut store = open(dir.path(), 7).unwrap();
        assert!(store.follow_up_job().unwrap().is_none());
        let status = store.follow_up_status().unwrap();
        assert_eq!(status["delivered"], 1);
        assert_eq!(status["completed"], 1);
        row.provider_id = Some("next".into());
        assert!(store.receive(row.clone()).unwrap());
        let obsolete = store.follow_up_job().unwrap().unwrap();
        store.enable_follow_ups(false).unwrap();
        store.enable_follow_ups(true).unwrap();
        row.provider_id = Some("last".into());
        assert!(store.receive(row).unwrap());
        assert!(!store.finish_follow_up(obsolete.id, &items).unwrap());
        let status = store.follow_up_status().unwrap();
        assert_eq!(status["completed"], 0);
        assert_eq!(status["pending"], 1);
    }

    #[test]
    fn failed_commit_does_not_publish_or_replace_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open(dir.path(), 7).unwrap();
        store.apply(save()).unwrap();
        let before = store.latest().clone();
        store
            .database
            .connection
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        assert!(store.apply(Command::Trash { target: TARGET }).is_err());
        assert_eq!(store.latest(), &before);
        assert_eq!(store.detail(TARGET).unwrap()["folder"], "drafts");
        drop(store);
        let restored = open(dir.path(), 7).unwrap();
        assert_eq!(restored.detail(TARGET).unwrap()["folder"], "drafts");
    }
}
