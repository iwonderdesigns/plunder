//! Only the profile key belongs in the OS store. Older profiles have a
//! separate connected key and one or two sign-in items per account.
use super::*;

fn old_entry(namespace: &str, id: &str) -> plunder_secrets::Result<Secret> {
    if id.is_empty() {
        Secret::new(Service::ConnectedMailbox, namespace)
    } else {
        Secret::new(Service::Account, &format!("{namespace}/{id}"))
    }
}

impl Profile {
    pub(super) fn account_secret(&self, a: &str) -> Result<String> {
        Ok(self
            .db
            .query_row("SELECT secret FROM account_secrets WHERE a=?", [a], |row| {
                row.get(0)
            })?)
    }

    pub(super) fn open(dir: &Path) -> Result<Self> {
        let dir = dir.canonicalize().map_err(storage)?;
        let namespace = dir.to_str().ok_or(Error::Storage)?;
        let key = plunder_secrets::profile_key(&dir, true).map_err(storage)?;
        let path = dir.join("readonly.sqlite");
        let existing = path.try_exists().map_err(storage)?;
        let mut profile = Self::shared(&dir, &key)?;
        if existing && !profile.credentials_installed()? {
            if !path.symlink_metadata().map_err(storage)?.is_file()
                || path.metadata().map_err(storage)?.len() == 0
            {
                return Err(Error::Storage);
            }
            let db = Self::upgrade_key(&path, &key, || {
                old_entry(namespace, "")
                    .and_then(|e| e.read_old())
                    .map_err(storage)
            })?;
            let mut old = Self::init(db, namespace.to_owned())?;
            old.install_credentials(true)?;
            drop(old);
            profile.import_connected(&path, &key)?;
        } else {
            profile.install_credentials(false)?;
        }
        profile.publish(&dir, existing)?;
        Ok(profile)
    }

