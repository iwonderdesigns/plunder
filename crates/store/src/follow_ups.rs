//! Durable sample reminders. Each account grant pins the reviewed bundle.
//! The event and its frozen header commit together with incoming mail.
use crate::{Store, database::unavailable};
use plunder_domain::{AccountId, MessageKey};
use plunder_mail::Message;
use plunder_plugin_host::Plugin;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use std::io;

pub struct FollowUpJob {
    pub account: AccountId,
    pub scope: String,
    pub id: i64,
    pub received: bool,
    pub header: Value,
    pub items: Value,
}

// The desktop offers half-hour slots. Keep persisted values in that domain.
pub fn valid_default_time(time: &str) -> bool {
    let Some((hour, minute)) = time.split_once(':') else {
        return false;
    };
    hour.len() == 2
        && hour.bytes().all(|b| b.is_ascii_digit())
        && hour <= "23"
        && matches!(minute, "00" | "30")
}

fn slot(account: AccountId) -> i64 {
    match account {
        AccountId::Work => 1,
        AccountId::Personal => 2,
    }
}

fn scope(account: AccountId) -> &'static str {
    Plugin::follow_up_scope(account.as_str()).expect("registered sample account")
}

fn preferences(db: &Connection, account: AccountId) -> io::Result<Value> {
    let (version,bytes,enabled) = db.query_row(
        "SELECT version,options,EXISTS(SELECT 1 FROM follow_up_work WHERE scope=?1 AND id=?2) FROM follow_up_preferences WHERE id=?2",
        (scope(account), slot(account)), |r| Ok((r.get::<_,u64>(0)?,r.get::<_,Vec<u8>>(1)?,r.get::<_,bool>(2)?))
    ).map_err(unavailable)?;
    let options: Value = serde_json::from_slice(&bytes)?;
    Ok(json!({"version":version,"options":options,"enabled":enabled}))
}

pub(super) fn reconcile(tx: &rusqlite::Transaction<'_>) -> io::Result<()> {
    for account in [AccountId::Work, AccountId::Personal] {
        preferences(tx, account)?;
        reconcile_account(tx, account)?;
    }
    Ok(())
}

fn reconcile_account(tx: &Connection, account: AccountId) -> io::Result<()> {
    let id = slot(account);
    // Keep stored reminders and the journal dormant across a scope change.
    // The same explicit approval as a restored profile reactivates them.
    let stale: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM follow_up_work WHERE scope<>? AND id=?)",
            (scope(account), id),
            |r| r.get(0),
        )
        .map_err(unavailable)?;
    if stale {
        tx.execute_batch("CREATE TABLE IF NOT EXISTS pending_follow_up_work AS SELECT id,items,delivered FROM follow_up_work WHERE 0;").map_err(unavailable)?;
        tx.execute("INSERT INTO pending_follow_up_work SELECT id,items,delivered FROM follow_up_work WHERE id=?", [id]).map_err(unavailable)?;
        tx.execute("DELETE FROM follow_up_work WHERE id=?", [id])
            .map_err(unavailable)?;
        tx.execute(
            "UPDATE follow_up_preferences SET version=version+1 WHERE id=?",
            [id],
        )
        .map_err(unavailable)?;
    }
    let (ack, failing, sequence): (i64, Option<i64>, i64) = tx
        .query_row(
            "SELECT acknowledged, failing,
         coalesce((SELECT seq FROM sqlite_sequence WHERE name='follow_up_events'),0)
         FROM follow_up_progress WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(unavailable)?;
    if ack > sequence {
        return Err(io::Error::other("invalid Follow-ups sequence"));
    }
    tx.execute(
        "DELETE FROM follow_up_events WHERE id<=?1 AND account=?2",
        [ack, id],
    )
    .map_err(unavailable)?;
    let head: Option<i64> = tx
        .query_row(
            "SELECT min(id) FROM follow_up_events WHERE account=?",
            [id],
            |r| r.get(0),
        )
        .map_err(unavailable)?;
    if failing.is_some() && failing != head {
        return Err(io::Error::other("invalid Follow-ups retry state"));
    }
    Ok(())
}

pub(super) fn enqueue_sent(db: &Connection, row: &Message, operation: &str) -> io::Result<()> {
    let account = row.key.account_id;
    let mut prefs = preferences(db, row.key.account_id)?;
    if prefs["enabled"] != true {
        return Ok(());
    }
    let header = json!({"account":account,"id":row.key.id.to_string(),
        "sent":operation, "to":row.address, "subject":row.subject, "settings":prefs["options"].take()});
    db.execute(
        "INSERT INTO follow_up_events(received,header,account) VALUES(0,?1,?2)",
        (serde_json::to_vec(&header)?, slot(account)),
    )
    .map_err(unavailable)?;
    Ok(())
}

