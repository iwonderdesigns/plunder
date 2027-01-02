mod parser;
use crate::Store;
use chrono::NaiveDate;
use parser::{Params, Row, parse};
use plunder_domain::{AccountId, LocalSearch, MessageKey};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const ERROR: &str = "cannot access local search";
type Result<T> = std::result::Result<T, &'static str>;

fn trim_history(db: &Connection) -> Result<()> {
    db.execute(
        "DELETE FROM search_history WHERE id NOT IN
        (SELECT id FROM search_history ORDER BY id DESC LIMIT (SELECT keep FROM search_options))",
        [],
    )
    .map_err(|_| ERROR)?;
    Ok(())
}

impl Store {
    pub fn local_search(&mut self, request: LocalSearch) -> Result<Value> {
        use LocalSearch::*;
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let db = &mut self.database.connection;
        match request {
            Query {
                expression,
                private,
            } => {
                let expr = parse(&expression, Some(&Params::new()), today)?;
                let result = self.evaluate(&expr)?;
                if !private {
                    let tx = self.database.connection.transaction().map_err(|_| ERROR)?;
                    tx.execute("INSERT OR REPLACE INTO search_history(query) SELECT ?1 WHERE (SELECT keep FROM search_options)>0",[expression]).map_err(|_|ERROR)?;
                    trim_history(&tx)?;
                    tx.commit().map_err(|_| ERROR)?;
                }
                Ok(result)
            }
            Save { name, expression } => {
                if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control)
                {
                    return Err("invalid smart folder name");
                }
                parse(&expression, None, today)?;
                db.execute(
                    "INSERT INTO sample_smart_folders VALUES(?1,?2)",
                    (name, expression),
                )
                .map_err(|_| "cannot save smart folder, check name")?;
                Ok(json!({"saved":true}))
            }
            Run { name, params } => {
                let expression: String = db
                    .query_row(
                        "SELECT expression FROM sample_smart_folders WHERE name=?1",
                        [name],
                        |r| r.get(0),
                    )
                    .map_err(|_| "unknown smart folder")?;
                self.evaluate(&parse(&expression, Some(&params), today)?)
            }
            History | Folders => {
                let sql = if matches!(request, History) {
                    "SELECT id,query FROM search_history ORDER BY id DESC"
                } else {
                    "SELECT name,expression FROM sample_smart_folders ORDER BY name"
                };
                let mut stmt = db.prepare(sql).map_err(|_| ERROR)?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok(if matches!(request, History) {
                            json!({"id":r.get::<_,i64>(0)?,"query":r.get::<_,String>(1)?})
                        } else {
                            json!({"name":r.get::<_,String>(0)?,"query":r.get::<_,String>(1)?})
                        })
                    })
                    .map_err(|_| ERROR)?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
                    .map(Value::Array)
                    .map_err(|_| ERROR)
            }
            Limit(n) => {
                if n > 1000 {
                    return Err("history limit is 0 to 1000");
                }
                let tx = db.transaction().map_err(|_| ERROR)?;
                tx.execute("UPDATE search_options SET keep=?1", [n])
                    .map_err(|_| ERROR)?;
                trim_history(&tx)?;
                tx.commit().map_err(|_| ERROR)?;
                Ok(json!({"limit":n}))
            }
            Forget(id) => Ok(
                json!({"removed":db.execute("DELETE FROM search_history WHERE id=?1",[id]).map_err(|_|ERROR)?}),
            ),
            Remove(name) => Ok(
                json!({"removed":db.execute("DELETE FROM sample_smart_folders WHERE name=?1",[name]).map_err(|_|ERROR)?}),
            ),
            Index => self.index_status(),
            Pause(pause) => {
                db.execute("UPDATE search_options SET paused=?1", [pause])
                    .map_err(|_| ERROR)?;
                self.index_status()
            }
            Retry(key) => {
                db.execute(
                    &format!(
                        "DELETE FROM {}_document_text WHERE message=?1 AND content IS NULL",
                        key.account_id.as_str()
                    ),
                    [key.id],
                )
                .map_err(|_| ERROR)?;
                self.index_status()
            }
        }
    }

    fn evaluate(&self, expr: &parser::Expr) -> Result<Value> {
        let db = &self.database.connection;
        let mut docs = HashMap::new();
        let mut missing = HashSet::new();
        for account_id in [AccountId::Work, AccountId::Personal] {
            let mut stmt=db.prepare(&format!("SELECT message,group_concat(content, char(10)) FROM {}_document_text WHERE content IS NOT NULL AND extractor=1 GROUP BY message",account_id.as_str())).map_err(|_|ERROR)?;
            let mut rows = stmt.query([]).map_err(|_| ERROR)?;
            while let Some(r) = rows.next().map_err(|_| ERROR)? {
                docs.insert(
                    MessageKey {
                        account_id,
                        id: r.get(0).map_err(|_| ERROR)?,
                    },
                    r.get::<_, String>(1).map_err(|_| ERROR)?,
                );
            }
            let mut stmt = db
                .prepare("SELECT message FROM body_access WHERE account=?1 AND missing IS NOT NULL")
                .map_err(|_| ERROR)?;
            for id in stmt
                .query_map([account_id.as_str()], |r| r.get(0))
                .map_err(|_| ERROR)?
            {
                missing.insert(MessageKey {
                    account_id,
                    id: id.map_err(|_| ERROR)?,
                });
            }
        }
        let mut unknown = 0;
        let mut hits = vec![];
        let mut total = 0;
        for message in self.mailbox.messages() {
            let document = docs.get(&message.key);
            let attachment = message.attachment.to_lowercase();
            let unavailable = missing.contains(&message.key)
                || (document.is_none()
                    && (attachment.ends_with(".pdf") || attachment.ends_with(".txt")));
            match expr.test(&Row {
                message,
                document: document.map_or("", String::as_str),
                missing: unavailable,
            }) {
                Some(true) => {
                    total += 1;
                    if hits.len() < 200 {
                        hits.push(message.key);
                    }
                }
                None => unknown += 1,
                _ => (),
            }
        }
        Ok(json!({"messages":hits,"total":total,"incomplete":unknown,"revision":self.revision}))
    }
}
