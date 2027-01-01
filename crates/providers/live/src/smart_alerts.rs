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
