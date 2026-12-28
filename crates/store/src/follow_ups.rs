//! Durable, Work-only pilot. A grant is the existence of the single state row.
//! The event and its frozen header commit together with incoming mail.
use crate::{Store, database::unavailable};
use plunder_domain::{AccountId, MessageKey};
use plunder_mail::Message;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use std::io;

pub struct FollowUpJob {
    pub id: i64,
    pub received: bool,
    pub header: Value,
    pub items: Value,
}

pub(super) fn initialize(db: &Connection) -> io::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS follow_up_work (
           id INTEGER PRIMARY KEY CHECK(id=1), items BLOB NOT NULL, delivered INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS follow_up_preferences (
           id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, options BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS follow_up_events (
           id INTEGER PRIMARY KEY AUTOINCREMENT, received INTEGER NOT NULL, header BLOB NOT NULL);",
    )
    .map_err(unavailable)?;
    let defaults =
        json!({"time":"09:00","cancel":true,"automatic":false,"action":true,"sidebar":true});
    db.execute(
        "INSERT OR IGNORE INTO follow_up_preferences VALUES(1,0,?1)",
        [serde_json::to_vec(&defaults)?],
    )
    .map_err(unavailable)?;
    Ok(())
}

// The desktop offers half-hour slots. Keep persisted values in that domain.
fn valid_default_time(time: &str) -> bool {
    let Some((hour, minute)) = time.split_once(':') else {
        return false;
    };
    hour.len() == 2
        && hour.bytes().all(|b| b.is_ascii_digit())
        && hour <= "23"
        && matches!(minute, "00" | "30")
}

fn preferences(db: &Connection) -> io::Result<Value> {
    let (version,bytes,enabled) = db.query_row(
        "SELECT version,options,EXISTS(SELECT 1 FROM follow_up_work) FROM follow_up_preferences WHERE id=1",
        [], |r| Ok((r.get::<_,u64>(0)?,r.get::<_,Vec<u8>>(1)?,r.get::<_,bool>(2)?))
    ).map_err(unavailable)?;
    let options: Value = serde_json::from_slice(&bytes)?;
    Ok(json!({"version":version,"options":options,"enabled":enabled}))
}

pub(super) fn enqueue(
    db: &Connection,
    row: &Message,
    received: bool,
    reminder: Option<(i64, bool)>,
) -> io::Result<bool> {
    if row.key.account_id != AccountId::Work {
        return Ok(false);
    }
    let mut header = json!({"id":row.key.id.to_string(), "account":"work",
        "subject":row.subject, "from":row.address, "providerId":row.provider_id});
    // Freeze the granted settings with the event so a later UI toggle cannot
    // invalidate an already accepted action during replay.
    header["settings"] = preferences(db)?["options"].take();
    if !received && reminder.is_none() {
        // CLI requests do not depend on the reader button being visible.
        header["settings"]["action"] = json!(true);
    }
    if let Some((time, cancel)) = reminder {
        header["reminder"] = json!({"time":time,"checked":cancel});
    }
    db.execute(
        "INSERT INTO follow_up_events(received,header)
         SELECT ?1,?2 FROM follow_up_work WHERE id=1",
        (received, header.to_string().into_bytes()),
    )
    .map(|n| n == 1)
    .map_err(unavailable)
}

impl Store {
    pub fn enable_follow_ups(&mut self, enable: bool) -> io::Result<()> {
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        if enable {
            tx.execute(
                "INSERT OR IGNORE INTO follow_up_work VALUES(1,?1,0)",
                [b"[]".as_slice()],
            )
            .map_err(unavailable)?;
        } else {
            tx.execute_batch("DELETE FROM follow_up_events; DELETE FROM follow_up_work;")
                .map_err(unavailable)?;
        }
        tx.execute("UPDATE follow_up_preferences SET version=version+1", [])
            .map_err(unavailable)?;
        tx.commit().map_err(unavailable)
    }

    pub fn follow_up_preferences(&self) -> io::Result<Value> {
        preferences(&self.database.connection)
    }

    pub fn configure_follow_ups(
        &mut self,
        version: u64,
        key: &str,
        value: Value,
    ) -> io::Result<bool> {
        let mut current = self.follow_up_preferences()?;
        if current["version"] != version {
            return Ok(false);
        }
        if key == "enabled"
            && let Some(enable) = value.as_bool()
        {
            self.enable_follow_ups(enable)?;
            return Ok(true);
        }
        if current["enabled"] != true {
            return Ok(false);
        }
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        match key {
            "clear" if value == true => {
                tx.execute_batch(
                    "DELETE FROM follow_up_events; UPDATE follow_up_work SET items=CAST('[]' AS BLOB);",
                )
                .map_err(unavailable)?;
            }
            "time" if value.as_str().is_some_and(valid_default_time) => {
                current["options"][key] = value
            }
            "cancel" | "automatic" | "action" | "sidebar" if value.is_boolean() => {
                current["options"][key] = value
            }
            _ => return Ok(false),
        }
        tx.execute(
            "UPDATE follow_up_preferences SET options=?1,version=version+1",
            [serde_json::to_vec(&current["options"])?],
        )
        .map_err(unavailable)?;
        tx.commit().map_err(unavailable)?;
        Ok(true)
    }

