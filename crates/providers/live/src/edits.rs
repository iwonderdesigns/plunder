//! Explicit changes only. A pending row survives process death. Sync reads
//! back the provider's result and never repeats the mutation.
use super::{auth::GMAIL, pages::safe_id, *};
use imap::types::Flag;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Action {
    Unread(bool),
    Star(bool),
    Inbox(bool),
    Trash(bool),
    Label(String, bool),
    Move { from: String, to: String },
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Flags {
    unread: bool,
    starred: bool,
    labels: Vec<String>,
    state: String,
}

impl Action {
    fn parse(v: &Value, gmail: bool) -> Result<Self> {
        let name = field(v, "action")?;
        Ok(match name {
            "read" | "unread" => Self::Unread(name == "unread"),
            "star" | "unstar" => Self::Star(name == "star"),
            "archive" | "inbox" if gmail => Self::Inbox(name == "inbox"),
            "trash" | "untrash" if gmail => Self::Trash(name == "trash"),
            "label" | "unlabel" if gmail => {
                let label = safe_id(field(v, "label")?)?;
                if !label.starts_with("Label_") {
                    return Err(Error::Invalid);
                }
                Self::Label(label.into(), name == "label")
            }
            _ => return Err(Error::Invalid),
        })
    }
    fn gmail(&self) -> (&str, Value) {
        let (label, add) = match self {
            Self::Unread(b) => ("UNREAD", *b),
            Self::Star(b) => ("STARRED", *b),
            Self::Inbox(b) => ("INBOX", *b),
            Self::Trash(b) => return (if *b { "trash" } else { "untrash" }, Value::Null),
            Self::Label(l, b) => (l.as_str(), *b),
            Self::Move { .. } => return ("invalid", Value::Null),
        };
        let key = if add { "addLabelIds" } else { "removeLabelIds" };
        ("modify", json!({key:[label]}))
    }
    fn matches(&self, f: &Flags) -> bool {
        let has = |l: &str| f.labels.iter().any(|s| s == l);
        match self {
            Self::Unread(b) => f.unread == *b,
            Self::Star(b) => f.starred == *b,
            Self::Inbox(b) => has("INBOX") == *b,
            Self::Trash(b) => has("TRASH") == *b,
            Self::Label(l, b) => has(l) == *b,
            Self::Move { from, to } => has(to) && !has(from),
        }
    }
    fn flag(&self) -> Result<(&str, &str, bool)> {
        match self {
            Self::Unread(b) => Ok(("$seen", "\\Seen", !*b)),
            Self::Star(b) => Ok(("$flagged", "\\Flagged", *b)),
            _ => Err(Error::Invalid),
        }
    }
    fn jmap(&self, id: &str, state: &str) -> Result<Value> {
        if let Self::Move { from, to } = self {
            let source = format!("mailboxIds/{}", safe_id(from)?);
            let target = format!("mailboxIds/{}", safe_id(to)?);
            return Ok(json!({"ifInState":state,"update":{id:{source:null,target:true}}}));
        }
        let (keyword, _, set) = self.flag()?;
        let path = format!("keywords/{keyword}");
        Ok(json!({"ifInState":state,"update":{id:{path:set.then_some(true)}}}))
    }
}

fn uid(id: &str, epoch: u32) -> Result<u32> {
    let (prefix, suffix) = id.split_once('-').ok_or(Error::Invalid)?;
    let n = suffix.parse::<u32>().map_err(invalid)?;
    if prefix != epoch.to_string() || n == 0 || n.to_string() != suffix {
        return Err(Error::Stale);
    }
    Ok(n)
}
pub(super) trait MailEdits {
    fn flags(&mut self, id: &str) -> Result<Flags>;
    fn change(&mut self, id: &str, action: &Action, before: &Flags) -> Result<()>;
}
impl MailEdits for Session {
    fn flags(&mut self, id: &str) -> Result<Flags> {
        let id = safe_id(id)?;
        match self {
            Session::Gmail(w) => {
                let v = w.get(&format!("{GMAIL}/messages/{id}?format=minimal"))?;
                if v["id"] != id {
                    return Err(Error::Stale);
                }
                let labels: Vec<String> = match v.get("labelIds") {
                    None => vec![],
                    Some(labels) => serde_json::from_value(labels.clone()).map_err(invalid)?,
                };
                Ok(Flags {
                    unread: labels.iter().any(|s| s == "UNREAD"),
                    starred: labels.iter().any(|s| s == "STARRED"),
                    labels,
                    ..Flags::default()
                })
            }
            Session::Jmap(w, url, account) => {
                let v = w.call(
                    url,
                    account,
                    "Email/get",
                    json!({"ids":[id],"properties":["id","keywords","mailboxIds"]}),
                )?;
                let m = &v["list"][0];
                if m["id"] != id || !m["keywords"].is_object() {
                    return Err(Error::Stale);
                }
                Ok(Flags {
                    unread: m["keywords"]["$seen"] != true,
                    starred: m["keywords"]["$flagged"] == true,
                    state: field(&v, "state")?.into(),
                    labels: m["mailboxIds"]
                        .as_object()
                        .ok_or(Error::Invalid)?
                        .keys()
                        .cloned()
                        .collect(),
                })
            }
            Session::Imap(c, epoch) => {
                let n = uid(id, *epoch)?;
                let rows = c.uid_fetch(n.to_string(), "(UID FLAGS)").map_err(offline)?;
                let row = rows
                    .iter()
                    .find(|r| r.uid == Some(n))
                    .ok_or(Error::Missing)?;
                Ok(Flags {
                    labels: vec!["INBOX".into()],
                    unread: !row.flags().contains(&Flag::Seen),
                    starred: row.flags().contains(&Flag::Flagged),
                    ..Flags::default()
                })
            }
        }
    }
    fn change(&mut self, id: &str, action: &Action, before: &Flags) -> Result<()> {
        match self {
            Session::Gmail(w) => {
                let (method, args) = action.gmail();
                if w.modify(id, method, args)?["id"] != id {
                    return Err(Error::Stale);
                }
            }
            Session::Jmap(w, url, account) => {
                let v = w.set_email(url, account, action.jmap(id, &before.state)?)?;
                if v["updated"].get(id).is_none() {
                    return Err(Error::Stale);
                }
            }
            Session::Imap(c, epoch) => {
                if let Action::Move { to, .. } = action {
                    c.uid_mv(uid(id, *epoch)?.to_string(), to)
                        .map_err(offline)?;
                    return Ok(());
                }
                let (_, flag, add) = action.flag()?;
                let op = if add { "+" } else { "-" };
                c.uid_store(
                    uid(id, *epoch)?.to_string(),
                    format!("{op}FLAGS.SILENT ({flag})"),
                )
                .map_err(offline)?;
            }
        }
        Ok(())
    }
}

impl Profile {
    fn save_flags(&self, a: &str, id: &str, f: &Flags) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        if tx.execute(
            "UPDATE headers SET unread=?,labels=? WHERE a=? AND id=?",
            params![f.unread, json!(f.labels).to_string(), a, id],
        )? != 1
        {
            return Err(Error::Missing);
        }
        Self::set_star(&tx, a, id, f.starred)?;
        if !f.unread {
            tx.execute("DELETE FROM arrivals WHERE a=? AND id=?", params![a, id])?;
        }
        tx.execute(
            "DELETE FROM pending_edits WHERE a=? AND id=?",
            params![a, id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn reconcile_edits(&self, a: &str, s: &mut impl MailEdits) -> Result<()> {
        let ids = self
            .db
            .prepare("SELECT id FROM pending_edits WHERE a=?")?
            .query_map([a], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        for id in ids {
            match s.flags(&id) {
                Ok(f) => self.save_flags(a, &id, &f)?,
                Err(Error::Missing) => {
                    self.db
                        .execute("DELETE FROM headers WHERE a=? AND id=?", params![a, id])?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn plan(&self, a: &str, v: &Value) -> Result<Vec<(String, Action)>> {
        self.check_generation(a, v)?;
        if !self.writable(a)? {
            return Err(Error::Authorization);
        }
        let ids = v["ids"]
            .as_array()
            .filter(|ids| (1..=100).contains(&ids.len()))
            .ok_or(Error::Invalid)?;
        let config = self.account(a)?.ok_or(Error::Missing)?.0;
        let action = match (field(v, "action")?, &config) {
            (
                "archive" | "trash" | "inbox" | "untrash",
                Config::Jmap { .. } | Config::Imap { .. },
            ) => {
                let roles = self.destinations(a)?;
                let inbox = roles.inbox.ok_or(Error::Invalid)?;
                let other = if v["action"] == "archive" || v["action"] == "inbox" {
                    roles.archive
                } else {
                    roles.trash
                }
                .ok_or(Error::Invalid)?;
                if other == inbox {
                    return Err(Error::Invalid);
                }
                if v["action"] == "archive" || v["action"] == "trash" {
                    Action::Move {
                        from: inbox,
                        to: other,
                    }
                } else if matches!(config, Config::Jmap { .. }) {
                    Action::Move {
                        from: other,
                        to: inbox,
                    }
                } else {
                    return Err(Error::Invalid);
                }
            }
            _ => Action::parse(v, config == Config::Gmail)?,
        };
        let mut seen = std::collections::HashSet::new();
        let mut plan = vec![];
        for item in ids {
            let id = safe_id(item.as_str().ok_or(Error::Invalid)?)?;
            if !seen.insert(id) {
                return Err(Error::Invalid);
            }
            let available:bool=self.db.query_row("SELECT EXISTS(SELECT 1 FROM provider_headers WHERE a=?1 AND id=?2 AND NOT EXISTS(SELECT 1 FROM pending_edits WHERE a=?1 AND id=?2))",params![a,id],|r|r.get(0))?;
            if !available {
                return Err(Error::Stale);
            }
            plan.push((id.into(), action.clone()));
        }
        Ok(plan)
    }
    fn apply_edit(&self, a: &str, s: &mut impl MailEdits, id: &str, action: &Action) -> Result<()> {
        let before = s.flags(id)?;
        if action.matches(&before) {
            return self.save_flags(a, id, &before);
        }
        if let Action::Move { from, .. } = action
            && !before.labels.contains(from)
        {
            self.save_flags(a, id, &before)?;
            return Err(Error::Stale);
        }
        self.db
            .execute("INSERT INTO pending_edits VALUES(?,?)", params![a, id])?;
        s.change(id, action, &before)?;
        let after = match s.flags(id) {
            Err(Error::Missing)
                if matches!(action, Action::Move { .. })
                    && matches!(
                        self.account(a)?.ok_or(Error::Missing)?.0,
                        Config::Imap { .. }
                    ) =>
            {
                self.db
                    .execute("DELETE FROM headers WHERE a=? AND id=?", params![a, id])?;
                return Ok(());
            }
            result => result?,
        };
        self.save_flags(a, id, &after)?;
        if !action.matches(&after) {
            return Err(Error::Stale);
        }
        Ok(())
    }
    pub fn edit(&self, a: &str, v: &Value) -> Result<()> {
        let plan = self.plan(a, v)?;
        self.online(a, |s| {
            s.check_access()?;
            if matches!(plan[0].1, Action::Move { .. })
                && self.destinations(a)? != s.destinations()?
            {
                return Err(Error::Stale);
            }
            for (index, (id, action)) in plan.iter().enumerate() {
                self.apply_edit(a, s, id, action)?;
                if plan.len() > 1 {
                    eprintln!("{}", json!({"updated":index+1}));
                }
            }
            Ok(())
        })?;
        println!(
            "{}",
            json!({"updated":plan.len(),"generation":v["generation"]})
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::fixtures::*;
    struct FakeMail {
        changes: usize,
        lose: bool,
    }
    impl MailEdits for FakeMail {
        fn flags(&mut self, _: &str) -> Result<Flags> {
            let changed = self.changes != 0;
            Ok(Flags {
                unread: !changed,
                starred: changed,
                labels: vec![if changed { "STARRED" } else { "UNREAD" }.into()],
                ..Flags::default()
            })
        }
        fn change(&mut self, _: &str, _: &Action, _: &Flags) -> Result<()> {
            self.changes += 1;
            if self.lose {
                Err(Error::Offline)
            } else {
                Ok(())
            }
        }
    }
    #[test]
    fn validate_entire_selection_before_login() {
        let p = profile();
        p.pull("a", &mut complete("fixture")).unwrap();
        let mut v = json!({"generation":p.generation("a").unwrap(),"ids":["same"],"action":"star"});
        assert_eq!(p.edit("a", &v), Err(Error::Authorization));
        p.access("a", true).unwrap();
        assert_eq!(p.edit("a", &v), Err(Error::Stale));
        v["generation"] = json!(p.generation("a").unwrap());
        assert_eq!(
            p.plan("a", &v).unwrap(),
            [("same".into(), Action::Star(true))]
        );
        for bad in [
            json!(["same", "other"]),
            json!(["same", "same"]),
            json!([]),
            json!(["../other"]),
        ] {
            v["ids"] = bad;
            assert!(p.plan("a", &v).is_err());
        }
    }
    #[test]
    fn confirmed_lost_and_conflicting_edits_reconcile_without_replay() {
        for lose in [true, false] {
            let p = profile();
            for a in ["a", "b"] {
                p.pull(a, &mut complete("fixture")).unwrap();
            }
            p.access("a", true).unwrap();
            let mut s = FakeMail { changes: 0, lose };
            let result = p.apply_edit("a", &mut s, "same", &Action::Star(true));
            let row = |a: &str| p.headers(a, 0).unwrap()["headers"][0].clone();
            if lose {
                assert_eq!(result, Err(Error::Offline));
                assert_eq!(row("a")["pending"], true);
                assert_eq!(row("a")["starred"], false);
                p.reconcile_edits("a", &mut s).unwrap();
            } else {
                result.unwrap();
            }
            assert_eq!(row("a")["pending"], false);
            assert_eq!(row("a")["starred"], true);
            assert_eq!(row("b")["starred"], false);
            assert_eq!(row("b")["writable"], false);
            p.apply_edit("a", &mut s, "same", &Action::Star(true))
                .unwrap();
            assert_eq!(s.changes, 1);
            s.lose = false;
            assert_eq!(
                p.apply_edit("a", &mut s, "same", &Action::Unread(true)),
                Err(Error::Stale)
            );
            assert_eq!(row("a")["unread"], false);
        }
    }
    #[test]
    fn provider_requests_are_narrow_and_versioned() {
        assert_eq!(
            Action::Unread(false).gmail(),
            ("modify", json!({"removeLabelIds":["UNREAD"]}))
        );
        assert_eq!(
            Action::Inbox(false).gmail(),
            ("modify", json!({"removeLabelIds":["INBOX"]}))
        );
        assert_eq!(Action::Trash(true).gmail().0, "trash");
        assert_eq!(
            Action::Label("Label_1".into(), true).gmail().1,
            json!({"addLabelIds":["Label_1"]})
        );
        assert_eq!(
            Action::Star(false).jmap("m", "v").unwrap(),
            json!({"ifInState":"v","update":{"m":{"keywords/$flagged":null}}})
        );
        assert_eq!(
            Action::Unread(false).jmap("m", "v").unwrap()["update"]["m"]["keywords/$seen"],
            true
        );
        assert!(Action::Inbox(false).flag().is_err());
        assert_eq!(uid("3-1", 3), Ok(1));
        for id in ["2-1", "3-0", "3-1:2", "3-*", "3-1,2"] {
            assert!(uid(id, 3).is_err())
        }
    }
}

#[test]
fn jmap_moves_patch_only_the_two_confirmed_memberships() {
    use crate::sync::fixtures::*;
    let p = profile();
    p.pull("a", &mut complete("fixture")).unwrap();
    p.db.execute(
        "UPDATE accounts SET config=? WHERE alias='a'",
        [json!(Config::Jmap {
            host: "example.invalid".into()
        })
        .to_string()],
    )
    .unwrap();
    p.db.execute(
        "UPDATE headers SET labels=? WHERE a='a'",
        [json!(["i", "work"]).to_string()],
    )
    .unwrap();
    p.access("a", true).unwrap();
    let v = json!({"generation":p.generation("a").unwrap(),"ids":["same"],"action":"archive"});
    assert!(p.plan("a", &v).is_err());
    p.db.execute(
        "INSERT INTO destinations VALUES('a',?)",
        [json!({"inbox":"i","archive":"ar","trash":null}).to_string()],
    )
    .unwrap();
    let row = p.headers("*", 0).unwrap()["headers"][0].clone();
    assert_eq!(row["canArchive"], true);
    assert_eq!(row["canTrash"], false);
    assert_eq!(row["inbox"], true);
    let plan = p.plan("a", &v).unwrap();
    assert_eq!(
        plan[0].1.jmap("same", "old").unwrap(),
        json!({"ifInState":"old","update":{"same":{"mailboxIds/i":null,"mailboxIds/ar":true}}})
    );
    p.access("a", false).unwrap();
    assert_eq!(
        p.headers("a", 0).unwrap()["headers"][0]["canArchive"],
        false
    );
}
