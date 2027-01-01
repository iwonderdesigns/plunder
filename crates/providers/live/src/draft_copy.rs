//! One explicit, append-only provider copy of a saved revision. The local
//! checkpoint never leaves the device. A lost response permits lookup only.
use super::*;

trait DraftProvider {
    fn prepare(&mut self, sender: &str) -> Result<String>;
    fn create(&mut self, folder: &str, raw: &[u8]) -> Result<String>;
    fn lookup(&mut self, mid: &str) -> Result<Option<String>>;
}
impl DraftProvider for Session {
    fn prepare(&mut self, sender: &str) -> Result<String> {
        self.prepare_copy(sender)
    }
    fn create(&mut self, folder: &str, raw: &[u8]) -> Result<String> {
        self.create_copy(folder, raw)
    }
    fn lookup(&mut self, mid: &str) -> Result<Option<String>> {
        self.find_draft(mid)
    }
}

impl Profile {
    pub(super) fn copy_sender(&self, a: &str) -> Result<Option<String>> {
        if !cfg!(debug_assertions)
            || std::env::var("PLUNDER_TEST_DRAFTS").as_deref() != Ok("1")
            || !self.writable(a)?
        {
            return Ok(None);
        }
        let (config, identity, _) = self.account(a)?.ok_or(Error::Missing)?;
        match config {
            Config::Gmail => Ok(Some(identity)),
            Config::Jmap { .. } => self.sender(a),
            Config::Imap { .. } => Ok(None),
        }
    }

    pub(super) fn provider_copy(&self, a: &str, id: &str, v: &Value) -> Result<Value> {
        if self.copy_sender(a)?.is_none() {
            return Err(Error::Authorization);
        }
        let mut session = self.copy_probe(a, v, || self.ticket(a)?.login())?;
        self.copy_probe(a, v, || session.check_access())?;
        self.copy_revision(a, id, v, &mut session)
    }

    fn copy_probe<T>(&self, a: &str, v: &Value, probe: impl FnOnce() -> Result<T>) -> Result<T> {
        let validate = || {
            self.check_generation(a, v)?;
            if !self.writable(a)? {
                return Err(Error::Stale);
            }
            self.check_copy_sender(a, field(v, "sender")?)
        };
        validate()?;
        let result = probe();
        validate()?;
        result
    }

    fn check_copy_sender(&self, a: &str, sender: &str) -> Result<()> {
        let (config, identity, _) = self.account(a)?.ok_or(Error::Missing)?;
        match config {
            Config::Gmail if sender.eq_ignore_ascii_case(&identity) => Ok(()),
            Config::Jmap { .. } if self.identities(a)?.iter().any(|s| s == sender) => Ok(()),
            _ => Err(Error::Stale),
        }
    }

