//! Build selective archives from a new encrypted database. Copying the live
//! files and deleting excluded rows could retain deleted data on free pages.
use super::{Database, backup, password, storage_error, unavailable};
use crate::Store;
use plunder_mail::SampleTime;
use rusqlite::{Connection, params_from_iter, types::Value};
use std::{
    io,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub struct ArchivePlan {
    dir: PathBuf,
    key: Zeroizing<Vec<u8>>,
    scope: String,
}

impl ArchivePlan {
    pub fn new(dir: &Path, secret: Option<&[u8]>, scope: &str) -> io::Result<Self> {
        if !dir.join("mail.sqlite").is_file() {
            return Err(io::Error::other("no saved mailbox to back up"));
        }
        if scope != "all"
            && !scope
                .split(',')
                .all(|s| matches!(s, "mail" | "drafts" | "settings" | "plugins"))
        {
            return Err(io::Error::other(
                "choose all or a list of mail,drafts,settings,plugins",
            ));
        }
        let key = match secret {
            Some(s) => password::key(dir, s, false)?,
            None if dir.join("password.salt").exists() => {
                return Err(io::Error::other("password required"));
            }
            None => Database::profile_key(dir, false)?,
        };
        Ok(Self {
            dir: dir.to_owned(),
            key,
            scope: scope.into(),
        })
    }

    pub fn save(&self, path: &Path, now: SampleTime, limit: usize) -> io::Result<()> {
        if self.scope == "all" {
            return backup::snapshot(&self.dir, path, &self.key, now, limit);
        }
        let mut db = Database::with_key(&self.dir, |_| Ok(self.key.clone()))?;
        let tx = db.connection.transaction().map_err(storage_error)?;
        // Stage checkpoint recovery without consuming live draft copies.
        let (_, mailbox) = Database::stage_load(
            &tx,
            false,
            &plunder_core::Mailbox::new(vec![], now),
            now,
            limit,
        )?;
        self.select(&tx, &mailbox, path, now, limit)
    }

    pub fn scheduled(
        &self,
        store: &Store,
        folder: &Path,
        minutes: u32,
        time_ms: i64,
        now: SampleTime,
    ) -> io::Result<bool> {
        if minutes == 0 || !folder.is_absolute() || !folder.is_dir() {
            return Err(io::Error::other(
                "expected positive interval and absolute backup directory",
            ));
        }
        let slot = time_ms.div_euclid(i64::from(minutes) * 60000);
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.dir.canonicalize()?.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(self.scope.as_bytes());
        let tag = format!("{:x}", hash.finalize());
        let target = folder.join(format!("plunder-{}-{minutes}-{slot}.backup", &tag[..16]));
        if target.try_exists()? {
            return Ok(false);
        }
        // Caller holds the sole mailbox mutex across this synchronous snapshot.
        if self.scope == "all" {
            backup::sample_snapshot(
                &store.database.connection,
                &target,
                &self.key,
                now,
                store.max_bytes,
            )?;
        } else {
            self.select(
                &store.database.connection,
                &store.mailbox,
                &target,
                now,
                store.max_bytes,
            )?;
        }
        Ok(true)
    }

    fn select(
        &self,
        source: &Connection,
        mailbox: &plunder_core::Mailbox,
        path: &Path,
        now: SampleTime,
        limit: usize,
    ) -> io::Result<()> {
        let has = |name: &str| self.scope.split(',').any(|s| s == name);
        let stage = tempfile::tempdir()?;
        let mut db = Database::with_key(stage.path(), |_| Ok(self.key.clone()))?;
        let subset = mailbox.selected_backup(has("mail"), has("drafts"), has("settings"));
        db.load_or_seed(&subset, now, limit)?;
        let tx = db.connection.transaction().map_err(storage_error)?;
        if has("drafts") {
            copy(source, &tx, "recovery", "")?;
            copy(
                source,
                &tx,
                "outbox",
                "WHERE state NOT IN ('accepted','canceled','superseded')",
            )?;
            copy(
                source,
                &tx,
                "fake_receipts",
                "WHERE id IN (SELECT id FROM outbox WHERE state IN ('dispatching','uncertain'))",
            )?;
        }
        if has("mail") {
            for table in [
                "work_attachment_cache",
                "personal_attachment_cache",
                "body_access",
            ] {
                copy(source, &tx, table, "")?;
            }
        }
        if has("settings") {
            copy(source, &tx, "sample_smart_folders", "")?;
            copy(source, &tx, "search_options", "")?;
            copy(source, &tx, "offline", "")?;
            copy(source, &tx, "follow_up_preferences", "")?;
        }
        if has("plugins") {
            for table in ["follow_up_work", "follow_up_events", "follow_up_progress"] {
                copy(source, &tx, table, "")?;
            }
            let pending:bool=source.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='pending_follow_up_work')",[],|r|r.get(0)).map_err(storage_error)?;
            if pending {
                tx.execute_batch(
                    "CREATE TABLE pending_follow_up_work AS SELECT id,items,delivered FROM follow_up_work WHERE 0",
                )
                .map_err(storage_error)?;
                copy(source, &tx, "pending_follow_up_work", "")?;
            }
            tx.execute(
                "DELETE FROM sqlite_sequence WHERE name='follow_up_events'",
                [],
            )
            .map_err(storage_error)?;
            copy(
                source,
                &tx,
                "sqlite_sequence",
                "WHERE name='follow_up_events'",
            )?;
        }
        tx.commit().map_err(storage_error)?;
        drop(db);
        backup::archive_files(stage.path(), path, &self.key)
    }
}

// Table names and predicates come exclusively from the fixed groups above.
pub(super) fn copy(
    source: &Connection,
    target: &Connection,
    table: &str,
    filter: &str,
) -> io::Result<()> {
    let mut stmt = source
        .prepare(&format!("SELECT * FROM {table} {filter}"))
        .map_err(storage_error)?;
    let count = stmt.column_count();
    let params = vec!["?"; count].join(",");
    let mut insert = target
        .prepare(&format!("INSERT OR REPLACE INTO {table} VALUES({params})"))
        .map_err(storage_error)?;
    let mut rows = stmt.query([]).map_err(storage_error)?;
    while let Some(row) = rows.next().map_err(storage_error)? {
        let values = (0..count)
            .map(|i| row.get::<_, Value>(i))
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(unavailable)?;
        insert
            .execute(params_from_iter(values))
            .map_err(storage_error)?;
    }
    Ok(())
}

impl Store {
    pub fn restore_password(
        dir: &Path,
        archive: &Path,
        target: &Path,
        secret: &[u8],
        now: SampleTime,
        limit: usize,
    ) -> io::Result<()> {
        let key = password::key(dir, secret, false)?;
        let salt = std::fs::read(dir.join("password.salt"))?;
        backup::restore_with_salt(archive, target, &key, now, limit, Some(&salt), |_| Ok(()))
    }
}
