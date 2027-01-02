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
    fn request(self, v: &Value) -> Value {
        let ids = v.get("ids").cloned().unwrap_or_else(|| json!([v["id"]]));
        let mut change = json!({"action":self,"ids":ids,"generation":v["generation"]});
        if let Some(token) = v.get("batch") {
            change["batch"] = token.clone();
        }
        change
    }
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
        let mut items = self.recordings(a)?;
        tx.commit()?;
        items.extend(plugins());
        Ok(json!({"macros":items,"generation":v["generation"]}))
    }
}

impl Profile {
    fn reviewed_macro<'a>(&self, a: &str, v: &'a Value) -> Result<(Macro, &'a [Value])> {
        self.check_generation(a, v)?;
        let m = Macro::parse(&v["macro"])?;
        let catalog = if m.source == "user" {
            self.recordings(a)?
        } else {
            plugins()
        };
        if v["approved"] != true || !catalog.contains(&v["macro"]) {
            return Err(Error::Stale);
        }
        // A bulk undo receipt describes exactly one inverse action.
        if v.get("batch").is_some() {
            if m.steps.len() != 1 || m.steps[0].group() < 3 {
                return Err(Error::Invalid);
            }
            pages::safe_id(field(v, "batch")?)?;
        }
        let targets = match v.get("targets") {
            None if v.get("ids").is_none() => std::slice::from_ref(v),
            Some(Value::Array(rows))
                if v.get("id").is_none() && (1..=100).contains(&rows.len()) =>
            {
                let ids = v["ids"].as_array().ok_or(Error::Invalid)?;
                if ids.len() != rows.len() || rows.iter().zip(ids).any(|(row, id)| &row["id"] != id)
                {
                    return Err(Error::Invalid);
                }
                rows.as_slice()
            }
            _ => return Err(Error::Invalid),
        };
        let mut seen = std::collections::HashSet::new();
        for row in targets {
            let id = field(row, "id")?;
            if !seen.insert(id) {
                return Err(Error::Invalid);
            }

            let (label, wake, inbox): (String, i64, bool) = self
                .db
                .query_row(
                    "SELECT local_label,wake,inbox AND NOT trash FROM mail_view WHERE owner=? AND id=?",
                    params![a, id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(Error::Stale)?;
            for step in &m.steps {
                match step.group() {
                    1 if row["previousLabel"] != label => return Err(Error::Stale),
                    2 if !inbox || row["previousWake"] != wake => return Err(Error::Stale),
                    3..=5 => {
                        if v["approvedProvider"] != true {
                            return Err(Error::Authorization);
                        }
                        if *step == Step::Archive && !inbox {
                            return Err(Error::Stale);
                        }
                    }
                    _ => {}
                }
            }
        }
        for step in &m.steps {
            if step.group() >= 3 {
                self.plan(a, &step.request(v))?;
            }
        }
        Ok((m, targets))
    }

    pub(super) fn run_macro(&self, a: &str, v: &Value) -> Result<Value> {
        self.replay(a, v, |change, last| {
            let source = if last {
                activity::Source::User
            } else {
                activity::Source::MacroStep
            };
            self.edit_as(a, change, source).map(|_| ())
        })
    }
    pub(super) fn replay(
        &self,
        a: &str,
        v: &Value,
        mut provider: impl FnMut(&Value, bool) -> Result<()>,
    ) -> Result<Value> {
        let (m, targets) = self.reviewed_macro(a, v)?;
        let ids: Vec<_> = targets.iter().map(|row| &row["id"]).collect();
        let last = m.steps.len() - 1;
        for (index, step) in m.steps.into_iter().enumerate() {
            use Step::*;
            match step {
                Studio | Travel | Receipts | ClearLabel => {
                    let label = match step {
                        Studio => "Studio",
                        Travel => "Travel",
                        Receipts => "Receipts",
                        _ => "",
                    };
                    self.local_label(
                        a,
                        &json!({"ids":ids,"generation":v["generation"],"label":label}),
                    )?;
                }
                SnoozeDay | SnoozeWeek => {
                    let days = if step == SnoozeDay { 1 } else { 7 };
                    let due = chrono::Utc::now().timestamp() + days * 86400;
                    for row in targets {
                        self.snooze(
                            a,
                            &json!({"id":row["id"],"generation":v["generation"],"previous":row["previousWake"],"due":due}),
                        )?;
                    }
                }
                Read | Unread | Star | Unstar | Archive => {
                    provider(&step.request(v), index == last)?
                }
            }
        }
        Ok(json!({"updated":targets.len(),"generation":v["generation"]}))
    }
}

// Read the developer library only on explicit review or execution. The
// package digest pins approval even when an upgrade reuses a command ID.
fn installed(dir: &Path) -> Vec<Value> {
    use sha2::{Digest, Sha256};
    let Ok(entries) = dir.read_dir() else {
        return vec![];
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.path().extension().is_some_and(|s| s == "plunder-plugin")
        })
        .map(|e| e.path())
        .take(64)
        .collect();
    paths.sort();
    let mut result = vec![];
    for path in paths {
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if id.len() > 128
            || !id.contains('.')
            || !id.split('.').all(|part| {
                part.starts_with(|c: char| c.is_ascii_lowercase())
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
        {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut data = vec![];
        const MAX: usize = 8 * 1024 * 1024;
        if file.take((MAX + 1) as u64).read_to_end(&mut data).is_err() || data.len() > MAX {
            continue;
        }
        let Ok(archive) = serde_json::from_slice::<Value>(&data) else {
            continue;
        };
        let m = &archive["manifest"];
        let Some(macros) = m["macros"].as_object() else {
            continue;
        };
        if archive["format"] != "plunder-plugin-1"
            || !archive["bundle"].is_string()
            || m["id"] != id
            || m["apiVersion"] != 1
            || macros.len() > 16
            || !m["permissions"]
                .as_array()
                .is_some_and(|p| p.iter().any(|perm| perm == "mail.headers"))
        {
            continue;
        }
        let source = format!("{id}@{:x}", Sha256::digest(&data));
        for (name, steps) in macros {
            if !name.starts_with(|c: char| c.is_ascii_lowercase())
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                || !m["messageActions"]
                    .as_array()
                    .is_some_and(|actions| actions.iter().any(|s| s == name))
            {
                continue;
            }
            let item = json!({"name":name,"steps":steps,"source":source});
            if Macro::parse(&item).is_ok() {
                result.push(item);
            }
        }
    }
    result
}

fn plugins() -> Vec<Value> {
    std::env::home_dir()
        .map(|dir| installed(&dir.join(".plunder-dev/plugins")))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_checks_every_target_before_changing_mail() {
        let p = sync::fixtures::profile();
        p.pull("a", &mut sync::fixtures::complete("Desk")).unwrap();
        p.db.execute("INSERT INTO headers SELECT a,'second',received,sender,subject,unread,labels FROM headers WHERE a='a' AND id='same'",[]).unwrap();
        let mut v = json!({"action":"macro-save","macro":{"name":"File","source":"user","steps":["studio"]},"generation":p.generation("a").unwrap(),"approved":true,
          "ids":["same","second"],"targets":[{"id":"same","previousLabel":""},{"id":"second","previousLabel":"Travel"}]});
        p.manage_macros("a", &v).unwrap();
        v["action"] = json!("macro");
        assert_eq!(p.edit("a", &v), Err(Error::Stale));
        v["targets"][1]["previousLabel"] = json!("");
        let mut dup = v.clone();
        dup["ids"][1] = json!("same");
        assert_eq!(p.edit("a", &dup), Err(Error::Invalid));
        dup["targets"][1]["id"] = json!("same");
        assert_eq!(p.edit("a", &dup), Err(Error::Invalid));
        assert_eq!(p.edit("a", &v).unwrap()["updated"], 2);
        assert_eq!(
            p.db.query_row("SELECT count(*) FROM local_labels WHERE a='a'", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
            2
        );
    }
    #[test]
    fn provider_macro_approves_whole_group_and_stops_at_failure() {
        let p = sync::fixtures::profile();
        p.pull("a", &mut sync::fixtures::complete("Desk")).unwrap();
        p.access("a", true).unwrap();
        p.db.execute(r#"UPDATE headers SET labels='["INBOX"]' WHERE a='a'"#, [])
            .unwrap();
        p.db.execute("INSERT INTO headers SELECT a,'second',received,sender,subject,unread,labels FROM headers WHERE a='a' AND id='same'",[]).unwrap();
        let mut v = json!({"action":"macro-save","macro":{"name":"Sort","source":"user","steps":["studio","star","read","archive"]},"generation":p.generation("a").unwrap(),"approved":true,
          "ids":["same","second"],"targets":[{"id":"same","previousLabel":""},{"id":"second","previousLabel":""}]});
        p.manage_macros("a", &v).unwrap();
        v["action"] = json!("macro");
        assert_eq!(p.edit("a", &v), Err(Error::Authorization));
        v["approvedProvider"] = json!(true);
        v["batch"] = json!("undo1");
        assert_eq!(p.edit("a", &v), Err(Error::Invalid));
        let mut single = v.clone();
        single["macro"] = json!({"name":"Flag","source":"user","steps":["star"]});
        single["action"] = json!("macro-save");
        p.manage_macros("a", &single).unwrap();
        single["action"] = json!("macro");
        p.replay("a", &single, |change, last| {
            assert!(last);
            assert_eq!(change["batch"], "undo1");
            Ok(())
        })
        .unwrap();
        v.as_object_mut().unwrap().remove("batch");
        let mut calls = vec![];
        let result = p.replay("a", &v, |change, last| {
            assert!(!last);
            assert_eq!(change["ids"], v["ids"]);
            calls.push(change["action"].clone());
            if change["action"] == "read" {
                return Err(Error::Stale);
            }
            Ok(())
        });
        assert_eq!(calls, vec!["star", "read"]);
        assert_eq!(result, Err(Error::Stale));
    }
    #[test]
    fn recordings_require_current_definition_and_explicit_approval() {
        let p = sync::fixtures::profile();
        p.pull("a", &mut sync::fixtures::complete("Desk")).unwrap();
        let generation = p.generation("a").unwrap();
        let mut request = json!({"action":"macro-save","generation":generation,"id":"same","previousLabel":"",
            "macro":{"source":"user","name":"File","steps":["studio"]}});
        let catalog = p.manage_macros("a", &request).unwrap();
        assert_eq!(catalog["macros"][0], request["macro"]);
        assert!(p.recordings("b").unwrap().is_empty());
        assert!(p.run_macro("a", &request).is_err());
        request["approved"] = json!(true);
        request["previous"] = request["macro"].clone();
        request["macro"]["steps"] = json!(["travel"]);
        let old = request["previous"].clone();
        p.manage_macros("a", &request).unwrap();
        let mut stale = request.clone();
        stale["macro"] = old;
        assert!(p.run_macro("a", &stale).is_err());
        p.run_macro("a", &request).unwrap();
        assert_eq!(
            p.browse("a", 0, "all", "", false).unwrap()["headers"][0]["label"],
            "Travel"
        );
        request["action"] = json!("macro-remove");
        p.manage_macros("a", &request).unwrap();
        assert!(p.recordings("a").unwrap().is_empty());
    }
}

#[test]
fn installed_commands_follow_package_identity_and_removal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("org.test.plunder-plugin");
    let mut pkg = json!({"format":"plunder-plugin-1","bundle":"throw Error('never evaluate')",
        "manifest":{"apiVersion":1,"id":"org.test","permissions":["mail.headers"],"messageActions":["sort"],
        "macros":{"sort":["travel","read"],"undeclared":["star"]}}});
    let write = |value: &Value| std::fs::write(&path, value.to_string()).unwrap();
    write(&pkg);
    let before = installed(dir.path());
    assert_eq!(before.len(), 1);
    assert_eq!(before[0]["name"], "sort");
    pkg["bundle"] = json!("replacement");
    write(&pkg);
    assert_ne!(installed(dir.path()), before);
    pkg["manifest"]["macros"]["sort"] = json!(["archive", "read"]);
    write(&pkg);
    assert!(installed(dir.path()).is_empty());
    std::fs::remove_file(path).unwrap();
    assert!(installed(dir.path()).is_empty());
}
