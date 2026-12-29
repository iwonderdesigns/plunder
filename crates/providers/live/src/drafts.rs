//! Local connected drafts never cross the sample service or a provider API.
//! Each checkpoint keeps the last explicit save intact until confirmed discard.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    recipient: String,
    subject: String,
    body: String,
    format: String,
}

impl Profile {
    pub fn draft_count(&self, a: &str) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT count(*) FROM local_drafts WHERE a=?", [a], |r| {
                r.get(0)
            })?)
    }
    pub fn draft(&self, a: &str, v: &Value) -> Result<Value> {
        self.check_generation(a, v)?;
        let action = field(v, "action")?;
        if action == "list" {
            let offset = v["offset"].as_i64().unwrap_or(0).max(0);
            let total = self.draft_count(a)?;
            let offset = offset.min((total - 1).max(0) / 50 * 50);
            let mut query=self.db.prepare("SELECT id,revision,modified,recovery IS NOT NULL,substr(json_extract(coalesce(recovery,saved),'$.subject'),1,1024),substr(json_extract(coalesce(recovery,saved),'$.recipient'),1,512) FROM local_drafts WHERE a=? ORDER BY modified DESC,id LIMIT 50 OFFSET ?")?;
            let list = query
                .query_map(params![a, offset], |r| {
                    Ok(json!({
                        "account":a,"id":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,
                        "received":r.get::<_,i64>(2)?,"recovered":r.get::<_,bool>(3)?,
                        "subject":r.get::<_,String>(4)?,"sender":r.get::<_,String>(5)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(json!({"headers":list,"total":total,"offset":offset}));
        }
        let id = pages::safe_id(field(v, "id")?)?;
        let tx = self.db.unchecked_transaction()?;
        let existing = tx
            .query_row(
                "SELECT revision,saved,recovery FROM local_drafts WHERE a=? AND id=?",
                params![a, id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        let (revision, saved, recovery) = existing.unwrap_or_default();
        if v["revision"].as_i64() != Some(revision) {
            return Err(Error::Stale);
        }
        let next = revision.checked_add(1).ok_or(Error::Invalid)?;
        match action {
            "open" => {
                let content: Value = serde_json::from_str(
                    recovery.as_ref().or(saved.as_ref()).ok_or(Error::Missing)?,
                )
                .map_err(storage)?;
                return Ok(
                    json!({"id":id,"revision":revision,"content":content,"recovered":recovery.is_some()}),
                );
            }
            "delete" | "discard" if revision > 0 => {
                if action == "delete" || saved.is_none() {
                    tx.execute(
                        "DELETE FROM local_drafts WHERE a=? AND id=?",
                        params![a, id],
                    )?;
                    tx.commit()?;
                    return Ok(json!({"id":id,"revision":0}));
                }
                tx.execute(
                    "UPDATE local_drafts SET recovery=NULL,revision=? WHERE a=? AND id=?",
                    params![next, a, id],
                )?;
            }
            "save" | "checkpoint" => {
                let text: Text = serde_json::from_value(v["content"].clone()).map_err(invalid)?;
                if !matches!(text.format.as_str(), "plain" | "rich" | "markdown")
                    || text
                        .subject
                        .chars()
                        .chain(text.recipient.chars())
                        .any(char::is_control)
                    || text.body.len() > 2 * 1024 * 1024
                {
                    return Err(Error::Invalid);
                }
                let data = serde_json::to_string(&text).map_err(invalid)?;
                let (saved, recovery) = if action == "save" {
                    (Some(data), None)
                } else {
                    (saved, Some(data))
                };
                tx.execute("INSERT INTO local_drafts VALUES(?,?,?,?,?,unixepoch()) ON CONFLICT(a,id) DO UPDATE SET revision=excluded.revision,saved=excluded.saved,recovery=excluded.recovery,modified=excluded.modified",params![a,id,next,saved,recovery])?;
            }
            _ => return Err(Error::Invalid),
        }
        tx.commit()?;
        Ok(json!({"id":id,"revision":next}))
    }
}

#[test]
fn encrypted_draft_survives_restart_and_rejects_conflicting_edits() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("mail.sqlite");
    let open = || Profile::open_keyed(&path, "test".into(), &[7; 32]).unwrap();
    let p = open();
    for a in ["a", "b"] {
        p.db.execute(
            "INSERT INTO accounts VALUES(?,'\"Gmail\"',?,'connected')",
            [a, a],
        )
        .unwrap();
    }
    let mut data = json!({"generation":p.generation("a").unwrap(),"action":"save","revision":0,"id":"unique","content":{"recipient":"user@example.invalid","subject":"Synthetic","body":"private draft fixture","format":"markdown"}});
    p.draft("a", &data).unwrap();
    assert_eq!(p.draft("a", &data), Err(Error::Stale));
    assert_eq!(p.draft("b", &data), Err(Error::Stale));
    data["revision"] = json!(1);
    data["action"] = json!("checkpoint");
    data["content"]["body"] = json!("recovery");
    p.draft("a", &data).unwrap();
    drop(p);
    assert!(
        !String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("private draft fixture")
    );
    let p = open();
    data["revision"] = json!(2);
    data["action"] = json!("open");
    assert_eq!(p.draft("a", &data).unwrap()["content"]["body"], "recovery");
    assert_eq!(p.draft_count("b").unwrap(), 0);
    assert!(
        p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
            .is_err()
    );
    data["action"] = json!("discard");
    p.draft("a", &data).unwrap();
    data["revision"] = json!(3);
    data["action"] = json!("open");
    assert_eq!(
        p.draft("a", &data).unwrap()["content"]["body"],
        "private draft fixture"
    );
    data["action"] = json!("delete");
    p.draft("a", &data).unwrap();
    assert_eq!(p.draft("a", &data), Err(Error::Stale));
    assert_eq!(p.draft_count("a").unwrap(), 0);
}