pub(super) fn enqueue(
    db: &Connection,
    row: &Message,
    received: bool,
    reminder: Option<(i64, bool)>,
) -> io::Result<bool> {
    let account = row.key.account_id;
    let mut header = json!({"id":row.key.id.to_string(), "account":account,
        "subject":row.subject, "from":row.address, "providerId":row.provider_id});
    // Freeze the granted settings with the event so a later UI toggle cannot
    // invalidate an already accepted action during replay.
    header["settings"] = preferences(db, row.key.account_id)?["options"].take();
    if !received && reminder.is_none() {
        // CLI requests do not depend on the reader button being visible.
        header["settings"]["action"] = json!(true);
    }
    if let Some((time, cancel)) = reminder {
        header["reminder"] = json!({"time":time,"checked":cancel});
    }
    db.execute(
        "INSERT INTO follow_up_events(received,header,account)
         SELECT ?1,?2,id FROM follow_up_work WHERE id=?4 AND scope=?3",
        (
            received,
            header.to_string().into_bytes(),
            scope(account),
            slot(account),
        ),
    )
    .map(|n| n == 1)
    .map_err(unavailable)
}

impl Store {
    pub fn enable_follow_ups(&mut self, enable: bool) -> io::Result<()> {
        self.enable_follow_ups_for(AccountId::Work, enable)
    }

