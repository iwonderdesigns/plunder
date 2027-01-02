use super::*;
use chrono::Utc;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Manual,
    Poll,
    Realtime,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    mode: Mode,
    minutes: i64,
    days: Option<i64>,
    #[serde(rename = "bodyDays")]
    pub(super) body_days: i64,
    include: Vec<String>,
    exclude: Vec<String>,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            mode: Mode::Poll,
            minutes: 5,
            days: Some(90),
            body_days: 7,
            include: vec![],
            exclude: vec![],
        }
    }
}
impl Policy {
    fn parse(v: &str) -> Result<Self> {
        let p: Self = serde_json::from_str(v).map_err(invalid)?;
        if !(0..=365).contains(&p.body_days)
            || !(1..=1440).contains(&p.minutes)
            || p.days.is_some_and(|d| !(1..=36500).contains(&d))
        {
            return Err(Error::Invalid);
        }
        Ok(p)
    }
    pub fn since(&self, now: i64) -> i64 {
        self.days.map(|d| now - d * 86400).unwrap_or(i64::MIN)
    }
    pub fn allows(&self, labels: &[String]) -> bool {
        if labels.is_empty() {
            return self.include.is_empty();
        }
        labels.iter().any(|l| {
            (self.include.is_empty() || self.include.contains(l)) && !self.exclude.contains(l)
        })
    }
}
impl Profile {
    pub fn policy(&self, a: &str) -> Result<Policy> {
        let data: Option<String> = self
            .db
            .query_row("SELECT rules FROM policies WHERE a=?", [a], |r| r.get(0))
            .optional()?;
        Policy::parse(data.as_deref().unwrap_or("{}"))
    }
    // Change only the schedule. Preserve label rules from the current profile.
    pub(super) fn schedule(&self, a: &str, v: &Value) -> Result<()> {
        let mut rules = self.policy(a)?;
        rules.mode = serde_json::from_value(v["mode"].clone()).map_err(invalid)?;
        rules.minutes = v["minutes"].as_i64().ok_or(Error::Invalid)?;
        rules.days = serde_json::from_value(v.get("days").ok_or(Error::Invalid)?.clone())
            .map_err(invalid)?;
        if let Some(days) = v.get("bodyDays") {
            rules.body_days = days.as_i64().ok_or(Error::Invalid)?;
        }
        self.configure(a, &json!(rules).to_string())
    }
    pub fn configure(&self, a: &str, data: &str) -> Result<()> {
        let rules = Policy::parse(data)?;
        let old = self.policy(a)?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute("INSERT INTO policies VALUES(?,?,0) ON CONFLICT(a) DO UPDATE SET rules=excluded.rules,due=0",params![a,json!(rules).to_string()])?;
        if old.body_days != rules.body_days {
            tx.execute(
                "UPDATE inbox_bodies SET expires=received+? WHERE a=?",
                params![rules.body_days * 86400, a],
            )?;
            tx.execute(
                "DELETE FROM inbox_bodies WHERE a=? AND expires<=unixepoch()",
                [a],
            )?;
        }
        if old.days != rules.days || old.include != rules.include || old.exclude != rules.exclude {
            tx.execute("DELETE FROM imap_marks WHERE a=?", [a])?;
            tx.execute("UPDATE progress SET state='{}' WHERE a=?", [a])?;
        }
        tx.commit()?;
        Ok(())
    }
    // Accounts created before scheduling was enabled may have no policy row.
    // Desktop deadlines are hints. Recheck eligibility under the sync lock.
    pub(super) fn schedule_state(&self, a: &str) -> Result<(Policy, Option<i64>)> {
        let (raw, deadline): (String, Option<i64>) = self
            .db
            .query_row(
                "SELECT coalesce(rules,'{}'), CASE WHEN status NOT IN ('revoked','disconnected')
             THEN max(coalesce(due,0),coalesce(retry,0)) END
             FROM accounts LEFT JOIN policies ON policies.a=alias
             LEFT JOIN progress ON progress.a=alias WHERE alias=?",
                [a],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Missing)?;
        let policy = Policy::parse(&raw)?;
        // Realtime uses polling until the service supports push or IDLE.
        let next = if policy.mode == Mode::Manual {
            None
        } else {
            deadline
        };
        Ok((policy, next))
    }
    fn due(&self, now: i64) -> Result<Vec<String>> {
        let mut st = self
            .db
            .prepare("SELECT alias FROM accounts ORDER BY alias")?;
        let mut due = vec![];
        for item in st.query_map([], |r| r.get::<_, String>(0))? {
            let alias = item?;
            let (_, next) = self.schedule_state(&alias)?;
            if next.is_some_and(|time| time <= now) {
                due.push(alias)
            }
        }
        Ok(due)
    }
    // A user-initiated sync also satisfies the next automatic check. Record
    // the deadline before network work so Stop doesn't immediately restart it.
    pub(super) fn defer_poll(&self, a: &str, now: i64) -> Result<()> {
        let (policy, next) = self.schedule_state(a)?;
        if next.is_none() {
            return Ok(());
        }
        let jitter = i64::from(getrandom::u32().map_err(storage)? % 15);
        let deadline = now + policy.minutes * 60 + jitter;
        self.db.execute(
            "INSERT INTO policies(a,rules,due) VALUES(?,'{}',?)
             ON CONFLICT(a) DO UPDATE SET due=excluded.due",
            params![a, deadline],
        )?;
        Ok(())
    }
    // Background probes have no desktop view. Signal work only once we hold
    // the sync lock and the encrypted profile confirms a deadline is due.
    pub(super) fn background_tick(&self) -> Result<()> {
        let sending = submission::enabled() && self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM submissions WHERE state='scheduled' AND due<=unixepoch())",
            [], |r| r.get::<_, bool>(0))?;
        if sending || !self.due(Utc::now().timestamp())?.is_empty() {
            sync::report(json!({"started":true}), None, Vec::new(), None);
            self.tick(None)?;
        }
        Ok(())
    }

    pub fn tick(&self, view: Option<&sync::View>) -> Result<()> {
        let mut failed = false;
        for (a, id, revision) in self.due_schedules()? {
            let Some(_work) = self.account_work(&a)? else {
                continue;
            };
            let result = self.submission(
                &a,
                &id,
                &json!({"action":"dispatch-scheduled","revision":revision}),
            );
            // A policy hold is a completed local decision, not a network failure.
            if !matches!(result, Ok(ref receipt) if matches!(receipt["submission"].as_str(), Some("accepted" | "held" | "subject-required")))
            {
                failed = true;
            }
        }
        self.poll(view)?;
        if failed { Err(Error::Offline) } else { Ok(()) }
    }
    pub(super) fn poll(&self, view: Option<&sync::View>) -> Result<()> {
        let mut failed = false;
        for a in self.due(Utc::now().timestamp())? {
            if let Err(e) = self.sync_account(&a, view, true) {
                failed = true;
                eprintln!("{a}: {e:?}")
            }
        }
        if failed { Err(Error::Offline) } else { Ok(()) }
    }
}
#[cfg(test)]
mod tests {
    use super::{
        sync::{fixtures::*, *},
        *,
    };
    #[test]
    fn all_setup_routes_require_explicit_hosts_except_gmail() {
        for data in [
            json!({"provider":"gmail"}),
            json!({"provider":"imap","host":"imap.example.invalid","user":"example"}),
            json!({"provider":"jmap","host":"example.invalid"}),
        ] {
            assert!(Config::parse(&data).is_ok())
        }
        for host in ["evil.invalid/path", "name@host", "bad\r\n", ""] {
            assert!(Config::parse(&json!({"provider":"jmap","host":host})).is_err())
        }
    }
    #[test]
    fn mixed_schedules_and_fallback() {
        let p = profile();
        assert_eq!(p.due(1).unwrap(), ["a", "b"]);
        p.defer_poll("b", 1).unwrap();
        assert!((301..=315).contains(&p.schedule_state("b").unwrap().1.unwrap()));
        p.configure("a", r#"{"mode":"realtime","minutes":2}"#)
            .unwrap();
        assert_eq!(p.due(1).unwrap(), ["a"]);
        p.defer_poll("a", 1).unwrap();
        assert!((121..=135).contains(&p.schedule_state("a").unwrap().1.unwrap()));
        p.configure("a", r#"{"mode":"realtime","minutes":2}"#)
            .unwrap();
        p.configure("b", r#"{"mode":"poll"}"#).unwrap();
        assert_eq!(p.due(1).unwrap().len(), 2);
        p.db.execute("UPDATE progress SET retry=5 WHERE a='a'", [])
            .unwrap();
        assert_eq!(p.due(3).unwrap(), ["b"]);
        p.configure("b", r#"{"mode":"manual"}"#).unwrap();
        assert!(p.due(3).unwrap().is_empty());
        assert_eq!(p.schedule_state("b").unwrap().1, None);
        assert_eq!(p.schedule_state("a").unwrap().1, Some(5));
        p.db.execute("UPDATE accounts SET status='disconnected'", [])
            .unwrap();
        assert!(p.due(500).unwrap().is_empty());
    }
    #[test]
    fn range_overlap_and_history() {
        let p = profile();
        let now = 10000000;
        let since = Policy::default().since(now);
        assert_eq!(since, now - 90 * 86400);
        p.configure("a", r#"{"exclude":["quiet"]}"#).unwrap();
        p.db.execute(
            "UPDATE progress SET state=? WHERE a='a'",
            [json!({"since":since}).to_string()],
        )
        .unwrap();
        let data = || {
            Fake(
                [Ok(Page {
                    rows: vec![
                        Header {
                            id: "old".into(),
                            received: since - 1,
                            ..row("old")
                        },
                        Header {
                            labels: vec!["quiet".into(), "inbox".into()],
                            received: since,
                            ..row("boundary")
                        },
                        Header {
                            id: "excluded".into(),
                            labels: vec!["quiet".into()],
                            received: now,
                            ..row("excluded")
                        },
                    ],
                    done: true,
                    ..Page::default()
                })]
                .into(),
            )
        };
        p.pull("a", &mut data()).unwrap();
        assert_eq!(p.hits("").unwrap().len(), 1);
        p.configure("a", r#"{"days":null,"exclude":["quiet"]}"#)
            .unwrap();
        p.pull("a", &mut data()).unwrap();
        assert_eq!(p.hits("").unwrap().len(), 2);
    }
}

#[test]
fn desktop_schedule_preserves_labels_and_requires_explicit_history() {
    let p = sync::fixtures::profile();
    p.configure("a", r#"{"include":["Work"],"exclude":["Trash"]}"#)
        .unwrap();
    let mut request = json!({"generation":p.generation("a").unwrap(),"action":"configure","mode":"poll","minutes":5});
    assert_eq!(p.manage("a", &request), Err(Error::Invalid));
    assert_eq!(p.policy("a").unwrap().days, Some(90));
    request["days"] = Value::Null;
    request["bodyDays"] = json!(14);
    p.manage("a", &request).unwrap();
    let rules = p.policy("a").unwrap();
    assert_eq!(rules.days, None);
    assert_eq!(rules.body_days, 14);
    assert_eq!(rules.include, ["Work"]);
    assert_eq!(rules.exclude, ["Trash"]);
    assert_eq!(p.due(1).unwrap(), ["a", "b"]);
    assert_eq!(p.policy("b").unwrap().days, Some(90));
}