    pub(super) fn credentials_installed(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='retired_credentials')",
            [],
            |r| r.get(0),
        )?)
    }

    pub(super) fn install_credentials(&mut self, existing: bool) -> Result<()> {
        let namespace = self.namespace.clone();
        self.migrate_credentials(
            existing,
            |id| match old_entry(&namespace, id).and_then(|e| e.get_text()) {
                Ok(text) => Ok(Some(Zeroizing::new(text))),
                Err(plunder_secrets::Error::NoEntry) => Ok(None),
                Err(_) => Err(Error::Storage),
            },
            |id| {
                matches!(
                    old_entry(&namespace, id).and_then(|e| e.delete()),
                    Ok(()) | Err(plunder_secrets::Error::NoEntry)
                )
            },
        )
    }

    fn upgrade_key(
        path: &Path,
        key: &[u8],
        previous: impl FnOnce() -> Result<Zeroizing<Vec<u8>>>,
    ) -> Result<Connection> {
        let check =
            |db: &Connection| db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()));
        let current = || -> Result<Option<Connection>> {
            let db = Self::keyed_connection(path, key)?;
            match check(&db) {
                Ok(()) => Ok(Some(db)),
                Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::NotADatabase) => {
                    Ok(None)
                }
                Err(_) => Err(Error::Storage),
            }
        };
        if let Some(db) = current()? {
            return Ok(db);
        }
        // Reader and sync processes can encounter the old file together.
        // Recheck after acquiring the lock in case the other one upgraded it.
        let lock = std::fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("upgrade.lock"))
            .map_err(storage)?;
        lock.lock().map_err(storage)?;
        if let Some(db) = current()? {
            return Ok(db);
        }
        let old = previous()?;
        if old.len() != 32 {
            return Err(Error::Storage);
        }
        let db = Self::keyed_connection(path, &old)?;
        check(&db)?;
        let pass = Zeroizing::new(auth::encode(key));
        db.pragma_update(None, "rekey", pass.as_str())?;
        drop(db);
        // Never retire the old key on the strength of PRAGMA success alone.
        let db = Self::keyed_connection(path, key)?;
        check(&db)?;
        Ok(db)
    }

    fn migrate_credentials(
        &mut self,
        existing: bool,
        mut read: impl FnMut(&str) -> Result<Option<Zeroizing<String>>>,
        mut remove: impl FnMut(&str) -> bool,
    ) -> Result<()> {
        if !self.credentials_installed()? {
            let tx = self
                .db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='retired_credentials')",
                [],
                |r| r.get::<_, bool>(0),
            )? {
                tx.execute("CREATE TABLE retired_credentials(id TEXT PRIMARY KEY)", [])?;
                if existing {
                    tx.execute("INSERT INTO retired_credentials VALUES('')", [])?;
                    let mut query = tx.prepare(
                        "SELECT alias, 0 FROM accounts WHERE status!='disconnected'
                        UNION ALL SELECT a, 1 FROM senders WHERE host IS NOT NULL",
                    )?;
                    for row in query
                        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?
                    {
                        let (a, smtp) = row?;
                        let id = if smtp { format!("{a}/smtp") } else { a.clone() };
                        if let Some(value) = read(&id)? {
                            tx.execute(
                                if smtp {
                                    "INSERT INTO smtp_secrets VALUES(?,?)"
                                } else {
                                    "INSERT INTO account_secrets VALUES(?,?)"
                                },
                                params![a, value.as_str()],
                            )?;
                            tx.execute("INSERT INTO retired_credentials VALUES(?)", [id])?;
                        }
                    }
                }
            }
            tx.commit()?;
        }
        // A crash or denied deletion retries cleanup only, never importing
        // stale credentials over a later reauthorization or disconnect.
        let pending = self
            .db
            .prepare("SELECT id FROM retired_credentials")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in pending {
            if remove(&id) {
                self.db
                    .execute("DELETE FROM retired_credentials WHERE id=?", [id])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(p: &Profile) {
        p.db.execute_batch(
            r#"
            INSERT INTO accounts VALUES('lab','"Gmail"','lab@example.invalid','connected');
            INSERT INTO edit_grants VALUES('lab');
            INSERT INTO senders VALUES('lab','lab@example.invalid','smtp.example.invalid','lab');
        "#,
        )
        .unwrap();
    }

    #[test]
    fn upgrade_reopens_before_cleanup_and_never_reimports() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("readonly.sqlite");
        let old = Profile::open_keyed(&path, String::new(), &[1; 32]).unwrap();
        seed(&old);
        drop(old);
        assert!(Profile::upgrade_key(&path, &[2; 32], || Err(Error::Storage)).is_err());
        let db = Profile::upgrade_key(&path, &[2; 32], || Ok(Zeroizing::new(vec![1; 32]))).unwrap();
        let mut p = Profile::init(db, String::new()).unwrap();
        let read = |id: &str| Ok(Some(Zeroizing::new(format!("synthetic-{id}"))));
        assert_eq!(
            p.migrate_credentials(
                true,
                |id| if id == "lab/smtp" {
                    Err(Error::Storage)
                } else {
                    read(id)
                },
                |_| panic!("deleted before commit")
            ),
            Err(Error::Storage)
        );
        assert!(p.account_secret("lab").is_err());
        let mut removed = vec![];
        p.migrate_credentials(true, read, |id| {
            removed.push(id.to_owned());
            id != "lab"
        })
        .unwrap();
        removed.sort();
        assert_eq!(removed, ["", "lab", "lab/smtp"]);
        drop(p);
        assert!(Profile::open_keyed(&path, String::new(), &[1; 32]).is_err());
        let db = Profile::upgrade_key(&path, &[2; 32], || panic!("requested old key")).unwrap();
        let mut p = Profile::init(db, String::new()).unwrap();
        assert_eq!(p.account_secret("lab").unwrap(), "synthetic-lab");
        assert_eq!(
            p.db.query_row("SELECT secret FROM smtp_secrets", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "synthetic-lab/smtp"
        );
        for _ in 0..3 {
            p.ticket("lab").unwrap();
        }
        p.forget("lab", false).unwrap();
        p.migrate_credentials(
            true,
            |_| panic!("read obsolete credential"),
            |id| {
                assert_eq!(id, "lab");
                true
            },
        )
        .unwrap();
        p.migrate_credentials(true, |_| panic!(), |_| panic!())
            .unwrap();
        assert!(p.account_secret("lab").is_err());
        assert_eq!(
            p.db.query_row("SELECT count(*) FROM smtp_secrets", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(
            !std::fs::read(path)
                .unwrap()
                .windows(13)
                .any(|w| w == b"synthetic-lab")
        );
    }

    #[test]
    fn simultaneous_opens_only_migrate_one_key() {
        use std::sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        };
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("readonly.sqlite");
        let old = Profile::open_keyed(&path, String::new(), &[1; 32]).unwrap();
        seed(&old);
        drop(old);
        let reads = AtomicUsize::new(0);
        let start = Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    start.wait();
                    let db = Profile::upgrade_key(&path, &[2; 32], || {
                        reads.fetch_add(1, Ordering::Relaxed);
                        Ok(Zeroizing::new(vec![1; 32]))
                    })
                    .unwrap();
                    assert_eq!(
                        db.query_row("SELECT alias FROM accounts", [], |r| r.get::<_, String>(0))
                            .unwrap(),
                        "lab"
                    );
                });
            }
        });
        assert_eq!(reads.into_inner(), 1);
    }

    #[test]
    fn new_profiles_never_request_legacy_items_and_sender_changes_drop_smtp_only() {
        let mut p = Profile::init(Connection::open_in_memory().unwrap(), String::new()).unwrap();
        p.migrate_credentials(false, |_| panic!(), |_| panic!())
            .unwrap();
        seed(&p);
        p.db.execute_batch(
            "INSERT INTO account_secrets VALUES('lab','synthetic');
            INSERT INTO smtp_secrets VALUES('lab','synthetic-smtp');
            INSERT OR REPLACE INTO senders VALUES('lab','lab@example.invalid',NULL,NULL);",
        )
        .unwrap();
        p.migrate_credentials(true, |_| panic!(), |_| panic!())
            .unwrap();
        assert_eq!(p.account_secret("lab").unwrap(), "synthetic");
        assert_eq!(
            p.db.query_row("SELECT count(*) FROM smtp_secrets", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        p.forget("lab", true).unwrap();
        assert!(p.account_secret("lab").is_err());
    }
}
