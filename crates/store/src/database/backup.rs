//! Offline snapshot. The archive contains only SQLCipher files, framed in a
//! fixed order. Authenticate the entire set before SQLite sees any input.
use super::{Database, migrations, storage_error, unavailable};
use crate::Store;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use plunder_mail::SampleTime;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use sha2::Sha256;
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub(super) const LEGACY_FILES: [&str; 3] = ["mail.sqlite", "work.sqlite", "personal.sqlite"];
pub(super) const LEGACY_MAGIC: &[u8; 8] = b"PLUNDR01";
const MAGIC: &[u8; 8] = b"PLUNDR02";
const MAX_FILE: u64 = 256 * 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::other("invalid backup or incorrect profile key")
}

pub(super) fn authenticator(key: &[u8], magic: &[u8]) -> Hmac<Sha256> {
    let mut derived = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(None, key)
        .expand(b"Plunder preview backup v1", derived.as_mut())
        .unwrap();
    let mut mac = Hmac::new_from_slice(derived.as_ref()).unwrap();
    mac.update(magic);
    mac
}

pub(super) fn transfer(
    input: &mut File,
    output: &mut File,
    mut len: u64,
    mac: &mut Hmac<Sha256>,
) -> io::Result<()> {
    if !(1..=MAX_FILE).contains(&len) {
        return Err(io::Error::other("invalid or oversized backup entry"));
    }
    mac.update(&len.to_le_bytes());
    let mut buf = [0; 32768];
    while len > 0 {
        let n = len.min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..n])?;
        mac.update(&buf[..n]);
        output.write_all(&buf[..n])?;
        len -= n as u64;
    }
    Ok(())
}

fn destination(path: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    let target = parent.join(path.file_name().ok_or_else(invalid)?);
    match target.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((parent, target)),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::other("destination already exists")),
    }
}

impl Store {
    pub fn backup(dir: &Path, archive: &Path, now: SampleTime, limit: usize) -> io::Result<()> {
        if !dir.join("mail.sqlite").is_file() {
            return Err(io::Error::other("no saved mailbox to back up"));
        }
        let key = Database::profile_key(dir, false)?;
        snapshot(dir, archive, &key, now, limit)
    }

    pub fn restore_backup(
        dir: &Path,
        archive: &Path,
        target: &Path,
        now: SampleTime,
        limit: usize,
    ) -> io::Result<()> {
        let key = Database::profile_key(dir, false)?;
        restore(archive, target, &key, now, limit, |path| {
            let entry = Database::credential(path)?;
            match entry.get() {
                Err(plunder_secrets::Error::NoEntry) => entry.set(&key).map_err(unavailable),
                Ok(bytes) => {
                    if bytes.as_slice() == key.as_slice() {
                        Ok(())
                    } else {
                        Err(io::Error::other("destination credential already in use"))
                    }
                }
                _ => Err(io::Error::other(
                    "destination credential unavailable or already in use",
                )),
            }
        })
    }
}

pub(super) fn snapshot(
    dir: &Path,
    archive: &Path,
    key: &[u8],
    now: SampleTime,
    limit: usize,
) -> io::Result<()> {
    let mut db = Database::with_key(dir, |fresh| {
        if fresh {
            return Err(io::Error::other("no saved mailbox to back up"));
        }
        Ok(Zeroizing::new(key.to_vec()))
    })?;
    let version: u32 = db
        .connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(storage_error)?;
    if version != migrations::CURRENT {
        return Err(io::Error::other(
            "open the mailbox with the current service before backup",
        ));
    }
    // Validate startup recovery without consuming live checkpoints. The
    // profile lock stays held while copying the sample tables.
    let tx = db.connection.transaction().map_err(storage_error)?;
    Database::stage_load(
        &tx,
        false,
        &plunder_core::Mailbox::new(vec![], now),
        now,
        limit,
    )?;
    tx.rollback().map_err(storage_error)?;
    sample_snapshot(&db.connection, archive, key, now, limit)
}

