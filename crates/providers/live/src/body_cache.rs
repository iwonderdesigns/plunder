//! Only new inbox mail enters this queue. A row owns the automatic copy
//! until expiry, removal from the inbox or eviction under storage pressure.
use super::*;

const BUDGET: i64 = 128 * 1024 * 1024;

impl Profile {
    pub(super) fn install_body_cache(db: &Connection) -> Result<()> {
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS inbox_bodies(
                a TEXT NOT NULL,id TEXT NOT NULL,received INTEGER NOT NULL,
                expires INTEGER NOT NULL,bytes INTEGER,
                PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS body_expiry ON inbox_bodies(expires);
            CREATE INDEX IF NOT EXISTS body_sizes ON inbox_bodies(bytes) WHERE bytes IS NOT NULL;
            CREATE INDEX IF NOT EXISTS body_queue ON inbox_bodies(a,received DESC) WHERE bytes IS NULL;
            CREATE TRIGGER IF NOT EXISTS evict_inbox_body AFTER DELETE ON inbox_bodies
            WHEN old.bytes IS NOT NULL BEGIN
                DELETE FROM parts WHERE a=old.a AND id=old.id AND part=0;
                DELETE FROM reader_sheets WHERE a=old.a AND id=old.id;
                DELETE FROM reader_html WHERE a=old.a AND id=old.id;
                DELETE FROM reader_images WHERE a=old.a AND id=old.id;
            END;
            CREATE TEMP VIEW body_inbox AS
                SELECT owner,id FROM mail_view WHERE inbox AND NOT trash AND NOT archived AND NOT sent
                AND NOT (gmail AND special);
            CREATE TEMP TRIGGER leave_inbox AFTER UPDATE OF labels ON headers
            WHEN old.labels<>new.labels BEGIN
                DELETE FROM inbox_bodies WHERE a=new.a AND id=new.id
                AND NOT EXISTS(SELECT 1 FROM body_inbox WHERE owner=new.a AND id=new.id);
            END;")?;
        Self::expire_bodies(db)
    }

    pub(super) fn expire_bodies(db: &Connection) -> Result<()> {
        // Avoid opening a write transaction on the warm reader's normal path.
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox_bodies WHERE expires<=unixepoch())",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            db.execute("DELETE FROM inbox_bodies WHERE expires<=unixepoch()", [])?;
        }
        Ok(())
    }

    pub(super) fn queue_body(
        db: &Connection,
        a: &str,
        id: &str,
        received: i64,
        days: i64,
    ) -> Result<()> {
        db.execute(
            "INSERT OR IGNORE INTO inbox_bodies(a,id,received,expires)
            SELECT owner,id,?3,?4 FROM body_inbox WHERE owner=?1 AND id=?2",
            params![a, id, received, received + days * 86400],
        )?;
        Ok(())
    }

    // Count the plain body, rendered alternative, image references and
    // newsletter preview. Approved rasters have their own global limit.
    pub(super) fn record_body_size(db: &Connection, a: &str, id: &str) -> Result<()> {
        if db.execute("UPDATE inbox_bodies SET bytes=
            coalesce((SELECT length(data) FROM parts WHERE a=?1 AND id=?2 AND part=0),0)+
            coalesce((SELECT length(CAST(document AS BLOB)) FROM reader_html WHERE a=?1 AND id=?2),0)+
            coalesce((SELECT length(CAST(refs AS BLOB)) FROM reader_images WHERE a=?1 AND id=?2),0)+
            coalesce((SELECT length(CAST(sheet AS BLOB)) FROM reader_sheets WHERE a=?1 AND id=?2),0)
            WHERE a=?1 AND id=?2", params![a,id])? > 0 {
            Self::trim_bodies(db, BUDGET)?;
        }
        Ok(())
    }

    fn trim_bodies(db: &Connection, budget: i64) -> Result<()> {
        if db.query_row(
            "SELECT coalesce(sum(bytes),0)>? FROM inbox_bodies WHERE bytes IS NOT NULL",
            [budget],
            |r| r.get::<_, bool>(0),
        )? {
            db.execute("DELETE FROM inbox_bodies WHERE rowid IN (
                SELECT rowid FROM (SELECT rowid,sum(bytes) OVER (ORDER BY received DESC,rowid DESC) AS total
                FROM inbox_bodies WHERE bytes IS NOT NULL) WHERE total>?)", [budget])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::{Page, fixtures::*};
    use chrono::Utc;

    fn sync_row(p: &Profile, a: &str, id: &str, received: i64, labels: &[&str]) {
        let mut h = row("synthetic");
        h.id = id.to_string();
        h.received = received;
        h.labels = labels.iter().map(|l| l.to_string()).collect();
        p.pull(
            a,
            &mut Fake(
                [Ok(Page {
                    rows: vec![h],
                    done: true,
                    ..Page::default()
                })]
                .into(),
            ),
        )
        .unwrap();
    }

    fn queued(p: &Profile, a: &str) -> Vec<String> {
        p.db.prepare("SELECT id FROM inbox_bodies WHERE a=? ORDER BY id")
            .unwrap()
            .query_map([a], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn seed(p: &Profile, a: &str, id: &str) {
        p.db.execute("INSERT INTO parts VALUES(?,?,0,x'4142')", params![a, id])
            .unwrap();
        p.db.execute("INSERT INTO parts VALUES(?,?,1,x'43')", params![a, id])
            .unwrap();
        p.db.execute("INSERT INTO reader_html VALUES(?,?,'HTML')", params![a, id])
            .unwrap();
        p.db.execute("INSERT INTO reader_images VALUES(?,?,'[]')", params![a, id])
            .unwrap();
        p.db.execute(
            "INSERT INTO reader_rasters VALUES(?,?,'g',1,x'44')",
            params![a, id],
        )
        .unwrap();
        p.db.execute("INSERT INTO reader_sheets VALUES(?,?,'{}')", params![a, id])
            .unwrap();
        Profile::record_body_size(&p.db, a, id).unwrap();
    }

    #[test]
    fn moves_and_deletions_evict_only_owned_content() {
        let p = profile();
        let now = Utc::now().timestamp();
        for a in ["a", "b"] {
            sync_row(&p, a, "same", now, &["INBOX"]);
            seed(&p, a, "same");
        }
        sync_row(&p, "a", "same", now, &["STARRED"]);
        assert!(p.cached("a", "same", 0).unwrap().is_none());
        assert_eq!(p.cached("a", "same", 1).unwrap().unwrap(), b"C");
        assert!(p.cached("b", "same", 0).unwrap().is_some());
        for table in [
            "reader_html",
            "reader_images",
            "reader_rasters",
            "reader_sheets",
        ] {
            assert_eq!(
                p.db.query_row(&format!("SELECT a FROM {table}"), [], |r| r
                    .get::<_, String>(0))
                    .unwrap(),
                "b"
            );
        }
        p.db.execute("UPDATE headers SET labels='[\"TRASH\"]' WHERE a='b'", [])
            .unwrap();
        assert!(p.cached("b", "same", 0).unwrap().is_none());
        sync_row(&p, "a", "gone", now, &["INBOX"]);
        seed(&p, "a", "gone");
        p.pull(
            "a",
            &mut Fake(
                [Ok(Page {
                    deleted: vec!["gone".into()],
                    done: true,
                    ..Page::default()
                })]
                .into(),
            ),
        )
        .unwrap();
        assert!(queued(&p, "a").is_empty());
        assert!(p.cached("a", "gone", 0).unwrap().is_none());
    }

    #[test]
    fn expiry_and_configuration_use_receipt_time_without_replaying_old_headers() {
        let p = profile();
        let now = Utc::now().timestamp();
        for (id, age, label) in [
            ("old", 8, "INBOX"),
            ("new", 0, "INBOX"),
            ("recent", 3, "INBOX"),
            ("spam", 0, "SPAM"),
            ("sent", 0, "SENT"),
        ] {
            sync_row(&p, "a", id, now - age * 86400, &[label]);
        }
        assert_eq!(queued(&p, "a"), ["new", "recent"]);
        seed(&p, "a", "recent");
        seed(&p, "a", "old");
        p.configure("a", r#"{"bodyDays":2}"#).unwrap();
        assert_eq!(queued(&p, "a"), ["new"]);
        assert!(p.cached("a", "recent", 0).unwrap().is_none());
        assert!(p.cached("a", "old", 0).unwrap().is_some());
        seed(&p, "a", "new");
        p.db.execute("UPDATE inbox_bodies SET expires=unixepoch()", [])
            .unwrap();
        Profile::expire_bodies(&p.db).unwrap();
        assert!(p.cached("a", "new", 0).unwrap().is_none());
        sync_row(&p, "a", "new", now, &["INBOX"]);
        assert!(queued(&p, "a").is_empty());
        p.configure("a", r#"{"bodyDays":0}"#).unwrap();
        sync_row(&p, "a", "manual", now, &["INBOX"]);
        assert!(queued(&p, "a").is_empty());
        assert_eq!(p.configure("a", r#"{"bodyDays":366}"#), Err(Error::Invalid));
    }

    #[test]
    fn filtered_archive_clears_body() {
        let p = profile();
        p.configure("a", r#"{"include":["INBOX"]}"#).unwrap();
        let now = Utc::now().timestamp();
        sync_row(&p, "a", "same", now, &["INBOX"]);
        seed(&p, "a", "same");
        sync_row(&p, "a", "same", now, &["STARRED"]);
        assert!(p.cached("a", "same", 0).unwrap().is_none());
    }

    #[test]
    fn jmap_roles_and_size_budget() {
        let p = profile();
        let now = Utc::now().timestamp();
        p.db.execute(
            "INSERT INTO mailbox_roles VALUES('a',?)",
            [json!({"inbox":"i","archive":"arc","trash":"bin"}).to_string()],
        )
        .unwrap();
        sync_row(&p, "a", "earlier", now - 5, &["i"]);
        sync_row(&p, "a", "later", now, &["i"]);
        assert_eq!(queued(&p, "a"), ["earlier", "later"]);
        seed(&p, "a", "earlier");
        seed(&p, "a", "later");
        Profile::trim_bodies(&p.db, 10).unwrap();
        assert_eq!(queued(&p, "a"), ["later"]);
        assert!(p.cached("a", "earlier", 0).unwrap().is_none());
        sync_row(&p, "a", "later", now, &["i", "arc"]);
        assert!(p.cached("a", "later", 0).unwrap().is_none());
    }
}
