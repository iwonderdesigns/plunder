//! A pending row survives process death. Sync reads
//! back the provider's result and never repeats the mutation.
mod bulk;
type Job = (String, Action, Value);
use super::{activity::Source, pages::safe_id, *};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Action {
    Unread(bool),
    Star(bool),
    Inbox(bool),
    Trash(bool),
    Label(String, bool),
    Move {
        from: String,
        to: String,
        gmail_labels: bool,
    },
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Flags {
    unread: bool,
    starred: bool,
    labels: Vec<String>,
    state: String,
}

impl Flags {
    fn gmail(v: &Value) -> Result<Self> {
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
    fn snapshot(&self, action: &Action, reversing: bool) -> String {
        let mut labels = self.labels.clone();
        labels.sort_unstable();
        // A change in discovered mailbox roles must not redirect an Undo.
        let route = match action {
            Action::Move { from, to, .. } if reversing => json!([to, from]),
            Action::Move { from, to, .. } => json!([from, to]),
            _ => Value::Null,
        };
        json!([self.unread, self.starred, labels, route]).to_string()
    }
}

impl Action {
    fn inverse(&self, before: &Flags) -> Option<&'static str> {
        match self {
            Self::Unread(true) => Some("read"),
            Self::Unread(false) => Some("unread"),
            Self::Star(true) => Some("unstar"),
            Self::Star(false) => Some("star"),
            Self::Inbox(false) => Some("inbox"),
            // A JMAP move is reversible only when the target membership
            // was absent. IMAP moves lose the source UID and have no receipt.
            Self::Move { to, .. } if !before.labels.contains(to) => Some("inbox"),
            _ => None,
        }
    }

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
            Self::Move { from, to, .. } => has(to) && !has(from),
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
        if let Self::Move { from, to, .. } = self {
            let source = format!("mailboxIds/{}", safe_id(from)?);
            let target = format!("mailboxIds/{}", safe_id(to)?);
            return Ok(json!({"ifInState":state,"update":{id:{source:null,target:true}}}));
        }
        let (keyword, _, set) = self.flag()?;
        let path = format!("keywords/{keyword}");
        Ok(json!({"ifInState":state,"update":{id:{path:set.then_some(true)}}}))
    }
}

// RFC 6851 sends COPYUID before expunging the source. Without a single
// matching receipt, rely on folder sync instead of guessing a new identity.
fn moved_key(mut data: &[u8], uid: u32, to: &str) -> Option<String> {
    use imap_proto::{Response, ResponseCode, Status, UidSetMember::Uid};
    let mut key = None;
    while !data.is_empty() {
        let (rest, response) = Response::from_bytes(data).ok()?;
        data = rest;
        if let Response::Data {
            status: Status::Ok,
            code: Some(ResponseCode::CopyUid(epoch, source, dest)),
            ..
        } = response
        {
            let ([Uid(from)], [Uid(target)]) = (source.as_slice(), dest.as_slice()) else {
                return None;
            };
            if key.is_some() || *from != uid || *target == 0 || epoch == 0 {
                return None;
            }
            key = Some(format!("{}-{target}", pages::imap_prefix(to, epoch)));
        }
    }
    key
}

