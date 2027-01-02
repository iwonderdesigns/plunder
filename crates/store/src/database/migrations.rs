//! Ordered upgrades for the encrypted preview. The caller owns the
//! transaction so draft recovery and the version stamp share a commit.
use super::{storage_error, unavailable};
use plunder_core::Mailbox;
use rusqlite::{Connection, Transaction};
use serde_json::json;
use std::io;

pub(super) const CURRENT: u32 = 14;

pub(super) fn upgrade(tx: &Transaction<'_>, fresh: bool, initial: &Mailbox) -> io::Result<()> {
    let mut version: u32 = tx
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(storage_error)?;
    // Only the process that exclusively created this file may seed it.
    if fresh != (version == 0) || version > CURRENT {
        return Err(io::Error::other("unsupported mailbox schema"));
    }
    if !fresh {
        let result: String = tx
            .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
            .map_err(storage_error)?;
        if result != "ok" {
            return Err(io::Error::other("mailbox integrity check failed"));
        }
    }
    if (3..14).contains(&version) {
        super::records::consolidate(tx, version)?;
    }
    // The derived index can be recreated from authoritative local mail.
    if version >= 6 {
        super::search::create(tx, true)?;
    }
    while version < CURRENT {
        match version {
            0 => seed(tx, initial)?,
            1 => add_follow_ups(tx)?,
            2 => super::records::split(tx)?,
            3 => super::records::add_attachment_cache(tx)?,
            4 => super::headers::create(tx)?,
            5 => super::search::create(tx, false)?,
            6 => tx
                .execute_batch(
                    "CREATE TABLE outbox(
                   id TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
                   account TEXT NOT NULL, draft INTEGER NOT NULL, revision INTEGER NOT NULL,
                   recipient TEXT NOT NULL, snapshot BLOB, checked INTEGER NOT NULL DEFAULT 0,
                   simulation TEXT NOT NULL, due INTEGER NOT NULL,
                   state TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0);
                 CREATE UNIQUE INDEX pending_draft ON outbox(account,draft)
                   WHERE state NOT IN ('accepted','canceled','superseded');
                 CREATE INDEX due_outbox ON outbox(due) WHERE state='queued';
                 CREATE TABLE fake_receipts(id TEXT PRIMARY KEY, remote TEXT NOT NULL);
                 CREATE TABLE sample_after_send(id TEXT PRIMARY KEY, remote TEXT NOT NULL);",
                )
                .map_err(storage_error)?,
            7 => tx
                .execute_batch(
                    "CREATE TABLE follow_up_progress(
                    id INTEGER PRIMARY KEY CHECK(id=1),
                    acknowledged INTEGER NOT NULL CHECK(acknowledged>=0),
                    failing INTEGER, failures INTEGER NOT NULL CHECK(failures BETWEEN 0 AND 3),
                    CHECK((failing IS NULL) = (failures=0)));
                 INSERT INTO follow_up_progress VALUES(1,0,NULL,0);",
                )
                .map_err(storage_error)?,
            8 => tx
                .execute_batch(
                    "CREATE TABLE offline(account TEXT PRIMARY KEY, options BLOB NOT NULL);
                 CREATE TABLE body_access(account TEXT, message INTEGER, touched INTEGER NOT NULL,
                    missing BLOB, PRIMARY KEY(account,message));",
                )
                .map_err(storage_error)?,
            9 => {
                tx.execute_batch("CREATE TABLE search_history(id INTEGER PRIMARY KEY AUTOINCREMENT, query TEXT UNIQUE NOT NULL);
                    CREATE TABLE sample_smart_folders(name TEXT PRIMARY KEY, expression TEXT NOT NULL);
                    CREATE TABLE search_options(id INTEGER PRIMARY KEY CHECK(id=1),keep INTEGER NOT NULL,paused INTEGER NOT NULL);
                    INSERT INTO search_options VALUES(1,50,0);").map_err(storage_error)?;
                documents(tx)?;
            }
            10 => {
                // Never bless the bundle shipped by a future upgrade. Old
                // rows represent consent only for this reviewed Work pilot.
                tx.execute_batch("ALTER TABLE follow_up_work ADD COLUMN scope TEXT NOT NULL DEFAULT '';
                    UPDATE follow_up_work SET scope='plunder.follow-ups:work:afterSend:afterReceive:remind:edit:mail.headers:storage:2069bf516b680b3e9f17010272167d4e9e0df0f9fe75851a0958174d9e66a8af';")
                    .map_err(storage_error)?;
            }
            11 => account_reminders(tx)?,
            12 => tx
                .execute_batch(
                    "CREATE TABLE notifications(
                    token TEXT PRIMARY KEY NOT NULL, linux_key TEXT UNIQUE, target TEXT NOT NULL,
                    created INTEGER NOT NULL, expires INTEGER NOT NULL);
                 CREATE INDEX notification_expiry ON notifications(expires);",
                )
                .map_err(storage_error)?,
            13 => (), // Account tables were consolidated before index repair.
            _ => return Err(io::Error::other("missing mailbox migration")),
        }
        version += 1;
        tx.pragma_update(None, "user_version", version)
            .map_err(storage_error)?;
    }
    // Never recreate a missing state table on an already upgraded profile.
    for query in [
        "SELECT id, items, delivered, scope FROM follow_up_work LIMIT 0",
        "SELECT id, received, header, account FROM follow_up_events LIMIT 0",
        "SELECT id,query FROM search_history LIMIT 0",
        "SELECT name,expression FROM sample_smart_folders LIMIT 0",
        "SELECT keep,paused FROM search_options LIMIT 0",
        "SELECT message,part,revision,extractor,content FROM work_document_text LIMIT 0",
        "SELECT message,part,revision,extractor,content FROM personal_document_text LIMIT 0",
        "SELECT account,options FROM offline LIMIT 0",
        "SELECT account,message,touched,missing FROM body_access LIMIT 0",
        "SELECT session, draft FROM recovery LIMIT 0",
        "SELECT id,account,draft,revision,recipient,snapshot,checked,simulation,due,state,attempts FROM outbox LIMIT 0",
        "SELECT id,remote FROM fake_receipts LIMIT 0",
        "SELECT id,remote FROM sample_after_send LIMIT 0",
        "SELECT token,linux_key,target,created,expires FROM notifications LIMIT 0",
    ] {
        tx.prepare(query).map_err(storage_error)?;
    }
    crate::follow_ups::reconcile(tx)?;
    Ok(())
}

