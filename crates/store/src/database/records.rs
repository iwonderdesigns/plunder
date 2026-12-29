//! One attached SQLCipher database per sample account. Schema names come
//! exclusively from AccountId. A single rollback-journal transaction spans
//! the registry, changed records, draft checkpoints and worker deliveries.
use super::{storage_error, unavailable};
use plunder_core::Mailbox;
use plunder_domain::AccountId;
use plunder_mail::Message;
use rusqlite::{Connection, Transaction};
use std::{fs::File, io, os::unix::fs::OpenOptionsExt, path::Path};

pub(super) const ACCOUNTS: [AccountId; 2] = [AccountId::Work, AccountId::Personal];

pub(super) fn attach(db: &Connection, profile: Option<(&Path, &str)>) -> io::Result<()> {
    let version: u32 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(storage_error)?;
    if version > super::migrations::CURRENT {
        return Err(io::Error::other("unsupported mailbox schema"));
    }
    db.execute_batch("PRAGMA foreign_keys=ON")
        .map_err(storage_error)?;
    if let Some((dir, _)) = profile {
        let mode: String = db
            .query_row("PRAGMA main.journal_mode", [], |r| r.get(0))
            .map_err(storage_error)?;
        if mode != "delete" {
            return Err(io::Error::other("unsupported mailbox journal mode"));
        }
        if (1..=2).contains(&version) {
            // The profile lock excludes writers. Reading user_version has
            // already recovered any hot journal. Copy ciphertext only.
            let mut source = File::open(dir.join("mail.sqlite"))?;
            // Estimate space for the copy, the rollback journal and the split
            // records. SQLITE_FULL still aborts the transaction if space changes.
            let space = rustix::fs::statvfs(dir)?;
            let available = space.f_bavail.saturating_mul(space.f_frsize);
            let needed = source
                .metadata()?
                .len()
                .saturating_mul(3)
                .saturating_add(128 * 1024);
            if available < needed {
                return Err(io::Error::new(
                    io::ErrorKind::StorageFull,
                    "insufficient space to upgrade mailbox",
                ));
            }
            let mut backup = tempfile::NamedTempFile::new_in(dir)?;
            io::copy(&mut source, &mut backup)?;
            backup.as_file().sync_all()?;
            backup
                .persist(dir.join("mail.before-v3.sqlite"))
                .map_err(|e| e.error)?;
            File::open(dir)?.sync_all()?;
        }
    }
    for account in ACCOUNTS {
        let name = account.as_str();
        if let Some((dir, key)) = profile {
            let path = dir.join(format!("{name}.sqlite"));
            match path.symlink_metadata() {
                Ok(meta) if meta.is_file() && (version < 3 || meta.len() > 0) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound && version < 3 => {
                    File::options()
                        .create_new(true)
                        .write(true)
                        .mode(0o600)
                        .open(&path)?;
                }
                _ => return Err(io::Error::other("missing or invalid account database")),
            }
            let file = path
                .to_str()
                .ok_or_else(|| io::Error::other("invalid profile path"))?;
            db.execute(&format!("ATTACH DATABASE ?1 AS {name} KEY ?2"), (file, key))
                .map_err(storage_error)?;
            let mode: String = db
                .query_row(&format!("PRAGMA {name}.journal_mode"), [], |r| r.get(0))
                .map_err(storage_error)?;
            if mode != "delete" {
                return Err(io::Error::other("unsupported account journal mode"));
            }
            db.execute_batch(&format!("PRAGMA {name}.synchronous=FULL"))
                .map_err(storage_error)?;
        } else {
            db.execute_batch(&format!("ATTACH DATABASE ':memory:' AS {name}"))
                .map_err(storage_error)?;
        }
    }
    Ok(())
}

pub(super) fn split(tx: &Transaction<'_>) -> io::Result<()> {
    let bytes: Vec<u8> = tx
        .query_row("SELECT data FROM mailbox WHERE id=1", [], |r| r.get(0))
        .map_err(storage_error)?;
    let mailbox: Mailbox = serde_json::from_slice(&bytes).map_err(unavailable)?;
    tx.execute_batch("CREATE TABLE account_state (account TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL);").map_err(storage_error)?;
    for account in ACCOUNTS {
        let name = account.as_str();
        let empty: bool = tx
            .query_row(
                &format!("SELECT NOT EXISTS(SELECT 1 FROM {name}.sqlite_schema)"),
                [],
                |r| r.get(0),
            )
            .map_err(storage_error)?;
        if !empty {
            return Err(io::Error::other("unexpected existing account data"));
        }
        tx.execute_batch(&format!(
            "CREATE TABLE {name}.messages (
                id INTEGER PRIMARY KEY, provider_id TEXT UNIQUE,
                rank INTEGER NOT NULL UNIQUE, data BLOB NOT NULL);
             CREATE TABLE {name}.identity (account TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL);
             INSERT INTO {name}.identity VALUES('{name}', 0);
             INSERT INTO main.account_state VALUES('{name}', 0);
             PRAGMA {name}.user_version=1;"
        ))
        .map_err(storage_error)?;
    }
    for (index, row) in mailbox.messages().iter().enumerate() {
        insert(tx, row, -(index as i64))?;
    }
    tx.execute_batch("ALTER TABLE mailbox ADD COLUMN record_count INTEGER NOT NULL DEFAULT 0")
        .map_err(storage_error)?;
    tx.execute(
        "UPDATE mailbox SET data=?1, record_count=?2 WHERE id=1",
        (
            serde_json::to_vec(&mailbox.metadata()).map_err(unavailable)?,
            mailbox.messages().len(),
        ),
    )
    .map_err(storage_error)?;
    Ok(())
}

