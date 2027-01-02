//! Account tables share the profile database. Their prefixes come
//! exclusively from AccountId. A single rollback-journal transaction spans
//! the registry, changed records, draft checkpoints and worker deliveries.
use super::{migration_source, storage_error, unavailable};
use plunder_core::Mailbox;
use plunder_domain::AccountId;
use plunder_mail::Message;
use rusqlite::{Connection, Transaction};
use std::{fs::File, io, path::Path};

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
    // Versions 3–13 kept each account in a separate encrypted file.
    if let Some((dir, key)) = profile
        && (3..14).contains(&version)
        && !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='work_messages')",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(storage_error)?
    {
        for account in ACCOUNTS {
            let name = account.as_str();
            let path = dir.join(format!("{name}.sqlite"));
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || meta.len() == 0 {
                return Err(io::Error::other("invalid account database"));
            }
            db.execute(
                &format!("ATTACH DATABASE ?1 AS {name} KEY ?2"),
                (
                    path.to_str()
                        .ok_or_else(|| io::Error::other("invalid profile path"))?,
                    key,
                ),
            )
            .map_err(storage_error)?;
            let check: String = db
                .query_row(&format!("PRAGMA {name}.quick_check(1)"), [], |r| r.get(0))
                .map_err(storage_error)?;
            let schema: u32 = db
                .query_row(&format!("PRAGMA {name}.user_version"), [], |r| r.get(0))
                .map_err(storage_error)?;
            if check != "ok" || schema != 1 {
                return Err(io::Error::other("invalid account database"));
            }
        }
    }
    Ok(())
}

fn create_tables(tx: &Transaction<'_>, name: &str) -> io::Result<()> {
    tx.execute_batch(&format!("CREATE TABLE {name}_messages (
        id INTEGER PRIMARY KEY, provider_id TEXT UNIQUE,
        rank INTEGER NOT NULL UNIQUE, data BLOB NOT NULL);
        CREATE TABLE {name}_identity (account TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL);")).map_err(storage_error)
}

pub(super) fn consolidate(tx: &Transaction<'_>, version: u32) -> io::Result<()> {
    if tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='work_messages')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(storage_error)?
    {
        return Ok(());
    }
    tx.execute_batch(
        "CREATE TABLE retired_accounts(account TEXT PRIMARY KEY, source TEXT NOT NULL)",
    )
    .map_err(storage_error)?;
    for account in ACCOUNTS {
        let name = account.as_str();
        let path: String = tx
            .query_row(
                "SELECT file FROM pragma_database_list WHERE name=?",
                [name],
                |r| r.get(0),
            )
            .map_err(storage_error)?;
        tx.execute(
            "INSERT INTO retired_accounts VALUES(?,?)",
            (name, migration_source(Path::new(&path))?),
        )
        .map_err(storage_error)?;
        create_tables(tx, name)?;
        tx.execute_batch(&format!(
            "INSERT INTO {name}_messages SELECT * FROM {name}.messages;
            INSERT INTO {name}_identity SELECT * FROM {name}.identity;"
        ))
        .map_err(storage_error)?;
    }
    if version >= 4 {
        add_attachment_cache(tx)?;
    }
    if version >= 5 {
        super::headers::create(tx)?;
    }
    if version >= 10 {
        super::migrations::documents(tx)?;
    }
    for account in ACCOUNTS {
        let name = account.as_str();
        if version >= 4 {
            tx.execute_batch(&format!(
                "INSERT INTO {name}_attachment_cache SELECT * FROM {name}.attachment_cache"
            ))
            .map_err(storage_error)?;
        }
        if version >= 10 {
            tx.execute_batch(&format!(
                "INSERT INTO {name}_document_text SELECT * FROM {name}.document_text"
            ))
            .map_err(storage_error)?;
        }
    }
    if version >= 7 {
        tx.execute_batch("ALTER TABLE after_send RENAME TO sample_after_send")
            .map_err(storage_error)?;
    }
    if version >= 10 {
        tx.execute_batch("ALTER TABLE smart_folders RENAME TO sample_smart_folders")
            .map_err(storage_error)?;
    }
    Ok(())
}

// The transaction above has committed. Never take a file path from a
// database row, even when opening a restored archive.
pub(super) fn retire_files(db: &Connection) -> io::Result<()> {
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='retired_accounts')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(storage_error)?
    {
        return Ok(());
    }
    let dir = db
        .path()
        .and_then(|path| Path::new(path).parent())
        .ok_or_else(|| unavailable(()))?;
    for account in ACCOUNTS {
        let name = account.as_str();
        if db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_database_list WHERE name=?)",
                [name],
                |r| r.get::<_, bool>(0),
            )
            .map_err(storage_error)?
        {
            db.execute_batch(&format!("DETACH DATABASE {name}"))
                .map_err(storage_error)?;
        }
        let file = dir.join(format!("{name}.sqlite"));
        if file.try_exists()? {
            let expected: String = db
                .query_row(
                    "SELECT source FROM retired_accounts WHERE account=?",
                    [name],
                    |r| r.get(0),
                )
                .map_err(storage_error)?;
            if migration_source(&file)? != expected {
                return Err(io::Error::other("account file changed after import"));
            }
            std::fs::remove_file(&file)?;
        }
    }
    db.execute_batch("DROP TABLE retired_accounts")
        .map_err(storage_error)
}

pub(super) fn split(tx: &Transaction<'_>) -> io::Result<()> {
    let bytes: Vec<u8> = tx
        .query_row("SELECT data FROM mailbox WHERE id=1", [], |r| r.get(0))
        .map_err(storage_error)?;
    let mailbox: Mailbox = serde_json::from_slice(&bytes).map_err(unavailable)?;
    tx.execute_batch("CREATE TABLE account_state (account TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL);").map_err(storage_error)?;
    for account in ACCOUNTS {
        let name = account.as_str();
        create_tables(tx, name)?;
        tx.execute_batch(&format!(
            "INSERT INTO {name}_identity VALUES('{name}',0);
            INSERT INTO account_state VALUES('{name}',0);"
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
        "INSERT INTO {name}_messages(id,provider_id,rank,data) VALUES(?1,?2,?3,?4)"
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
    for schema in ["main.account_state".to_owned(), format!("{name}_identity")] {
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
            &format!("SELECT rank FROM {name}_messages WHERE id=?1"),
            [row.key.id],
            |r| r.get(0),
        )
        .map_err(storage_error)?;
    let rank = if front {
        // Promotion changes the FTS rowid. Retire the old hit in the same
        // transaction as the header and message, even on a failed edit.
        tx.execute(&format!("DELETE FROM {name}_search WHERE rowid=?1"), [rank])
            .map_err(storage_error)?;
        i64::from(revision)
    } else {
        rank
    };
    let sql = format!(
        "UPDATE {name}_messages SET data=?1,rank=?2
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
            "CREATE TABLE {name}_attachment_cache (
                message INTEGER NOT NULL REFERENCES {name}_messages(id) ON DELETE CASCADE,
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
        db.prepare(&format!(
            "SELECT message,part,revision,data FROM {name}_attachment_cache LIMIT 0"
        ))
        .map_err(storage_error)?;
        let matching: bool = db.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {name}_identity JOIN main.account_state USING(account,revision)
                      WHERE account=?1 AND revision<=?2)"),(name,revision),|r|r.get(0)
        ).map_err(storage_error)?;
        if !matching {
            return Err(io::Error::other("invalid account database"));
        }
        let mut statement = db
            .prepare(&format!(
                "SELECT m.id,m.provider_id,m.rank,m.data FROM {name}_messages m JOIN {name}_headers h ON h.id=m.id"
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
