//! Only unread arrivals that missed the immediate header check may wait
//! for content. Membership follows the original saved folders.
use super::*;
impl Profile {
    pub(super) fn install_smart_alerts(db: &Connection) -> Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS pending_matches(
            a TEXT,id TEXT,name TEXT COLLATE NOCASE,expires INTEGER NOT NULL,dirty INTEGER NOT NULL,
            PRIMARY KEY(a,id,name),
            FOREIGN KEY(a,id) REFERENCES arrivals ON DELETE CASCADE,
            FOREIGN KEY(a,name) REFERENCES smart_folders ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS pending_expiry ON pending_matches(expires);
            CREATE INDEX IF NOT EXISTS pending_ready ON pending_matches(a,id) WHERE dirty=1;
            CREATE TRIGGER IF NOT EXISTS forget_pending AFTER UPDATE OF generation ON connections
            WHEN old.generation<>new.generation BEGIN DELETE FROM pending_matches WHERE a=new.a; END;
            CREATE TRIGGER IF NOT EXISTS stop_pending AFTER INSERT ON alert_rules
            WHEN new.mode<>'smart' BEGIN DELETE FROM pending_matches WHERE a=new.a; END;")?;
        for table in ["parts", "manifests", "attachment_text"] {
            for event in ["INSERT", "UPDATE"] {
                db.execute_batch(&format!(
                    "CREATE TRIGGER IF NOT EXISTS match_{table}_{event} AFTER {event} ON {table}
                    BEGIN UPDATE pending_matches SET dirty=1 WHERE a=new.a AND id=new.id; END;"
                ))?;
            }
        }
        Ok(())
    }
    pub(super) fn defer_matches(&self, a: &str, id: &str, now: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO pending_matches
          SELECT a,?2,name,?3,0 FROM smart_folders WHERE a=?1 AND query<>'' AND
          lower(query) NOT LIKE 'from:%' AND lower(query) NOT LIKE 'subject:%'",
            params![a, id, now + 86400],
        )?;
        Ok(())
    }
}

impl Profile {
    // Claim a bounded batch under the writer lock. Two desktop windows can
    // never deliver the same match, even after the source is re-indexed.
    pub(super) fn claim_matches(&self, now: i64) -> Result<Vec<(String, sync::Header)>> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        tx.execute("DELETE FROM pending_matches WHERE expires<=?", [now])?;
        let keys = tx
            .prepare("SELECT DISTINCT a,id FROM pending_matches WHERE dirty=1 LIMIT 32")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut alerts = Vec::new();
        for (a, id) in keys {
            let row = tx
                .query_row(
                    "SELECT sender,subject,received FROM visible_headers JOIN accounts ON alias=a
                WHERE a=? AND id=? AND unread AND status='connected'",
                    params![a, id],
                    |r| {
                        Ok(sync::Header {
                            sender: r.get(0)?,
                            subject: r.get(1)?,
                            received: r.get(2)?,
                            ..Default::default()
                        })
                    },
                )
                .optional()?;
            if let Some(h) = row
                && self.effective_alert_mode(&a)? == "smart"
                && !self
                    .muted_sender(&a)?
                    .is_some_and(|m| mailbox::sender_matches(&h.sender, &m))
                && self.focus_filter(&a)?.is_none_or(|(addr, label)| {
                    label.is_empty() && mailbox::sender_matches(&h.sender, &addr)
                })
            {
                if !self.content_matches(&a, &id)? {
                    tx.execute(
                        "UPDATE pending_matches SET dirty=0 WHERE a=? AND id=?",
                        params![a, id],
                    )?;
                    continue;
                }
                alerts.push((a.clone(), h));
            }
            tx.execute(
                "DELETE FROM pending_matches WHERE a=? AND id=?",
                params![a, id],
            )?;
        }
        tx.commit()?;
        Ok(alerts)
    }
    fn content_matches(&self, a: &str, id: &str) -> Result<bool> {
        let mut q = self.db.prepare(
            "SELECT query FROM pending_matches JOIN smart_folders USING(a,name) WHERE a=? AND id=?",
        )?;
        for query in q.query_map(params![a, id], |r| r.get::<_, String>(0))? {
            let query = query?;
            let (predicate, term) = mailbox::search_predicate(&query, false);
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM mail_view h WHERE h.owner=?1 AND h.id=?2 AND ({predicate}))"
            );
            if self
                .db
                .query_row(&sql, params![a, id, term], |r| r.get::<_, bool>(0))?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
