//! One bounded batch from the connected viewport. Return disk hits before
//! starting network work. Neither the profile lock nor a transaction spans I/O.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Write;

const WEEK: i64 = 7 * 86400;
const MISS: i64 = 3600;
const MAX_BYTES: i64 = 8 * 1024 * 1024;

impl Profile {
    fn saved_icon(&self, domain: &str, now: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .db
            .query_row(
                "SELECT png FROM sender_icons WHERE domain=? AND expires>?",
                (domain, now),
                |row| row.get(0),
            )
            .optional()?)
    }

    fn save_icon(
        &self,
        domain: &str,
        owner: &Value,
        png: &[u8],
        now: i64,
        budget: i64,
    ) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        let ttl = if png.is_empty() { MISS } else { WEEK };
        tx.execute(
            "INSERT OR REPLACE INTO sender_icons(domain,a,expires,png)
             SELECT ?1,a,?2,?3 FROM connections WHERE a=?4 AND generation=?5",
            params![
                domain,
                now + ttl,
                png,
                field(owner, "account")?,
                field(owner, "generation")?
            ],
        )?;
        tx.execute("DELETE FROM sender_icons WHERE expires<=?", [now])?;
        tx.execute(
            "DELETE FROM sender_icons WHERE rowid IN (
            SELECT rowid FROM (SELECT rowid, row_number() OVER (ORDER BY rowid DESC) AS n,
            sum(length(png)) OVER (ORDER BY rowid DESC) AS bytes FROM sender_icons)
            WHERE n>1024 OR bytes>?)",
            [budget],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn icons(
        &self,
        batch: &Value,
        now: i64,
        fetch: impl Fn(&str) -> Option<Vec<u8>> + Sync,
        mut send: impl FnMut(&str, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let requests = batch
            .as_object()
            .filter(|v| v.len() <= 50)
            .ok_or(Error::Invalid)?;
        let mut missing = Vec::new();
        for (domain, owner) in requests {
            let a = field(owner, "account")?;
            if !valid(a) || self.check_generation(a, owner).is_err() {
                continue;
            }
            if let Some(png) = self.saved_icon(domain, now)? {
                send(domain, &png)?;
            } else {
                missing.push((domain, owner));
            }
        }
        for group in missing.chunks(3) {
            std::thread::scope(|scope| -> Result<()> {
                let (tx, rx) = std::sync::mpsc::channel();
                for &(domain, owner) in group {
                    let tx = tx.clone();
                    let fetch = &fetch;
                    scope.spawn(move || {
                        let _ = tx.send((domain, owner, fetch(domain).unwrap_or_default()));
                    });
                }
                drop(tx);
                for (domain, owner, png) in rx {
                    // A failed optional write must not hide a usable icon.
                    let _ = self.save_icon(domain, owner, &png, now, MAX_BYTES);
                    send(domain, &png)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

pub(super) fn serve(dir: &Path) -> io::Result<()> {
    let invalid = |_| io::Error::other("icon cache unavailable");
    let batch = Profile::bounded_input(32 * 1024).map_err(invalid)?;
    let profile = {
        let _locks = lock_profile(dir, &["desktop-favicons"])?;
        Profile::open(dir).map_err(invalid)?
    };
    let mut out = io::stdout().lock();
    profile
        .icons(
            &batch,
            chrono::Utc::now().timestamp(),
            images::fetch_favicon,
            |domain, png| {
                writeln!(
                    out,
                    "{}",
                    json!({"domain": domain, "png": STANDARD.encode(png)})
                )
                .map_err(storage)
            },
        )
        .map_err(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_hits_misses_and_expiry_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mail.sqlite");
        let open = || Profile::open_keyed(&file, String::new(), &[7; 32]).unwrap();
        let p = open();
        p.db.execute(
            "INSERT INTO accounts VALUES('lab','{}','lab','connected')",
            [],
        )
        .unwrap();
        let owner = json!({"account":"lab","generation":p.generation("lab").unwrap()});
        let batch = json!({"studio.example.org":owner,"news.example.org":owner});
        let mut png = io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(16, 16)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        p.icons(
            &batch,
            100,
            |domain| (domain == "studio.example.org").then(|| png.clone()),
            |_, _| Ok(()),
        )
        .unwrap();
        drop(p);
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(11).any(|w| w == b"example.org"));
        let p = open();
        let mut hits = Vec::new();
        p.icons(
            &batch,
            101,
            |_| panic!("repeated lookup"),
            |domain, data| {
                assert_eq!(
                    data,
                    if domain == "studio.example.org" {
                        png.as_slice()
                    } else {
                        &[]
                    }
                );
                hits.push(domain.to_owned());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(p.saved_icon("news.example.org", 100 + MISS).unwrap(), None);
        assert_eq!(
            p.saved_icon("studio.example.org", 100 + WEEK).unwrap(),
            None
        );
        p.icons(
            &batch,
            100 + MISS,
            |domain| {
                assert_eq!(domain, "news.example.org");
                Some(png.clone())
            },
            |_, data| {
                assert_eq!(data, png);
                Ok(())
            },
        )
        .unwrap();
        p.db.execute("DELETE FROM accounts", []).unwrap();
        assert_eq!(p.saved_icon("studio.example.org", 101).unwrap(), None);
    }

    #[test]
    fn bounds_cache_and_rejects_replaced_accounts() {
        let p = sync::fixtures::profile();
        let owner = json!({"account":"a","generation":p.generation("a").unwrap()});
        for domain in ["first.example.org", "second.example.org"] {
            p.save_icon(domain, &owner, b"icon", 1, 4).unwrap();
        }
        assert_eq!(p.saved_icon("first.example.org", 2).unwrap(), None);
        assert_eq!(
            p.saved_icon("second.example.org", 2).unwrap(),
            Some(b"icon".to_vec())
        );
        p.db.execute("UPDATE connections SET generation='changed'", [])
            .unwrap();
        p.save_icon("stale.example.org", &owner, b"icon", 3, 4)
            .unwrap();
        assert_eq!(p.saved_icon("stale.example.org", 4).unwrap(), None);
        p.icons(
            &json!({"stale.example.org":owner}),
            4,
            |_| panic!("stale lookup"),
            |_, _| panic!("stale reply"),
        )
        .unwrap();
    }
}