    fn copy_revision(
        &self,
        a: &str,
        id: &str,
        v: &Value,
        provider: &mut impl DraftProvider,
    ) -> Result<Value> {
        self.check_generation(a, v)?;
        if !self.writable(a)? {
            return Err(Error::Authorization);
        }
        let revision = v["revision"].as_i64().ok_or(Error::Invalid)?;
        let lookup = field(v, "action")? == "check-copy";
        let (saved,recovering):(Option<String>,bool)=self.db.query_row(
            "SELECT saved,recovery IS NOT NULL FROM local_drafts WHERE a=? AND id=? AND revision=?
            AND NOT EXISTS(SELECT 1 FROM submissions WHERE a=local_drafts.a AND id=local_drafts.id)",
            params![a,id,revision],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(Error::Stale)?;
        let previous: Option<(i64, String, Option<String>)> = self
            .db
            .query_row(
                "SELECT revision,mid,remote FROM draft_copies WHERE a=? AND id=?",
                params![a, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let status = |state: &str, source: i64| json!({"id":id,"revision":revision,"copyRevision":source,"copyState":state});
        if let Some((source, mid, expected)) = &previous {
            // A second window can observe a new mismatch without changing
            // the local revision or copy ID. Only clear the conflict we saw.
            let conflict_version = || {
                self.db
                    .query_row(
                        "SELECT coalesce(version,'') FROM draft_copy_conflicts
                         LEFT JOIN draft_conflict_versions USING(mid) WHERE mid=?",
                        [mid],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
            };
            let observed = conflict_version()?;
            // Older profiles may have conflicts without version tokens.
            // Require an explicit lookup before another publish in either case.
            if !lookup && observed.is_some() {
                return Ok(status("conflict", *source));
            }
            self.check_copy_sender(a, field(v, "sender")?)?;
            let found = provider.lookup(mid);
            // Never hold SQLite across the provider request. Apply its result
            // only to the same local revision and the same copy attempt.
            let tx = self.db.unchecked_transaction()?;
            self.check_copy_target(a, id, v, mid, expected.as_deref())?;
            let found = found?;
            if let Some(remote) = &found {
                pages::safe_id(remote)?;
            }

            if expected.is_some() && found != *expected {
                tx.execute(
                    "INSERT OR IGNORE INTO draft_copy_conflicts VALUES(?)",
                    [mid],
                )?;
                tx.execute(
                    "INSERT OR REPLACE INTO draft_conflict_versions VALUES(?,?)",
                    params![mid, auth::random()?],
                )?;
                tx.commit()?;
                return Ok(status("conflict", *source));
            }
            if observed != conflict_version()? {
                return Err(Error::Stale);
            }
            let Some(found) = found else {
                return Ok(status("unknown", *source));
            };
            if expected.is_none() {
                self.confirm_copy(a, id, mid, &found)?;
            }
            tx.execute("DELETE FROM draft_copy_conflicts WHERE mid=?", [mid])?;
            tx.commit()?;
            if lookup || *source == revision || expected.is_none() {
                return Ok(status("confirmed", *source));
            }
            if v["previousRevision"].as_i64() != Some(*source) {
                return Err(Error::Stale);
            }
        } else if lookup || !v["previousRevision"].is_null() {
            return Err(Error::Missing);
        }
        if recovering {
            return Err(Error::Stale);
        }
        let saved = saved.ok_or(Error::Stale)?;
        let text: Value = serde_json::from_str(&saved).map_err(storage)?;
        if !text["forward"].is_null() {
            return Err(Error::Invalid);
        }
        let sender = field(v, "sender")?;
        self.check_copy_sender(a, sender)?;
        if text["identity"]
            .as_str()
            .is_some_and(|from| !from.is_empty() && from != sender)
        {
            return Err(Error::Stale);
        }
        let mid = format!("<{}@plunder.invalid>", auth::random()?);
        let raw = self
            .draft_message(a, id, &text, sender, &mid, true)?
            .formatted();
        let folder = provider.prepare(sender);

        // The saved text, grant and previous receipt can change during login.
        // Claim atomically, then release SQLite before any provider write.
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        self.check_copy_sender(a, sender)?;
        if !self.writable(a)? || !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_drafts WHERE a=? AND id=? AND revision=? AND saved=? AND recovery IS NULL)",
            params![a,id,revision,saved],|r|r.get::<_,bool>(0))? || self.submission_state(a,id)?.is_some(){
            return Err(Error::Stale);
        }
        let folder = folder?;
        let claimed = if let Some((_, old, _)) = previous {
            tx.execute("UPDATE draft_copies SET revision=?,mid=?,remote=NULL WHERE a=? AND id=? AND mid=? AND remote IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM draft_copy_conflicts c WHERE c.mid=draft_copies.mid)",
                params![revision,mid,a,id,old])?
        } else {
            tx.execute(
                "INSERT OR IGNORE INTO draft_copies VALUES(?,?,?,?,NULL)",
                params![a, id, revision, mid],
            )?
        };
        if claimed != 1 {
            return Err(Error::Stale);
        }
        tx.commit()?;
        let response = provider.create(&folder, &raw);
        let tx = self.db.unchecked_transaction()?;
        self.check_copy_target(a, id, v, &mid, None)?;
        let Ok(remote) = response else {
            return Ok(status("unknown", revision));
        };
        self.confirm_copy(a, id, &mid, &remote)?;
        tx.commit()?;
        Ok(status("confirmed", revision))
    }

    fn check_copy_target(
        &self,
        a: &str,
        id: &str,
        v: &Value,
        mid: &str,
        remote: Option<&str>,
    ) -> Result<()> {
        self.check_generation(a, v)?;
        self.check_copy_sender(a, field(v, "sender")?)?;
        let current: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_drafts d JOIN draft_copies c USING(a,id)
                WHERE d.a=? AND d.id=? AND d.revision=? AND c.mid=? AND c.remote IS ?
                AND NOT EXISTS(SELECT 1 FROM submissions s WHERE s.a=d.a AND s.id=d.id))",
            params![a, id, v["revision"].as_i64(), mid, remote],
            |r| r.get(0),
        )?;
        if !current || !self.writable(a)? {
            return Err(Error::Stale);
        }
        Ok(())
    }

