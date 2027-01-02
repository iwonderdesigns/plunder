use super::*;

pub(super) enum BrowsePage<'a> {
    Headers,
    Desktop,
    Around {
        owner: &'a str,
        generation: &'a str,
        id: &'a str,
    },
    Selection,
}

pub(super) fn sender_matches(sender: &str, address: &str) -> bool {
    sender
        .parse::<lettre::message::Mailbox>()
        .is_ok_and(|sender| sender.email.to_string().eq_ignore_ascii_case(address))
}

impl Profile {
    pub(super) fn install_views(db: &Connection) -> Result<()> {
        db.create_scalar_function(
            "sender_matches",
            2,
            rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC
                | rusqlite::functions::FunctionFlags::SQLITE_UTF8,
            |ctx| {
                Ok(sender_matches(
                    ctx.get_raw(0).as_str()?,
                    ctx.get_raw(1).as_str()?,
                ))
            },
        )?;
        Self::install_automation(db)?;
        Self::install_reminders(db)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS private_notes(
                a TEXT,id TEXT,revision TEXT NOT NULL,body TEXT NOT NULL,PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS note_tasks(
                a TEXT,id TEXT,state TEXT NOT NULL CHECK(state IN ('open','done')),PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES private_notes ON UPDATE CASCADE ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS focus_account(
                slot INTEGER PRIMARY KEY CHECK(slot=1),a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
                generation TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS focus_filter(
                slot INTEGER PRIMARY KEY REFERENCES focus_account ON DELETE CASCADE,
                address TEXT NOT NULL, label TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS focus_paused(
                slot INTEGER PRIMARY KEY REFERENCES focus_account ON DELETE CASCADE);
            CREATE TEMP VIEW saved_focus AS SELECT a,address,label,slot FROM focus_account
                JOIN connections USING(a,generation) LEFT JOIN focus_filter USING(slot);
            CREATE TEMP VIEW focused AS SELECT a,address,label FROM saved_focus
                WHERE slot NOT IN (SELECT slot FROM focus_paused);
            CREATE TEMP VIEW focus_matches AS SELECT h.a,h.id FROM headers h
                JOIN focused f ON h.a=f.a LEFT JOIN local_labels l ON l.a=h.a AND l.id=h.id
                WHERE (coalesce(f.address,'')='' OR sender_matches(h.sender,f.address))
                AND (coalesce(f.label,'')='' OR f.label=l.name);
            CREATE TABLE IF NOT EXISTS privacy_reports(
                a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, generation TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS conversation_keys(a TEXT,id TEXT,thread TEXT NOT NULL,
                PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS conversation_members ON conversation_keys(a,thread);
            CREATE TABLE IF NOT EXISTS local_labels(a TEXT,id TEXT,name TEXT NOT NULL,
            PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS smart_folders(
                a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
                name TEXT NOT NULL COLLATE NOCASE,query TEXT NOT NULL,unread INTEGER NOT NULL,
                PRIMARY KEY(a,name));
            CREATE TABLE IF NOT EXISTS follow_up_reminders(a TEXT,id TEXT,due INTEGER NOT NULL,PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS waiting_for(
                a TEXT,id TEXT,PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES follow_up_reminders ON UPDATE CASCADE ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS snoozes(a TEXT,id TEXT,due INTEGER NOT NULL,PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS local_sent(a TEXT,id TEXT,PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TEMP VIEW provider_headers AS SELECT h.* FROM headers h
                WHERE NOT EXISTS(SELECT 1 FROM local_sent s WHERE s.a=h.a AND s.id=h.id);
            CREATE TABLE IF NOT EXISTS local_seen(a TEXT,id TEXT,generation TEXT NOT NULL,PRIMARY KEY(a,id),
                FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TEMP VIEW visible_headers AS SELECT h.a,h.id,h.received,h.sender,h.subject,
                h.unread AND NOT EXISTS(SELECT 1 FROM local_seen s JOIN connections USING(a,generation)
                    WHERE s.a=h.a AND s.id=h.id) AS unread,h.labels FROM headers h;
            CREATE TEMP VIEW waiting_messages AS
              SELECT a,id FROM waiting_for
              UNION ALL SELECT a,anchor FROM follow_up_contacts WHERE due IS NOT NULL;
            CREATE TEMP VIEW reminder_list AS
              SELECT a,id,due FROM follow_up_reminders
              UNION ALL
              SELECT f.a,f.anchor,min(f.due) FROM follow_up_contacts f
              JOIN headers h ON h.a=f.a AND h.id=f.anchor
              WHERE f.due IS NOT NULL AND NOT EXISTS(
                SELECT 1 FROM follow_up_reminders m WHERE m.a=f.a AND m.id=f.anchor)
              GROUP BY f.a,f.anchor;
            CREATE TEMP VIEW mail_view AS SELECT h.id,received,sender,subject,unread,
             EXISTS(SELECT 1 FROM parts p WHERE p.a=h.a AND p.id=h.id AND p.part=0),h.a AS owner,c.generation,
             EXISTS(SELECT 1 FROM stars s WHERE s.a=h.a AND s.id=h.id) OR
             ((SELECT json_extract(config,'$')='Gmail' FROM accounts WHERE alias=h.a) AND EXISTS(SELECT 1 FROM json_each(h.labels) WHERE value='STARRED')) AS starred,
             ls.id IS NULL AND EXISTS(SELECT 1 FROM edit_grants g JOIN accounts ON g.a=alias WHERE g.a=h.a AND status NOT IN ('disconnected','revoked')),
             (SELECT json_extract(config,'$')='Gmail' FROM accounts WHERE alias=h.a) AS gmail,
             EXISTS(SELECT 1 FROM json_each(h.labels) WHERE value=coalesce(json_extract(m.roles,'$.inbox'),json_extract(d.roles,'$.inbox'),'INBOX')) AS inbox,
             EXISTS(SELECT 1 FROM json_each(h.labels) WHERE value=coalesce(json_extract(m.roles,'$.trash'),json_extract(d.roles,'$.trash'),'TRASH')) AS trash,
             EXISTS(SELECT 1 FROM pending_edits e WHERE e.a=h.a AND e.id=h.id),
             json_extract(d.roles,'$.archive') IS NOT NULL AND json_extract(d.roles,'$.inbox') IS NOT NULL AND EXISTS(
                 SELECT 1 FROM json_each(h.labels) WHERE value IN (json_extract(d.roles,'$.archive'),json_extract(d.roles,'$.inbox'))),
             json_extract(d.roles,'$.trash') IS NOT NULL AND json_extract(d.roles,'$.inbox') IS NOT NULL AND EXISTS(
                 SELECT 1 FROM json_each(h.labels) WHERE value IN (json_extract(d.roles,'$.trash'),json_extract(d.roles,'$.inbox'))),
             EXISTS(SELECT 1 FROM json_each(h.labels) WHERE value=coalesce(json_extract(m.roles,'$.archive'),json_extract(d.roles,'$.archive'))) AS archived,
             EXISTS(SELECT 1 FROM json_each(h.labels) WHERE value IN ('SPAM','DRAFT','SENT')) AS special,
             EXISTS(SELECT 1 FROM json_each(h.labels) WHERE value=coalesce(json_extract(m.roles,'$.sent'),json_extract(d.roles,'$.sent'),'SENT')) AS sent,
             coalesce(l.name,'') AS local_label,
             EXISTS(SELECT 1 FROM manifests f WHERE f.a=h.a AND f.id=h.id AND json_array_length(f.files)>0) AS has_file,
             coalesce((SELECT due FROM snoozes z WHERE z.a=h.a AND z.id=h.id AND due>unixepoch()),0) AS wake,
             coalesce((SELECT due FROM follow_up_reminders z WHERE z.a=h.a AND z.id=h.id),
               (SELECT min(due) FROM follow_up_contacts f WHERE f.a=h.a AND f.anchor=h.id),0) AS reminder
             FROM visible_headers h LEFT JOIN local_sent ls ON ls.a=h.a AND ls.id=h.id LEFT JOIN local_labels l ON l.a=h.a AND l.id=h.id JOIN connections c ON c.a=h.a LEFT JOIN destinations d ON d.a=h.a LEFT JOIN mailbox_roles m ON m.a=h.a;")?;
        Ok(())
    }
    // Only the explicit note operation returns private text. It never joins mail_view.
    pub(super) fn private_note(&self, a: &str, v: &Value) -> Result<Value> {
        let id = field(v, "id")?;
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let (revision, body, task): (String, String, String) = tx
            .query_row(
                "SELECT coalesce(n.revision,''),coalesce(n.body,''),coalesce(t.state,'') FROM headers h
             LEFT JOIN private_notes n USING(a,id) LEFT JOIN note_tasks t USING(a,id) WHERE h.a=? AND h.id=?",
                params![a, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(Error::Stale)?;
        if v["action"] == "open-note" {
            return Ok(json!({"id":id,"revision":revision,"note":body,"task":task}));
        }
        if v["revision"] != revision {
            return Err(Error::Stale);
        }
        let note = v["note"].as_str().ok_or(Error::Invalid)?;
        if note.len() > 8192 || note.contains('\0') {
            return Err(Error::Invalid);
        }
        if note.trim().is_empty() {
            tx.execute(
                "DELETE FROM private_notes WHERE a=? AND id=?",
                params![a, id],
            )?;
        } else {
            let state = match v.get("task") {
                None => task.as_str(),
                Some(value) => value.as_str().ok_or(Error::Invalid)?,
            };
            if !matches!(state, "" | "open" | "done") {
                return Err(Error::Invalid);
            }
            // REPLACE cascades the old link. Recreate it on the same transaction.
            tx.execute(
                "INSERT OR REPLACE INTO private_notes VALUES(?,?,?,?)",
                params![a, id, auth::random()?, note],
            )?;
            if !state.is_empty() {
                tx.execute(
                    "INSERT INTO note_tasks VALUES(?,?,?)",
                    params![a, id, state],
                )?;
            }
        }
        tx.commit()?;
        Ok(json!({"id":id}))
    }

    pub(super) fn local_label(&self, account: &str, v: &Value) -> Result<Value> {
        self.check_generation(account, v)?;
        let ids = match v.get("ids") {
            None => vec![field(v, "id")?],
            Some(Value::Array(rows)) if (1..=100).contains(&rows.len()) => rows
                .iter()
                .map(|id| id.as_str().ok_or(Error::Invalid))
                .collect::<Result<Vec<_>>>()?,
            _ => return Err(Error::Invalid),
        };
        let tx = self.db.unchecked_transaction()?;
        let mut seen = std::collections::HashSet::new();
        for &id in &ids {
            if !seen.insert(id)
                || !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM headers WHERE a=? AND id=?)",
                    params![account, id],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Err(Error::Stale);
            }
            match v["label"].as_str() {
                Some("") => tx.execute(
                    "DELETE FROM local_labels WHERE a=? AND id=?",
                    params![account, id],
                )?,
                Some(label @ ("Studio" | "Travel" | "Receipts")) => tx.execute(
                    "INSERT OR REPLACE INTO local_labels VALUES(?,?,?)",
                    params![account, id, label],
                )?,
                _ => return Err(Error::Invalid),
            };
        }
        tx.commit()?;
        Ok(json!({"id":v["id"],"updated":ids.len(),"generation":v["generation"]}))
    }
    pub(super) fn follow_up(&self, a: &str, v: &Value) -> Result<()> {
        use plunder_plugin_host::{Grant, Operation, Plugin};
        let id = field(v, "id")?;
        let due = v["due"].as_i64().ok_or(Error::Invalid)?;
        let now = chrono::Utc::now().timestamp();
        if due != 0 && !(now + 1..=now + 366 * 86400).contains(&due) {
            return Err(Error::Invalid);
        }
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let (previous, sender, subject, received): (i64, String, String, i64) = tx
            .query_row(
                "SELECT reminder,sender,subject,received FROM mail_view WHERE owner=? AND id=?",
                params![a, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::Stale)?;
        if Some(previous) != v["previous"].as_i64() {
            return Err(Error::Stale);
        }
        if let Some(review) = v.get("command") {
            let command = self
                .commands(a)?
                .iter()
                .find(|c| json!(c) == *review)
                .ok_or(Error::Stale)?;
            if due == 0 || v["waiting"] != command.waiting || v["approved"] != true {
                return Err(Error::Invalid);
            }
            let label: String = tx.query_row(
                "SELECT local_label FROM mail_view WHERE owner=? AND id=?",
                params![a, id],
                |r| r.get(0),
            )?;
            if v["previousLabel"] != label {
                return Err(Error::Stale);
            }
            // Roll back the label together with the reminder if authorization
            // or the worker fails later in this transaction.
            tx.execute(
                "INSERT OR REPLACE INTO local_labels VALUES(?,?,?)",
                params![a, id, command.label],
            )?;
        }
        if due == 0 {
            if previous == 0 {
                return Err(Error::Stale);
            }
            tx.execute(
                "INSERT INTO reminder_history(a,id,due,completed,by_reply) VALUES(?,?,?,?,0)",
                params![a, id, previous, now],
            )?;
        }
        tx.execute(
            "DELETE FROM reminder_alerts WHERE a=? AND id=?",
            params![a, id],
        )?;
        // Explicit completion or replacement applies to the whole message.
        tx.execute(
            "DELETE FROM follow_up_contacts WHERE a=? AND anchor=?",
            params![a, id],
        )?;
        if due == 0 {
            tx.execute(
                "DELETE FROM follow_up_reminders WHERE a=? AND id=?",
                params![a, id],
            )?;
        } else {
            let generation = self.generation(a)?;
            Grant {
                account: a,
                generation: Some(field(v, "generation")?),
                scope: field(v, "scope")?,
            }
            .authorize(Plugin::FollowUps, a, Some(&generation), Operation::Remind)
            .ok_or(Error::Stale)?;
            // The host keeps the real account and message IDs. Only this
            // approved action can write a time back to the selected row.
            let input = json!({"account":"connected","items":[],"mail":{"account":"connected","thread":"selected","id":"selected",
                "from":sender,"subject":subject,"timestamp":received.checked_mul(1000).ok_or(Error::Invalid)?,"to":[]},
                "reminder":{"time":due*1000,"checked":false}});
            let reply =
                self.reminder.ok_or(Error::Invalid)?(&input.to_string()).ok_or(Error::Invalid)?;
            let rows: Value = serde_json::from_str(&reply).map_err(|_| Error::Invalid)?;
            if !rows.as_array().is_some_and(|rows| rows.len() == 1)
                || rows[0]["account"] != "connected"
                || rows[0]["thread"] != "selected"
                || rows[0]["time"] != due * 1000
                || rows[0]["done"] != false
            {
                return Err(Error::Invalid);
            }
            tx.execute(
                "INSERT OR REPLACE INTO follow_up_reminders VALUES(?,?,?)",
                params![a, id, due],
            )?;
            if v["waiting"] == true {
                tx.execute("INSERT INTO waiting_for VALUES(?,?)", params![a, id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub(super) fn snooze(&self, a: &str, v: &Value) -> Result<()> {
        let id = field(v, "id")?;
        let due = v["due"].as_i64().ok_or(Error::Invalid)?;
        let now = chrono::Utc::now().timestamp();
        if due != 0 && !(now + 1..=now + 366 * 86400).contains(&due) {
            return Err(Error::Invalid);
        }
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let old = tx
            .query_row(
                "SELECT wake FROM mail_view WHERE owner=? AND id=? AND inbox AND NOT trash",
                params![a, id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if old.is_none() || old != v["previous"].as_i64() {
            return Err(Error::Stale);
        }
        if due == 0 {
            tx.execute("DELETE FROM snoozes WHERE a=? AND id=?", params![a, id])?;
        } else {
            tx.execute(
                "INSERT OR REPLACE INTO snoozes VALUES(?,?,?)",
                params![a, id, due],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub(super) fn viewed(&self, a: &str, v: &Value) -> Result<Value> {
        self.record_view(a, v, true)
    }
    pub(super) fn record_view(&self, a: &str, v: &Value, immediate: bool) -> Result<Value> {
        self.check_generation(a, v)?;
        let id = field(v, "id")?;
        let unread: bool = self
            .db
            .query_row(
                "SELECT unread FROM visible_headers JOIN parts USING(a,id)
             WHERE a=?1 AND id=?2 AND part=0 AND NOT EXISTS(
                SELECT 1 FROM pending_edits WHERE a=?1 AND id=?2)",
                params![a, id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing)?;
        if unread {
            let mut local = true;
            if immediate && self.writable(a)? {
                let request = json!({"generation":v["generation"],"action":"read","ids":[id]});
                match self.edit_as(a, &request, activity::Source::Core) {
                    Ok(_) => local = false,
                    Err(Error::Offline | Error::SessionExpired | Error::Throttled(_)) => (),
                    Err(error) => return Err(error),
                }
            }
            if local {
                // Keep raw provider flags for incremental sync. A read-only
                // connection never gets an edit grant under this generation.
                self.db.execute(
                    "INSERT OR REPLACE INTO local_seen VALUES(?,?,?)",
                    params![a, id, field(v, "generation")?],
                )?;
            }
        }
        let count: i64 = self.db.query_row(
            "SELECT count(*) FROM visible_headers WHERE a=? AND unread",
            [a],
            |r| r.get(0),
        )?;
        Ok(json!({"generation":v["generation"],"unread":count,"badges":self.badges(a)?}))
    }

    fn badges(&self, account: &str) -> Result<Value> {
        let restricted = self.focus_filter(account)?.is_some();
        Ok(self.db.query_row("SELECT count(*) FILTER(WHERE inbox AND NOT trash AND wake=0),
            count(*) FILTER(WHERE starred AND NOT trash),count(*) FILTER(WHERE sent AND NOT trash),
            count(*) FILTER(WHERE NOT trash AND (archived OR (gmail AND NOT inbox AND NOT special))),
            count(*) FILTER(WHERE trash), count(*) FILTER(WHERE NOT trash AND local_label='Studio'),
            count(*) FILTER(WHERE NOT trash AND local_label='Travel'),
            count(*) FILTER(WHERE NOT trash AND local_label='Receipts'),count(*) FILTER(WHERE inbox AND NOT trash AND wake>0),
            (SELECT count(*) FROM reminder_list WHERE a=?1 AND (NOT ?2 OR id IN (SELECT id FROM focus_matches)))
            FROM mail_view WHERE owner=?1 AND unread AND (NOT ?2 OR id IN (SELECT id FROM focus_matches))", params![account,restricted], |r| {
            Ok(json!({"inbox":r.get::<_,i64>(0)?,"stars":r.get::<_,i64>(1)?,
                "sent":r.get::<_,i64>(2)?,"archive":r.get::<_,i64>(3)?,"trash":r.get::<_,i64>(4)?,
                "label:Studio":r.get::<_,i64>(5)?,"label:Travel":r.get::<_,i64>(6)?,"label:Receipts":r.get::<_,i64>(7)?,"snoozed":r.get::<_,i64>(8)?,"follow-ups":r.get::<_,i64>(9)?}))
        })?)
    }

    fn counts(&self) -> Result<Vec<Value>> {
        let mut st=self.db.prepare("SELECT alias,status,count(id),coalesce(sum(unread),0),min(received) FROM accounts LEFT JOIN visible_headers ON a=alias GROUP BY alias ORDER BY alias")?;
        let mut rows = Vec::new();
        let mut total = 0;
        let mut unread = 0;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })? {
            let (account, status, n, u, oldest) = row?;
            total += n;
            unread += u;
            let provider = match self.account(&account)?.ok_or(Error::Missing)?.0 {
                Config::Gmail => "gmail",
                Config::Imap { .. } => "imap",
                Config::Jmap { .. } => "jmap",
            };
            let badges = self.badges(&account)?;
            let next_wake: Option<i64> = self.db.query_row(
                "SELECT min(deadline) FROM (
                    SELECT min(due) AS deadline FROM snoozes WHERE a=?1 AND due>unixepoch()
                    UNION ALL SELECT min(expires) FROM inbox_bodies WHERE a=?1)",
                [&account],
                |r| r.get(0),
            )?;
            let scheduled = submission::enabled()
                && self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM submissions s JOIN connections c ON c.a=s.a
                    AND c.generation=s.generation WHERE s.a=? AND state='scheduled')",
                    [&account],
                    |r| r.get::<_, bool>(0),
                )?;
            let (policy, next_sync) = self.schedule_state(&account)?;
            let (subject_check, approval) = self.subject_status(&account)?;
            let next_reminder: Option<i64> = self.db.query_row(
                "SELECT min(due) FROM reminder_list WHERE a=?",
                [&account],
                |r| r.get(0),
            )?;
            rows.push(
                json!({"reminderScope":plunder_plugin_host::Plugin::connected_reminder_scope(),"nextReminder":next_reminder,"sendGuards":self.guard_summary(&account)?,"imapFiling":self.filing_status(&account)?,"subjectCheck":subject_check,"subjectApproval":approval,"nextSync":next_sync,"nextWake":next_wake,"scheduled":scheduled,"pendingCount":self.pending_count(&account)?,"sendSetup":submission::enabled(),"sender":self.sender(&account)?,"inboxUnread":badges["inbox"],"badges":badges,"drafts":self.draft_count(&account)?,"writable":self.writable(&account)?,"policy":policy,"generation":self.generation(&account)?,"provider":provider,"account":account,"status":status,"total":n,"unread":u,"oldest":oldest}),
            );
        }
        rows.push(json!({"unified":true,"total":total,"unread":unread}));
        Ok(rows)
    }
    // Save criteria only. Opening a folder uses the same scoped browse
    // request as the search field so new mail and read changes are reflected.
    fn smart_folders(&self, a: &str) -> Result<Vec<Value>> {
        let mut stmt = self
            .db
            .prepare("SELECT name,query,unread FROM smart_folders WHERE a=? ORDER BY name")?;
        Ok(stmt
            .query_map([a], |r| {
                Ok(json!({"name":r.get::<_,String>(0)?,
            "query":r.get::<_,String>(1)?,"unread":r.get::<_,bool>(2)?}))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub(super) fn smart_folder(&self, a: &str, v: &Value) -> Result<()> {
        let name = field(v, "name")?.trim();
        let query = v["query"].as_str().ok_or(Error::Invalid)?.trim();
        let unread = v["unread"].as_bool().ok_or(Error::Invalid)?;
        let remove = v["remove"].as_bool().ok_or(Error::Invalid)?;
        if name.is_empty()
            || name.chars().count() > 48
            || query.len() > 1024
            || (query.is_empty() && !unread)
            || (!remove && query::predicate(query, false).is_none())
            || name.chars().chain(query.chars()).any(char::is_control)
        {
            return Err(Error::Invalid);
        }
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let sql = if remove {
            "DELETE FROM smart_folders WHERE a=?1 AND name=?2 AND query=?3 AND unread=?4"
        } else {
            "INSERT OR IGNORE INTO smart_folders SELECT ?1,?2,?3,?4
                WHERE (SELECT count(*) FROM smart_folders WHERE a=?1)<32"
        };
        if tx.execute(sql, params![a, name, query, unread])? != 1 {
            return Err(Error::Stale);
        }
        tx.commit()?;
        Ok(())
    }
    pub(super) fn archive_help(&self, a: &str) -> Result<Option<&'static str>> {
        let roles = self.destinations(a)?;
        if roles.archive.is_some() {
            return Ok(None);
        }
        // Older caches predate X-GM-EXT-1 discovery. Use the configured
        // host only for guidance, never to authorize a Gmail label edit.
        let gmail = roles.gmail_labels
            || matches!(self.account(a)?,
            Some((Config::Imap {host, ..}, _, _)) if host.eq_ignore_ascii_case("imap.gmail.com"));
        Ok(Some(if gmail {
            "show-all-mail"
        } else {
            "check-archive"
        }))
    }

    pub(super) fn focus_filter(&self, account: &str) -> Result<Option<(String, String)>> {
        Ok(self
            .db
            .query_row(
                "SELECT address,label FROM focused WHERE a=? AND (address<>'' OR label<>'')",
                [account],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub(super) fn focus(&self) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT a FROM focused", [], |r| r.get(0))
            .optional()?)
    }

    pub(super) fn configure_privacy_report(&self, a: &str, v: &Value) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        if v["enabled"].as_bool().ok_or(Error::Invalid)? {
            tx.execute(
                "INSERT OR REPLACE INTO privacy_reports VALUES(?,?)",
                params![a, field(v, "generation")?],
            )?;
        } else {
            tx.execute("DELETE FROM privacy_reports WHERE a=?", [a])?;
        }
        tx.commit()?;
        Ok(())
    }

    // Derive counts from the current reader cache. No history of URLs or openings.
    fn privacy_report(&self, a: &str) -> Result<Value> {
        let report = self
            .db
            .query_row(
                "SELECT count(i.id), coalesce(sum(EXISTS(
                SELECT 1 FROM json_each(i.refs) ref WHERE json_extract(ref.value,'$.tracker') = 1
             )),0)
             FROM privacy_reports p JOIN connections c USING(a,generation)
             LEFT JOIN reader_images i ON i.a=p.a AND json_array_length(i.refs)>0
             WHERE p.a=? GROUP BY p.a",
                [a],
                |r| Ok(json!({"remote":r.get::<_, i64>(0)?, "tracker":r.get::<_, i64>(1)?})),
            )
            .optional()?;
        Ok(report.unwrap_or(Value::Null))
    }

    pub fn status(&self, desktop: bool) -> Result<()> {
        let focus = self.focus()?;
        let saved: Option<(String, String, String)> = self
            .db
            .query_row(
                "SELECT a,coalesce(address,''),coalesce(label,'') FROM saved_focus",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        for mut row in self.counts()? {
            if desktop && let Some(a) = row["account"].as_str() {
                let archive_help = if row["provider"] == "imap" && row["writable"] == true {
                    self.archive_help(a)?
                } else {
                    None
                };
                let index = self.index_status(a)?;
                let snippets = self.snippets(a)?;
                let writing = self.writing(a)?;
                let focused = focus.as_deref() == Some(a);
                let preset = saved.as_ref().filter(|r| r.0 == a);
                let (address, label) = preset
                    .map(|r| (r.1.as_str(), r.2.as_str()))
                    .unwrap_or_default();
                let privacy = self.privacy_report(a)?;
                let automation = self.automation_settings(a)?;
                let muted = self.muted_sender(a)?;
                let mode = self.alert_mode(a)?;
                let identities = self.identities(a)?;
                let folders = self.smart_folders(a)?;
                let commands = self.commands(a)?;
                let undo = self.undo_targets(a)?;
                let copy_sender = self.copy_sender(a)?;
                if let Some(reason) = archive_help {
                    row["archiveHelp"] = json!(reason);
                }
                row["undo"] = json!(undo);
                row["copySender"] = json!(copy_sender);
                row["smartFolders"] = json!(folders);
                row["followUpCommands"] = json!(commands);
                row["identities"] = json!(identities);
                row["mutedSender"] = json!(muted);
                row["alerts"] = json!(mode);
                row["focused"] = json!(focused);
                row["focusPaused"] = json!(preset.is_some() && !focused);
                row["focusSender"] = json!(address);
                row["focusLabel"] = json!(label);
                row["privacyReport"] = privacy;
                row["attachmentIndex"] = index;
                row["automation"] = automation;
                row["snippets"] = json!(snippets);
                row["writing"] = writing;
            }
            println!("{row}")
        }
        Ok(())
    }
    // Page a single account or the unified list. Never load a body for a list
    // preview, including when it is already available in the encrypted cache.
    pub fn headers(&self, account: &str, offset: i64) -> Result<Value> {
        self.browse(account, offset, "all", "", false)
    }
    pub fn browse(
        &self,
        account: &str,
        offset: i64,
        folder: &str,
        query: &str,
        unread_only: bool,
    ) -> Result<Value> {
        self.browse_rows(
            account,
            offset,
            folder,
            query,
            unread_only,
            BrowsePage::Headers,
        )
    }

    pub(super) fn browse_rows(
        &self,
        account: &str,
        offset: i64,
        folder: &str,
        query: &str,
        unread_only: bool,
        page: BrowsePage<'_>,
    ) -> Result<Value> {
        let selection = matches!(page, BrowsePage::Selection);
        let notification = folder == "notification";
        if offset < 0
            || query.len() > (if notification { 16384 } else { 1024 })
            || (selection && offset != 0)
        {
            return Err(Error::Invalid);
        }
        // "*" cannot be an account alias. The combined view is cache-only
        // until the user explicitly selects a message to read.
        let status = if account == "*" {
            "local".into()
        } else {
            self.account(account)?.ok_or(Error::Missing)?.2
        };
        // Both counts and pages use the same predicate. Search text stays in
        // bound parameters and never becomes a provider request or argv.
        let filter = match folder {
            "conversation" => "1",
            "all" if query.is_empty() => "NOT inbox OR trash OR wake=0",
            "all" => "1",
            "notification" if !query.is_empty() => "1",
            "inbox" => "inbox AND NOT trash AND wake=0",
            "attachments" => "has_file AND NOT trash",
            "attachments-local" => {
                "has_file AND NOT trash AND (owner,id) IN
                (SELECT a,id FROM parts WHERE part>0)"
            }
            "attachments-images" => {
                "has_file AND NOT trash AND (owner,id) IN
                (SELECT manifests.a,manifests.id FROM manifests,json_each(files) AS item WHERE
                lower(substr(json_extract(item.value,'$.name'),-4)) IN ('.jpg','.png','.gif')
                OR lower(substr(json_extract(item.value,'$.name'),-5)) IN ('.jpeg','.webp'))"
            }
            "notes" => "(owner,id) IN (SELECT a,id FROM private_notes)",
            "tasks" => "(owner,id) IN (SELECT a,id FROM note_tasks WHERE state='open')",
            "tasks-done" => "(owner,id) IN (SELECT a,id FROM note_tasks WHERE state='done')",
            "follow-ups" => "reminder>0",
            "waiting-for" => "reminder>0 AND waiting",
            "follow-ups-completed" => "1",
            "snoozed" => "inbox AND NOT trash AND wake>0",
            "sent" => "sent AND NOT trash",
            "label:Studio" => "local_label='Studio' AND NOT trash",
            "label:Travel" => "local_label='Travel' AND NOT trash",
            "label:Receipts" => "local_label='Receipts' AND NOT trash",
            "stars" => "starred AND NOT trash",
            "archive" => "NOT trash AND (archived OR (gmail AND NOT inbox AND NOT special))",
            "trash" => "trash",
            _ => return Err(Error::Invalid),
        };
        // Keep the ordinary inbox query unchanged. Group repeat completions
        // by message so reader anchors and bulk actions retain unique targets.
        let history = folder == "follow-ups-completed";
        let attachments = matches!(
            folder,
            "attachments" | "attachments-local" | "attachments-images"
        );
        let projection = if attachments {
            "SELECT h.*, EXISTS(SELECT 1 FROM waiting_messages w
                WHERE w.a=h.owner AND w.id=h.id) AS waiting,
                (SELECT substr(group_concat(json_extract(value,'$.name'),', '),1,512)
                 FROM json_each(f.files)) AS filenames
             FROM mail_view h JOIN manifests f ON f.a=h.owner AND f.id=h.id"
        } else if history {
            "SELECT h.*,c.seq AS completion_seq,c.completed,c.by_reply,c.due,
                (SELECT count(*) FROM reminder_history e WHERE e.a=h.owner AND e.id=h.id AND e.pending_mid IS NULL)
             FROM mail_view h JOIN reminder_history c ON c.a=h.owner AND c.id=h.id
             AND c.seq=(SELECT max(seq) FROM reminder_history e WHERE e.a=h.owner AND e.id=h.id AND e.pending_mid IS NULL)"
        } else {
            "SELECT h.*, EXISTS(SELECT 1 FROM waiting_messages w
                WHERE w.a=h.owner AND w.id=h.id) AS waiting FROM mail_view h"
        };
        let (predicate, query) = if folder == "conversation" {
            if query.is_empty() {
                return Err(Error::Invalid);
            }
            ("h.owner=json_extract(?3,'$.account') AND h.generation=json_extract(?3,'$.generation')
              AND h.id IN (SELECT member.id FROM conversation_keys root JOIN conversation_keys member USING(a,thread)
              WHERE root.a=json_extract(?3,'$.account') AND root.id=json_extract(?3,'$.id'))".to_owned(), query.to_owned())
        } else if notification {
            // Use the same scoped set for paging, refresh and Select all.
            (
                "(h.owner,h.generation,h.id) IN (SELECT json_extract(value,'$.account'),
                json_extract(value,'$.generation'),json_extract(value,'$.id') FROM json_each(?3))"
                    .to_owned(),
                query.to_owned(),
            )
        } else if let Some(parsed) = query::predicate(query, attachments) {
            parsed
        } else {
            if selection {
                return Err(Error::Invalid);
            }
            return Ok(
                json!({"account":account,"generation":if account=="*"{None}else{Some(self.generation(account)?)},"writable":self.writable(account)?,"status":status,"total":0,"unread":0,"offset":0,"headers":[],"queryError":true}),
            );
        };
        let source = format!("{projection} WHERE h.owner = CASE WHEN ?1='*' THEN coalesce((SELECT a FROM focused),h.owner) ELSE ?1 END
             AND (?1<>'*' OR NOT EXISTS(SELECT 1 FROM focused WHERE address<>'' OR label<>'')
                  OR h.id IN (SELECT id FROM focus_matches))
             AND (NOT ?2 OR unread)
             AND (?3='' OR {predicate})");
        // Keep the count and target IDs on one SQLite snapshot. Large
        // selections fail closed instead of silently editing the first page.
        let _snapshot = self.db.unchecked_transaction()?;
        // Follow an open message only on background refresh. Resolve it
        // inside the filtered view, including its connection generation.
        let view = format!("({source}) WHERE ({filter})");
        let sort = if history {
            "completion_seq"
        } else if matches!(folder, "follow-ups" | "waiting-for") {
            "-reminder"
        } else {
            "received"
        };
        let anchor = if let BrowsePage::Around {
            owner,
            generation,
            id,
        } = page
        {
            self.db
                .query_row(
                    &format!("SELECT {sort} FROM {view} AND owner=?4 AND generation=?5 AND id=?6"),
                    params![account, unread_only, query, owner, generation, id],
                    |r| Ok((r.get::<_, i64>(0)?, owner, id)),
                )
                .optional()?
        } else {
            None
        };
        const PAGE_SIZE: i64 = 50;
        let counts = "count(*),coalesce(sum(unread),0)";
        let (total, unread, offset): (i64, i64, i64) = if let Some((received, owner, id)) = anchor {
            // Count preceding rows in the same pass as the badges. Match
            // the descending date and ascending account/ID tie breakers below.
            self.db.query_row(
                &format!(
                    "SELECT {counts},count(*) FILTER (WHERE {sort}>?4 OR
                    ({sort}=?4 AND (owner,id)<(?5,?6))) FROM {view}"
                ),
                params![account, unread_only, query, received, owner, id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get::<_, i64>(2)? / PAGE_SIZE * PAGE_SIZE,
                    ))
                },
            )?
        } else {
            self.db.query_row(
                &format!("SELECT {counts} FROM {view}"),
                params![account, unread_only, query],
                |r| Ok((r.get(0)?, r.get(1)?, offset)),
            )?
        };
        if selection && total > 5000 {
            return Err(Error::Invalid);
        }
        let size = if selection { 5001 } else { PAGE_SIZE };
        let offset = offset.min((total - 1).max(0) / size * size);
        let mut statement = self.db.prepare(&format!(
            "SELECT * FROM {view} ORDER BY {sort} DESC,owner,id LIMIT ?4 OFFSET ?5"
        ))?;
        // Only private desktop pages get bounded snippets. Never fetch a body
        // for a preview or return text in CLI headers or selection snapshots.
        let mut details = self.db.prepare_cached(
            "SELECT (SELECT substr(data,1,512) FROM parts WHERE a=?1 AND id=?2 AND part=0),
             (SELECT count(*) FROM conversation_keys root JOIN conversation_keys member USING(a,thread)
              WHERE root.a=?1 AND root.id=?2 AND (?3 OR member.id IN (SELECT id FROM focus_matches)))")?;
        let unrestricted = account != "*"
            || !self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM focused WHERE address<>'' OR label<>'')",
                [],
                |r| r.get::<_, bool>(0),
            )?;
        let rows = statement
            .query_map(params![account, unread_only, query, size, offset], |r| {
                let mut row=json!({
                    "id":r.get::<_,String>(0)?, "account":r.get::<_,String>(6)?,"generation":r.get::<_,String>(7)?,
                    "label":r.get::<_,String>(19)?,
                    "wake":r.get::<_,i64>(21)?,
                    "canArchive":r.get::<_,bool>(14)?,"canTrash":r.get::<_,bool>(15)?,
                    "pending":r.get::<_,bool>(13)?,"starred":r.get::<_,bool>(8)?,"writable":r.get::<_,bool>(9)?,"gmail":r.get::<_,bool>(10)?,
                    "inbox":r.get::<_,bool>(11)?,"trash":r.get::<_,bool>(12)?,
                    "unread":r.get::<_,bool>(4)?
                });
                if !selection {
                    let sender = r.get::<_,String>(2)?;
                    row["sender"]=json!(sender.chars().take(512).collect::<String>());
                    row["subject"]=json!(r.get::<_,String>(3)?.chars().take(1024).collect::<String>());
                    row["received"]=json!(r.get::<_,i64>(1)?);
                    row["reminder"]=json!(r.get::<_,i64>(22)?);
                    if !history && row["reminder"] != 0 {
                        row["waiting"]=json!(r.get::<_,bool>("waiting")?);
                    }
                    if history {
                        row["completed"]=json!(r.get::<_,i64>(24)?);
                        row["byReply"]=json!(r.get::<_,bool>(25)?);
                        row["previousDue"]=json!(r.get::<_,i64>(26)?);
                        row["completionCount"]=json!(r.get::<_,i64>(27)?);
                    }
                    row["attachment"]=json!(r.get::<_,bool>(20)?);
                    if attachments {
                        row["filenames"]=json!(r.get::<_,Option<String>>("filenames")?);
                    }
                    row["cached"]=json!(r.get::<_,bool>(5)?);
                    if matches!(page, BrowsePage::Desktop | BrowsePage::Around { .. }) {
                        if let Some(domain) = images::sender_domain(&sender) {
                            row["senderDomain"] = json!(domain);
                        }
                        let (snippet,count) = details.query_row(params![row["account"].as_str(),row["id"].as_str(),unrestricted],
                            |d| Ok((d.get::<_,Option<Vec<u8>>>(0)?,d.get::<_,i64>(1)?)))?;
                        if let Some(bytes) = snippet {
                            let text = String::from_utf8_lossy(&bytes);
                            row["preview"] = json!(text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect::<String>());
                        }
                        if count>1 {row["conversationCount"] = json!(count);}
                    }
                }
                Ok(row)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(
            json!({"account":account,"generation":if account=="*"{None}else{Some(self.generation(account)?)},"drafts":self.draft_count(account)?,"writable":self.writable(account)?,"status":status,"total":total,"unread":unread,"offset":offset,"headers":rows}),
        )
    }

    pub fn hits(&self, query: &str) -> Result<Vec<Value>> {
        let mut stmt=self.db.prepare("SELECT h.a,h.id,sender,subject,received,unread,data FROM visible_headers h LEFT JOIN parts p ON h.a=p.a AND h.id=p.id AND p.part=0 ORDER BY received DESC,h.a,h.id")?;
        let mut rows = stmt.query([])?;
        let mut matches = vec![];
        let q = query.to_lowercase();
        while let Some(r) = rows.next()? {
            let sender: String = r.get(2)?;
            let subject: String = r.get(3)?;
            let body = r.get_ref(6)?.as_blob_or_null().map_err(storage)?;
            if q.is_empty()
                || sender.to_lowercase().contains(&q)
                || subject.to_lowercase().contains(&q)
                || body.is_some_and(|v| String::from_utf8_lossy(v).to_lowercase().contains(&q))
            {
                matches.push(json!({"account":r.get::<_,String>(0)?,"id":r.get::<_,String>(1)?,"sender":sender,"subject":subject,"received":r.get::<_,i64>(4)?,"unread":r.get::<_,bool>(5)?,"cached":body.is_some()}));
            }
        }
        Ok(matches)
    }
    pub fn local(&self, q: &str) -> Result<()> {
        for row in self.hits(q)? {
            println!("{row}")
        }
        Ok(())
    }
    pub fn notifications(&self, a: &str) -> Result<()> {
        let mut st = self
            .db
            .prepare("SELECT id FROM arrivals WHERE a=? ORDER BY id")?;
        for id in st.query_map([a], |r| r.get::<_, String>(0))? {
            println!("{}", json!({"account":a,"new":id?}))
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::{
        sync::{fixtures::*, *},
        *,
    };
    #[test]
    fn viewing_requires_a_cached_body_and_preserves_provider_flags() {
        let p = profile();
        for a in ["a", "b"] {
            p.pull(a, &mut complete("shared")).unwrap();
        }
        let v = json!({"generation":p.generation("a").unwrap(),"id":"same"});
        assert_eq!(p.viewed("a", &v), Err(Error::Missing));
        p.db.execute("INSERT INTO parts VALUES('a','same',0,x'41')", [])
            .unwrap();
        assert_eq!(p.viewed("a", &v).unwrap()["unread"], 0);
        p.pull("a", &mut complete("shared")).unwrap();
        assert_eq!(p.counts().unwrap()[2]["unread"], 1);
        assert_eq!(
            p.browse("*", 0, "all", "", true).unwrap()["headers"][0]["account"],
            "b"
        );
        assert!(
            p.db.query_row("SELECT unread FROM provider_headers WHERE a='a'", [], |r| r
                .get::<_, bool>(0))
                .unwrap()
        );
        // After seeing a provider read, a later provider unread wins.
        let mut seen = complete("shared");
        seen.0[0].as_mut().unwrap().rows[0].unread = false;
        p.pull("a", &mut seen).unwrap();
        p.pull("a", &mut complete("shared")).unwrap();
        assert_eq!(p.counts().unwrap()[2]["unread"], 2);
        assert_eq!(p.viewed("a", &v).unwrap()["unread"], 0);
        p.db.execute("UPDATE connections SET generation='new' WHERE a='a'", [])
            .unwrap();
        assert_eq!(p.viewed("a", &v), Err(Error::Stale));
        assert_eq!(p.counts().unwrap()[2]["unread"], 2);
    }
    #[test]
    fn identical_ids_are_independent_even_when_revoked() {
        let p = profile();
        for a in ["a", "b"] {
            p.pull(a, &mut complete("shared")).unwrap();
            p.db.execute(
                "INSERT INTO parts VALUES(?,'same',0,?)",
                params![a, format!("private {a}").as_bytes()],
            )
            .unwrap();
        }
        p.db.execute("UPDATE accounts SET status='revoked' WHERE alias='a'", [])
            .unwrap();
        assert_eq!(p.sync("a", None), Err(Error::Authorization));
        assert_eq!(p.counts().unwrap()[2]["unread"], 2);
        assert_eq!(p.counts().unwrap()[1]["status"], "connected");
        assert_eq!(p.hits("shared").unwrap().len(), 2);
        assert_eq!(p.hits("PRIVATE B").unwrap()[0]["account"], "b");
        assert_eq!(p.cached("a", "same", 0).unwrap().unwrap(), b"private a");
        p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
            .unwrap();
        assert!(p.cached("a", "same", 0).unwrap().is_none());
        assert_eq!(p.cached("b", "same", 0).unwrap().unwrap(), b"private b");
        assert_eq!(p.counts().unwrap()[1]["total"], 1);
    }
    #[test]
    fn only_new_unread_arrivals_notify_once() {
        let p = profile();
        p.pull("a", &mut complete("history")).unwrap();
        let count = || {
            p.db.query_row("SELECT count(*) FROM arrivals", [], |r| r.get::<_, i32>(0))
                .unwrap()
        };
        assert_eq!(count(), 0);
        for unread in [true, true, false] {
            let new = Header {
                id: "new".into(),
                received: chrono::Utc::now().timestamp(),
                unread,
                ..row("next")
            };
            p.pull(
                "a",
                &mut Fake(
                    [Ok(Page {
                        rows: vec![new],
                        done: true,
                        ..Page::default()
                    })]
                    .into(),
                ),
            )
            .unwrap();
            assert_eq!(count(), unread as i32);
        }
    }
}

#[test]
fn desktop_pages_are_scoped_and_never_include_cached_bodies() {
    let p = crate::sync::fixtures::profile();
    for a in ["a", "b"] {
        for id in 1..=51 {
            p.db.execute(
                "INSERT INTO headers VALUES(?,?,?,'sender',?,1,'[]')",
                params![a, id.to_string(), id, a],
            )
            .unwrap();
        }
    }
    p.db.execute(
        "INSERT INTO parts VALUES('a','51',0,?)",
        [b"private text".as_slice()],
    )
    .unwrap();
    p.db.execute(
        "UPDATE headers SET sender='Maya <maya@Studio.Example.org>' WHERE id='51'",
        [],
    )
    .unwrap();
    let desktop = p
        .browse_rows("a", 0, "all", "", true, BrowsePage::Desktop)
        .unwrap();
    assert_eq!(desktop["headers"][0]["senderDomain"], "studio.example.org");
    assert!(
        p.headers("a", 0).unwrap()["headers"][0]
            .get("senderDomain")
            .is_none()
    );
    let targets = p
        .browse_rows("*", 0, "all", "", true, BrowsePage::Selection)
        .unwrap();
    assert_eq!(targets["headers"].as_array().unwrap().len(), 102);
    assert_eq!(targets["headers"][0]["wake"], 0);
    assert!(targets["headers"][0].get("sender").is_none());
    assert!(targets["headers"][0].get("subject").is_none());
    assert!(!targets.to_string().contains("private text"));
    let filtered = p
        .browse_rows("a", 0, "all", "private text", true, BrowsePage::Selection)
        .unwrap();
    assert_eq!(filtered["headers"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["headers"][0]["id"], "51");
    let page = p.headers("a", 0).unwrap();
    assert_eq!(page["total"], 51);
    assert_eq!(page["headers"].as_array().unwrap().len(), 50);
    assert_eq!(page["headers"][0]["id"], "51");
    assert_eq!(page["headers"][0]["cached"], true);
    assert!(!page.to_string().contains("private text"));
    let last = p.headers("b", 50).unwrap();
    assert_eq!(last["headers"][0]["subject"], "b");
    assert_eq!(last["headers"][0]["id"], "1");
    assert_eq!(p.headers("b", 0).unwrap()["headers"][0]["cached"], false);
    let all = p.headers("*", 0).unwrap();
    assert_eq!(all["unread"], 102);
    let first = &all["headers"][0];
    let second = &all["headers"][1];
    assert_eq!(first["id"], second["id"]);
    assert_ne!(first["generation"], second["generation"]);
    assert_eq!(first["account"], "a");
    assert_eq!(second["account"], "b");
    assert!(p.headers("missing", 0).is_err());
    assert!(p.headers("a", -1).is_err());
}

#[test]
fn refresh_follows_only_a_matching_message_across_pages() {
    let p = sync::fixtures::profile();
    p.db.execute_batch(
        r#"
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<49)
        INSERT INTO headers SELECT 'a','new-'||n,20,'Lab','News',1,'["INBOX"]' FROM seq;
        INSERT INTO headers VALUES('a','same',10,'Lab','First',1,'["INBOX"]'),
                                  ('b','same',10,'Lab','Second',1,'["INBOX"]'),
                                  ('b','tail',9,'Lab','Last',1,'["INBOX"]');
    "#,
    )
    .unwrap();
    let mut request = json!({"folder":"inbox","offset":0,"unread":false,"query":"",
        "anchor":{"account":"b","id":"same","generation":p.generation("b").unwrap()}});
    let page = p.desktop_browse("*", &request).unwrap();
    assert_eq!(page["offset"], 50);
    assert_eq!(page["headers"][0]["account"], "b");
    assert_eq!(page["headers"][0]["id"], "same");
    assert_eq!(p.desktop_browse("a", &request).unwrap()["offset"], 0);
    request["offset"] = json!(50);
    request["query"] = json!("Second");
    assert_eq!(p.desktop_browse("*", &request).unwrap()["offset"], 0);
    request["offset"] = json!(0);
    request["query"] = json!("");
    request["anchor"]["generation"] = json!("replaced");
    assert_eq!(p.desktop_browse("*", &request).unwrap()["offset"], 0);
    request["anchor"]["generation"] = json!(p.generation("b").unwrap());
    p.db.execute("UPDATE headers SET unread=0 WHERE a='b' AND id='same'", [])
        .unwrap();
    request["unread"] = json!(true);
    assert_eq!(p.desktop_browse("*", &request).unwrap()["offset"], 0);
    p.db.execute("DELETE FROM headers WHERE a='b' AND id='same'", [])
        .unwrap();
    request["unread"] = json!(false);
    assert_eq!(p.desktop_browse("*", &request).unwrap()["offset"], 0);
}

#[test]
fn connected_views_share_a_scoped_filter_before_paging() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Fixture")).unwrap();
    }
    p.db.execute(
        "UPDATE headers SET labels='[\"INBOX\",\"STARRED\"]' WHERE a='a'",
        [],
    )
    .unwrap();
    p.db.execute(
        "UPDATE headers SET labels='[\"TRASH\"]',unread=0 WHERE a='b'",
        [],
    )
    .unwrap();
    p.db.execute(
        "INSERT INTO parts VALUES('b','same',0,?)",
        [b"local body".as_slice()],
    )
    .unwrap();
    let page = |folder, q, unread| p.browse("*", 0, folder, q, unread).unwrap();
    assert_eq!(page("inbox", "", false)["total"], 1);
    assert_eq!(page("stars", "fixture", true)["headers"][0]["account"], "a");
    assert_eq!(
        page("trash", "local body", false)["headers"][0]["account"],
        "b"
    );
    assert_eq!(page("trash", "", true)["total"], 0);
    assert_eq!(page("all", "%", false)["total"], 0);
    assert_eq!(
        p.browse("a", 0, "all", "local body", false).unwrap()["total"],
        0
    );
    assert!(p.browse("*", 0, "invalid", "", false).is_err());
}

#[test]
fn labels_and_badges_are_local_and_scoped() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Test")).unwrap();
    }
    let batch =
        json!({"ids":["same","gone"],"label":"Studio","generation":p.generation("a").unwrap()});
    assert_eq!(p.local_label("a", &batch), Err(Error::Stale));
    assert_eq!(p.badges("a").unwrap()["label:Studio"], 0);
    let mut v = json!({"id":"same","label":"Travel","generation":p.generation("a").unwrap()});
    assert_eq!(p.local_label("b", &v), Err(Error::Stale));
    p.local_label("a", &v).unwrap();
    let page = p.browse("*", 0, "label:Travel", "", false).unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["headers"][0]["label"], "Travel");
    assert_eq!(p.badges("a").unwrap()["label:Travel"], 1);
    p.db.execute(
        "UPDATE headers SET labels=json_array('SENT') WHERE a='a'",
        [],
    )
    .unwrap();
    assert_eq!(p.browse("*", 0, "sent", "", false).unwrap()["total"], 1);
    v["label"] = json!("");
    p.local_label("a", &v).unwrap();
    assert_eq!(p.badges("a").unwrap()["label:Travel"], 0);
}

#[test]
fn local_snooze_survives_resync_and_expires_without_writing_to_provider() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Snooze")).unwrap();
    }
    p.db.execute("UPDATE headers SET labels=json_array('INBOX'),unread=1", [])
        .unwrap();
    let due = chrono::Utc::now().timestamp() + 3600;
    let mut v = json!({"action":"snooze","generation":p.generation("a").unwrap(),"id":"same","due":due,"previous":0});
    p.manage("a", &v).unwrap();
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    assert_eq!(p.browse("*", 0, "inbox", "", false).unwrap()["total"], 1);
    assert_eq!(p.badges("a").unwrap()["snoozed"], 1);
    assert_eq!(
        p.browse("*", 0, "snoozed", "", false).unwrap()["headers"][0]["account"],
        "a"
    );
    assert_eq!(p.browse("a", 0, "all", "", false).unwrap()["total"], 0);
    p.pull("a", &mut sync::fixtures::complete("Changed"))
        .unwrap();
    p.db.execute("UPDATE headers SET labels=json_array('INBOX')", [])
        .unwrap();
    assert_eq!(p.browse("*", 0, "snoozed", "", false).unwrap()["total"], 1);
    v["previous"] = json!(due);
    v["due"] = json!(0);
    p.manage("a", &v).unwrap();
    p.db.execute("INSERT INTO snoozes VALUES('a','same',unixepoch()-1)", [])
        .unwrap();
    assert_eq!(p.browse("*", 0, "inbox", "", false).unwrap()["total"], 2);
}

#[test]
fn smart_folders_are_private_live_queries_with_guarded_removal() {
    let p = sync::fixtures::profile();
    let mut v = json!({"action":"smart-folder","generation":p.generation("a").unwrap(),
        "name":"Proofs","query":"Fixture","unread":false,"remove":false});
    p.manage("a", &v).unwrap();
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    assert!(p.smart_folders("b").unwrap().is_empty());
    let rows = p.smart_folders("a").unwrap();
    let q = rows[0]["query"].as_str().unwrap();
    assert_eq!(p.browse("a", 0, "all", q, false).unwrap()["total"], 0);
    p.pull("a", &mut sync::fixtures::complete("Fixture"))
        .unwrap();
    assert_eq!(p.browse("a", 0, "all", q, false).unwrap()["total"], 1);
    v["remove"] = json!(true);
    v["unread"] = json!(true);
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    v["unread"] = json!(false);
    p.manage("a", &v).unwrap();
    assert!(p.smart_folders("a").unwrap().is_empty());
}

#[test]
fn connected_reminders_follow_the_selected_account_and_sort_by_due_time() {
    let mut p = sync::fixtures::profile();
    p.reminder = Some(|input| {
        let request: Value = serde_json::from_str(input).unwrap();
        assert_eq!(request["mail"]["id"], "selected");
        Some(json!([{"account":"connected","thread":"selected","time":request["reminder"]["time"],"done":false}]).to_string())
    });
    let due = chrono::Utc::now().timestamp() + 3600;
    for (a, time) in [("a", due + 10), ("b", due)] {
        p.pull(a, &mut sync::fixtures::complete("Follow up"))
            .unwrap();
        let mut v = json!({"action":"follow-up","scope":"old","waiting":a=="b","generation":p.generation(a).unwrap(),"id":"same","due":time,"previous":0});
        assert_eq!(p.manage(a, &v), Err(Error::Stale));
        v["scope"] = json!(plunder_plugin_host::Plugin::connected_reminder_scope());
        p.manage(a, &v).unwrap();
        assert_eq!(p.manage(a, &v), Err(Error::Stale));
        assert_eq!(p.badges(a).unwrap()["follow-ups"], 1);
    }
    let page = p.browse("*", 0, "follow-ups", "", false).unwrap();
    assert_eq!(page["headers"][0]["account"], "b");
    assert_eq!(page["headers"][0]["reminder"], due);
    let waiting = || p.browse("*", 0, "waiting-for", "", false).unwrap();
    assert_eq!(waiting()["total"], 1);
    assert_eq!(waiting()["headers"][0]["account"], "b");
    p.manage("b",&json!({"action":"follow-up","generation":p.generation("b").unwrap(),"id":"same","previous":due,"due":0})).unwrap();
    assert_eq!(waiting()["total"], 0);
    assert_eq!(
        p.browse("*", 0, "follow-ups", "", false).unwrap()["total"],
        1
    );
}

#[test]
fn connected_privacy_reports_require_current_consent() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.db.execute("INSERT INTO headers(a,id,received) VALUES(?,'same',1)", [a])
            .unwrap();
        p.db.execute(
            "INSERT INTO reader_images VALUES(?,'same',?)",
            params![a, r#"[{"tracker":true},{"tracker":true}]"#],
        )
        .unwrap();
    }
    assert_eq!(p.privacy_report("a").unwrap(), Value::Null);
    let mut change =
        json!({"action":"privacy-report","generation":p.generation("a").unwrap(),"enabled":true});
    p.manage("a", &change).unwrap();
    assert_eq!(
        p.privacy_report("a").unwrap(),
        json!({"remote":1,"tracker":1})
    );
    assert_eq!(p.privacy_report("b").unwrap(), Value::Null);
    change["enabled"] = json!(false);
    p.manage("a", &change).unwrap();
    assert_eq!(p.privacy_report("a").unwrap(), Value::Null);
    change["enabled"] = json!(true);
    p.manage("a", &change).unwrap();
    p.db.execute("UPDATE connections SET generation='next' WHERE a='a'", [])
        .unwrap();
    assert_eq!(p.privacy_report("a").unwrap(), Value::Null);
    assert_eq!(p.manage("a", &change), Err(Error::Stale));
}

#[test]
fn focus_defers_other_accounts_without_overwriting_alerts() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Shared subject"))
            .unwrap();
    }
    let mut rule = json!({"action":"focus","enabled":true,"generation":p.generation("a").unwrap()});
    p.manage(
        "b",
        &json!({"action":"alerts","generation":p.generation("b").unwrap(),"mode":"starred"}),
    )
    .unwrap();
    p.db.execute("INSERT INTO follow_up_reminders VALUES('b','same',100)", [])
        .unwrap();
    p.manage("a", &rule).unwrap();
    assert_eq!(p.manage("b", &rule), Err(Error::Stale));
    let search = |a| p.browse(a, 0, "all", "Shared", false).unwrap();
    assert_eq!(search("*")["total"], 1);
    assert_eq!(search("*")["headers"][0]["account"], "a");
    assert_eq!(search("b")["total"], 1);
    assert_eq!(p.effective_alert_mode("b").unwrap(), "off");
    assert!(!p.claim_due_reminders(101).unwrap());
    rule["enabled"] = json!(false);
    p.manage("a", &rule).unwrap();
    assert_eq!(search("*")["total"], 2);
    assert_eq!(p.effective_alert_mode("b").unwrap(), "starred");
    assert!(p.claim_due_reminders(102).unwrap());
}

#[test]
fn private_notes_never_enter_mail_search_or_reply_context() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Public")).unwrap();
    }
    let read = |a: &str| {
        p.private_note(
            a,
            &json!({"action":"open-note","generation":p.generation(a).unwrap(),"id":"same"}),
        )
        .unwrap()
    };
    let before = p.reply_context("a", "same").unwrap();
    let mut save = json!({"action":"save-note","generation":p.generation("a").unwrap(),"id":"same","revision":"","note":"**Private**","task":"open"});
    p.private_note("a", &save).unwrap();
    assert_eq!(p.private_note("a", &save), Err(Error::Stale));
    assert_eq!(read("b")["note"], "");
    assert_eq!(read("b")["task"], "");
    let count = |folder| p.browse("*", 0, folder, "", false).unwrap()["total"].clone();
    assert_eq!(read("a")["task"], "open");
    assert_eq!(count("notes"), 1);
    assert_eq!(count("tasks"), 1);
    assert_eq!(count("tasks-done"), 0);
    save["revision"] = read("a")["revision"].clone();
    save["task"] = json!("done");
    p.private_note("a", &save).unwrap();
    assert_eq!(read("a")["task"], "done");
    assert_eq!(count("tasks"), 0);
    assert_eq!(count("tasks-done"), 1);
    assert_eq!(
        p.browse("*", 0, "notes", "Private", false).unwrap()["total"],
        0
    );
    assert_eq!(read("a")["note"], "**Private**");
    assert_eq!(before, p.reply_context("a", "same").unwrap());
    assert_eq!(
        p.browse("*", 0, "all", "Private", false).unwrap()["total"],
        0
    );
    assert!(
        !p.browse("*", 0, "all", "", false)
            .unwrap()
            .to_string()
            .contains("Private")
    );
    save["revision"] = read("a")["revision"].clone();
    save["note"] = json!("");
    p.private_note("a", &save).unwrap();
    assert_eq!(read("a")["note"], "");
    assert_eq!(read("a")["task"], "");
    assert_eq!(count("notes"), 0);
    assert_eq!(count("tasks-done"), 0);
}

#[test]
fn focus_combines_sender_and_label_for_unified_mail_and_reminders() {
    let p = sync::fixtures::profile();
    let mut page = sync::fixtures::complete("Shared");
    let rows = &mut page.0[0].as_mut().unwrap().rows;
    rows[0].sender = "Maya <MAYA@example.invalid>".into();
    rows[0].labels = vec!["INBOX".into()];
    let mut other = sync::fixtures::row("Shared");
    other.id = "other".into();
    other.sender = "Other <other@example.invalid>".into();
    other.labels = vec!["INBOX".into()];
    rows.push(other);
    p.pull("a", &mut page).unwrap();
    p.db.execute(
        "INSERT INTO follow_up_reminders VALUES('a','same',100),('a','other',100)",
        [],
    )
    .unwrap();
    let mut rule = json!({"action":"focus","enabled":true,"generation":p.generation("a").unwrap(),
        "address":"maya@example.invalid","label":"Travel"});
    p.manage("a", &rule).unwrap();
    let inbox = |a| p.browse(a, 0, "inbox", "", false).unwrap();
    assert_eq!(inbox("*")["total"], 0);
    assert_eq!(inbox("a")["total"], 2);
    assert!(!p.claim_due_reminders(101).unwrap());
    p.local_label(
        "a",
        &json!({"generation":rule["generation"],"ids":["same","other"],"label":"Travel"}),
    )
    .unwrap();
    assert_eq!(inbox("*")["total"], 1);
    assert_eq!(inbox("*")["headers"][0]["id"], "same");
    assert_eq!(p.badges("a").unwrap()["inbox"], 1);
    assert_eq!(p.badges("a").unwrap()["follow-ups"], 1);
    assert!(p.claim_due_reminders(102).unwrap());
    rule["address"] = json!("invalid");
    assert_eq!(p.manage("a", &rule), Err(Error::Invalid));
    assert_eq!(inbox("*")["total"], 1);
    rule["address"] = json!("");
    p.manage("a", &rule).unwrap();
    assert_eq!(inbox("*")["total"], 2);
    assert!(p.claim_due_reminders(103).unwrap());
    rule["label"] = json!("");
    rule["address"] = json!("other@example.invalid");
    p.manage("a", &rule).unwrap();
    assert_eq!(inbox("*")["headers"][0]["id"], "other");
    let mut pause = json!({"action":"pause-focus","generation":rule["generation"],"paused":true});
    p.manage("a", &pause).unwrap();
    assert_eq!(inbox("*")["total"], 2);
    assert_eq!(p.focus_filter("a").unwrap(), None);
    assert_eq!(p.effective_alert_mode("b").unwrap(), "all");
    pause["paused"] = json!(false);
    p.manage("a", &pause).unwrap();
    assert_eq!(inbox("*")["headers"][0]["id"], "other");
    rule["enabled"] = json!(false);
    p.manage("a", &rule).unwrap();
    assert_eq!(inbox("*")["total"], 2);
}

#[test]
fn attachment_browser_matches_local_filenames_once_per_message() {
    let p = sync::fixtures::profile();
    for account in ["a", "b"] {
        p.pull(account, &mut sync::fixtures::complete("Documents"))
            .unwrap();
    }
    let files = json!([{"part":1,"name":"Plan.pdf"},{"part":2,"name":"Proof.pdf"}]);
    p.db.execute(
        "INSERT INTO manifests VALUES('a','same',?,0)",
        [files.to_string()],
    )
    .unwrap();
    let browse = |q| p.browse("*", 0, "attachments", q, false).unwrap();
    assert_eq!(browse("")["total"], 1);
    assert_eq!(browse("PDF")["total"], 1);
    for query in ["file:Proof", "TYPE:.pdf", "Proof.pdf"] {
        assert_eq!(p.browse("*", 0, "all", query, false).unwrap()["total"], 1);
    }
    assert_eq!(browse("file:Documents")["total"], 0);
    assert_eq!(browse("subject: Documents")["total"], 1);
    assert_eq!(browse("from:Documents")["total"], 0);
    assert_eq!(browse("body:Documents")["total"], 0);
    assert_eq!(browse("type:df")["total"], 0);
    assert_eq!(
        browse("proof")["headers"][0]["filenames"],
        "Plan.pdf, Proof.pdf"
    );
    assert_eq!(browse("Documents")["headers"][0]["account"], "a");
    assert_eq!(browse("missing")["total"], 0);
    let count = |folder| p.browse("*", 0, folder, "", false).unwrap()["total"].clone();
    assert_eq!(count("attachments-images"), 0);
    assert_eq!(count("attachments-local"), 0);
    p.db.execute("INSERT INTO parts VALUES('a','same',1,x'01')", [])
        .unwrap();
    p.db.execute(
        "UPDATE manifests SET files=json_set(files,'$[1].name','Proof.JPEG')",
        [],
    )
    .unwrap();
    assert_eq!(count("attachments-images"), 1);
    assert_eq!(count("attachments-local"), 1);
    assert_eq!(
        p.browse("*", 0, "all", "Proof.pdf", false).unwrap()["total"],
        0
    );
}

#[test]
fn notification_batches_use_exact_account_generation_and_id() {
    let p = sync::fixtures::profile();
    p.db.execute_batch(
        "INSERT INTO headers VALUES('a','same',3,'Ada','One',1,'[]'),
        ('b','same',2,'Maya','Two',1,'[]'),('b','other',1,'Maya','Three',1,'[]');",
    )
    .unwrap();
    let mut request = json!({"folder":"notification","offset":0,"unread":false,
        "targets":[sync::target("a",&p.generation("a").unwrap(),"same"),
                   sync::target("b",&p.generation("b").unwrap(),"other")]});
    let page = p.desktop_browse("*", &request).unwrap();
    assert_eq!(page["total"], 2);
    assert_eq!(page["headers"][0]["account"], "a");
    assert_eq!(page["headers"][1]["id"], "other");
    p.db.execute(
        "UPDATE connections SET generation='replacement' WHERE a='a'",
        [],
    )
    .unwrap();
    request["selection"] = json!(true);
    let page = p.desktop_browse("*", &request).unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["headers"][0]["id"], "other");
    p.db.execute("DELETE FROM headers WHERE id='other'", [])
        .unwrap();
    assert_eq!(p.desktop_browse("*", &request).unwrap()["total"], 0);
}

#[test]
fn desktop_queries_keep_previews_private_and_scope_conversations_to_one_account() {
    use crate::sync::{
        Header, Page,
        fixtures::{Fake, profile},
    };
    let p = profile();
    for account in ["a", "b"] {
        let rows = ["root", "reply", "unrelated", "provider1", "provider2"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| Header {
                id: id.into(),
                received: 10 + i as i64,
                subject: "Proof set".into(),
                sender: "Maya Chen".into(),
                unread: true,
                message_id: format!("<{id}@example.invalid>"),
                references: if id == "reply" {
                    "<root@example.invalid>"
                } else {
                    ""
                }
                .into(),
                thread_id: if i >= 3 { "shared" } else { "" }.into(),
                labels: if id == "root" {
                    vec![]
                } else {
                    vec!["INBOX".into()]
                },
                ..Default::default()
            })
            .collect();
        p.pull(
            account,
            &mut Fake(
                [Ok(Page {
                    rows,
                    done: true,
                    ..Default::default()
                })]
                .into(),
            ),
        )
        .unwrap();
    }
    p.db.execute(
        "INSERT INTO parts VALUES('a','reply',0,?)",
        [format!("Hello\n  world {}private tail", "x".repeat(600)).as_bytes()],
    )
    .unwrap();
    p.db.execute(
        "INSERT INTO manifests VALUES('a','reply',?,0)",
        [json!([{"name":"proof.pdf","part":1}]).to_string()],
    )
    .unwrap();
    let browse = |folder: &str, query: &str, selection: bool| {
        p.desktop_browse(
            "*",
            &json!({"folder":folder,"query":query,"offset":0,"unread":false,"selection":selection}),
        )
        .unwrap()
    };
    let query = r#"from:"Maya Chen" has:attachment type:pdf is:unread subject:Proof set"#;
    let page = browse("inbox", query, false);
    assert_eq!(page["total"], 1);
    let row = &page["headers"][0];
    assert_eq!(row["id"], "reply");
    assert_eq!(row["conversationCount"], 2);
    assert!(row["preview"].as_str().unwrap().starts_with("Hello world "));
    assert!(!page.to_string().contains("private tail"));
    let targets = browse("inbox", query, true);
    assert_eq!(targets["total"], 1);
    assert!(targets["headers"][0].get("preview").is_none());
    assert_eq!(
        browse("inbox", "from:maya has:unknown", false)["queryError"],
        true
    );
    assert_eq!(browse("inbox", "from:maya is:read", false)["total"], 0);
    assert_eq!(browse("inbox", "has:attachment proof", false)["total"], 1);
    assert_eq!(browse("inbox", "is:starred", false)["total"], 0);
    assert_eq!(browse("inbox", "from:", false)["queryError"], true);
    assert_eq!(browse("inbox", "from:\"Maya", false)["queryError"], true);
    assert!(
        !p.headers("a", 0)
            .unwrap()
            .to_string()
            .contains("Hello world")
    );
    assert!(
        p.desktop_browse(
            "a",
            &json!({"folder":"inbox","query":"unknown:op","offset":0,
        "unread":false,"selection":true})
        )
        .is_err()
    );
    for id in ["reply", "provider1", "unrelated"] {
        let target = json!({"account":"a","generation":p.generation("a").unwrap(),"id":id});
        let group = browse("conversation", &target.to_string(), false);
        assert_eq!(group["total"], if id == "unrelated" { 1 } else { 2 });
        assert!(
            group["headers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["account"] == "a")
        );
        let stale = json!({"account":"a","generation":"stale","id":id});
        assert_eq!(
            browse("conversation", &stale.to_string(), false)["total"],
            0
        );
    }
}
