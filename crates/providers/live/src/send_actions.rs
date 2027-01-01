//! The selected local action belongs to the frozen submission. Only its
//! confirmed receipt can enqueue work. Draining this queue never calls send.
use super::*;

pub(super) fn valid(action: &str) -> bool {
    matches!(
        action,
        "" | "Studio" | "Travel" | "Receipts" | "day" | "week"
    )
}

impl Profile {
    pub(super) fn install_send_actions(db: &Connection) -> Result<()> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS queued_actions(
            a TEXT,id TEXT,action TEXT NOT NULL,PRIMARY KEY(a,id),
            FOREIGN KEY(a,id) REFERENCES submissions ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS sent_actions(
            a TEXT,mid TEXT,anchor TEXT,action TEXT NOT NULL,PRIMARY KEY(a,mid),
            FOREIGN KEY(a,mid) REFERENCES receipts ON DELETE CASCADE);",
        )?;
        Ok(())
    }

    pub(super) fn apply_sent_actions(&self) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        // A JMAP submission ID can differ from its email ID. Wait for a
        // matching Sent header. Preserve manual changes made before sync.
        tx.execute_batch(
            "CREATE TEMP TABLE ready_actions AS
            SELECT j.a,j.mid,j.anchor,j.action,r.accepted FROM sent_actions j
            JOIN receipts r USING(a,mid) JOIN mail_view h ON h.owner=j.a AND h.id=j.anchor
            WHERE h.sent LIMIT 100;
            INSERT OR IGNORE INTO local_labels SELECT a,anchor,action FROM ready_actions
                WHERE action IN ('Studio','Travel','Receipts');
            INSERT OR IGNORE INTO follow_up_reminders SELECT a,anchor,
                accepted+CASE action WHEN 'day' THEN 86400 ELSE 604800 END FROM ready_actions
                WHERE action IN ('day','week');
            DELETE FROM sent_actions WHERE (a,mid) IN (SELECT a,mid FROM ready_actions);
            DROP TABLE ready_actions;",
        )?;
        tx.commit()?;
        Ok(())
    }
}
