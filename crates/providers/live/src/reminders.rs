//! Connected reminder deadlines are independent of provider polling.
use super::*;

impl Profile {
    pub(super) fn install_reminders(db: &Connection) -> Result<()> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS reminder_alerts(
            a TEXT,id TEXT,due INTEGER NOT NULL,PRIMARY KEY(a,id),
            FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);",
        )?;
        Ok(())
    }

    // Persist the claim before waking the notification adapter. A single
    // generic notification covers all overdue messages across all accounts.
    pub(super) fn claim_due_reminders(&self, now: i64) -> Result<bool> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM reminder_alerts AS n WHERE NOT EXISTS
            (SELECT 1 FROM reminder_list r WHERE r.a=n.a AND r.id=n.id AND r.due=n.due)",
            [],
        )?;
        let changed = tx.execute(
            "INSERT OR IGNORE INTO reminder_alerts(a,id,due)
            SELECT a,id,due FROM reminder_list WHERE due<=?",
            [now],
        )?;
        tx.commit()?;
        Ok(changed > 0)
    }
}

#[test]
fn deadlines_coalesce_and_rearm_only_for_a_new_due_time() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Reminder"))
            .unwrap();
        p.db.execute("INSERT INTO follow_up_reminders VALUES(?,'same',500)", [a])
            .unwrap();
    }
    assert!(!p.claim_due_reminders(499).unwrap());
    assert!(p.claim_due_reminders(500).unwrap());
    assert!(!p.claim_due_reminders(550).unwrap());
    p.db.execute("UPDATE follow_up_reminders SET due=600 WHERE a='a'", [])
        .unwrap();
    assert!(!p.claim_due_reminders(590).unwrap());
    assert!(p.claim_due_reminders(600).unwrap());
    assert!(!p.claim_due_reminders(601).unwrap());
}

#[test]
fn service_restart_does_not_repeat_missed_deadlines() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        Profile::open_keyed(&dir.path().join("readonly.sqlite"), String::new(), &[9; 32]).unwrap()
    };
    {
        let p = open();
        p.db.execute_batch(
            "INSERT INTO accounts VALUES('a','{}','lab','connected');
            INSERT INTO headers VALUES('a','one',10,'Alex','Synthetic',0,'[]');
            INSERT INTO follow_up_reminders VALUES('a','one',20);",
        )
        .unwrap();
        assert!(p.claim_due_reminders(100).unwrap());
    }
    assert!(!open().claim_due_reminders(200).unwrap());
}
