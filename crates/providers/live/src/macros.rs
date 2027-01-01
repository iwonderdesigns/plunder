//! Mailbox commands are data. Never store typed input or plugin callbacks.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    Studio,
    Travel,
    Receipts,
    ClearLabel,
    SnoozeDay,
    SnoozeWeek,
    Read,
    Unread,
    Star,
    Unstar,
    Archive,
}
impl Step {
    fn group(self) -> u8 {
        use Step::*;
        match self {
            Studio | Travel | Receipts | ClearLabel => 1,
            SnoozeDay | SnoozeWeek => 2,
            Read | Unread => 3,
            Star | Unstar => 4,
            Archive => 5,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Macro {
    name: String,
    steps: Vec<Step>,
    source: String,
}

impl Macro {
    fn parse(v: &Value) -> Result<Self> {
        let m: Self = serde_json::from_value(v.clone()).map_err(|_| Error::Invalid)?;
        let mut groups = std::collections::HashSet::new();
        if m.name.trim().is_empty()
            || m.name.trim() != m.name
            || m.name.chars().count() > 60
            || m.name.chars().any(char::is_control)
            || m.steps.is_empty()
            || !m.steps.iter().all(|s| groups.insert(s.group()))
            || (groups.contains(&5)
                && (groups.contains(&2) || m.steps.last() != Some(&Step::Archive)))
        {
            return Err(Error::Invalid);
        }
        Ok(m)
    }
}

impl Profile {
    pub(super) fn install_macros(db: &Connection) -> Result<()> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS recorded_macros(
            a TEXT REFERENCES accounts ON DELETE CASCADE,name TEXT COLLATE NOCASE,
            steps TEXT NOT NULL,PRIMARY KEY(a,name));",
        )?;
        Ok(())
    }
    fn recordings(&self, a: &str) -> Result<Vec<Value>> {
        let mut q = self
            .db
            .prepare("SELECT name,steps FROM recorded_macros WHERE a=? ORDER BY name")?;
        let rows = q.query_map([a], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut result = vec![];
        for row in rows {
            let (name, steps) = row?;
            result.push(json!({"source":"user","name":name,"steps":serde_json::from_str::<Vec<Step>>(&steps).map_err(|_|Error::Invalid)?}));
        }
        Ok(result)
    }
    pub(super) fn manage_macros(&self, a: &str, v: &Value) -> Result<Value> {
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let action = field(v, "action")?;
        if action != "macro-list" {
            let m = Macro::parse(&v["macro"])?;
            if m.source != "user" {
                return Err(Error::Invalid);
            }
            if action == "macro-remove" || v.get("previous").is_some() {
                let old = if action == "macro-remove" {
                    &v["macro"]
                } else {
                    &v["previous"]
                };
                let previous = Macro::parse(old)?;
                if previous.source != "user"
                    || tx.execute(
                        "DELETE FROM recorded_macros WHERE a=? AND name=? AND steps=?",
                        params![a, previous.name, json!(previous.steps).to_string()],
                    )? != 1
                {
                    return Err(Error::Stale);
                }
            }
            if action == "macro-save"
                && tx.execute(
                    "INSERT OR IGNORE INTO recorded_macros SELECT ?1,?2,?3 WHERE
                (SELECT count(*) FROM recorded_macros WHERE a=?1)<32",
                    params![a, m.name, json!(m.steps).to_string()],
                )? != 1
            {
                return Err(Error::Invalid);
            }
        }
        let items = self.recordings(a)?;
        tx.commit()?;
        Ok(json!({"macros":items,"generation":v["generation"]}))
    }
}
