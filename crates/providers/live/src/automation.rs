//! Optional, account-scoped Follow-ups on committed provider events.
use super::*;
use plunder_plugin_host::{Grant, Operation, Plugin};

impl Profile {
    pub(super) fn install_automation(db: &Connection) -> Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS follow_up_rules(
            a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, generation TEXT NOT NULL,
            scope TEXT NOT NULL, clock TEXT NOT NULL, cancel INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS follow_up_contacts(
            a TEXT REFERENCES follow_up_rules ON DELETE CASCADE, mid TEXT, contact TEXT,
            anchor TEXT NOT NULL, title TEXT NOT NULL, clock TEXT NOT NULL, cancel INTEGER NOT NULL,
            due INTEGER, reply INTEGER, PRIMARY KEY(a,mid,contact),
            FOREIGN KEY(a,mid) REFERENCES receipts ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS follow_up_anchor ON follow_up_contacts(a,anchor);
            CREATE TRIGGER IF NOT EXISTS revoke_follow_up_rules AFTER UPDATE OF generation ON connections
            WHEN old.generation != new.generation BEGIN DELETE FROM follow_up_rules WHERE a=old.a; END;")?;
        Ok(())
    }
    pub(super) fn automation_settings(&self, a: &str) -> Result<Value> {
        let scope = Plugin::connected_automation_scope();
        let settings=self.db.query_row("SELECT clock,cancel FROM follow_up_rules JOIN connections USING(a,generation) WHERE a=? AND scope=?",params![a,scope],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?))).optional()?;
        let enabled = settings.is_some();
        let (time, cancel) = settings.unwrap_or_else(|| ("09:00".into(), true));
        Ok(json!({"scope":scope,"enabled":enabled,"time":time,"cancel":cancel}))
    }
    pub(super) fn configure_automation(&self, a: &str, v: &Value) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        if v["enabled"] == false {
            tx.execute("DELETE FROM follow_up_rules WHERE a=?", [a])?;
        } else {
            let scope = field(v, "scope")?;
            let generation = self.generation(a)?;
            let clock = field(v, "time")?;
            let cancel = v["cancel"].as_bool().ok_or(Error::Invalid)?;
            if v["enabled"] != true
                || clock.len() != 5
                || chrono::NaiveTime::parse_from_str(clock, "%H:%M").is_err()
                || self.account(a)?.ok_or(Error::Missing)?.2 != "connected"
            {
                return Err(Error::Invalid);
            }
            Grant {
                account: a,
                generation: Some(&generation),
                scope,
            }
            .authorize(
                Plugin::FollowUps,
                a,
                Some(&generation),
                Operation::AfterSend,
            )
            .ok_or(Error::Stale)?;
            tx.execute(
                "DELETE FROM follow_up_rules WHERE a=? AND scope<>?",
                params![a, scope],
            )?;
            tx.execute("INSERT INTO follow_up_rules VALUES(?,?,?,?,?) ON CONFLICT(a) DO UPDATE SET clock=excluded.clock,cancel=excluded.cancel",
                params![a,generation,scope,clock,cancel])?;
        }
        tx.commit()?;
        Ok(())
    }
}

impl Profile {
    // Stage only public recipients alongside the immutable acceptance. No
    // worker or network call belongs in this transaction.
    pub(super) fn track_acceptance(&self, a: &str, draft: &str, anchor: &str) -> Result<()> {
        let Some((mid, saved, clock, cancel)) = self
            .db
            .query_row(
                "SELECT s.mid,d.saved,g.clock,g.cancel FROM submissions s
             JOIN local_drafts d USING(a,id,revision) JOIN connections USING(a,generation)
             JOIN follow_up_rules g USING(a,generation) JOIN accounts ON alias=s.a
             WHERE s.a=? AND s.id=? AND g.scope=? AND status='connected'",
                params![a, draft, Plugin::connected_automation_scope()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(());
        };
        let identities = self.identities(a)?;
        let content: Value = serde_json::from_str(&saved).map_err(storage)?;
        for key in ["recipient", "cc"] {
            for mailbox in submission::recipients(content[key].as_str().unwrap_or_default())? {
                let contact = mailbox.email.to_string().to_ascii_lowercase();
                if identities.iter().any(|s| s.eq_ignore_ascii_case(&contact)) {
                    continue;
                }
                self.db.execute("INSERT OR IGNORE INTO follow_up_contacts(a,mid,contact,anchor,title,clock,cancel) VALUES(?,?,?,?,?,?,?)",
                params![a,mid,contact,anchor,field(&content,"subject")?,clock,cancel])?;
            }
        }
        Ok(())
    }
}