fn insert(tx: &Transaction<'_>, row: &Message, rank: i64) -> io::Result<()> {
    let name = row.key.account_id.as_str();
    tx.prepare_cached(&format!(
        "INSERT INTO {name}.messages(id,provider_id,rank,data) VALUES(?1,?2,?3,?4)"
    ))
    .map_err(storage_error)?
    .execute((
        row.key.id,
        &row.provider_id,
        rank,
        serde_json::to_vec(row).map_err(unavailable)?,
    ))
    .map_err(storage_error)?;
    Ok(())
}

// Initial positions are nonpositive. Each new delivery or saved draft gets
// its commit revision as a positive rank, so no other row needs to move.
pub(super) fn write(
    tx: &Transaction<'_>,
    row: &Message,
    new: bool,
    front: bool,
    revision: u32,
) -> io::Result<()> {
    let name = row.key.account_id.as_str();
    // Detect an account file restored independently of its registry, even
    // when an edit left both the row count and the display order unchanged.
    for schema in ["main.account_state".to_owned(), format!("{name}.identity")] {
        let count = tx
            .execute(
                &format!("UPDATE {schema} SET revision=?1 WHERE account=?2"),
                (revision, name),
            )
            .map_err(storage_error)?;
        if count != 1 {
            return Err(io::Error::other("missing account identity"));
        }
    }
    if new {
        insert(tx, row, i64::from(revision))?;
        super::headers::write(tx, row)?;
        return super::search::index(tx, row, i64::from(revision));
    }
    let rank = tx
        .query_row(
            &format!("SELECT rank FROM {name}.messages WHERE id=?1"),
            [row.key.id],
            |r| r.get(0),
        )
        .map_err(storage_error)?;
    let rank = if front {
        // Promotion changes the FTS rowid. Retire the old hit in the same
        // transaction as the header and message, even on a failed edit.
        tx.execute(&format!("DELETE FROM {name}.search WHERE rowid=?1"), [rank])
            .map_err(storage_error)?;
        i64::from(revision)
    } else {
        rank
    };
    let sql = format!(
        "UPDATE {name}.messages SET data=?1,rank=?2
                       WHERE id=?3 AND provider_id IS ?4"
    );
    let bytes = serde_json::to_vec(row).map_err(unavailable)?;
    let count = tx
        .execute(&sql, (bytes, rank, row.key.id, &row.provider_id))
        .map_err(storage_error)?;
    if count != 1 {
        return Err(io::Error::other("missing message record"));
    }
    super::headers::write(tx, row)?;
    super::search::index(tx, row, rank)
}

pub(super) fn add_attachment_cache(tx: &Transaction<'_>) -> io::Result<()> {
    for account in ACCOUNTS {
        let name = account.as_str();
        tx.execute_batch(&format!(
            "CREATE TABLE {name}.attachment_cache (
                message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
                part INTEGER NOT NULL,
                revision INTEGER NOT NULL,
                data BLOB NOT NULL CHECK(length(data) BETWEEN 1 AND 1048576),
                PRIMARY KEY(message, part));"
        ))
        .map_err(storage_error)?;
    }
    Ok(())
}

pub(super) fn read(db: &Connection, count: usize, revision: u32) -> io::Result<Vec<Message>> {
    let mut rows = Vec::new();
    for account in ACCOUNTS {
        let name = account.as_str();
        let version: u32 = db
            .query_row(&format!("PRAGMA {name}.user_version"), [], |r| r.get(0))
            .map_err(storage_error)?;
        db.prepare(&format!(
            "SELECT message,part,revision,data FROM {name}.attachment_cache LIMIT 0"
        ))
        .map_err(storage_error)?;
        let check: String = db
            .query_row(&format!("PRAGMA {name}.quick_check(1)"), [], |r| r.get(0))
            .map_err(storage_error)?;
        let matching: bool = db.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {name}.identity JOIN main.account_state USING(account,revision)
                      WHERE account=?1 AND revision<=?2)"),(name,revision),|r|r.get(0)
        ).map_err(storage_error)?;
        if version != 1 || check != "ok" || !matching {
            return Err(io::Error::other("invalid account database"));
        }
        let mut statement = db
            .prepare(&format!(
                "SELECT m.id,m.provider_id,m.rank,m.data FROM {name}.messages m JOIN {name}.headers h ON h.id=m.id"
            ))
            .map_err(storage_error)?;
        let mut records = statement.query([]).map_err(storage_error)?;
        while let Some(record) = records.next().map_err(storage_error)? {
            let bytes: Vec<u8> = record.get(3).map_err(storage_error)?;
            let row: Message = serde_json::from_slice(&bytes).map_err(unavailable)?;
            let rank: i64 = record.get(2).map_err(storage_error)?;
            if row.key.account_id != account
                || row.key.id != record.get::<_, u32>(0).map_err(storage_error)?
                || row.provider_id != record.get::<_, Option<String>>(1).map_err(storage_error)?
                || rank > i64::from(revision)
            {
                return Err(io::Error::other("inconsistent message record"));
            }
            rows.push((rank, row));
        }
    }
    rows.sort_unstable_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    if rows.len() != count || rows.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(io::Error::other("inconsistent message list"));
    }
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}