pub(super) trait MailEdits {
    fn check_write_access(&mut self) -> Result<()>;
    fn readbacks(&mut self, _ids: &[String]) -> Result<std::collections::HashMap<String, Flags>> {
        Ok(Default::default())
    }
    fn grouped(&mut self, _p: &Profile, _a: &str, _jobs: &[Job], _source: Source) -> Result<bool> {
        Ok(false)
    }
    fn verified_change(
        &mut self,
        id: &str,
        action: &Action,
        before: &Flags,
    ) -> Result<(Option<String>, Option<Flags>)> {
        self.change(id, action, before).map(|m| (m, None))
    }
    fn flags(&mut self, id: &str) -> Result<Flags>;
    fn change(&mut self, id: &str, action: &Action, before: &Flags) -> Result<Option<String>>;
}
impl<T: io::Read + io::Write> MailEdits for Session<T> {
    fn readbacks(&mut self, ids: &[String]) -> Result<std::collections::HashMap<String, Flags>> {
        let size = match self {
            Session::Gmail(_) => 10,
            Session::Jmap(w, ..) => w.limits.get,
            Session::Imap(..) => 100,
        };
        let mut flags = std::collections::HashMap::new();
        let imap = matches!(self, Session::Imap(..));
        for group in ids.chunk_by(|left, right| {
            !imap || left.split_once('-').map(|p| p.0) == right.split_once('-').map(|p| p.0)
        }) {
            for chunk in group.chunks(size).filter(|v| v.len() > 1) {
                self.select_message(&chunk[0], false)?;
                let keys = chunk.iter().map(String::as_str).collect::<Vec<_>>();
                flags.extend(self.group_flags(&keys)?);
            }
        }
        Ok(flags)
    }
    fn check_write_access(&mut self) -> Result<()> {
        self.check_access()
    }
    fn grouped(&mut self, p: &Profile, a: &str, jobs: &[Job], source: Source) -> Result<bool> {
        self.batch_edits(p, a, jobs, source)
    }
    fn verified_change(
        &mut self,
        id: &str,
        action: &Action,
        before: &Flags,
    ) -> Result<(Option<String>, Option<Flags>)> {
        if let Session::Gmail(w) = self {
            let (method, args) = action.gmail();
            let v = w.modify(id, method, args)?;
            if v["id"] != id {
                return Err(Error::Stale);
            }
            if v["labelIds"].is_array() {
                let flags = Flags::gmail(&v)?;
                if action.matches(&flags) {
                    return Ok((None, Some(flags)));
                }
            }
            return Ok((None, None));
        }
        self.change(id, action, before).map(|m| (m, None))
    }
    fn flags(&mut self, id: &str) -> Result<Flags> {
        let id = safe_id(id)?;
        self.select_message(id, true)?;
        match self {
            Session::Gmail(w) => {
                let v = w.get(&format!("{}/messages/{id}?format=minimal", w.gmail_base()))?;
                if v["id"] != id {
                    return Err(Error::Stale);
                }
                Flags::gmail(&v)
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
            Session::Imap(c, epoch, folder, ..) => {
                let n = pages::imap_uid(id, folder, *epoch)?;
                connections::count("flags", 1);
                let rows = c.uid_fetch(n.to_string(), "(UID FLAGS)").map_err(offline)?;
                // An unsolicited update can precede the requested flags.
                let (unread, starred) =
                    if let Some(row) = rows.iter().rev().find(|r| r.uid == Some(n)) {
                        pages::imap_flags(row.flags())
                    } else {
                        // An untagged FETCH can omit the UID. Its sequence number
                        // is not a safe identity. Require positive evidence for
                        // either state before treating the message as present.
                        let mut has = |key: &str| -> Result<bool> {
                            Ok(c.uid_search(format!("UID {n} {key}"))
                                .map_err(offline)?
                                .contains(&n))
                        };
                        let unread = has("UNSEEN")?;
                        if !unread && !has("SEEN")? {
                            return Err(Error::Missing);
                        }
                        (unread, has("FLAGGED")?)
                    };
                Ok(Flags {
                    labels: vec![folder.clone()],
                    unread,
                    starred,
                    ..Flags::default()
                })
            }
        }
    }
    fn change(&mut self, id: &str, action: &Action, before: &Flags) -> Result<Option<String>> {
        if let Action::Move {
            from,
            to,
            gmail_labels: true,
        } = action
        {
            return self.gmail_inbox_label(id, from, to).map(Some);
        }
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
            Session::Imap(c, epoch, folder, ..) => {
                if let Action::Move { to, .. } = action {
                    let uid = pages::imap_uid(id, folder, *epoch)?;
                    if to.chars().any(char::is_control) {
                        return Err(Error::Invalid);
                    }
                    let quoted = to.replace('\\', "\\\\").replace('"', "\\\"");
                    let reply = c
                        .run_command_and_read_response(format!(r#"UID MOVE {uid} "{quoted}""#))
                        .map_err(offline)?;
                    return Ok(moved_key(&reply, uid, to));
                }
                let (_, flag, add) = action.flag()?;
                let op = if add { "+" } else { "-" };
                connections::count("store", 1);
                c.uid_store(
                    pages::imap_uid(id, folder, *epoch)?.to_string(),
                    format!("{op}FLAGS.SILENT ({flag})"),
                )
                .map_err(offline)?;
            }
        }
        Ok(None)
    }
}

impl Profile {
    pub(super) fn undo_targets(&self, a: &str) -> Result<Option<Value>> {
        if !self.writable(a)? {
            return Ok(None);
        }
        let mut q = self.db.prepare(
            "SELECT u.batch,u.inverse,u.id FROM edit_undo u JOIN connections c
            ON c.a=u.a AND c.generation=u.generation WHERE u.a=? ORDER BY u.rowid",
        )?;
        let mut rows = q.query([a])?;
        let mut ids = vec![];
        let mut info = Value::Null;
        while let Some(row) = rows.next()? {
            let batch: String = row.get(0)?;
            let action: String = row.get(1)?;
            if info.is_null() {
                info = json!({"batch":batch,"action":action});
            }
            if info["batch"] != batch || info["action"] != action || ids.len() >= 5000 {
                return Ok(None);
            }
            ids.push(row.get::<_, String>(2)?);
        }
        if ids.is_empty() {
            return Ok(None);
        }
        info["ids"] = json!(ids);
        Ok(Some(info))
    }

    fn save_flags(
        &self,
        a: &str,
        id: &str,
        f: &Flags,
        undo: Option<(&str, &str, &str, &Action)>,
        activity: Option<(i64, bool)>,
        stale_batch: Option<&str>,
    ) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO sync_touched VALUES(?,?)",
            params![a, id],
        )?;
        tx.execute(
            "DELETE FROM sync_conflicts WHERE a=? AND id=?",
            params![a, id],
        )?;
        tx.execute("DELETE FROM local_seen WHERE a=? AND id=?", params![a, id])?;
        if tx.execute(
            "UPDATE headers SET unread=?,labels=? WHERE a=? AND id=?",
            params![f.unread, json!(f.labels).to_string(), a, id],
        )? != 1
        {
            return Err(Error::Missing);
        }
        Self::set_star(&tx, a, id, f.starred)?;
        if let Some(batch) = stale_batch {
            tx.execute(
                "DELETE FROM edit_undo WHERE a=? AND id=? AND batch=?",
                params![a, id, batch],
            )?;
        }
        if let Some((batch, inverse, generation, action)) = undo
            && self.generation(a)? == generation
            && self.writable(a)?
        {
            // Keep one confirmed group for the profile, including successful
            // operations from earlier accounts when a later account fails.
            tx.execute("DELETE FROM edit_undo WHERE batch<>?", [batch])?;
            tx.execute(
                "INSERT INTO edit_undo VALUES(?,?,?,?,?,?)",
                params![a, id, generation, batch, inverse, f.snapshot(action, false)],
            )?;
        }
        if let Some((seq, matched)) = activity {
            self.finish_edit(a, seq, matched)?;
        }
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
    // Take the writer slot only for a local claim. A queued view must
    // still belong to this generation after the preflight read.
    fn writer_slot(&self, a: &str) -> Result<Option<(std::fs::File, Option<std::fs::File>)>> {
        if self.namespace.is_empty() {
            return Ok(None);
        }
        lock_profile(Path::new(&self.namespace), &["edit", a])
            .map(Some)
            .map_err(|_| Error::Stale)
    }
    fn view_slot(
        &self,
        a: &str,
        source: Source,
        ids: &[&str],
    ) -> Result<Option<(std::fs::File, Option<std::fs::File>)>> {
        if !matches!(source, Source::DeferredView) {
            return Ok(None);
        }
        let slot = self.writer_slot(a)?;
        let queued = self.queued_views(a, &self.generation(a)?)?;
        if !ids.iter().all(|id| queued.iter().any(|v| v == id)) {
            return Err(Error::Stale);
        }
        Ok(slot)
    }
    pub(super) fn reconcile_edits(&self, a: &str, s: &mut impl MailEdits) -> Result<()> {
        let Ok(slot) = self.writer_slot(a) else {
            return Ok(());
        };
        self.db.execute(
            "INSERT OR IGNORE INTO pending_edits SELECT a,id FROM sync_conflicts WHERE a=?",
            [a],
        )?;
        let ids = self
            .db
            .prepare("SELECT id FROM pending_edits WHERE a=?")?
            .query_map([a], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        drop(slot);
        let mut grouped = s.readbacks(&ids)?;
        for id in ids {
            // Missing rows require the single-message adapter's positive
            // deletion check, especially for unsolicited IMAP FETCH replies.
            match grouped.remove(&id).map_or_else(|| s.flags(&id), Ok) {
                Ok(f) => self.save_flags(a, &id, &f, None, None, None)?,
                Err(Error::Missing) => {
                    self.db
                        .execute("DELETE FROM headers WHERE a=? AND id=?", params![a, id])?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    // Reconcile uncertain outcomes before delivering unsent views. Never
    // submit a second mutation for a message with an outstanding edit.
    fn queued_views(&self, a: &str, generation: &str) -> Result<Vec<String>> {
        let ids = self
            .db
            .prepare(
                "SELECT v.id FROM local_seen v JOIN provider_headers h USING(a,id)
             WHERE v.a=? AND v.generation=? AND h.unread AND NOT EXISTS(
                SELECT 1 FROM pending_edits e WHERE e.a=v.a AND e.id=v.id)
             ORDER BY v.rowid LIMIT 16",
            )?
            .query_map(params![a, generation], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }
    pub(super) fn drain_views(&self, a: &str, input: &Value) -> Result<Value> {
        self.check_generation(a, input)?;
        let generation = field(input, "generation")?;
        let mut more = false;
        if self.writable(a)? {
            let ids = self.queued_views(a, generation)?;
            if !ids.is_empty() {
                self.edit_as(
                    a,
                    &json!({"generation":generation,"action":"read","ids":ids}),
                    Source::Core,
                )?;
                more = !self.queued_views(a, generation)?.is_empty();
            }
        }
        Ok(json!({"generation":generation,"more":more}))
    }
    pub(super) fn flush_views(&self, a: &str, s: &mut impl MailEdits) -> Result<()> {
        if !self.writable(a)? {
            return Ok(());
        }
        let generation = self.generation(a)?;
        let ids = self.queued_views(a, &generation)?;
        if ids.is_empty() {
            return Ok(());
        }
        s.check_write_access()?;
        let request = json!({"action":"read","generation":generation});
        let jobs = ids
            .iter()
            .map(|id| (id.clone(), Action::Unread(false), request.clone()))
            .collect::<Vec<_>>();
        if s.grouped(self, a, &jobs, Source::DeferredView)? {
            return Ok(());
        }
        for id in ids {
            self.apply_edit_as(
                a,
                s,
                (safe_id(&id)?, &Action::Unread(false)),
                &request,
                Source::DeferredView,
                None,
            )?;
        }
        Ok(())
    }

    pub(super) fn plan(&self, a: &str, v: &Value) -> Result<Vec<(String, Action)>> {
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
                        gmail_labels: roles.gmail_labels && v["action"] == "archive",
                        from: inbox,
                        to: other,
                    }
                } else if matches!(config, Config::Jmap { .. }) || v["action"] == "inbox" {
                    Action::Move {
                        gmail_labels: roles.gmail_labels,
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
    #[cfg(test)]
    fn apply_edit(
        &self,
        a: &str,
        s: &mut impl MailEdits,
        id: &str,
        action: &Action,
        request: &Value,
    ) -> Result<()> {
        self.apply_edit_as(a, s, (id, action), request, Source::User, None)
    }
    fn apply_edit_as(
        &self,
        a: &str,
        s: &mut impl MailEdits,
        (id, action): (&str, &Action),
        request: &Value,
        source: Source,
        state_gate: Option<&std::sync::Mutex<()>>,
    ) -> Result<()> {
        // JMAP's ifInState covers the account, even for different messages.
        // Serialize the snapshot through Email/set, then overlap readback.
        let state = state_gate
            .map(|gate| gate.lock().map_err(storage))
            .transpose()?;
        let before = s.flags(id)?;
        let slot = self.view_slot(a, source, &[id])?;
        if !self.validate_edit(a, id, action, request, &before)? {
            return Ok(());
        }
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let seq = self.journal_edit(a, id, request, source)?;
        tx.commit()?;
        drop(slot);
        let (moved, verified) = s.verified_change(id, action, &before)?;
        drop(state);
        // A verified Gmail label change leaves the All Mail UID in place.
        // Ordinary MOVE instead requires confirmation that the source vanished.
        let after = if verified.is_some() {
            verified
        } else if matches!(
            action,
            Action::Move {
                gmail_labels: true,
                ..
            }
        ) && moved.is_some()
        {
            None
        } else {
            match s.flags(id) {
                Err(Error::Missing)
                    if matches!(action, Action::Move { .. })
                        && matches!(
                            self.account(a)?.ok_or(Error::Missing)?.0,
                            Config::Imap { .. }
                        ) =>
                {
                    None
                }
                result => Some(result?),
            }
        };
        let Some(after) = after else {
            let tx = rusqlite::Transaction::new_unchecked(
                &self.db,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            if let (Some(new), Action::Move { to, .. }) = (moved, action)
                && (to == "INBOX" || request["action"] == "archive")
                && self.policy(a)?.allows(std::slice::from_ref(to))
            {
                tx.execute("INSERT INTO headers SELECT a,?3,received,sender,subject,?4,json_array(?5) FROM headers WHERE a=?1 AND id=?2",params![a,id,new,before.unread,to])?;
                tx.execute(
                    "UPDATE conversation_keys SET id=?3 WHERE a=?1 AND id=?2",
                    params![a, id, new],
                )?;
                tx.execute("INSERT INTO reply_headers SELECT a,?3,reply_to,recipients FROM reply_headers WHERE a=?1 AND id=?2",params![a,id,new])?;
                tx.execute(
                    "UPDATE private_notes SET id=?3 WHERE a=?1 AND id=?2",
                    params![a, id, new],
                )?;
                tx.execute(
                    "UPDATE local_labels SET id=?3 WHERE a=?1 AND id=?2",
                    params![a, id, new],
                )?;
                tx.execute(
                    "UPDATE follow_up_contacts SET anchor=?3 WHERE a=?1 AND anchor=?2",
                    params![a, id, new],
                )?;
                tx.execute(
                    "UPDATE reminder_history SET id=?3 WHERE a=?1 AND id=?2 AND pending_mid IS NULL",params![a,id,new])?;
                tx.execute(
                    "UPDATE reminder_alerts SET id=?3 WHERE a=?1 AND id=?2",
                    params![a, id, new],
                )?;
                tx.execute(
                    "UPDATE follow_up_reminders SET id=?3 WHERE a=?1 AND id=?2",
                    params![a, id, new],
                )?;
                tx.execute(
                    "UPDATE local_seen SET id=?3 WHERE a=?1 AND id=?2",
                    params![a, id, new],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO sync_touched VALUES(?,?)",
                    params![a, new],
                )?;
                Self::set_star(&tx, a, &new, before.starred)?;
            }
            // The journal may predate the current folder scan. Keep the
            // source tombstone even after the pending row cascades away.
            tx.execute(
                "INSERT OR IGNORE INTO sync_touched VALUES(?,?)",
                params![a, id],
            )?;
            tx.execute("DELETE FROM headers WHERE a=? AND id=?", params![a, id])?;
            self.finish_edit(a, seq, true)?;
            tx.commit()?;
            return Ok(());
        };
        self.confirm_edit(a, (id, action, request), &before, seq, after)
    }
    fn validate_edit(
        &self,
        a: &str,
        id: &str,
        action: &Action,
        request: &Value,
        before: &Flags,
    ) -> Result<bool> {
        let batch = request
            .get("batch")
            .map(|_| safe_id(field(request, "batch")?))
            .transpose()?;
        let undo = request
            .get("undoBatch")
            .map(|_| safe_id(field(request, "undoBatch")?))
            .transpose()?;
        if batch.is_some() && undo.is_some() {
            return Err(Error::Invalid);
        }
        let generation = field(request, "generation")?;
        self.check_generation(a, request)?;
        if !self.writable(a)? {
            return Err(Error::Authorization);
        }
        if let Some(token) = undo {
            let expected:String=self.db.query_row(
                "SELECT expected FROM edit_undo WHERE a=? AND id=? AND generation=? AND batch=? AND inverse=?",
                params![a,id,generation,token,field(request,"action")?],|r|r.get(0)).optional()?.ok_or(Error::Stale)?;
            if before.snapshot(action, true) != expected {
                // Retire the stale undo and show what the provider returned
                // together, without submitting an inverse mutation.
                self.save_flags(a, id, before, None, None, Some(token))?;
                return Err(Error::Stale);
            }
        }
        if action.matches(before) {
            self.save_flags(a, id, before, None, None, None)?;
            return Ok(false);
        }
        if let Action::Move { from, .. } = action
            && !before.labels.contains(from)
        {
            self.save_flags(a, id, before, None, None, None)?;
            return Err(Error::Stale);
        }
        Ok(true)
    }
    fn journal_edit(&self, a: &str, id: &str, request: &Value, source: Source) -> Result<i64> {
        // Consume the reversal before transport so a lost acknowledgement
        // goes through normal readback and cannot submit the inverse twice.
        let tx = &self.db;
        let undo = request["undoBatch"].as_str();
        let batch = request["batch"].as_str();
        self.check_generation(a, request)?;
        if !self.writable(a)? {
            return Err(Error::Authorization);
        }
        let consumed = tx.execute(
            "DELETE FROM edit_undo WHERE a=? AND id=? AND (?3 IS NULL OR batch=?3)",
            params![a, id, undo],
        )?;
        if undo.is_some() && consumed != 1 {
            return Err(Error::Stale);
        }
        tx.execute(
            "INSERT OR IGNORE INTO sync_touched VALUES(?,?)",
            params![a, id],
        )?;
        tx.execute("INSERT INTO pending_edits VALUES(?,?)", params![a, id])?;
        let seq = self.begin_edit(a, source, field(request, "action")?, batch, undo)?;
        Ok(seq)
    }
    fn confirm_edit(
        &self,
        a: &str,
        (id, action, request): (&str, &Action, &Value),
        before: &Flags,
        seq: i64,
        after: Flags,
    ) -> Result<()> {
        let batch = request["batch"].as_str();
        let generation = field(request, "generation")?;
        let receipt = batch
            .filter(|_| {
                action.matches(&after)
                    && matches!(
                        request["action"].as_str(),
                        Some("star" | "unstar" | "read" | "unread" | "archive")
                    )
            })
            .and_then(|b| {
                action
                    .inverse(before)
                    .map(|inverse| (b, inverse, generation, action))
            });
        self.save_flags(
            a,
            id,
            &after,
            receipt,
            Some((seq, action.matches(&after))),
            None,
        )?;
        if !action.matches(&after) {
            return Err(Error::Stale);
        }
        Ok(())
    }
    pub fn edit(&self, a: &str, v: &Value) -> Result<Value> {
        if v["action"] == "macro" {
            return self.run_macro(a, v);
        }
        self.edit_as(a, v, Source::User)
    }
    // Coalesced keyboard actions retain their own action names in the
    // journal. Validate every target before opening a network connection.
    fn jobs(&self, a: &str, v: &Value) -> Result<Vec<(String, Action, Value)>> {
        if v["action"] != "mixed" {
            let plan = self.plan(a, v)?;
            let mut request = v.clone();
            request.as_object_mut().ok_or(Error::Invalid)?.remove("ids");
            return Ok(plan
                .into_iter()
                .map(|(id, action)| (id, action, request.clone()))
                .collect());
        }
        let ids = v["ids"]
            .as_array()
            .filter(|r| (1..=100).contains(&r.len()))
            .ok_or(Error::Invalid)?;
        let actions = v["actions"]
            .as_array()
            .filter(|r| r.len() == ids.len())
            .ok_or(Error::Invalid)?;
        if v.get("batch").is_some() || v.get("undoBatch").is_some() {
            return Err(Error::Invalid);
        }
        let mut seen = std::collections::HashSet::new();
        ids.iter()
            .zip(actions)
            .map(|(id, name)| {
                if !seen.insert(id) {
                    return Err(Error::Invalid);
                }
                let request = json!({"generation":v["generation"],"action":name,"ids":[id]});
                let (id, action) = self.plan(a, &request)?.pop().ok_or(Error::Invalid)?;
                Ok((id, action, request))
            })
            .collect()
    }

    pub(super) fn edit_as(&self, a: &str, v: &Value, source: Source) -> Result<Value> {
        let plan = self.jobs(a, v)?;
        self.online(a, connections::Operation::Edit, |s| {
            if plan
                .iter()
                .any(|(_, action, _)| matches!(action, Action::Move { .. }))
            {
                let roles = s.destinations()?;
                if self.destinations(a)? != roles {
                    self.db.execute("DELETE FROM role_cache WHERE a=?", [a])?;
                    return Err(Error::Stale);
                }
                if roles.create_archive
                    && plan
                        .iter()
                        .any(|(_, action, _)| matches!(action,Action::Move{to,..} if to=="Archive"))
                    && let Session::Imap(c, ..) = s
                {
                    c.run_command_and_check_ok(r#"CREATE "Archive" (USE (\Archive))"#)
                        .map_err(offline)?;
                    let actual = self.refresh_imap_roles(a, s)?;
                    if actual.create_archive || actual.archive.as_deref() != Some("Archive") {
                        return Err(Error::Stale);
                    }
                }
            }
            if s.grouped(self, a, &plan, source)? {
                return Ok(());
            }
            if matches!(source, Source::User | Source::MacroStep)
                && plan.len() >= 2
                && !self.namespace.is_empty()
            {
                return self.pooled_edits(a, s, &plan, v, source);
            }
            for (index, (id, action, request)) in plan.iter().enumerate() {
                self.apply_edit_as(a, s, (id, action), request, source, None)?;
                if matches!(source, Source::User) && plan.len() > 1 {
                    eprintln!("{}", json!({"updated":index+1}));
                }
            }
            Ok(())
        })?;
        Ok(json!({"updated":plan.len(),"generation":v["generation"]}))
    }
}

// One writer process owns the writer slot for the whole plan. Only disjoint
// message identities may run concurrently. The queue lock never covers network or SQL.
#[derive(Default)]
struct EditQueue {
    next: usize,
    confirmed: usize,
    stopped: bool,
}

fn drain_edits(
    queue: &std::sync::Mutex<EditQueue>,
    count: usize,
    report: bool,
    mut apply: impl FnMut(usize) -> Result<()>,
) -> Result<()> {
    loop {
        let index = {
            let mut state = queue.lock().map_err(storage)?;
            if state.stopped || state.next >= count {
                return Ok(());
            }
            let i = state.next;
            state.next += 1;
            i
        };
        let result = apply(index);
        let mut state = queue.lock().map_err(storage)?;
        if let Err(error) = result {
            state.stopped = true;
            return Err(error);
        }
        state.confirmed += 1;
        // Completion order can differ from selection order. Report indexes,
        // never mailbox IDs, so the desktop can retain confirmed edits.
        if report {
            eprintln!("{}", json!({"updated":state.confirmed,"index":index}));
        }
    }
}

impl Profile {
    fn pooled_edits(
        &self,
        a: &str,
        s: &mut Session,
        plan: &[(String, Action, Value)],
        v: &Value,
        source: Source,
    ) -> Result<()> {
        let queue = std::sync::Mutex::new(EditQueue::default());
        let directory = Path::new(&self.namespace);
        let http = s.shared_http();
        let state_gate = matches!(s, Session::Jmap(..)).then(|| std::sync::Mutex::new(()));
        let run = |profile: &Profile, session: &mut Session| {
            drain_edits(&queue, plan.len(), matches!(source, Source::User), |i| {
                let (id, action, request) = &plan[i];
                profile.apply_edit_as(
                    a,
                    session,
                    (id, action),
                    request,
                    source,
                    state_gate.as_ref(),
                )
            })
        };
        let peer = self.pool.peer.take();
        let enabled = self.pool.enabled;
        std::thread::scope(|scope| {
            let extra = scope.spawn(|| {
                // Setup failure leaves all unclaimed jobs to the primary.
                let mut profile = match peer
                    .map(Ok)
                    .unwrap_or_else(|| Profile::open(directory).map(Box::new))
                {
                    Ok(p) => p,
                    Err(_) => return (None, Ok(())),
                };
                profile.pool.enabled = enabled;
                let mut dispatched = false;
                let mut dispatch = |session: &mut Session| {
                    profile.check_generation(a, v)?;
                    if plan
                        .iter()
                        .any(|(_, action, _)| matches!(action, Action::Move { .. }))
                        && session.destinations()? != profile.destinations(a)?
                    {
                        return Err(Error::Stale);
                    }
                    dispatched = true;
                    run(&profile, session)
                };
                let result = match http {
                    Some(mut shared) => dispatch(&mut shared),
                    None => profile.online(a, connections::Operation::EditWorker, dispatch),
                };
                (Some(profile), if dispatched { result } else { Ok(()) })
            });
            let primary = run(self, s);
            let (peer, secondary) = extra.join().map_err(|_| Error::Storage)?;
            if enabled {
                self.pool.peer.replace(peer);
            }
            primary.and(secondary)
        })
    }
}

#[test]
fn edit_workers_overlap_without_reclaiming_failed_jobs() {
    use std::sync::{Barrier, Mutex};
    let queue = Mutex::new(EditQueue::default());
    let both = Barrier::new(2);
    let work = || {
        drain_edits(&queue, 10, true, |i| {
            if i < 2 {
                both.wait();
            }
            if i == 0 {
                return Err(Error::Offline);
            }
            while !queue.lock().unwrap().stopped {
                std::thread::yield_now();
            }
            Ok(())
        })
    };
    std::thread::scope(|scope| {
        let other = scope.spawn(work);
        let results = [work(), other.join().unwrap()];
        assert!(results.contains(&Err(Error::Offline)));
        assert!(results.contains(&Ok(())));
    });
    let state = queue.into_inner().unwrap();
    assert_eq!((state.next, state.confirmed), (2, 1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::fixtures::*;
    #[test]
    fn two_journaled_moves_leave_an_independent_reader_free() {
        use std::sync::{Mutex, mpsc};
        use std::time::Duration;
        struct HeldMove {
            started: mpsc::Sender<String>,
            release: mpsc::Receiver<()>,
            moved: bool,
        }
        impl MailEdits for HeldMove {
            fn check_write_access(&mut self) -> Result<()> {
                Ok(())
            }
            fn flags(&mut self, _: &str) -> Result<Flags> {
                if self.moved {
                    return Err(Error::Missing);
                }
                Ok(Flags {
                    labels: vec!["INBOX".into()],
                    ..Default::default()
                })
            }
            fn change(&mut self, id: &str, _: &Action, _: &Flags) -> Result<Option<String>> {
                self.started.send(id.into()).unwrap();
                self.release.recv_timeout(Duration::from_secs(10)).unwrap();
                self.moved = true;
                Ok(None)
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let open =
            || Profile::open_keyed(&dir.join("mail.sqlite"), String::new(), &[4; 32]).unwrap();
        let reader = open();
        reader.db.execute_batch(r#"
            INSERT INTO accounts VALUES('a','{"Imap":{"host":"mail.invalid","port":993,"user":"lab"}}','a','connected');
            INSERT INTO headers VALUES('a','42-7',10,'','First',1,'["INBOX"]');
            INSERT INTO headers VALUES('a','42-8',11,'','Second',1,'["INBOX"]');
            INSERT INTO headers VALUES('a','42-9',12,'','Read',1,'["INBOX"]');
            INSERT INTO parts VALUES('a','42-9',0,x'48656c6c6f');"#).unwrap();
        reader.access("a", true).unwrap();
        let generation = reader.generation("a").unwrap();
        let _writer = lock_profile(dir, &["edit", "a"]).unwrap();
        let queue = Mutex::new(EditQueue::default());
        let (started, events) = mpsc::channel();
        let work = |p: Profile, mut session: HeldMove| {
            drain_edits(&queue, 2, true, |i| {
                p.apply_edit(
                    "a",
                    &mut session,
                    &format!("42-{}", 7 + i),
                    &Action::Move {
                        from: "INBOX".into(),
                        to: "Archive".into(),
                        gmail_labels: false,
                    },
                    &json!({"generation":generation,"action":"archive"}),
                )
            })
            .unwrap();
        };
        std::thread::scope(|scope| {
            let mut releases = vec![];
            for _ in 0..2 {
                let (tx, release) = mpsc::channel();
                releases.push(tx);
                let session = HeldMove {
                    started: started.clone(),
                    release,
                    moved: false,
                };
                let profile = open();
                scope.spawn(move || work(profile, session));
            }
            let next = || events.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_ne!(next(), next());
            let _lock = lock_profile(dir, &["desktop-reader"]).unwrap();
            let body = reader
                .desktop_read("a", &json!({"generation":generation,"id":"42-9"}))
                .unwrap();
            assert_eq!(body["text"], "Hello");
            for tx in releases {
                tx.send(()).unwrap();
            }
        });
        assert_eq!(reader.headers("a", 0).unwrap()["total"], 1);
    }

    struct FakeMail {
        changes: usize,
        lose: bool,
    }
    impl MailEdits for FakeMail {
        fn check_write_access(&mut self) -> Result<()> {
            Ok(())
        }
        fn flags(&mut self, _: &str) -> Result<Flags> {
            let changed = self.changes != 0;
            Ok(Flags {
                unread: !changed,
                starred: changed,
                labels: vec![if changed { "STARRED" } else { "UNREAD" }.into()],
                ..Flags::default()
            })
        }
        fn change(&mut self, _: &str, _: &Action, _: &Flags) -> Result<Option<String>> {
            self.changes += 1;
            if self.lose {
                Err(Error::Offline)
            } else {
                Ok(None)
            }
        }
    }
    #[derive(Default)]
    struct StarMailbox {
        starred: bool,
        calls: usize,
        moved: bool,
        lose: bool,
    }
    impl MailEdits for StarMailbox {
        fn check_write_access(&mut self) -> Result<()> {
            Ok(())
        }
        fn flags(&mut self, _: &str) -> Result<Flags> {
            Ok(Flags {
                starred: self.starred,
                labels: if self.moved {
                    vec!["OTHER".into()]
                } else {
                    vec!["INBOX".into()]
                },
                ..Default::default()
            })
        }
        fn change(&mut self, _: &str, action: &Action, _: &Flags) -> Result<Option<String>> {
            let Action::Star(value) = action else {
                panic!("unexpected action")
            };
            self.calls += 1;
            self.starred = *value;
            if self.lose {
                Err(Error::Offline)
            } else {
                Ok(None)
            }
        }
    }

    #[test]
    fn only_confirmed_changes_are_reversible_across_accounts() {
        let p = profile();
        let mut a = StarMailbox::default();
        let mut b = StarMailbox {
            lose: true,
            ..Default::default()
        };
        for name in ["a", "b"] {
            p.pull(name, &mut complete("fixture")).unwrap();
            p.access(name, true).unwrap();
        }
        let request = |name: &str| json!({"action":"star","batch":"selection","generation":p.generation(name).unwrap()});
        p.apply_edit("a", &mut a, "same", &Action::Star(true), &request("a"))
            .unwrap();
        assert_eq!(
            p.apply_edit("b", &mut b, "same", &Action::Star(true), &request("b")),
            Err(Error::Offline)
        );
        assert_eq!(
            p.undo_targets("a").unwrap().unwrap(),
            json!({"batch":"selection","action":"unstar","ids":["same"]})
        );
        assert!(p.undo_targets("b").unwrap().is_none());
        let undo = json!({"action":"unstar","undoBatch":"selection","generation":p.generation("a").unwrap()});
        p.apply_edit("a", &mut a, "same", &Action::Star(false), &undo)
            .unwrap();
        assert_eq!(
            p.apply_edit("a", &mut a, "same", &Action::Star(false), &undo),
            Err(Error::Stale)
        );
        assert!(!a.starred && b.starred);
        assert_eq!((a.calls, b.calls), (2, 1));
        let history = p
            .activity("*", json!({"batch":"selection","source":"user"}))
            .unwrap();
        let rows = history["entries"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["action"], "unstar");
        assert_eq!(rows[0]["reversal"], true);
        assert_eq!(rows[0]["outcome"], "confirmed");
        assert_eq!(rows[1]["account"], "b");
        assert_eq!(rows[1]["outcome"], "uncertain");
        assert_eq!(rows[2]["reversal"], false);
        assert_eq!(rows[2]["outcome"], "confirmed");
        assert!(!history.to_string().contains("same"));
        for (reversal, expected) in [(true, &rows[..1]), (false, &rows[1..])] {
            let filtered = p
                .activity("*", json!({"batch":"selection","reversal":reversal}))
                .unwrap();
            assert_eq!(filtered["entries"], json!(expected));
        }
        assert!(
            p.activity("a", json!({"outcome":"uncertain"})).unwrap()["entries"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            p.activity("a", json!({"query":"UNDO"})).unwrap()["entries"],
            json!([rows[0]])
        );
        assert!(p.undo_targets("a").unwrap().is_none());
    }

    #[test]
    fn lost_undo_is_reconciled_without_replaying_the_change() {
        let p = profile();
        p.pull("a", &mut complete("fixture")).unwrap();
        p.access("a", true).unwrap();
        let mut s = StarMailbox::default();
        let edit =
            json!({"action":"star","batch":"selection","generation":p.generation("a").unwrap()});
        p.apply_edit("a", &mut s, "same", &Action::Star(true), &edit)
            .unwrap();
        s.lose = true;
        let undo =
            json!({"action":"unstar","undoBatch":"selection","generation":edit["generation"]});
        assert_eq!(
            p.apply_edit("a", &mut s, "same", &Action::Star(false), &undo),
            Err(Error::Offline)
        );
        assert!(p.undo_targets("a").unwrap().is_none());
        p.reconcile_edits("a", &mut s).unwrap();
        assert_eq!(
            p.apply_edit("a", &mut s, "same", &Action::Star(false), &undo),
            Err(Error::Stale)
        );
        assert_eq!(s.calls, 2);
    }

    #[test]
    fn archive_requires_a_unique_reversible_move() {
        let flags = Flags {
            labels: vec!["archive".into()],
            ..Default::default()
        };
        let archive = Action::Move {
            gmail_labels: false,
            from: "inbox".into(),
            to: "archive".into(),
        };
        let undo = Action::Move {
            gmail_labels: false,
            from: "archive".into(),
            to: "inbox".into(),
        };
        let changed = Action::Move {
            gmail_labels: false,
            from: "archive".into(),
            to: "new".into(),
        };
        assert!(archive.inverse(&flags).is_none());
        assert_eq!(flags.snapshot(&archive, false), flags.snapshot(&undo, true));
        assert_ne!(
            flags.snapshot(&archive, false),
            flags.snapshot(&changed, true)
        );
    }

    #[test]
    fn undo_skips_noops_moved_mail_and_revoked_accounts() {
        let p = profile();
        p.pull("a", &mut complete("fixture")).unwrap();
        p.access("a", true).unwrap();
        let mut a = StarMailbox {
            starred: true,
            ..Default::default()
        };
        let edit =
            json!({"action":"star","batch":"selection","generation":p.generation("a").unwrap()});
        let undo =
            json!({"action":"unstar","undoBatch":"selection","generation":edit["generation"]});
        p.apply_edit("a", &mut a, "same", &Action::Star(true), &edit)
            .unwrap();
        assert!(p.undo_targets("a").unwrap().is_none());
        a.starred = false;
        p.apply_edit("a", &mut a, "same", &Action::Star(true), &edit)
            .unwrap();
        a.moved = true;
        assert_eq!(
            p.apply_edit("a", &mut a, "same", &Action::Star(false), &undo),
            Err(Error::Stale)
        );
        assert_eq!(a.calls, 1);
        assert!(p.undo_targets("a").unwrap().is_none());
        a.starred = false;
        p.apply_edit("a", &mut a, "same", &Action::Star(true), &edit)
            .unwrap();
        a.starred = false;
        assert_eq!(
            p.apply_edit("a", &mut a, "same", &Action::Star(false), &undo),
            Err(Error::Stale)
        );
        assert_eq!(a.calls, 2);
        assert!(p.undo_targets("a").unwrap().is_none());
        assert_eq!(p.headers("a", 0).unwrap()["headers"][0]["starred"], false);
        p.apply_edit("a", &mut a, "same", &Action::Star(true), &edit)
            .unwrap();
        p.access("a", false).unwrap();
        assert!(p.undo_targets("a").unwrap().is_none());
        assert_eq!(
            p.apply_edit("a", &mut a, "same", &Action::Star(false), &undo),
            Err(Error::Stale)
        );
        assert_eq!(a.calls, 3);
    }

    #[test]
    fn mixed_edits_validate_each_provider_before_login() {
        for config in [
            Config::Gmail,
            Config::Jmap {
                host: "mail.invalid".into(),
                basic_user: None,
            },
            Config::Imap {
                host: "mail.invalid".into(),
                port: 993,
                user: "lab".into(),
            },
        ] {
            let p = Profile::init(Connection::open_in_memory().unwrap(), String::new()).unwrap();
            p.db.execute(
                "INSERT INTO accounts VALUES('a',?,'a','connected')",
                [serde_json::to_string(&config).unwrap()],
            )
            .unwrap();
            p.db.execute_batch(
                r#"INSERT INTO headers VALUES('a','42-7',10,'','First',1,'["INBOX"]');
                INSERT INTO headers VALUES('a','42-8',11,'','Second',1,'["INBOX"]');"#,
            )
            .unwrap();
            p.access("a", true).unwrap();
            let mut v = json!({"generation":p.generation("a").unwrap(),"ids":["42-7","42-8"],"action":"mixed","actions":["star","read"]});
            let jobs = p.jobs("a", &v).unwrap();
            assert_eq!(jobs[0].1, Action::Star(true));
            assert_eq!(jobs[1].1, Action::Unread(false));
            assert_eq!(jobs[1].2["action"], "read");
            for bad in [json!(["star"]), json!(["star", "unknown"])] {
                v["actions"] = bad;
                assert!(p.jobs("a", &v).is_err());
            }
            v["actions"] = json!(["star", "read"]);
            v["ids"][1] = json!("42-7");
            assert!(p.jobs("a", &v).is_err());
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
    fn imap_fixture<'a>(
        script: &str,
        commands: &'a mut Vec<u8>,
    ) -> Session<impl io::Read + io::Write + 'a> {
        use std::io::Write;
        struct Wire<'a> {
            input: io::Cursor<Vec<u8>>,
            commands: &'a mut Vec<u8>,
        }
        impl io::Read for Wire<'_> {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                self.input.read(b)
            }
        }
        impl Write for Wire<'_> {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.commands.write(b)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let script = format!(
            "* OK ready\r\na1 OK login\r\n\
             * OK [UIDVALIDITY 42] valid\r\na2 OK [READ-ONLY] examine\r\n\
             * OK [UIDVALIDITY 42] valid\r\na3 OK [READ-WRITE] select\r\n{script}"
        );
        let mut client = imap::Client::new(Wire {
            input: io::Cursor::new(script.into_bytes()),
            commands,
        });
        client.read_greeting().unwrap();
        let mut inbox = client.login("fixture", "test").map_err(|_| ()).unwrap();
        let epoch = inbox.examine("INBOX").unwrap().uid_validity.unwrap();
        let mut session = Session::Imap(Box::new(inbox), epoch, "INBOX".into(), Default::default());
        session.check_access().unwrap();
        session
    }

    #[test]
    fn imap_bulk_stars_use_three_uid_set_commands_and_preserve_undo() {
        let p = profile();
        p.access("a", true).unwrap();
        let generation = p.generation("a").unwrap();
        let mut jobs = vec![];
        let mut script = String::new();
        for uid in 1..=40 {
            let id = format!("42-{uid}");
            p.db.execute("INSERT INTO headers VALUES('a',?,12,'','',1,'[]')", [&id])
                .unwrap();
            jobs.push((
                id,
                Action::Star(true),
                json!({"action":"star","batch":"one","generation":generation}),
            ));
            script.push_str(&format!("* {uid} FETCH (UID {uid} FLAGS ())\r\n"));
        }
        script.push_str("a4 OK flags\r\na5 OK store\r\n");
        for uid in 1..=40 {
            script.push_str(&format!("* {uid} FETCH (UID {uid} FLAGS (\\Flagged))\r\n"));
        }
        script.push_str("a6 OK flags\r\n");
        let mut wire = vec![];
        let mut session = imap_fixture(&script, &mut wire);
        assert!(session.grouped(&p, "a", &jobs, Source::User).unwrap());
        drop(session);
        let wire = String::from_utf8(wire).unwrap();
        assert_eq!(wire.matches("UID FETCH").count(), 2);
        assert_eq!(wire.matches("UID STORE").count(), 1);
        assert!(wire.contains("39,40 +FLAGS.SILENT (\\Flagged)"));
        assert_eq!(
            p.undo_targets("a").unwrap().unwrap()["ids"]
                .as_array()
                .unwrap()
                .len(),
            40
        );
    }

    #[test]
    fn gmail_imap_bulk_archive_reselects_inbox_and_commits_each_confirmed_uid() {
        let p = profile();
        let config = Config::Imap {
            host: "imap.gmail.com".into(),
            port: 993,
            user: "fixture@example.invalid".into(),
        };
        p.db.execute(
            "UPDATE accounts SET config=? WHERE alias='a'",
            [json!(config).to_string()],
        )
        .unwrap();
        p.access("a", true).unwrap();
        let roles = json!({"inbox":"INBOX","archive":"All","gmail_labels":true});
        p.db.execute(
            "INSERT INTO destinations VALUES('a',?)",
            [roles.to_string()],
        )
        .unwrap();
        p.db.execute_batch(
            r#"INSERT INTO headers VALUES ('a','42-7',10,'Lab','One',1,'["INBOX"]'),
                ('a','42-8',11,'Lab','Two',1,'["INBOX"]');"#,
        )
        .unwrap();
        let headers = p.browse("*", 0, "inbox", "", false).unwrap();
        assert_eq!(headers["total"], 2);
        assert!(
            headers["headers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["canArchive"] == true && row["writable"] == true)
        );
        let request = json!({"generation":p.generation("a").unwrap(),"action":"archive","batch":"pair","ids":["42-7","42-8"]});
        let plan = p.plan("a", &request).unwrap();
        let mut script = String::new();
        let mut tag = 3;
        let mut reply = |data: &str| {
            tag += 1;
            script.push_str(&format!("{data}a{tag} OK done\r\n"));
        };
        for uid in [7, 8] {
            if uid == 8 {
                reply("* OK [UIDVALIDITY 42] inbox\r\n");
            }
            reply(&format!("* 1 FETCH (UID {uid} FLAGS ())\r\n"));
            reply(&format!("* 1 FETCH (UID {uid} X-GM-MSGID 100{uid})\r\n"));
            reply("* OK [UIDVALIDITY 51] all\r\n");
            reply(&format!("* SEARCH 3{uid}\r\n"));
            reply(&format!("* 3 FETCH (UID 3{uid} X-GM-LABELS (\\Inbox))\r\n"));
            reply("");
            reply(&format!("* 3 FETCH (UID 3{uid} X-GM-LABELS ())\r\n"));
        }
        let mut commands = vec![];
        let mut session = imap_fixture(&script, &mut commands);
        for (id, action) in plan {
            p.apply_edit("a", &mut session, &id, &action, &request)
                .unwrap();
        }
        drop(session);
        let wire = String::from_utf8(commands).unwrap();
        assert_eq!(wire.matches("-X-GM-LABELS").count(), 2);
        assert!(!wire.contains(" MOVE "));
        assert_eq!(p.browse("*", 0, "inbox", "", false).unwrap()["total"], 0);
        assert_eq!(p.browse("*", 0, "archive", "", false).unwrap()["total"], 2);
        assert_eq!(
            p.db.query_row("SELECT count(*) FROM pending_edits WHERE a='a'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
    }

    #[test]
    fn gmail_imap_round_trip_uses_one_label_and_preserves_message_identity() {
        let mut commands = vec![];
        let mut s = imap_fixture(
            "* 1 FETCH (UID 7 X-GM-MSGID 1234567890123456789)\r\na4 OK fetch\r\n\
             * OK [UIDVALIDITY 51] valid\r\na5 OK [READ-WRITE] select\r\n\
             * SEARCH 30\r\na6 OK search\r\n\
             * 3 FETCH (UID 30 X-GM-LABELS (\\Inbox Studio))\r\na7 OK fetch\r\n\
             a8 OK store\r\n* 3 FETCH (UID 30 X-GM-LABELS (Studio))\r\na9 OK fetch\r\n\
             * 3 FETCH (UID 30 X-GM-MSGID 1234567890123456789)\r\na10 OK fetch\r\n\
             * 3 FETCH (UID 30 X-GM-LABELS (Studio))\r\na11 OK fetch\r\n\
             a12 OK store\r\n* 3 FETCH (UID 30 X-GM-LABELS (\\Inbox Studio))\r\na13 OK fetch\r\n\
             * OK [UIDVALIDITY 42] valid\r\na14 OK [READ-WRITE] select\r\n\
             * SEARCH 88\r\na15 OK search\r\n",
            &mut commands,
        );
        let all = "[Gmail]/All Mail";
        let change = |from: &str, to: &str| Action::Move {
            from: from.into(),
            to: to.into(),
            gmail_labels: true,
        };
        let archived = s
            .change("42-7", &change("INBOX", all), &Flags::default())
            .unwrap()
            .unwrap();
        assert_eq!(archived, format!("{}-30", pages::imap_prefix(all, 51)));
        assert_eq!(
            s.change(&archived, &change(all, "INBOX"), &Flags::default())
                .unwrap()
                .as_deref(),
            Some("42-88")
        );
        drop(s);
        let wire = String::from_utf8(commands).unwrap();
        assert_eq!(
            wire.matches("UID SEARCH X-GM-MSGID 1234567890123456789")
                .count(),
            2
        );
        assert!(wire.contains(r"UID STORE 30 -X-GM-LABELS (\Inbox)"));
        assert!(wire.contains(r"UID STORE 30 +X-GM-LABELS (\Inbox)"));
        assert!(!wire.contains(" MOVE ") && !wire.contains("EXPUNGE"));
    }

    #[test]
    fn gmail_imap_uses_the_all_role_in_any_language() {
        let mut commands = vec![];
        let mut session = imap_fixture(
            "* CAPABILITY IMAP4rev1 MOVE X-GM-EXT-1\r\na4 OK capabilities\r\n\
             * LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
             * LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Alle Nachrichten\"\r\na5 OK list\r\n",
            &mut commands,
        );
        let p = profile();
        let config = Config::Imap {
            host: "imap.gmail.com".into(),
            port: 993,
            user: "fixture@example.invalid".into(),
        };
        p.db.execute(
            "UPDATE accounts SET config=? WHERE alias='a'",
            [json!(config).to_string()],
        )
        .unwrap();
        p.access("a", true).unwrap();
        p.db.execute_batch(
            r#"INSERT INTO destinations VALUES('a','{"inbox":"INBOX","archive":null,"trash":null}');
            INSERT INTO headers VALUES ('a','42-7',10,'Lab','One',1,'["INBOX"]');"#,
        )
        .unwrap();
        assert_eq!(p.archive_help("a").unwrap(), Some("show-all-mail"));
        let can_archive =
            || p.browse("*", 0, "inbox", "", false).unwrap()["headers"][0]["canArchive"].clone();
        assert_eq!(can_archive(), false);
        assert!(matches!(p.discover_archive("a", "old"), Err(Error::Stale)));
        let roles = p.refresh_imap_roles("a", &mut session).unwrap();
        assert_eq!(p.archive_help("a").unwrap(), None);
        assert_eq!(can_archive(), true);
        // A second window sees the resolved destination without another login.
        p.discover_archive("a", &p.generation("a").unwrap())
            .unwrap();
        drop(session);
        let wire = String::from_utf8(commands).unwrap();
        assert!(!wire.contains("FETCH") && !wire.contains("STORE") && !wire.contains("CREATE"));
        assert!(roles.gmail_labels);
        assert_eq!(roles.archive.as_deref(), Some("[Gmail]/Alle Nachrichten"));
        assert!(!roles.create_archive);
    }

    #[test]
    fn gmail_imap_never_infers_archive_from_an_ordinary_all_folder() {
        for (caps, role) in [
            ("MOVE", r"\All"),
            ("X-GM-EXT-1 CREATE-SPECIAL-USE", r"\Noselect \All"),
        ] {
            let mut commands = vec![];
            let mut session = imap_fixture(
                &format!(
                    "* CAPABILITY IMAP4rev1 {caps}\r\na4 OK caps\r\n* LIST ({role}) \"/\" \"All Mail\"\r\na5 OK list\r\n"
                ),
                &mut commands,
            );
            let roles = session.destinations().unwrap();
            assert!(roles.archive.is_none() && !roles.create_archive);
        }
    }

    #[test]
    fn imap_unidentified_flags_require_exact_uid_confirmation() {
        let mut commands = Vec::new();
        let mut session = imap_fixture(
            "* 7 FETCH (FLAGS (\\Seen))\r\n* 2 FETCH (UID 6 FLAGS (\\Seen))\r\na4 OK fetch\r\n\
             * SEARCH 7\r\na5 OK unseen\r\n* SEARCH 7\r\na6 OK flagged\r\n\
             a7 OK store\r\na8 OK fetch\r\n\
             * SEARCH\r\na9 OK unseen\r\n* SEARCH 7\r\na10 OK seen\r\n\
             * SEARCH 7\r\na11 OK flagged\r\n\
             * 7 FETCH (FLAGS (\\Seen))\r\na12 OK fetch\r\n\
             * SEARCH\r\na13 OK unseen\r\n* SEARCH\r\na14 OK seen\r\n",
            &mut commands,
        );
        let before = session.flags("42-7").unwrap();
        assert!(before.unread && before.starred);
        session
            .change("42-7", &Action::Unread(false), &before)
            .unwrap();
        let after = session.flags("42-7").unwrap();
        assert!(!after.unread && after.starred);
        assert_eq!(session.flags("42-7"), Err(Error::Missing));
        assert_eq!(session.flags("43-7"), Err(Error::Stale));
        drop(session);
        let text = String::from_utf8(commands).unwrap();
        assert_eq!(text.matches("UID STORE ").count(), 1);
        assert!(text.contains("UID STORE 7 +FLAGS.SILENT (\\Seen)\r\n"));
        assert!(text.contains("UID SEARCH UID 7 UNSEEN\r\n"));
        assert!(text.contains("UID SEARCH UID 7 SEEN\r\n"));
        assert!(text.contains("UID SEARCH UID 7 FLAGGED\r\n"));
    }

    #[test]
    fn approved_macro_checks_access_before_local_changes_and_confirms_imap_read() {
        let p = profile();
        p.db.execute_batch(r#"
            UPDATE accounts SET config='{"Imap":{"host":"mail.invalid","port":993,"user":"lab"}}' WHERE alias='a';
            INSERT INTO headers VALUES('a','42-7',11,'','First',1,'["INBOX"]');"#).unwrap();
        let mut request = json!({"action":"macro-save","generation":p.generation("a").unwrap(),"id":"42-7",
            "macro":{"source":"user","name":"Sort","steps":["studio","read"]},"previousLabel":"","approved":true});
        p.manage_macros("a", &request).unwrap();
        request["action"] = json!("macro");
        request["approvedProvider"] = json!(true);
        assert_eq!(p.edit("a", &request), Err(Error::Authorization));
        p.access("a", true).unwrap();
        request["generation"] = json!(p.generation("a").unwrap());
        request["approvedProvider"] = json!(false);
        assert_eq!(p.edit("a", &request), Err(Error::Authorization));
        assert_eq!(p.headers("a", 0).unwrap()["headers"][0]["label"], "");
        request["approvedProvider"] = json!(true);
        let mut commands = Vec::new();
        let mut session = imap_fixture(
            "* 2 FETCH (UID 7 FLAGS ())\r\na4 OK fetch\r\na5 OK store\r\n* 2 FETCH (UID 7 FLAGS (\\Seen))\r\na6 OK fetch\r\n",
            &mut commands,
        );
        p.replay("a", &request, |change, last| {
            assert!(last);
            let plan = p.plan("a", change)?;
            p.apply_edit("a", &mut session, &plan[0].0, &plan[0].1, change)
        })
        .unwrap();
        drop(session);
        assert!(
            String::from_utf8(commands)
                .unwrap()
                .contains("UID STORE 7 +FLAGS.SILENT (\\Seen)")
        );
        let row = &p.headers("a", 0).unwrap()["headers"][0];
        assert_eq!(row["label"], "Studio");
        assert_eq!(row["unread"], false);
    }
    #[test]
    fn imap_read_verifies_seen_on_the_requested_uid() {
        for (flags, seen) in [
            (r"\Seen \Flagged", true),
            (r"\SEEN \fLaGgEd", true),
            (r"Seen \Flagged", false),
        ] {
            let p = profile();
            p.db.execute_batch(r#"
                UPDATE accounts SET config='{"Imap":{"host":"mail.invalid","port":993,"user":"lab"}}' WHERE alias='a';
                INSERT INTO headers VALUES('a','42-7',11,'','First',1,'["INBOX"]');
                INSERT INTO parts VALUES('a','42-7',0,x'41');"#).unwrap();
            p.access("a", true).unwrap();
            let request =
                json!({"action":"read","generation":p.generation("a").unwrap(),"ids":["42-7"]});
            let plan = p.plan("a", &request).unwrap();
            let script = format!(
                "* 2 FETCH (UID 7 FLAGS (\\Flagged))\r\na4 OK fetch\r\n\
                a5 OK store\r\n\
                * 2 FETCH (UID 7 FLAGS ())\r\n* 2 FETCH (FLAGS ({flags}) UID 7)\r\n* 1 FETCH (UID 6 FLAGS (\\Seen))\r\na6 OK fetch\r\n"
            );
            let mut commands = Vec::new();
            let mut session = imap_fixture(&script, &mut commands);
            let (id, action) = &plan[0];
            let result = p.apply_edit("a", &mut session, id, action, &request);
            drop(session);
            let text = String::from_utf8(commands).unwrap();
            assert!(text.contains("UID STORE 7 +FLAGS.SILENT (\\Seen)\r\n"));
            assert_eq!(
                result,
                if seen { Ok(()) } else { Err(Error::Stale) },
                "{flags}"
            );
            let page = p.headers("a", 0).unwrap();
            assert_eq!(page["unread"], i32::from(!seen));
            assert_eq!(page["headers"][0]["starred"], true);
            assert_eq!(page["headers"][0]["pending"], false);
        }
    }

    #[test]
    fn cached_views_during_backoff_stay_read() {
        let p = profile();
        p.pull("a", &mut complete("fixture")).unwrap();
        p.access("a", true).unwrap();
        p.db.execute("INSERT INTO parts VALUES('a','same',0,x'41')", [])
            .unwrap();
        p.record::<()>("a", &Err(Error::Throttled(600))).unwrap();
        let v = json!({"generation":p.generation("a").unwrap(),"id":"same"});
        assert_eq!(p.viewed("a", &v).unwrap()["unread"], 0);
        assert_eq!(p.viewed("a", &v).unwrap()["unread"], 0);
        assert_eq!(p.headers("a", 0).unwrap()["headers"][0]["unread"], false);
        assert!(matches!(p.ticket("a"), Err(Error::Throttled(_))));
        p.db.execute("UPDATE progress SET retry=0", []).unwrap();
        let mut s = FakeMail {
            changes: 0,
            lose: false,
        };
        p.pull("a", &mut complete("fixture")).unwrap();
        p.flush_views("a", &mut s).unwrap();
        p.flush_views("a", &mut s).unwrap();
        assert_eq!(s.changes, 1);
        let history = p
            .activity("a", json!({"source":"core","action":"read"}))
            .unwrap();
        assert_eq!(history["entries"].as_array().unwrap().len(), 1);
        assert_eq!(history["entries"][0]["outcome"], "confirmed");
        assert_eq!(p.headers("a", 0).unwrap()["headers"][0]["unread"], false);
    }

    #[test]
    fn deferred_views_require_the_original_grant_and_never_repeat_uncertain_writes() {
        let p = profile();
        for a in ["a", "b"] {
            p.pull(a, &mut complete("fixture")).unwrap();
            p.access(a, true).unwrap();
            p.db.execute("INSERT INTO parts VALUES(?,'same',0,x'41')", [a])
                .unwrap();
            p.record::<()>(a, &Err(Error::Offline)).unwrap();
            let input = json!({"generation":p.generation(a).unwrap(),"id":"same"});
            p.viewed(a, &input).unwrap();
            p.db.execute("UPDATE progress SET retry=0 WHERE a=?", [a])
                .unwrap();
        }
        let mut mail = FakeMail {
            changes: 0,
            lose: true,
        };
        p.access("b", false).unwrap();
        p.flush_views("b", &mut mail).unwrap();
        p.access("b", true).unwrap();
        p.flush_views("b", &mut mail).unwrap();
        assert_eq!(mail.changes, 0);
        assert_eq!(p.flush_views("a", &mut mail), Err(Error::Offline));
        p.flush_views("a", &mut mail).unwrap();
        p.reconcile_edits("a", &mut mail).unwrap();
        p.flush_views("a", &mut mail).unwrap();
        assert_eq!(mail.changes, 1);
        assert_eq!(p.headers("a", 0).unwrap()["headers"][0]["unread"], false);
        assert_eq!(p.headers("b", 0).unwrap()["headers"][0]["unread"], true);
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
            let result = p.apply_edit(
                "a",
                &mut s,
                "same",
                &Action::Star(true),
                &json!({"generation":p.generation("a").unwrap(),"action":"star"}),
            );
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
            p.apply_edit(
                "a",
                &mut s,
                "same",
                &Action::Star(true),
                &json!({"generation":p.generation("a").unwrap(),"action":"star"}),
            )
            .unwrap();
            assert_eq!(s.changes, 1);
            s.lose = false;
            assert_eq!(
                p.apply_edit(
                    "a",
                    &mut s,
                    "same",
                    &Action::Unread(true),
                    &json!({"generation":p.generation("a").unwrap(),"action":"unread"})
                ),
                Err(Error::Stale)
            );
            assert_eq!(row("a")["unread"], false);
            let history = p.activity("a", json!({})).unwrap();
            assert_eq!(history["entries"].as_array().unwrap().len(), 2);
            assert_eq!(history["entries"][0]["outcome"], "conflict");
            assert_eq!(
                history["entries"][1]["outcome"],
                if lose { "uncertain" } else { "confirmed" }
            );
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
        assert_eq!(pages::imap_uid("3-1", "INBOX", 3), Ok(1));
        for id in ["2-1", "3-0", "3-1:2", "3-*", "3-1,2"] {
            assert!(pages::imap_uid(id, "INBOX", 3).is_err())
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
            basic_user: None,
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

#[test]
fn imap_move_receipt_requires_exact_source_and_one_destination() {
    let receipt = b"* OK [COPYUID 53 8 12] Moved\r\n* 2 EXPUNGE\r\n";
    assert_eq!(moved_key(receipt, 8, "INBOX").as_deref(), Some("53-12"));
    assert_eq!(moved_key(receipt, 7, "INBOX"), None);
    assert_eq!(moved_key(b"* 2 EXPUNGE\r\n", 8, "Archive"), None);
    assert_eq!(
        moved_key(b"* OK [COPYUID 53 8 12:13] Moved\r\n", 8, "Archive"),
        None
    );
}
