//! Local-only attachment search. Cache ownership and account permission
//! are both foreign keys, so evicting either removes the extracted text.
use super::*;

const TEXT_LIMIT: usize = 128 * 1024;

impl Profile {
    pub(super) fn install_attachment_index(db: &Connection) -> Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS index_grants(
            a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, generation TEXT,mode INTEGER);
            CREATE TABLE IF NOT EXISTS attachment_text(
                a TEXT REFERENCES index_grants ON DELETE CASCADE,id TEXT,part INTEGER,
                version INTEGER,content TEXT,PRIMARY KEY(a,id,part),
                FOREIGN KEY(a,id,part) REFERENCES parts ON DELETE CASCADE ON UPDATE CASCADE);
            CREATE TRIGGER IF NOT EXISTS revoke_attachment_index AFTER UPDATE OF generation ON connections
                WHEN old.generation<>new.generation BEGIN DELETE FROM index_grants WHERE a=old.a; END;
            CREATE TRIGGER IF NOT EXISTS invalidate_extraction AFTER UPDATE OF data ON parts BEGIN
                DELETE FROM attachment_text WHERE a=new.a AND id=new.id AND part=new.part; END;
            CREATE TEMP VIEW index_candidates AS
                SELECT p.a,p.id,p.part,g.generation,g.mode,lower(json_extract(j.value,'$.name')) AS filename,
                    CASE WHEN lower(substr(json_extract(j.value,'$.name'),-4)) IN ('.txt','.csv','.log')
                        OR lower(substr(json_extract(j.value,'$.name'),-3))='.md' THEN 1
                    WHEN lower(substr(json_extract(j.value,'$.name'),-4))='.pdf' THEN 2
                    WHEN lower(substr(json_extract(j.value,'$.name'),-4)) IN ('.jpg','.png','.gif')
                      OR lower(substr(json_extract(j.value,'$.name'),-5)) IN ('.jpeg','.webp') THEN 3
                    ELSE 99 END AS kind
                FROM index_grants g JOIN connections USING(a,generation)
                JOIN parts p ON p.a=g.a JOIN manifests m ON m.a=p.a AND m.id=p.id
                JOIN json_each(m.files) j ON json_extract(j.value,'$.part')=p.part
                WHERE p.part>0 AND length(p.data)<=16777216 AND kind<=g.mode;")?;
        Ok(())
    }

    pub(super) fn index_status(&self, a: &str) -> Result<Value> {
        let mode: i64 = self
            .db
            .query_row(
                "SELECT mode FROM index_grants JOIN connections USING(a,generation) WHERE a=?",
                [a],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let (total, ready, failed): (i64, i64, i64) = if mode == 0 {
            (0, 0, 0)
        } else {
            self.db.query_row("SELECT count(*),count(t.content),count(t.version)-count(t.content) FROM index_candidates c
                LEFT JOIN attachment_text t USING(a,id,part) WHERE c.a=?", [a],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?
        };
        let max = if !extract::available(2) {
            1
        } else if !extract::available(3) {
            2
        } else {
            3
        };
        Ok(json!({"mode":mode,"max":max,"total":total,"ready":ready,"failed":failed}))
    }

    pub(super) fn configure_index(&self, a: &str, v: &Value) -> Result<()> {
        let mode = v["mode"]
            .as_i64()
            .filter(|n| (0..=3).contains(n))
            .ok_or(Error::Invalid)?;
        if (2..=mode).any(|kind| !extract::available(kind)) {
            return Err(Error::Missing);
        }
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        if v["retry"] == true {
            tx.execute(
                "DELETE FROM attachment_text WHERE a=? AND content IS NULL",
                [a],
            )?;
            tx.commit()?;
            return Ok(());
        }
        tx.execute("DELETE FROM index_grants WHERE a=?", [a])?;
        if mode > 0 {
            tx.execute(
                "INSERT INTO index_grants VALUES(?,?,?)",
                params![a, field(v, "generation")?, mode],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(super) fn index_one(&self) -> Result<bool> {
        let job = self
            .db
            .query_row(
                "SELECT c.a,c.id,c.part,c.generation,c.kind,p.data FROM index_candidates c
            JOIN parts p USING(a,id,part) LEFT JOIN attachment_text t USING(a,id,part)
            WHERE t.version IS NOT 1 LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, Vec<u8>>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((a, id, part, generation, kind, data)) = job else {
            return Ok(false);
        };
        // No database transaction is held during extraction.
        let text = match kind {
            1 => Some(String::from_utf8_lossy(&data[..data.len().min(TEXT_LIMIT)]).into_owned()),
            2 | 3 => extract::extract(&a, &generation, kind, &data, TEXT_LIMIT),
            _ => None,
        };
        self.db.execute(
            "INSERT OR REPLACE INTO attachment_text
            SELECT c.a,c.id,c.part,1,? FROM index_candidates c JOIN parts p USING(a,id,part)
            WHERE c.a=? AND c.id=? AND c.part=? AND c.generation=? AND c.kind=? AND p.data=?",
            params![text, a, id, part, generation, kind, data],
        )?;
        Ok(true)
    }
}

#[test]
fn cached_text_requires_permission_and_follows_eviction() {
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Project"))
        .unwrap();
    p.db.execute(
        "INSERT INTO manifests VALUES('a','same',?,0)",
        [json!([{"part":1,"name":"Log.txt"}]).to_string()],
    )
    .unwrap();
    let configure = |mode| {
        p.configure_index(
            "a",
            &json!({"mode":mode,"generation":p.generation("a").unwrap()}),
        )
        .unwrap()
    };
    let cache = || {
        p.db.execute(
            "INSERT OR REPLACE INTO parts VALUES('a','same',1,?)",
            [b"zebra"],
        )
        .unwrap()
    };
    let hits = |q| p.browse("*", 0, "all", q, false).unwrap()["total"].clone();
    configure(1);
    assert!(!p.index_one().unwrap());
    cache();
    assert!(p.index_one().unwrap());
    assert!(!p.index_one().unwrap());
    assert_eq!(hits("zebra"), 1);
    assert_eq!(hits("content:zebra"), 1);
    assert_eq!(p.index_status("a").unwrap()["ready"], 1);
    p.db.execute("UPDATE attachment_text SET content=NULL", [])
        .unwrap();
    assert_eq!(p.index_status("a").unwrap()["failed"], 1);
    p.configure_index(
        "a",
        &json!({"mode":1,"generation":p.generation("a").unwrap(),"retry":true}),
    )
    .unwrap();
    assert!(p.index_one().unwrap());
    assert_eq!(hits("body:zebra"), 0);
    cache();
    assert_eq!(hits("zebra"), 0);
    assert!(p.index_one().unwrap());
    configure(0);
    assert_eq!(hits("zebra"), 0);
    assert!(!p.index_one().unwrap());
}
