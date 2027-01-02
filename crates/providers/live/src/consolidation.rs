//! Import the old connected file while the provider lock excludes every
//! other worker. The sample service can keep reading its own tables.
use super::*;
use plunder_store::migration_source;
use rusqlite::config::DbConfig;
use std::fs::File;

impl Profile {
    pub(super) fn shared(dir: &Path, key: &[u8]) -> Result<Self> {
        let db = plunder_store::provider_connection(
            dir,
            key,
            plunder_fake::messages,
            plunder_fake::NOW,
            plunder_ipc::MAX_PAYLOAD,
        )
        .map_err(storage)?;
        Self::init(db, dir.to_str().ok_or(Error::Storage)?.to_owned())
    }

    pub(super) fn import_connected(&mut self, path: &Path, key: &[u8]) -> Result<()> {
        let identity = migration_source(path).map_err(storage)?;
        if self.credentials_installed()? {
            return self.verify_import(path);
        }
        // Derive an allowlist from the provider schema alone. Never install
        // triggers or execute SQL supplied by the source database.
        let schema = Self::init(Connection::open_in_memory()?, String::new())?;
        let mut tables = schema
            .db
            .prepare(
                "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tables.push("retired_credentials".into());
        let pass = Zeroizing::new(auth::encode(key));
        self.db.execute(
            "ATTACH DATABASE ? AS previous KEY ?",
            (path.to_str().ok_or(Error::Storage)?, pass.as_str()),
        )?;
        if self
            .db
            .query_row("PRAGMA previous.quick_check(1)", [], |r| {
                r.get::<_, String>(0)
            })?
            != "ok"
        {
            return Err(Error::Storage);
        }
        // Refuse a newer or unrelated source instead of discarding tables
        // that this build cannot represent.
        let source_tables=self.db.prepare("SELECT name FROM previous.sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")?
            .query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        if source_tables.len() != tables.len()
            || source_tables.iter().any(|name| !tables.contains(name))
        {
            return Err(Error::Storage);
        }
        // Preserve exact generations, queued sends and grants. Replaying the
        // ordinary INSERT triggers would rotate or invalidate those records.
        self.db
            .set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "PRAGMA defer_foreign_keys=ON; CREATE TABLE retired_credentials(id TEXT PRIMARY KEY);",
        )?;
        for table in tables {
            tx.execute(
                &format!("INSERT INTO main.{table} SELECT * FROM previous.{table}"),
                [],
            )?;
        }
        // Do not let imported sequences overwrite sample counters.
        for table in ["activity", "after_send", "reminder_history"] {
            tx.execute("DELETE FROM main.sqlite_sequence WHERE name=?", [table])?;
            tx.execute("INSERT INTO main.sqlite_sequence SELECT * FROM previous.sqlite_sequence WHERE name=?",[table])?;
        }
        tx.execute_batch("CREATE TABLE connected_import(source TEXT NOT NULL)")?;
        tx.execute("INSERT INTO connected_import VALUES(?)", [identity])?;
        if tx.prepare("PRAGMA main.foreign_key_check")?.exists([])? {
            return Err(Error::Storage);
        }
        tx.commit()?;
        self.db
            .set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, true)?;
        self.db.execute_batch("DETACH DATABASE previous")?;
        Ok(())
    }

    fn verify_import(&self, path: &Path) -> Result<()> {
        let expected: String =
            self.db
                .query_row("SELECT source FROM connected_import", [], |r| r.get(0))?;
        if migration_source(path).map_err(storage)? != expected {
            return Err(Error::Storage);
        }
        Ok(())
    }

    pub(super) fn publish(&self, dir: &Path, existing: bool) -> Result<()> {
        let marker = dir.join("connected.profile");
        if !marker.try_exists().map_err(storage)? {
            File::create_new(marker)
                .and_then(|f| f.sync_all())
                .map_err(storage)?;
            File::open(dir)
                .and_then(|f| f.sync_all())
                .map_err(storage)?;
        }
        if existing {
            let path = dir.join("readonly.sqlite");
            self.verify_import(&path)?;
            std::fs::remove_file(path).map_err(storage)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_mail_preserves_connected_state_and_separates_sample_tables() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let key = [3; 32];
        let path = dir.join("readonly.sqlite");
        let mut old = Profile::open_keyed(&path, String::new(), &key).unwrap();
        old.db
            .execute_batch(
                r#"
            INSERT INTO accounts VALUES('lab','"Gmail"','lab@example.invalid','connected');
            INSERT INTO account_secrets VALUES('lab','synthetic-private');
            INSERT INTO headers VALUES('lab','42',1,'sender','private',1,'[]');
            INSERT INTO local_drafts VALUES('lab','d',1,'saved','recovery',1);
            INSERT INTO smart_folders VALUES('lab','Saved','private',0);
        "#,
            )
            .unwrap();
        let generation = old.generation("lab").unwrap();
        old.install_credentials(false).unwrap();
        drop(old);
        let mut p = Profile::shared(dir, &key).unwrap();
        p.db.execute_batch("INSERT INTO sample_smart_folders VALUES('Saved','sample')")
            .unwrap();
        assert!(p.import_connected(&path, &[4; 32]).is_err());
        drop(p);
        let mut p = Profile::shared(dir, &key).unwrap();
        p.import_connected(&path, &key).unwrap();
        drop(p);
        let mut p = Profile::shared(dir, &key).unwrap();
        p.import_connected(&path, &key).unwrap();
        p.publish(dir, true).unwrap();
        assert_eq!(p.generation("lab").unwrap(), generation);
        assert_eq!(p.account_secret("lab").unwrap(), "synthetic-private");
        assert_eq!(
            p.db.query_row("SELECT recovery FROM local_drafts", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "recovery"
        );
        assert_eq!(
            p.db.query_row("SELECT query FROM smart_folders", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "private"
        );
        assert_eq!(
            p.db.query_row("SELECT expression FROM sample_smart_folders", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "sample"
        );
        assert!(has_connected_mail(dir));
        for name in ["work.sqlite", "personal.sqlite", "readonly.sqlite"] {
            assert!(!dir.join(name).exists());
        }
        std::fs::write(&path, b"replacement").unwrap();
        assert!(p.publish(dir, true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
        let bytes = std::fs::read(dir.join("mail.sqlite")).unwrap();
        assert!(!bytes.windows(17).any(|w| w == b"synthetic-private"));
    }
}
