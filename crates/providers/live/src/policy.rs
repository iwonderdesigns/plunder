use super::*;
use chrono::Utc;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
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
    include: Vec<String>,
    exclude: Vec<String>,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            mode: Mode::Manual,
            minutes: 15,
            days: Some(90),
            include: vec![],
            exclude: vec![],
        }
    }
}
impl Policy {
    fn parse(v: &str) -> Result<Self> {
        let p: Self = serde_json::from_str(v).map_err(invalid)?;
        if !(1..=1440).contains(&p.minutes) || p.days.is_some_and(|d| !(1..=36500).contains(&d)) {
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
        self.configure(a, &json!(rules).to_string())
    }
    pub fn configure(&self, a: &str, data: &str) -> Result<()> {
        let rules = Policy::parse(data)?;
        let old = self.policy(a)?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute("INSERT INTO policies VALUES(?,?,0) ON CONFLICT(a) DO UPDATE SET rules=excluded.rules,due=0",params![a,json!(rules).to_string()])?;
        if old.days != rules.days || old.include != rules.include || old.exclude != rules.exclude {
            tx.execute("UPDATE progress SET state='{}' WHERE a=?", [a])?;
        }
        tx.commit()?;
        Ok(())
    }
    fn due(&self, now: i64) -> Result<Vec<(String, i64)>> {
        let mut st=self.db.prepare("SELECT policies.a,rules FROM policies JOIN accounts ON alias=policies.a LEFT JOIN progress ON progress.a=alias WHERE due<=?1 AND coalesce(retry,0)<=?1 AND status NOT IN ('revoked','disconnected') ORDER BY alias")?;
        let mut due = vec![];
        for item in st.query_map([now], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (alias, raw) = item?;
            let p = Policy::parse(&raw)?;
            // Neither push nor IDLE is active in the one-shot service.
            if p.mode != Mode::Manual {
                due.push((alias, p.minutes * 60))
            }
        }
        Ok(due)
    }
    pub fn tick(&self, view: Option<&sync::View>) -> Result<()> {
        let mut failed = false;
        for (a, id, revision) in self.due_schedules()? {
            let result = self.submission(
                &a,
                &id,
                &json!({"action":"dispatch-scheduled","revision":revision}),
            );
            if !matches!(result, Ok(ref receipt) if receipt["submission"] == "accepted") {
                failed = true;
            }
        }
        for (a, interval) in self.due(Utc::now().timestamp())? {
            let jitter = i64::from(getrandom::u32().map_err(storage)? % 15);
            self.db.execute(
                "UPDATE policies SET due=? WHERE a=?",
                params![Utc::now().timestamp() + interval + jitter, a],
            )?;
            if let Err(e) = self.sync(&a, view) {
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
        p.configure("a", r#"{"mode":"realtime","minutes":2}"#)
            .unwrap();
        assert_eq!(p.due(1).unwrap(), [("a".into(), 120)]);
        p.configure("b", r#"{"mode":"poll"}"#).unwrap();
        assert_eq!(p.due(1).unwrap().len(), 2);
        p.db.execute("UPDATE progress SET retry=5 WHERE a='a'", [])
            .unwrap();
        assert_eq!(p.due(3).unwrap(), [("b".into(), 900)]);
        p.configure("b", "{}").unwrap();
        assert!(p.due(3).unwrap().is_empty());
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
    p.manage("a", &request).unwrap();
    let rules = p.policy("a").unwrap();
    assert_eq!(rules.days, None);
    assert_eq!(rules.include, ["Work"]);
    assert_eq!(rules.exclude, ["Trash"]);
    assert_eq!(p.due(1).unwrap(), [("a".to_string(), 300)]);
    assert_eq!(p.policy("b").unwrap().days, Some(90));
}