fn seed(db: &Connection, initial: &Mailbox) -> io::Result<()> {
    db.execute_batch(
        "CREATE TABLE mailbox (
           id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL, data BLOB NOT NULL);
         CREATE TABLE recovery (session INTEGER PRIMARY KEY, draft BLOB NOT NULL);",
    )
    .map_err(storage_error)?;
    db.execute(
        "INSERT INTO mailbox VALUES(1, 0, ?1)",
        [serde_json::to_vec(initial).map_err(unavailable)?],
    )
    .map_err(storage_error)?;
    Ok(())
}

fn add_follow_ups(db: &Connection) -> io::Result<()> {
    // Three v1 layouts shipped in development: mailbox only, worker with
    // queue, and worker with preferences. Never infer a grant from a queue.
    let exists = |name: &str| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
            [name],
            |r| r.get::<_, bool>(0),
        )
        .map_err(storage_error)
    };
    let worker = exists("follow_up_work")?;
    let preferences = exists("follow_up_preferences")?;
    if worker != exists("follow_up_events")? || (preferences && !worker) {
        return Err(io::Error::other("incomplete Follow-ups schema"));
    }
    if !worker {
        db.execute_batch(
            "CREATE TABLE follow_up_work (
               id INTEGER PRIMARY KEY CHECK(id=1), items BLOB NOT NULL, delivered INTEGER NOT NULL);
             CREATE TABLE follow_up_events (
               id INTEGER PRIMARY KEY AUTOINCREMENT, received INTEGER NOT NULL, header BLOB NOT NULL);",
        ).map_err(storage_error)?;
    }
    if !preferences {
        db.execute_batch(
            "CREATE TABLE follow_up_preferences (
               id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, options BLOB NOT NULL);",
        ).map_err(storage_error)?;
        db.execute(
            "INSERT INTO follow_up_preferences VALUES(1,0,?1)",
            [serde_json::to_vec(&reminder_defaults())?],
        )
        .map_err(storage_error)?;
    }
    Ok(())
}

fn reminder_defaults() -> serde_json::Value {
    json!({"time":"09:00","cancel":true,"automatic":false,"action":true,"sidebar":true})
}

// Keep the original Work slot and event sequence, including outstanding retries.
// The legacy table name is also used by profile selection and backup recovery.
fn account_reminders(tx: &Transaction<'_>) -> io::Result<()> {
    tx.execute_batch("
        ALTER TABLE follow_up_events ADD COLUMN account INTEGER NOT NULL DEFAULT 1 CHECK(account IN (1,2));
        ALTER TABLE follow_up_work RENAME TO old_grants;
        CREATE TABLE follow_up_work(
            id INTEGER PRIMARY KEY CHECK(id IN (1,2)), items BLOB NOT NULL,
            delivered INTEGER NOT NULL, scope TEXT NOT NULL);
        INSERT INTO follow_up_work SELECT id,items,delivered,scope FROM old_grants;
        DROP TABLE old_grants;
        ALTER TABLE follow_up_preferences RENAME TO old_preferences;
        CREATE TABLE follow_up_preferences(
            id INTEGER PRIMARY KEY CHECK(id IN (1,2)), version INTEGER NOT NULL, options BLOB NOT NULL);
        INSERT INTO follow_up_preferences SELECT * FROM old_preferences;
        DROP TABLE old_preferences;
        ALTER TABLE follow_up_progress RENAME TO old_progress;
        CREATE TABLE follow_up_progress(
            id INTEGER PRIMARY KEY CHECK(id IN (1,2)),
            acknowledged INTEGER NOT NULL CHECK(acknowledged>=0),
            failing INTEGER, failures INTEGER NOT NULL CHECK(failures BETWEEN 0 AND 3),
            CHECK((failing IS NULL) = (failures=0)));
        INSERT INTO follow_up_progress SELECT * FROM old_progress;
        DROP TABLE old_progress;
        INSERT INTO follow_up_progress VALUES(2,0,NULL,0);
    ").map_err(storage_error)?;
    tx.execute(
        "INSERT INTO follow_up_preferences VALUES(2,0,?1)",
        [serde_json::to_vec(&reminder_defaults())?],
    )
    .map_err(storage_error)?;
    Ok(())
}

pub(super) fn documents(tx: &Transaction<'_>) -> io::Result<()> {
    for account in super::records::ACCOUNTS {
        let name = account.as_str();
        tx.execute_batch(&format!("CREATE TABLE {name}_document_text(
                      message INTEGER,part INTEGER,revision INTEGER,extractor INTEGER,content TEXT,
                      PRIMARY KEY(message,part),FOREIGN KEY(message,part) REFERENCES {name}_attachment_cache(message,part) ON DELETE CASCADE);
                      CREATE TRIGGER {name}_replace_document AFTER UPDATE ON {name}_attachment_cache BEGIN
                        DELETE FROM {name}_document_text WHERE message=OLD.message AND part=OLD.part;
                      END;")).map_err(storage_error)?;
    }
    Ok(())
}