// Never archive the shared file directly. Build a fresh encrypted database
// from a fixed list so neither connected rows nor their free pages can leak.
pub(super) fn sample_snapshot(
    source: &rusqlite::Connection,
    archive: &Path,
    key: &[u8],
    now: SampleTime,
    limit: usize,
) -> io::Result<()> {
    use super::selection::copy;
    let stage = tempfile::tempdir()?;
    let mut db = Database::with_key(stage.path(), |_| Ok(Zeroizing::new(key.to_vec())))?;
    db.load_or_seed(&plunder_core::Mailbox::new(vec![], now), now, limit)?;
    let tx = db.connection.transaction().map_err(storage_error)?;
    for table in [
        "mailbox",
        "recovery",
        "account_state",
        "work_identity",
        "personal_identity",
        "work_messages",
        "personal_messages",
        "work_headers",
        "personal_headers",
        "work_attachment_cache",
        "personal_attachment_cache",
        "work_document_text",
        "personal_document_text",
        "offline",
        "body_access",
        "search_options",
        "search_history",
        "sample_smart_folders",
        "outbox",
        "fake_receipts",
        "sample_after_send",
        "follow_up_work",
        "follow_up_preferences",
        "follow_up_events",
        "follow_up_progress",
    ] {
        copy(source, &tx, table, "")?;
    }
    if source
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='pending_follow_up_work')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(storage_error)?
    {
        tx.execute_batch("CREATE TABLE pending_follow_up_work AS SELECT id,items,delivered FROM follow_up_work WHERE 0").map_err(storage_error)?;
        copy(source, &tx, "pending_follow_up_work", "")?;
    }
    tx.execute_batch(
        "DROP TABLE work_search; DROP TABLE personal_search; DELETE FROM sqlite_sequence",
    )
    .map_err(storage_error)?;
    copy(
        source,
        &tx,
        "sqlite_sequence",
        "WHERE name IN ('search_history','follow_up_events')",
    )?;
    tx.commit().map_err(storage_error)?;
    drop(db);
    archive_files(stage.path(), archive, key)
}

pub(super) fn archive_files(dir: &Path, archive: &Path, key: &[u8]) -> io::Result<()> {
    let (parent, target) = destination(archive)?;
    publish(&parent, &target, |out| {
        let mut mac = authenticator(key, MAGIC);
        out.write_all(MAGIC)?;
        {
            let mut file = File::open(dir.join("mail.sqlite"))?;
            let len = file.metadata()?.len();
            out.write_all(&len.to_le_bytes())?;
            transfer(&mut file, out, len, &mut mac)?;
        }
        out.write_all(&mac.finalize().into_bytes())?;
        Ok(())
    })
}

fn publish(
    parent: &Path,
    target: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let mut out = tempfile::NamedTempFile::new_in(parent)?;
    write(out.as_file_mut())?;
    out.as_file().sync_all()?;
    out.persist_noclobber(target).map_err(|e| e.error)?;
    File::open(parent)?.sync_all()
}

pub(super) fn restore(
    archive: &Path,
    target: &Path,
    key: &[u8],
    now: SampleTime,
    limit: usize,
    register: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    restore_with_salt(archive, target, key, now, limit, None, register)
}

pub(super) fn restore_with_salt(
    archive: &Path,
    target: &Path,
    key: &[u8],
    now: SampleTime,
    limit: usize,
    salt: Option<&[u8]>,
    register: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let (parent, target) = destination(target)?;
    if !archive.symlink_metadata()?.is_file() {
        return Err(invalid());
    }
    let mut input = File::open(archive)?;
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    let files: &[&str] = match &header {
        MAGIC => &["mail.sqlite"],
        LEGACY_MAGIC => &LEGACY_FILES,
        _ => return Err(invalid()),
    };
    let mut mac = authenticator(key, &header);
    let stage = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(&parent)?;
    for name in files {
        input.read_exact(&mut header)?;
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(stage.path().join(name))?;
        transfer(&mut input, &mut file, u64::from_le_bytes(header), &mut mac)?;
        file.sync_all()?;
    }
    let mut tag = [0; 32];
    input.read_exact(&mut tag)?;
    mac.verify_slice(&tag).map_err(|_| invalid())?;
    if input.read(&mut header)? != 0 {
        return Err(invalid());
    }

    let db = Database::with_key(stage.path(), |_| Ok(Zeroizing::new(key.to_vec())))?;
    let store = Store::load(db, vec![], now, limit)?;
    store
        .database
        .connection
        .execute("UPDATE outbox SET state='held' WHERE state='queued'", [])
        .map_err(storage_error)?;
    {
        // Worker jobs and new events both require a live grant row.
        store
            .database
            .connection
            .execute_batch(
                "BEGIN;
             CREATE TABLE IF NOT EXISTS pending_follow_up_work AS SELECT id,items,delivered FROM follow_up_work WHERE 0;
             INSERT INTO pending_follow_up_work SELECT id,items,delivered FROM follow_up_work;
             UPDATE follow_up_preferences SET version=version+1 WHERE id IN (SELECT id FROM follow_up_work);
             DELETE FROM follow_up_work;
             DELETE FROM notifications;
             COMMIT;",
            )
            .map_err(storage_error)?;
    }
    drop(store);
    if let Some(bytes) = salt {
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(stage.path().join("password.salt"))?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    File::open(stage.path())?.sync_all()?;
    register(&target)?;
    renameat_with(CWD, stage.path(), CWD, &target, RenameFlags::NOREPLACE)?;
    let _ = stage.keep();
    File::open(parent)?.sync_all()
}

#[test]
fn failed_write_leaves_no_partial_archive() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("backup");
    let result = publish(dir.path(), &target, |out| {
        out.write_all(MAGIC)?;
        Err(io::Error::from(io::ErrorKind::StorageFull))
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::StorageFull);
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}
