//! Connected reminder deadlines are independent of provider polling.
use super::*;

impl Profile {
    pub(super) fn install_reminders(db: &Connection) -> Result<()> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS reminder_alerts(
            a TEXT,id TEXT,due INTEGER NOT NULL,PRIMARY KEY(a,id),
            FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS reminder_history(
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
                id TEXT NOT NULL, due INTEGER NOT NULL, completed INTEGER NOT NULL,
                by_reply INTEGER NOT NULL, pending_mid TEXT);
            CREATE INDEX IF NOT EXISTS reminder_history_message ON reminder_history(a,id);
            CREATE INDEX IF NOT EXISTS reminder_history_pending ON reminder_history(a,pending_mid)
                WHERE pending_mid IS NOT NULL;
            CREATE TRIGGER IF NOT EXISTS drop_reminder_history AFTER DELETE ON headers BEGIN
                DELETE FROM reminder_history WHERE a=old.a AND id=old.id AND pending_mid IS NULL;
            END;",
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
            SELECT a,id,due FROM reminder_list WHERE due<=? AND a=coalesce((SELECT a FROM focused),a)
                AND (NOT EXISTS(SELECT 1 FROM focused WHERE address<>'' OR label<>'')
                     OR id IN (SELECT id FROM focus_matches))",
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

#[test]
fn a_stale_completion_cannot_duplicate_history() {
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Note")).unwrap();
    p.db.execute("INSERT INTO follow_up_reminders VALUES('a','same',501)", [])
        .unwrap();
    let mut v = json!({"action":"follow-up","generation":p.generation("a").unwrap(),"id":"same","previous":501,"due":0});
    p.manage("a", &v).unwrap();
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    v["previous"] = json!(0);
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    assert_eq!(
        p.db.query_row(
            "SELECT count(*) FROM reminder_history WHERE due=501 AND NOT by_reply",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert!(!p.claim_due_reminders(600).unwrap());
}

#[test]
fn history_shows_latest_completion_per_message_and_scopes_search() {
    let p = sync::fixtures::profile();
    for a in ["a", "b", "a"] {
        p.pull(
            a,
            &mut sync::fixtures::complete(if a == "a" { "Travel" } else { "Notes" }),
        )
        .unwrap();
        p.db.execute("INSERT INTO follow_up_reminders VALUES(?,'same',501)", [a])
            .unwrap();
        p.manage(a,&json!({"action":"follow-up","generation":p.generation(a).unwrap(),"id":"same","previous":501,"due":0})).unwrap();
    }
    let history = |a, q| p.browse(a, 0, "follow-ups-completed", q, false).unwrap();
    let page = history("*", "");
    assert_eq!(page["total"], 2);
    let first = &page["headers"][0];
    assert_eq!(first["account"], "a");
    assert_eq!(first["previousDue"], 501);
    assert_eq!(first["byReply"], false);
    assert_eq!(first["completionCount"], 2);
    assert_eq!(history("b", "Travel")["total"], 0);
    assert_eq!(history("*", "Notes")["total"], 1);
    p.db.execute("INSERT INTO follow_up_reminders VALUES('a','same',700)", [])
        .unwrap();
    assert_eq!(history("a", "")["headers"][0]["reminder"], 700);
    p.db.execute("DELETE FROM headers WHERE a='a'", []).unwrap();
    assert_eq!(history("*", "")["total"], 1);
}