    // Only work:1 is schedulable in this pilot. Expose timing and state,
    // never the plugin's private storage or the contact in its internal ID.
    pub fn agenda(&self) -> io::Result<Option<Value>> {
        let row = self
            .database
            .connection
            .query_row(
                "SELECT items, (SELECT seq FROM sqlite_sequence WHERE name='follow_up_events'),
             EXISTS(SELECT 1 FROM follow_up_events) FROM follow_up_work",
                [],
                |r| {
                    Ok((
                        r.get::<_, Vec<u8>>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        r.get::<_, bool>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(unavailable)?;
        let Some((bytes, version, pending)) = row else {
            return Ok(None);
        };
        let items: Vec<Value> = serde_json::from_slice(&bytes)?;
        let item = items
            .first()
            .filter(|r| r["account"] == "work" && r["thread"] == "1");
        Ok(Some(json!({
            "pending":pending,
            "row": item.map(|r| json!({"time":r["time"],"done":r["done"],
                "version":version.map(|id|id.to_string())}))
        })))
    }

    // The service holds the store lock across this check and insert. Each
    // queued event advances the sequence, including across disable/re-enable.
    pub fn edit_reminder(&self, version: &str, time: Option<i64>) -> io::Result<bool> {
        let Some(agenda) = self.agenda()? else {
            return Ok(false);
        };
        if agenda["pending"] == true
            || agenda["row"]["version"] != version
            || (time.is_none() && agenda["row"]["done"] == true)
        {
            return Ok(false);
        }
        let settings = self.follow_up_preferences()?;
        if settings["options"]["sidebar"] != true {
            return Ok(false);
        }
        let action = json!({"account":"work","edit":{"time":time},"settings":settings["options"]});
        self.database
            .connection
            .execute(
                "INSERT INTO follow_up_events(received,header) VALUES(0,?1)",
                [serde_json::to_vec(&action)?],
            )
            .map_err(unavailable)?;
        Ok(true)
    }

    pub fn remind(&self, key: MessageKey, reminder: Option<(i64, bool)>) -> io::Result<bool> {
        let Some(row) = self.mailbox.messages().iter().find(|m| m.key == key) else {
            return Ok(false);
        };
        enqueue(&self.database.connection, row, false, reminder)
    }

    pub fn follow_up_job(&self) -> io::Result<Option<FollowUpJob>> {
        let job = self
            .database
            .connection
            .query_row(
                "SELECT e.id,e.received,e.header,w.items FROM follow_up_events e
             CROSS JOIN follow_up_work w ORDER BY e.id LIMIT 1",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(unavailable)?;
        job.map(|(id, received, header, items)| {
            Ok(FollowUpJob {
                id,
                received,
                header: serde_json::from_slice(&header)?,
                items: serde_json::from_slice(&items)?,
            })
        })
        .transpose()
    }

    // The acknowledgement and storage update are one transaction. AUTOINCREMENT
    // keeps late results from a revoked grant out of a later installation.
    pub fn finish_follow_up(&mut self, id: i64, items: &Value) -> io::Result<()> {
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        let received = tx.query_row(
            "DELETE FROM follow_up_events WHERE id=?1 AND id=(SELECT min(id) FROM follow_up_events)
             RETURNING received", [id], |row| row.get::<_,bool>(0),
        ).optional().map_err(unavailable)?;
        if let Some(received) = received {
            tx.execute(
                "UPDATE follow_up_work SET items=?1, delivered=delivered+?2 WHERE id=1",
                (serde_json::to_vec(items)?, received),
            )
            .map_err(unavailable)?;
        }
        tx.commit().map_err(unavailable)
    }

    pub fn follow_up_status(&self) -> io::Result<Value> {
        let row = self.database.connection.query_row(
            "SELECT items, delivered, (SELECT count(*) FROM follow_up_events) FROM follow_up_work",
            [], |r| Ok((r.get::<_,Vec<u8>>(0)?,r.get::<_,u64>(1)?,r.get::<_,u64>(2)?)),
        ).optional().map_err(unavailable)?;
        let Some((bytes, delivered, pending)) = row else {
            return Ok(json!({"enabled":false}));
        };
        let items: Vec<Value> = serde_json::from_slice(&bytes)?;
        let completed = items.iter().filter(|r| r["done"] == true).count();
        Ok(
            json!({"enabled":true,"account":"work","delivered":delivered,"pending":pending,
            "active":items.len()-completed,"completed":completed}),
        )
    }
}
