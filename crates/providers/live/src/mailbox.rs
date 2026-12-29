use super::*;
impl Profile {
    fn counts(&self) -> Result<Vec<Value>> {
        let mut st=self.db.prepare("SELECT alias,status,count(id),coalesce(sum(unread),0),min(received) FROM accounts LEFT JOIN headers ON a=alias GROUP BY alias ORDER BY alias")?;
        let mut rows = Vec::new();
        let mut total = 0;
        let mut unread = 0;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })? {
            let (account, status, n, u, oldest) = row?;
            total += n;
            unread += u;
            rows.push(
                json!({"account":account,"status":status,"total":n,"unread":u,"oldest":oldest}),
            );
        }
        rows.push(json!({"unified":true,"total":total,"unread":unread}));
        Ok(rows)
    }
    pub fn status(&self) -> Result<()> {
        for row in self.counts()? {
            println!("{row}")
        }
        Ok(())
    }
    pub fn hits(&self, query: &str) -> Result<Vec<Value>> {
        let mut stmt=self.db.prepare("SELECT h.a,h.id,sender,subject,received,unread,data FROM headers h LEFT JOIN parts p ON h.a=p.a AND h.id=p.id AND p.part=0 ORDER BY received DESC,h.a,h.id")?;
        let mut rows = stmt.query([])?;
        let mut matches = vec![];
        let q = query.to_lowercase();
        while let Some(r) = rows.next()? {
            let sender: String = r.get(2)?;
            let subject: String = r.get(3)?;
            let body = r.get_ref(6)?.as_blob_or_null().map_err(storage)?;
            if q.is_empty()
                || sender.to_lowercase().contains(&q)
                || subject.to_lowercase().contains(&q)
                || body.is_some_and(|v| String::from_utf8_lossy(v).to_lowercase().contains(&q))
            {
                matches.push(json!({"account":r.get::<_,String>(0)?,"id":r.get::<_,String>(1)?,"sender":sender,"subject":subject,"received":r.get::<_,i64>(4)?,"unread":r.get::<_,bool>(5)?,"cached":body.is_some()}));
            }
        }
        Ok(matches)
    }
    pub fn local(&self, q: &str) -> Result<()> {
        for row in self.hits(q)? {
            println!("{row}")
        }
        Ok(())
    }
    pub fn notifications(&self, a: &str) -> Result<()> {
        let mut st = self
            .db
            .prepare("SELECT id FROM arrivals WHERE a=? ORDER BY id")?;
        for id in st.query_map([a], |r| r.get::<_, String>(0))? {
            println!("{}", json!({"account":a,"new":id?}))
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::{
        sync::{fixtures::*, *},
        *,
    };
    #[test]
    fn identical_ids_are_independent_even_when_revoked() {
        let p = profile();
        for a in ["a", "b"] {
            p.pull(a, &mut complete("shared")).unwrap();
            p.db.execute(
                "INSERT INTO parts VALUES(?,'same',0,?)",
                params![a, format!("private {a}").as_bytes()],
            )
            .unwrap();
        }
        p.db.execute("UPDATE accounts SET status='revoked' WHERE alias='a'", [])
            .unwrap();
        assert_eq!(p.sync("a"), Err(Error::Authorization));
        assert_eq!(p.counts().unwrap()[2]["unread"], 2);
        assert_eq!(p.counts().unwrap()[1]["status"], "connected");
        assert_eq!(p.hits("shared").unwrap().len(), 2);
        assert_eq!(p.hits("PRIVATE B").unwrap()[0]["account"], "b");
        assert_eq!(p.cached("a", "same", 0).unwrap().unwrap(), b"private a");
        p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
            .unwrap();
        assert!(p.cached("a", "same", 0).unwrap().is_none());
        assert_eq!(p.cached("b", "same", 0).unwrap().unwrap(), b"private b");
        assert_eq!(p.counts().unwrap()[1]["total"], 1);
    }
    #[test]
    fn only_new_unread_arrivals_notify_once() {
        let p = profile();
        p.pull("a", &mut complete("history")).unwrap();
        let count = || {
            p.db.query_row("SELECT count(*) FROM arrivals", [], |r| r.get::<_, i32>(0))
                .unwrap()
        };
        assert_eq!(count(), 0);
        for unread in [true, true, false] {
            let new = Header {
                id: "new".into(),
                received: chrono::Utc::now().timestamp(),
                unread,
                ..row("next")
            };
            p.pull(
                "a",
                &mut Fake(
                    [Ok(Page {
                        rows: vec![new],
                        done: true,
                        ..Page::default()
                    })]
                    .into(),
                ),
            )
            .unwrap();
            assert_eq!(count(), unread as i32);
        }
    }
}