    fn confirm_copy(&self, a: &str, id: &str, mid: &str, remote: &str) -> Result<()> {
        pages::safe_id(remote)?;
        if self.db.execute("UPDATE draft_copies SET remote=? WHERE a=? AND id=? AND mid=? AND (remote IS NULL OR remote=?)",
            params![remote,a,id,mid,remote])?!=1 {return Err(Error::Stale);}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake {
        created: usize,
        found: Option<String>,
        lose: bool,
    }
    impl DraftProvider for Fake {
        fn prepare(&mut self, sender: &str) -> Result<String> {
            assert_eq!(sender, "me@example.invalid");
            Ok("Drafts".into())
        }
        fn create(&mut self, folder: &str, raw: &[u8]) -> Result<String> {
            assert_eq!(folder, "Drafts");
            let text = String::from_utf8_lossy(raw);
            assert!(text.contains("Bcc: private@example.invalid"));
            assert!(text.contains("Original"));
            assert!(!text.contains("local only"));
            self.created += 1;
            if self.lose {
                Err(Error::Offline)
            } else {
                Ok(format!("mail{}", self.created))
            }
        }
        fn lookup(&mut self, mid: &str) -> Result<Option<String>> {
            assert!(mid.ends_with("@plunder.invalid>"));
            Ok(self.found.clone())
        }
    }
    fn save(p: &Profile) -> Value {
        p.access("a", true).unwrap();
        p.db.execute(
            "UPDATE accounts SET identity='me@example.invalid' WHERE alias='a'",
            [],
        )
        .unwrap();
        let mut v = json!({"id":"draft","generation":p.generation("a").unwrap(),"action":"save",
            "revision":0,"sender":"me@example.invalid",
            "content":{"subject":"Original","body":"Test","recipient":"to@example.invalid","bcc":"private@example.invalid","format":"plain"}});
        p.draft("a", &v).unwrap();
        v["revision"] = json!(1);
        v["action"] = json!("publish-copy");
        v
    }
    #[test]
    fn lost_reply_survives_restart_and_only_an_exact_match_resolves_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        let open = || Profile::open_keyed(&path, "test".into(), &[7; 32]).unwrap();
        let p = open();
        p.db.execute(
            "INSERT INTO accounts VALUES('a','\"Gmail\"','a','connected')",
            [],
        )
        .unwrap();
        let mut v = save(&p);
        let mut f = Fake {
            lose: true,
            ..Default::default()
        };
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "unknown"
        );
        let mut open_request = v.clone();
        open_request["action"] = json!("open");
        drop(p);
        let p = open();
        assert_eq!(
            p.draft("a", &open_request).unwrap()["copy"],
            json!({"revision":1,"confirmed":false})
        );
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "unknown"
        );
        f.found = Some("remote".into());
        v["action"] = json!("check-copy");
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "confirmed"
        );
        f.found = Some("changed".into());
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "conflict"
        );
        drop(p);
        let p = open();
        assert_eq!(
            p.draft("a", &open_request).unwrap()["copy"]["confirmed"],
            false
        );
        f.found = Some("remote".into());
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "confirmed"
        );
        assert_eq!(
            p.draft("a", &open_request).unwrap()["copy"]["confirmed"],
            true
        );
        assert_eq!(f.created, 1);
        assert_eq!(p.pending_count("a").unwrap(), 0);
    }
    #[test]
    fn obsolete_copy_errors_do_not_report_the_new_grant_offline() {
        struct Reapprove<'a>(&'a Profile);
        impl DraftProvider for Reapprove<'_> {
            fn prepare(&mut self, _: &str) -> Result<String> {
                self.0.access("a", true)?;
                Err(Error::Offline)
            }
            fn lookup(&mut self, _: &str) -> Result<Option<String>> {
                self.0.access("a", true)?;
                Err(Error::Offline)
            }
            fn create(&mut self, _: &str, _: &[u8]) -> Result<String> {
                panic!("obsolete authorization must never upload")
            }
        }
        for lookup in [false, true] {
            let p = sync::fixtures::profile();
            let mut v = save(&p);
            if lookup {
                p.copy_revision("a", "draft", &v, &mut Fake::default())
                    .unwrap();
                v["action"] = json!("check-copy");
            }
            assert!(matches!(
                p.copy_revision("a", "draft", &v, &mut Reapprove(&p)),
                Err(Error::Stale)
            ));
            let copies: i64 =
                p.db.query_row("SELECT count(*) FROM draft_copies", [], |r| r.get(0))
                    .unwrap();
            assert_eq!(copies, i64::from(lookup));
        }
    }

    #[test]
    fn delayed_lookup_cannot_confirm_after_an_edit_deletion_or_acceptance() {
        struct Delayed<'a>(&'a Profile, Value);
        impl DraftProvider for Delayed<'_> {
            fn prepare(&mut self, _: &str) -> Result<String> {
                panic!("unexpected upload preparation")
            }
            fn create(&mut self, _: &str, _: &[u8]) -> Result<String> {
                panic!("unexpected upload")
            }
            fn lookup(&mut self, _: &str) -> Result<Option<String>> {
                self.0.draft("a", &self.1)?;
                if self.1["action"] == "queue" {
                    self.0
                        .dispatch_once("a", "draft", 2, || Ok("synthetic-receipt".into()))?;
                }
                Ok(Some("mail1".into()))
            }
        }
        for action in ["checkpoint", "delete", "queue"] {
            let p = sync::fixtures::profile();
            let mut v = save(&p);
            p.copy_revision("a", "draft", &v, &mut Fake::default())
                .unwrap();
            if action == "queue" {
                p.configure_sender("a", &json!({"generation":p.generation("a").unwrap(),"address":"me@example.invalid"}))
                    .unwrap();
            }
            v["action"] = json!("check-copy");
            let mut edit = v.clone();
            edit["action"] = json!(action);
            edit["content"]["body"] = json!("Newer text");
            assert_eq!(
                p.copy_revision("a", "draft", &v, &mut Delayed(&p, edit)),
                Err(Error::Stale)
            );
            if action == "checkpoint" {
                v["action"] = json!("open");
                v["revision"] = json!(2);
                assert_eq!(p.draft("a", &v).unwrap()["content"]["body"], "Newer text");
            } else {
                assert_eq!(p.draft_count("a").unwrap(), 0);
                if action == "queue" {
                    assert_eq!(
                        p.db.query_row(
                            "SELECT count(*) FROM receipts WHERE draft_id='draft'",
                            [],
                            |r| r.get::<_, i64>(0)
                        )
                        .unwrap(),
                        1
                    );
                }
                assert_eq!(
                    p.db.query_row("SELECT count(*) FROM draft_copies", [], |r| r
                        .get::<_, i64>(0))
                        .unwrap(),
                    0
                );
            }
        }
    }

    #[test]
    fn stale_match_cannot_clear_a_concurrent_conflict() {
        struct Delayed<'a>(&'a Profile, Value);
        impl DraftProvider for Delayed<'_> {
            fn prepare(&mut self, _: &str) -> Result<String> {
                panic!("unexpected preparation")
            }
            fn create(&mut self, _: &str, _: &[u8]) -> Result<String> {
                panic!("unexpected upload")
            }
            fn lookup(&mut self, _: &str) -> Result<Option<String>> {
                let changed = self
                    .0
                    .copy_revision("a", "draft", &self.1, &mut Fake::default())?;
                assert_eq!(changed["copyState"], "conflict");
                Ok(Some("mail1".into()))
            }
        }
        let p = sync::fixtures::profile();
        let mut v = save(&p);
        p.copy_revision("a", "draft", &v, &mut Fake::default())
            .unwrap();
        v["action"] = json!("check-copy");
        // A second mismatch must invalidate an older check even while already in conflict.
        for _ in 0..2 {
            assert_eq!(
                p.copy_revision("a", "draft", &v, &mut Delayed(&p, v.clone())),
                Err(Error::Stale)
            );
            let mut open = v.clone();
            open["action"] = json!("open");
            assert_eq!(p.draft("a", &open).unwrap()["copy"]["confirmed"], false);
        }
        let mut exact = Fake {
            found: Some("mail1".into()),
            ..Default::default()
        };
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut exact).unwrap()["copyState"],
            "confirmed"
        );
        assert_eq!(exact.created, 0);
    }

    #[test]
    fn late_creation_keeps_the_attempt_for_lookup_only() {
        let p = sync::fixtures::profile();
        let mut v = save(&p);
        struct Delayed<'a>(&'a Profile, Value);
        impl DraftProvider for Delayed<'_> {
            fn prepare(&mut self, _: &str) -> Result<String> {
                Ok("Drafts".into())
            }
            fn create(&mut self, _: &str, _: &[u8]) -> Result<String> {
                self.1["action"] = json!("save");
                self.1["content"]["body"] = json!("Second revision");
                self.0.draft("a", &self.1)?;
                Ok("mail1".into())
            }
            fn lookup(&mut self, _: &str) -> Result<Option<String>> {
                panic!("unexpected lookup")
            }
        }
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut Delayed(&p, v.clone())),
            Err(Error::Stale)
        );
        v["revision"] = json!(2);
        v["action"] = json!("open");
        let opened = p.draft("a", &v).unwrap();
        assert_eq!(opened["content"]["body"], "Second revision");
        assert_eq!(opened["copy"], json!({"revision":1,"confirmed":false}));
        let mut f = Fake {
            found: Some("mail1".into()),
            ..Default::default()
        };
        v["action"] = json!("publish-copy");
        let checked = p.copy_revision("a", "draft", &v, &mut f).unwrap();
        assert_eq!(checked["copyState"], "confirmed");
        assert_eq!(checked["copyRevision"], 1);
        assert_eq!(f.created, 0);
    }

    #[test]
    fn losing_copy_sender_during_login_stops_access_probe() {
        for reply in [Ok(()), Err(Error::Offline)] {
            let p = sync::fixtures::profile();
            let v = save(&p);
            p.db.execute(
                "UPDATE accounts SET config=? WHERE alias='a'",
                [json!({"Jmap":{"host":"jmap.example.invalid"}}).to_string()],
            )
            .unwrap();
            p.db.execute(
                "INSERT INTO senders VALUES('a','me@example.invalid',NULL,NULL)",
                [],
            )
            .unwrap();
            let result = p.copy_probe("a", &v, || {
                p.clear_sender("a")?;
                reply
            });
            assert_eq!(result, Err(Error::Stale));
            assert_eq!(
                p.copy_probe::<()>("a", &v, || panic!("obsolete probe")),
                Err(Error::Stale)
            );
        }
    }

    #[test]
    fn jmap_sender_must_still_be_approved_after_preparation() {
        let p = sync::fixtures::profile();
        let mut v = save(&p);
        p.db.execute(
            "UPDATE accounts SET config=? WHERE alias='a'",
            [json!({"Jmap":{"host":"jmap.example.invalid"}}).to_string()],
        )
        .unwrap();
        p.db.execute(
            "INSERT INTO senders VALUES('a','primary@example.invalid',NULL,NULL)",
            [],
        )
        .unwrap();
        let mut f = Fake::default();
        assert_eq!(p.copy_revision("a", "draft", &v, &mut f), Err(Error::Stale));
        assert_eq!(f.created, 0);
        p.db.execute(
            "INSERT INTO sender_aliases(a,address) VALUES('a','me@example.invalid')",
            [],
        )
        .unwrap();
        struct Revoke<'a>(&'a Profile);
        impl DraftProvider for Revoke<'_> {
            fn prepare(&mut self, _: &str) -> Result<String> {
                assert_eq!(
                    self.0
                        .db
                        .execute("DELETE FROM sender_aliases WHERE a='a'", [])?,
                    1
                );
                Ok("Drafts".into())
            }
            fn lookup(&mut self, mid: &str) -> Result<Option<String>> {
                assert!(mid.ends_with("@plunder.invalid>"));
                self.0
                    .db
                    .execute("DELETE FROM sender_aliases WHERE a='a'", [])?;
                Ok(Some("different".into()))
            }
            fn create(&mut self, _: &str, _: &[u8]) -> Result<String> {
                panic!("revoked sender")
            }
        }
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut Revoke(&p)),
            Err(Error::Stale)
        );
        assert_eq!(
            p.db.query_row("SELECT count(*) FROM draft_copies", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        p.db.execute(
            "INSERT INTO sender_aliases(a,address) VALUES('a','me@example.invalid')",
            [],
        )
        .unwrap();
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "confirmed"
        );
        assert_eq!(f.created, 1);
        v["action"] = json!("check-copy");
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut Revoke(&p)),
            Err(Error::Stale)
        );
        assert_eq!(
            p.db.query_row("SELECT count(*) FROM draft_copy_conflicts", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(p.copy_revision("a", "draft", &v, &mut f), Err(Error::Stale));
        assert_eq!(f.created, 1);
    }

    #[test]
    fn edits_during_preflight_prevent_upload() {
        let p = sync::fixtures::profile();
        let v = save(&p);
        struct CompetingWindow<'a>(&'a Profile, Value);
        impl DraftProvider for CompetingWindow<'_> {
            fn prepare(&mut self, _: &str) -> Result<String> {
                self.1["action"] = json!("checkpoint");
                self.1["content"]["body"] = json!("concurrent edits");
                self.0.draft("a", &self.1)?;
                Ok("drafts".into())
            }
            fn lookup(&mut self, _: &str) -> Result<Option<String>> {
                panic!("unexpected lookup")
            }
            fn create(&mut self, _: &str, _: &[u8]) -> Result<String> {
                panic!("stale upload")
            }
        }
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut CompetingWindow(&p, v.clone())),
            Err(Error::Stale)
        );
        let open = json!({"action":"open","revision":2,"generation":v["generation"],"id":"draft"});
        let row = p.draft("a", &open).unwrap();
        assert_eq!(row["content"]["body"], "concurrent edits");
        assert!(row["copy"].is_null());
    }

    #[test]
    fn recovery_grant_and_revision_are_checked_before_creating_copies() {
        let p = sync::fixtures::profile();
        let mut v = save(&p);
        let mut f = Fake::default();
        v["content"]["body"] = json!("local only");
        p.copy_revision("a", "draft", &v, &mut f).unwrap();
        f.found = Some("mail1".into());
        p.copy_revision("a", "draft", &v, &mut f).unwrap();
        v["action"] = json!("checkpoint");
        p.draft("a", &v).unwrap();
        v["action"] = json!("publish-copy");
        assert_eq!(p.copy_revision("a", "draft", &v, &mut f), Err(Error::Stale));
        v["revision"] = json!(2);
        v["previousRevision"] = json!(1);
        assert_eq!(p.copy_revision("a", "draft", &v, &mut f), Err(Error::Stale));
        v["action"] = json!("save");
        v["content"]["body"] = json!("Updated");
        p.draft("a", &v).unwrap();
        v["action"] = json!("publish-copy");
        v["revision"] = json!(3);
        f.found = None;
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "conflict"
        );
        assert_eq!(f.created, 1);
        f.found = Some("mail1".into());
        // A publish command from a stale window cannot both dismiss a
        // conflict and upload a newer revision. Review is a separate action.
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "conflict"
        );
        assert_eq!(f.created, 1);
        p.db.execute("DELETE FROM draft_conflict_versions", [])
            .unwrap();
        assert_eq!(
            p.copy_revision("a", "draft", &v, &mut f).unwrap()["copyState"],
            "conflict"
        );
        assert_eq!(f.created, 1);
        v["action"] = json!("check-copy");
        let previous = p.copy_revision("a", "draft", &v, &mut f).unwrap();
        assert_eq!(previous["copyState"], "confirmed");
        assert_eq!(previous["copyRevision"], 1);
        assert_eq!(f.created, 1);
        v["action"] = json!("publish-copy");
        p.copy_revision("a", "draft", &v, &mut f).unwrap();
        p.access("a", false).unwrap();
        assert_eq!(p.copy_revision("a", "draft", &v, &mut f), Err(Error::Stale));
        assert_eq!(f.created, 2);
    }
}

#[test]
fn local_only_account_can_save_but_cannot_request_a_copy() {
    let p = sync::fixtures::profile();
    let mut v = json!({"id":"local","action":"save","generation":p.generation("a").unwrap(),
        "revision":0,"content":{"subject":"Local","recipient":"","body":"Unsent","format":"plain"}});
    p.draft("a", &v).unwrap();
    v["revision"] = json!(1);
    for action in ["publish-copy", "check-copy"] {
        v["action"] = json!(action);
        assert_eq!(p.draft("a", &v), Err(Error::Authorization));
    }
    v["action"] = json!("open");
    let saved = p.draft("a", &v).unwrap();
    assert_eq!(saved["content"]["body"], "Unsent");
    assert!(saved["copy"].is_null());
}