    pub fn enable_follow_ups_for(&mut self, account: AccountId, enable: bool) -> io::Result<()> {
        let id = slot(account);
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        // A restored grant stays inactive until the user makes a fresh choice.
        let pending: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='pending_follow_up_work')",
                [],
                |r| r.get(0),
            )
            .map_err(unavailable)?;
        if pending {
            if enable {
                tx.execute("INSERT INTO follow_up_work SELECT id,items,delivered,? FROM pending_follow_up_work WHERE id=?",(scope(account),id))
                    .map_err(unavailable)?;
            }
            tx.execute("DELETE FROM pending_follow_up_work WHERE id=?", [id])
                .map_err(unavailable)?;
        }
        if enable {
            tx.execute(
                "INSERT OR IGNORE INTO follow_up_work VALUES(?3,?1,0,?2)",
                (b"[]".as_slice(), scope(account), id),
            )
            .map_err(unavailable)?;
        } else {
            tx.execute("DELETE FROM follow_up_events WHERE account=?", [id])
                .map_err(unavailable)?;
            tx.execute("DELETE FROM follow_up_work WHERE id=?", [id])
                .map_err(unavailable)?;
        }
        tx.execute(
            "UPDATE follow_up_progress SET failures=0,failing=NULL,
            acknowledged=CASE WHEN ?1 THEN acknowledged ELSE 0 END WHERE id=?2",
            (enable, id),
        )
        .map_err(unavailable)?;
        tx.execute(
            "UPDATE follow_up_preferences SET version=version+1 WHERE id=?",
            [id],
        )
        .map_err(unavailable)?;
        tx.commit().map_err(unavailable)
    }

    pub fn follow_up_preferences(&self) -> io::Result<Value> {
        self.follow_up_preferences_for(AccountId::Work)
    }

    pub fn follow_up_preferences_for(&self, account: AccountId) -> io::Result<Value> {
        preferences(&self.database.connection, account)
    }

    pub fn configure_follow_ups(
        &mut self,
        version: u64,
        key: &str,
        value: Value,
    ) -> io::Result<bool> {
        self.configure_follow_ups_for(AccountId::Work, version, key, value)
    }

    pub fn configure_follow_ups_for(
        &mut self,
        account: AccountId,
        version: u64,
        key: &str,
        value: Value,
    ) -> io::Result<bool> {
        let id = slot(account);
        let mut current = self.follow_up_preferences_for(account)?;
        if current["version"] != version {
            return Ok(false);
        }
        if key == "enabled"
            && let Some(enable) = value.as_bool()
        {
            self.enable_follow_ups_for(account, enable)?;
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
                tx.execute("DELETE FROM follow_up_events WHERE account=?", [id])
                    .map_err(unavailable)?;
                tx.execute(
                    "UPDATE follow_up_progress SET failures=0,failing=NULL WHERE id=?",
                    [id],
                )
                .map_err(unavailable)?;
                tx.execute(
                    "UPDATE follow_up_work SET items=CAST('[]' AS BLOB) WHERE id=?",
                    [id],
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
            "UPDATE follow_up_preferences SET options=?1,version=version+1 WHERE id=?2",
            (serde_json::to_vec(&current["options"])?, id),
        )
        .map_err(unavailable)?;
        tx.commit().map_err(unavailable)?;
        Ok(true)
    }

    // Subscriber rows carry no private contact IDs. The acknowledged event
    // and storage position identify a row only within this account snapshot.
    pub fn agenda_for(&self, account: AccountId) -> io::Result<Option<Value>> {
        let row = self.database.connection.query_row(
            "SELECT w.items,p.acknowledged,EXISTS(SELECT 1 FROM follow_up_events WHERE account=w.id)
             FROM follow_up_work w JOIN follow_up_progress p ON p.id=w.id
             WHERE w.id=?1 AND w.scope=?2", (slot(account),scope(account)),
             |r| Ok((r.get::<_, Vec<u8>>(0)?,r.get::<_, i64>(1)?,r.get::<_, bool>(2)?))
        ).optional().map_err(unavailable)?;
        let Some((bytes, version, pending)) = row else {
            return Ok(None);
        };
        let items: Vec<Value> = serde_json::from_slice(&bytes)?;
        let mut rows = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if item["account"] != account.as_str() {
                continue;
            }
            let Some(thread) = item["thread"].as_str() else {
                continue;
            };
            let Some(id) = thread
                .strip_prefix("sent:")
                .unwrap_or(thread)
                .parse::<u64>()
                .ok()
            else {
                continue;
            };
            rows.push(
                json!({"account":account,"thread":thread,"messageId":id,"index":index,
                "time":item["time"],"done":item["done"],"pending":pending,
                "version":format!("{}:{version}:{index}",account.as_str())}),
            );
        }
        Ok(Some(
            json!({"pending":pending,"rows":rows,"revision":version.to_string()}),
        ))
    }

    // Preserve the original Work thread contract for older desktop clients.
    pub fn agenda(&self) -> io::Result<Option<Value>> {
        Ok(self.agenda_for(AccountId::Work)?.map(|agenda| {
            let item = agenda["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["thread"] == "1");
            json!({"pending":agenda["pending"],"row":item.map(|r|
                json!({"time":r["time"],"done":r["done"],"version":agenda["revision"]}))})
        }))
    }

    // The service holds the store lock across this check and insert. Each
    // queued event advances the sequence, including across disable/re-enable.
    pub fn edit_reminder(&self, version: &str, time: Option<i64>) -> io::Result<bool> {
        let Some(agenda) = self.agenda()? else {
            return Ok(false);
        };
        if agenda["row"]["version"] != version {
            return Ok(false);
        }
        self.queue_reminder_edit(AccountId::Work, None, time)
    }

    pub fn edit_reminder_for(
        &self,
        account: AccountId,
        version: &str,
        time: Option<i64>,
    ) -> io::Result<bool> {
        self.queue_reminder_edit(account, Some(version), time)
    }

    fn queue_reminder_edit(
        &self,
        account: AccountId,
        version: Option<&str>,
        time: Option<i64>,
    ) -> io::Result<bool> {
        let Some(agenda) = self.agenda_for(account)? else {
            return Ok(false);
        };
        let rows = agenda["rows"].as_array().unwrap();
        let Some(row) = rows.iter().find(|r| match version {
            Some(token) => r["version"] == token,
            None => r["thread"] == "1",
        }) else {
            return Ok(false);
        };
        let settings = self.follow_up_preferences_for(account)?;
        if agenda["pending"] == true
            || (time.is_none() && row["done"] == true)
            || settings["options"]["sidebar"] != true
        {
            return Ok(false);
        }
        let index = &row["index"];
        let action = json!({"account":account,"edit":{"time":time,"index":index},"settings":settings["options"]});
        self.database
            .connection
            .execute(
                "INSERT INTO follow_up_events(received,header,account) VALUES(0,?1,?2)",
                (serde_json::to_vec(&action)?, slot(account)),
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

    pub fn follow_ups_paused(&self) -> io::Result<bool> {
        self.follow_ups_paused_for(AccountId::Work)
    }
    pub fn follow_ups_paused_for(&self, account: AccountId) -> io::Result<bool> {
        self.database
            .connection
            .query_row(
                "SELECT failures=3 AND EXISTS(SELECT 1 FROM follow_up_work WHERE id=?1)
             FROM follow_up_progress WHERE id=?1",
                [slot(account)],
                |r| r.get(0),
            )
            .map_err(unavailable)
    }

    // Charge only the exact attempt that failed. Revocation or clearing the
    // queue while QuickJS runs must never pause a replacement grant.
    pub fn fail_follow_up(&self, id: i64) -> io::Result<bool> {
        self.database
            .connection
            .query_row(
                "UPDATE follow_up_progress SET failing=?1, failures=failures+1
             WHERE failures<3 AND id IN (SELECT id FROM follow_up_work WHERE scope=CASE id WHEN 1 THEN ?2 ELSE ?3 END)
             AND ?1=(SELECT min(id) FROM follow_up_events WHERE account=follow_up_progress.id) RETURNING failures=3",
                (id,scope(AccountId::Work),scope(AccountId::Personal)),
                |r| r.get(0),
            )
            .optional()
            .map(|v| v.unwrap_or(false))
            .map_err(unavailable)
    }

    pub fn follow_up_job(&self) -> io::Result<Option<FollowUpJob>> {
        let job = self
            .database
            .connection
            .query_row(
                "SELECT e.id,e.received,e.header,w.items,w.scope,e.account FROM follow_up_events e
             JOIN follow_up_work w ON w.id=e.account JOIN follow_up_progress p ON p.id=e.account
             WHERE w.scope=CASE w.id WHEN 1 THEN ?1 ELSE ?2 END AND p.failures<3 AND e.id>p.acknowledged ORDER BY e.id LIMIT 1",
                (scope(AccountId::Work),scope(AccountId::Personal)),
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get(4)?, if row.get::<_,i64>(5)?==1 { AccountId::Work } else {AccountId::Personal},
                    ))
                },
            )
            .optional()
            .map_err(unavailable)?;
        // Keep the event ID even if a payload cannot be decoded. The worker
        // rejects null input before execution and pauses that exact event.
        Ok(job.map(
            |(id, received, header, items, scope, account)| FollowUpJob {
                account,
                scope,
                id,
                received,
                header: serde_json::from_slice(&header).unwrap_or(Value::Null),
                items: serde_json::from_slice(&items).unwrap_or(Value::Null),
            },
        ))
    }

    // The acknowledgement and storage update are one transaction. AUTOINCREMENT
    // keeps late results from a revoked grant out of a later installation.
    pub fn finish_follow_up(&mut self, id: i64, items: &Value) -> io::Result<bool> {
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        let applied = stage_finish(&tx, id, items)?;
        tx.commit().map_err(unavailable)?;
        Ok(applied)
    }

    pub fn follow_up_status(&self) -> io::Result<Value> {
        self.follow_up_status_for(AccountId::Work)
    }
    pub fn follow_up_status_for(&self, account: AccountId) -> io::Result<Value> {
        self.reminder_summary(account, false)
    }

    pub fn reminder_summary(&self, account: AccountId, details: bool) -> io::Result<Value> {
        let row = self.database.connection.query_row(
            "SELECT items, delivered, (SELECT count(*) FROM follow_up_events WHERE account=?2) FROM follow_up_work WHERE scope=?1 AND id=?2",
            (scope(account),slot(account)), |r| Ok((r.get::<_,Vec<u8>>(0)?,r.get::<_,u64>(1)?,r.get::<_,u64>(2)?)),
        ).optional().map_err(unavailable)?;
        let Some((bytes, delivered, pending)) = row else {
            return Ok(json!({"enabled":false}));
        };
        let items: Vec<Value> = serde_json::from_slice(&bytes)?;
        let completed = items.iter().filter(|r| r["done"] == true).count();
        let mut summary = json!({"enabled":true,"account":account,"delivered":delivered,"pending":pending,
            "active":items.len()-completed,"completed":completed});
        if details {
            summary["options"] = self.follow_up_preferences_for(account)?["options"].take();
            summary["reminders"] = Value::Array(
                items
                    .iter()
                    .filter(|r| r["account"] == account.as_str())
                    .map(|r| json!({"thread":r["thread"],"time":r["time"],"done":r["done"]}))
                    .collect(),
            );
        }
        Ok(summary)
    }
}

