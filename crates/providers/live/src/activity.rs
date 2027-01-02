//! Bounded connected-mail activity, independent of diagnostic logs.
//! Never retain message IDs, label names, provider errors or search input here.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Source {
    User,
    MacroStep,
    Core,
    DeferredView,
}

#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    before: Option<i64>,
    since: Option<i64>,
    until: Option<i64>,
    source: Option<String>,
    action: Option<String>,
    outcome: Option<String>,
    batch: Option<String>,
    reversal: Option<bool>,
    query: String,
}

impl Profile {
    pub(super) fn install_activity(db: &Connection) -> Result<()> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS activity(
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
                occurred INTEGER NOT NULL DEFAULT (unixepoch()),
                source TEXT NOT NULL, action TEXT NOT NULL, outcome TEXT NOT NULL,
                batch TEXT, reversal INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS activity_account ON activity(a,seq);
             CREATE TRIGGER IF NOT EXISTS trim_activity AFTER INSERT ON activity
             BEGIN DELETE FROM activity WHERE seq<=new.seq-10000; END;",
        )?;
        Ok(())
    }

    // Claim in the same transaction as the pending edit. A lost connection
    // leaves uncertainty, even if a later sync observes the desired flags.
    pub(super) fn begin_edit(
        &self,
        a: &str,
        source: Source,
        action: &str,
        batch: Option<&str>,
        undo: Option<&str>,
    ) -> Result<i64> {
        let actor = match source {
            Source::User | Source::MacroStep => "user",
            Source::Core | Source::DeferredView => "core",
        };
        Ok(self.db.query_row(
            "INSERT INTO activity(a,source,action,outcome,batch,reversal)
             VALUES(?,?,?,'uncertain',?,?) RETURNING seq",
            params![a, actor, action, batch.or(undo), undo.is_some()],
            |r| r.get(0),
        )?)
    }

    pub(super) fn finish_edit(&self, a: &str, seq: i64, matched: bool) -> Result<()> {
        let outcome = if matched { "confirmed" } else { "conflict" };
        self.db.execute(
            "UPDATE activity SET outcome=? WHERE a=? AND seq=?",
            params![outcome, a, seq],
        )?;
        Ok(())
    }

    pub(super) fn activity(&self, a: &str, input: Value) -> Result<Value> {
        if !input.is_object() {
            return Err(Error::Invalid);
        }
        let f: Filter = serde_json::from_value(input).map_err(invalid)?;
        if f.query.len() > 128
            || f.before.is_some_and(|n| n <= 0)
            || f.since
                .zip(f.until)
                .is_some_and(|(start, end)| start >= end)
        {
            return Err(Error::Invalid);
        }
        let mut stmt = self.db.prepare(
            "SELECT seq,a,occurred,source,action,outcome,batch,reversal FROM activity
             WHERE (?1='*' OR a=?1) AND seq < ?2
             AND (?3 IS NULL OR occurred>=?3) AND (?4 IS NULL OR occurred<?4)
             AND (?5 IS NULL OR source=?5) AND (?6 IS NULL OR action=?6)
             AND (?7 IS NULL OR outcome=?7) AND (?8 IS NULL OR batch=?8)
             AND (?9='' OR instr(lower(source||' '||action||' '||outcome||
                 CASE WHEN reversal THEN ' undo' ELSE '' END),lower(?9))>0)
             AND (?10 IS NULL OR reversal=?10)
             ORDER BY seq DESC LIMIT 51",
        )?;
        let mut rows = stmt
            .query_map(
                params![
                    a,
                    f.before.unwrap_or(i64::MAX),
                    f.since,
                    f.until,
                    f.source,
                    f.action,
                    f.outcome,
                    f.batch,
                    f.query,
                    f.reversal
                ],
                |r| {
                    Ok(json!({
                        "seq": r.get::<_, i64>(0)?,
                        "account": r.get::<_, String>(1)?,
                        "time": r.get::<_, i64>(2)?,
                        "source": r.get::<_, String>(3)?,
                        "action": r.get::<_, String>(4)?,
                        "outcome": r.get::<_, String>(5)?,
                        "batch": r.get::<_, Option<String>>(6)?,
                        "reversal": r.get::<_, bool>(7)?
                    }))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let next = (rows.len() > 50).then(|| rows[49]["seq"].clone());
        rows.truncate(50);
        Ok(json!({"entries":rows,"next":next}))
    }
}

#[test]
fn history_survives_restart_and_pages_across_new_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("readonly.sqlite");
    let open = || Profile::open_keyed(&path, String::new(), &[7; 32]).unwrap();
    let p = open();
    p.db.execute_batch(
        r#"
        INSERT INTO accounts VALUES('a','"Gmail"','a','connected'),('b','"Gmail"','b','connected');
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<10001)
        INSERT INTO activity(a,occurred,source,action,outcome,reversal)
        SELECT 'a',n,'user','archive','confirmed',0 FROM seq;
    "#,
    )
    .unwrap();
    assert_eq!(
        p.db.query_row("SELECT count(*) FROM activity", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        10000
    );
    assert_eq!(
        p.activity("a", json!({"until":3})).unwrap()["entries"][0]["time"],
        2
    );
    let first = p
        .activity("a", json!({"since":9951,"until":10002}))
        .unwrap();
    assert_eq!(first["entries"].as_array().unwrap().len(), 50);
    assert_eq!(first["next"], 9952);
    let seq = p
        .begin_edit("b", Source::User, "star", Some("fixtureBatch"), None)
        .unwrap();
    p.finish_edit("b", seq, true).unwrap();
    drop(p);
    let p = open();
    let last = p
        .activity("*", json!({"since":9951,"before":first["next"]}))
        .unwrap();
    assert_eq!(last["entries"].as_array().unwrap().len(), 1);
    assert_eq!(last["entries"][0]["time"], 9951);
    assert!(last["next"].is_null());
    assert_eq!(
        p.activity("b", json!({})).unwrap()["entries"][0]["batch"],
        "fixtureBatch"
    );
    p.db.execute("DELETE FROM accounts WHERE alias='b'", [])
        .unwrap();
    assert_eq!(
        p.activity("*", json!({"batch":"fixtureBatch"})).unwrap()["entries"],
        json!([])
    );
    for bad in [
        json!({"reversal":"false"}),
        json!({"before":0}),
        json!({"since":3,"until":3}),
        json!({"query":"x".repeat(129)}),
        json!({"acount":"b"}),
    ] {
        assert_eq!(p.activity("*", bad), Err(Error::Invalid));
    }
}