pub(super) fn stage_finish(
    tx: &rusqlite::Transaction<'_>,
    id: i64,
    items: &Value,
) -> io::Result<bool> {
    let received = tx
        .query_row(
            "DELETE FROM follow_up_events WHERE id=?1 AND id=(SELECT min(e.id) FROM follow_up_events e WHERE e.account=follow_up_events.account)
         AND account IN (SELECT id FROM follow_up_work WHERE scope=CASE id WHEN 1 THEN ?2 ELSE ?3 END) RETURNING received,account",
            (id,scope(AccountId::Work),scope(AccountId::Personal)),
            |row| Ok((row.get::<_, bool>(0)?,row.get::<_,i64>(1)?)),
        )
        .optional()
        .map_err(unavailable)?;
    if let Some((received, account)) = received {
        let effect = tx
            .execute(
                "UPDATE follow_up_work SET items=?1, delivered=delivered+?2 WHERE id=?3",
                (serde_json::to_vec(items)?, received, account),
            )
            .map_err(unavailable)?;
        let ack = tx
            .execute(
                "UPDATE follow_up_progress SET acknowledged=?1,failing=NULL,failures=0
             WHERE id=?2 AND acknowledged<?1 AND failures<3",
                [id, account],
            )
            .map_err(unavailable)?;
        if effect != 1 || ack != 1 {
            return Err(io::Error::other("incomplete Follow-ups acknowledgement"));
        }
    }
    Ok(received.is_some())
}
