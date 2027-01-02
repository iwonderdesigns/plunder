use super::*;
use chrono::Utc;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct State {
    // Only for the current All Mail scan. Never persist it in Inbox progress.
    #[serde(skip)]
    pub gmail_archive: bool,
    // Search the selected IMAP folder once per pass, never once per page.
    #[serde(skip)]
    pub imap_pending: Option<Vec<u32>>,
    #[serde(skip)]
    pub updates: Vec<FlagUpdate>,
    #[serde(skip)]
    pub skipped: std::collections::HashSet<String>,
    #[serde(skip)]
    pub older_offset: [usize; 2],
    #[serde(skip)]
    pub mark: Option<(String, u64)>,
    #[serde(skip)]
    pub delta: Option<imap_delta::Changes>,
    // Gmail's estimate belongs to the original query, even after a restart.
    pub gmail_estimate: Option<u64>,
    pub gmail_checked: u64,
    pub since: i64,
    pub cursor: String,
    pub page: String,
    pub incremental: bool,
    pub ready: bool,
    pub started: i64,
}
#[derive(Clone, Debug)]
pub struct FlagUpdate {
    pub id: String,
    pub unread: bool,
    pub starred: bool,
    pub labels: Option<Vec<String>>,
}

#[derive(Default, Debug)]
pub struct Header {
    pub id: String,
    pub received: i64,
    pub thread_id: String,
    pub message_id: String,
    pub references: String,
    pub sender: String,
    pub subject: String,
    pub unread: bool,
    pub starred: bool,
    pub reply_to: String,
    pub recipients: String,
    pub labels: Vec<String>,
}
impl Header {
    fn conversation_key(&self) -> Option<String> {
        if !self.thread_id.is_empty() && self.thread_id.len() <= 512 {
            return Some(format!("provider:{}", self.thread_id));
        }
        // References lists the root first. Never group by a common subject.
        self.references
            .split_ascii_whitespace()
            .chain(std::iter::once(self.message_id.trim()))
            .find(|v| v.starts_with('<') && v.ends_with('>') && v.contains('@') && v.len() <= 512)
            .map(|id| format!("mid:{id}"))
    }
}
// Only private desktop pipes carry the preview. Normal CLI diagnostics
// retain the counts-only format even when the same sync code is used.
pub(super) fn target(account: &str, generation: &str, id: &str) -> Value {
    json!({"account":account,"generation":generation,"id":id})
}

pub(super) fn report(
    mut progress: Value,
    preview: Option<&Header>,
    targets: Vec<Value>,
    forward: Option<fn(Notification)>,
) {
    if std::env::var_os("PLUNDER_DESKTOP_PROGRESS").is_some() {
        if let Some(h) = preview {
            let notification = json!({
                "targets": targets,
                "sender": notification_text(&h.sender, 96),
                "subject": notification_text(&h.subject, 180),
            });
            if let Some(send) = forward {
                send(Notification::Mail(notification));
            } else {
                progress["notification"] = notification;
            }
        }
        println!("{progress}");
    } else {
        eprintln!("{progress}");
    }
}

fn notification_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .take(limit)
        .map(|c| {
            if c.is_control() || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Default)]
struct Alerts<'a> {
    ids: Vec<&'a str>,
    latest: Option<&'a Header>,
}
impl<'a> Alerts<'a> {
    // Only previously unseen unread messages reach this filter. A folder whose
    // only condition is unread therefore matches every eligible arrival.
    fn record_arrival(
        &mut self,
        mode: &str,
        folders: &[String],
        focus: Option<&(String, String)>,
        muted: Option<&str>,
        h: &'a Header,
    ) {
        // New arrivals have no local label. The caller records the arrival
        // before filtering so ending Focus cannot replay alerts.
        if focus.is_some_and(|(address, label)| {
            !label.is_empty() || !mailbox::sender_matches(&h.sender, address)
        }) {
            return;
        }
        if mode != "smart" {
            self.record(mode, muted, h);
            return;
        }
        let sender = h.sender.to_ascii_lowercase();
        let subject = h.subject.to_ascii_lowercase();
        if folders
            .iter()
            .any(|q| query::matches_header(q, &sender, &subject, h))
        {
            self.record("all", muted, h)
        }
    }

    fn record(&mut self, mode: &str, muted: Option<&str>, h: &'a Header) {
        if let Some(address) = muted
            && mailbox::sender_matches(&h.sender, address)
        {
            return;
        }
        if mode == "all"
            || (mode == "starred" && (h.starred || h.labels.iter().any(|l| l == "STARRED")))
        {
            self.ids.push(&h.id);
            if self
                .latest
                .is_none_or(|previous| previous.received < h.received)
            {
                self.latest = Some(h);
            }
        }
    }
}

#[derive(Default)]
pub struct Page {
    pub rows: Vec<Header>,
    pub deleted: Vec<String>,
    pub done: bool,
}
pub trait Source {
    fn archive_scan(&self) -> bool {
        false
    }
    fn needs_known_flags(&self) -> bool;
    fn missing(&mut self, ids: &[String]) -> Result<Vec<String>>;
    fn cached_page(
        &mut self,
        _p: &Profile,
        _a: &str,
        state: &mut State,
        known: &mut std::collections::HashMap<String, (bool, bool)>,
    ) -> Result<Page> {
        self.page(state, known)
    }
    fn page(
        &mut self,
        state: &mut State,
        known: &mut std::collections::HashMap<String, (bool, bool)>,
    ) -> Result<Page>;
}
// Only desktop sync requests a page of cached headers. The query arrives
// over stdin and message data never goes to the progress/diagnostic channel.
#[derive(Clone, Deserialize)]
pub(super) struct View {
    pub account: String,
    offset: i64,
    folder: String,
    query: String,
    unread: bool,
}

impl View {
    pub fn input() -> Result<Self> {
        serde_json::from_value(Profile::input()?).map_err(invalid)
    }

    fn snapshot(&self, profile: &Profile, changed: &str) -> Option<Value> {
        if self.account != "*" && self.account != changed {
            return None;
        }
        profile
            .browse_rows(
                &self.account,
                self.offset,
                &self.folder,
                &self.query,
                self.unread,
                mailbox::BrowsePage::Desktop,
            )
            .ok()
    }
}

pub struct Ticket {
    budget: quota::Budget,
    namespace: String,
    #[cfg(test)]
    test_web: Option<std::net::SocketAddr>,
    config: Config,
    identity: String,
    secret: Zeroizing<String>,
}
impl Ticket {
    pub fn login(self) -> Result<Session> {
        self.login_for(None)
    }
    pub(super) fn login_for(self, operation: Option<connections::Operation>) -> Result<Session> {
        let start = std::time::Instant::now();
        let result = self.authenticate(operation);
        connections::log(&self.namespace, &self.config, "login", start, &result);
        result
    }
    fn authenticate(&self, operation: Option<connections::Operation>) -> Result<Session> {
        #[cfg(test)]
        if let Some(addr) = self.test_web {
            return Ok(auth::loopback_session(addr, self.config == Config::Gmail));
        }
        let (session, who) =
            Session::login_budget(&self.config, &self.secret, self.budget.clone(), operation)?;
        if who != self.identity {
            return Err(Error::Authorization);
        }
        Ok(session)
    }
}
impl Profile {
    pub fn set_star(db: &Connection, a: &str, id: &str, starred: bool) -> Result<()> {
        db.execute(
            if starred {
                "INSERT OR IGNORE INTO stars VALUES(?,?)"
            } else {
                "DELETE FROM stars WHERE a=? AND id=?"
            },
            params![a, id],
        )?;
        Ok(())
    }
    pub(super) fn checked_account(&self, a: &str) -> Result<(Config, String)> {
        let (c, id, status) = self.account(a)?.ok_or(Error::Missing)?;
        if matches!(status.as_str(), "disconnected" | "revoked") {
            return Err(Error::Authorization);
        }
        self.db
            .execute("INSERT OR IGNORE INTO progress(a) VALUES(?)", [a])?;
        let retry: i64 = self
            .db
            .query_row("SELECT retry FROM progress WHERE a=?", [a], |r| r.get(0))?;
        if retry > Utc::now().timestamp() {
            return Err(Error::Throttled(
                (retry - Utc::now().timestamp()).max(1) as u64
            ));
        }
        Ok((c, id))
    }
    pub fn ticket(&self, a: &str) -> Result<Ticket> {
        let (config, identity) = self.checked_account(a)?;
        self.issue_ticket(a, config, identity)
    }
    pub(super) fn issue_ticket(&self, a: &str, c: Config, id: String) -> Result<Ticket> {
        let password = || self.account_secret(a);
        #[cfg(test)]
        let password = || {
            if let Some(secret) = &self.test_password {
                Ok(secret.to_string())
            } else if self.test_web.is_some() {
                Ok(String::new())
            } else {
                password()
            }
        };
        let secret = Zeroizing::new(password()?);
        let budget = if c == Config::Gmail && !secret.is_empty() {
            quota::Budget::for_account(self, &id, &secret)?
        } else {
            quota::Budget::default()
        };
        Ok(Ticket {
            budget,
            namespace: self.namespace.clone(),
            #[cfg(test)]
            test_web: self.test_web,
            config: c,
            identity: id,
            secret,
        })
    }
    pub fn record<T>(&self, a: &str, result: &Result<T>) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.stage_status(&tx, a, result)?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn stage_status<T>(
        &self,
        tx: &rusqlite::Transaction<'_>,
        a: &str,
        result: &Result<T>,
    ) -> Result<()> {
        let (status, wait) = match &result {
            Err(Error::Authorization) => ("revoked", 0),
            Err(Error::Offline) => ("offline", 30),
            Err(Error::Throttled(s)) => ("throttled", *s as i64),
            Err(Error::Missing) | Ok(_) => ("connected", 0),
            _ => ("failed", 0),
        };
        // A read and a sync may finish in either order. A late success
        // must not lift a newer retry deadline or reauthorize an account.
        let until = Utc::now().timestamp() + wait;
        tx.execute(
            "UPDATE accounts SET status=?1 WHERE alias=?2 AND status NOT IN ('revoked','disconnected')
             AND (?1='revoked' OR NOT EXISTS(SELECT 1 FROM progress WHERE a=?2 AND retry>?3))",
            params![status, a, until],
        )?;
        tx.execute(
            "UPDATE progress SET retry=max(retry,?) WHERE a=?",
            params![until, a],
        )?;
        Ok(())
    }
    pub fn sync(&self, a: &str, view: Option<&View>) -> Result<()> {
        self.sync_account(a, view, false)
    }
    pub(super) fn sync_account(&self, a: &str, view: Option<&View>, scheduled: bool) -> Result<()> {
        // A previous account can take minutes. Recheck the schedule after
        // acquiring this connection, including removal or a switch to manual.
        let _work = match self.account_work(a) {
            Ok(Some(work)) => work,
            Ok(None) => return Ok(()),
            Err(Error::Missing) if scheduled => return Ok(()),
            Err(error) => return Err(error),
        };
        if scheduled
            && self
                .schedule_state(a)?
                .1
                .is_none_or(|deadline| deadline > Utc::now().timestamp())
        {
            return Ok(());
        }
        self.defer_poll(a, Utc::now().timestamp())?;
        if std::env::var_os("PLUNDER_DESKTOP_PROGRESS").is_some() {
            report(
                json!({"started":true,"generation":self.generation(a)?}),
                None,
                vec![],
                None,
            );
        }
        self.online(a, connections::Operation::Sync, |s| {
            let roles = self.sync_roles(a, s)?;
            let archive = if matches!(s, Session::Imap(..)) {
                roles
                    .archive
                    .filter(|_| !roles.create_archive)
                    .map(|name| (name, roles.gmail_labels))
            } else {
                None
            };
            if !self.pull_pages(a, s, false, || {
                if let Some(page) = view.and_then(|v| v.snapshot(self, a)) {
                    println!("{page}");
                }
            })? {
                return Ok(());
            }
            if let Some((name, gmail_labels)) = archive {
                if let Err(e) = s.select_folder(&name, false) {
                    self.db.execute("DELETE FROM role_cache WHERE a=?", [a])?;
                    return Err(e);
                }
                if !self.pull_pages(a, s, gmail_labels, || {})? {
                    return Ok(());
                }
                s.select_folder("INBOX", false)?;
            }
            self.reconcile_edits(a, s)?;
            match self.flush_views(a, s) {
                Err(Error::Stale) => (), // a foreground edit took priority
                result => result?,
            }
            // A queued read or edit may have selected Archive.
            if s.archive_scan() {
                s.select_folder("INBOX", false)?;
            }
            self.prefetch_bodies(a, s)?;
            // Sent discovery changes the selected folder. Do it only after
            // every INBOX operation and never use this session afterwards.
            if let Session::Imap(client, ..) = s {
                self.file_sent(a, client.as_mut())?;
            }
            Ok(())
        })
    }
    pub(super) fn muted_sender(&self, a: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT address FROM sender_mutes JOIN connections USING(a,generation) WHERE a=?",
                [a],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub(super) fn effective_alert_mode(&self, a: &str) -> Result<String> {
        if self.focus()?.is_some_and(|owner| owner != a) {
            Ok("off".to_owned())
        } else {
            self.alert_mode(a)
        }
    }
    pub(super) fn alert_mode(&self, a: &str) -> Result<String> {
        Ok(self
            .db
            .query_row("SELECT mode FROM alert_rules WHERE a=?", [a], |r| r.get(0))
            .optional()?
            .unwrap_or_else(|| "all".into()))
    }
    #[cfg(test)]
    pub fn pull(&self, a: &str, s: &mut impl Source) -> Result<()> {
        self.pull_pages(a, s, false, || {}).map(|_| ())
    }

    fn pull_pages(
        &self,
        a: &str,
        s: &mut impl Source,
        gmail_archive: bool,
        mut committed: impl FnMut(),
    ) -> Result<bool> {
        // The sync slot serializes scans. Writers record individual identities
        // in the same transactions as the journal and the final receipt.
        self.db.execute("DELETE FROM sync_touched WHERE a=?", [a])?;
        let raw: String = self
            .db
            .query_row("SELECT state FROM progress WHERE a=?", [a], |r| r.get(0))?;
        let mut state: State = serde_json::from_str(&raw).map_err(storage)?;
        state.gmail_archive = gmail_archive;
        let rules = self.policy(a)?;
        if state.since == 0 || s.needs_known_flags() {
            state.since = rules.since(Utc::now().timestamp());
        }
        if state.started == 0 {
            state.started = Utc::now().timestamp();
        }
        // IMAP compares UID flags against the local mailbox. Cursor-based
        // providers can start their first request without scanning every row.
        let mut known = if s.needs_known_flags() {
            self.db
                .prepare(
                    "SELECT id,unread,EXISTS(SELECT 1 FROM stars s WHERE s.a=h.a AND s.id=h.id)
                     FROM provider_headers h WHERE a=?",
                )?
                .query_map([a], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<rusqlite::Result<_>>()?
        } else {
            std::collections::HashMap::new()
        };
        let policy = json!(rules).to_string();
        if s.needs_known_flags() {
            self.db.execute(
                "DELETE FROM imap_skipped WHERE a=? AND policy<>?",
                params![a, policy],
            )?;
            state.skipped = self
                .db
                .prepare("SELECT id FROM imap_skipped WHERE a=?")?
                .query_map([a], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        let generation = self.generation(a)?;
        let mut checked = state.gmail_checked;
        let mut timing = None;
        let archive = s.archive_scan();
        let mut reset = false;
        loop {
            if self.change_pending(a)? {
                return Ok(false);
            }
            let was_incremental = state.incremental;
            let result = s.cached_page(self, a, &mut state, &mut known);
            let mut page = match result {
                Err(Error::Stale) if !reset => {
                    reset = true;
                    timing = None;
                    checked = 0;
                    self.db.execute(
                        "INSERT OR IGNORE INTO reconcile SELECT a,id FROM provider_headers WHERE a=?",
                        [a],
                    )?;
                    state = State {
                        since: state.since,
                        started: Utc::now().timestamp(),
                        ..State::default()
                    };
                    continue;
                }
                r => r?,
            };
            // Reserve the writer before reading alert rules, so a concurrent
            // body cache write cannot deadlock a deferred lock upgrade.
            let tx = rusqlite::Transaction::new_unchecked(
                &self.db,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let protected: std::collections::HashSet<String> = tx.prepare(
                "SELECT id FROM sync_touched WHERE a=?1 UNION SELECT id FROM pending_edits WHERE a=?1"
            )?.query_map([a],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?;
            for id in page
                .deleted
                .iter()
                .chain(page.rows.iter().map(|h| &h.id))
                .chain(state.updates.iter().map(|u| &u.id))
            {
                if protected.contains(id) {
                    connections::count("conflicting_rows", 1);
                    tx.execute("INSERT OR IGNORE INTO sync_conflicts SELECT a,id FROM headers WHERE a=? AND id=?",params![a,id])?;
                }
            }
            page.rows.retain(|h| !protected.contains(&h.id));
            for u in state
                .updates
                .drain(..)
                .filter(|u| !protected.contains(&u.id))
            {
                if let Some(labels) = &u.labels
                    && !rules.allows(labels)
                {
                    tx.execute(
                        "DELETE FROM inbox_bodies WHERE a=? AND id=?",
                        params![a, u.id],
                    )?;
                }
                tx.execute(
                    "UPDATE headers SET unread=?,labels=coalesce(?,labels) WHERE a=? AND id=?",
                    params![u.unread, u.labels.map(|l| json!(l).to_string()), a, u.id],
                )?;
                Self::set_star(&tx, a, &u.id, u.starred)?;
                if !u.unread {
                    tx.execute(
                        "DELETE FROM local_seen WHERE a=? AND id=?",
                        params![a, u.id],
                    )?;
                    tx.execute("DELETE FROM arrivals WHERE a=? AND id=?", params![a, u.id])?;
                }
            }
            for id in page
                .deleted
                .into_iter()
                .filter(|id| !protected.contains(id))
            {
                tx.execute("DELETE FROM headers WHERE a=? AND id=?", params![a, id])?;
            }
            let tracking: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM follow_up_contacts WHERE a=?1)
                    OR EXISTS(SELECT 1 FROM reminder_history WHERE a=?1 AND pending_mid IS NOT NULL)",
                [a],
                |r| r.get(0),
            )?;
            let mode = self.effective_alert_mode(a)?;
            let folders = if mode == "smart" {
                let mut q = tx.prepare("SELECT lower(query) FROM smart_folders WHERE a=?")?;
                q.query_map([a], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                Vec::new()
            };
            let muted = self.muted_sender(a)?;
            let focus = self.focus_filter(a)?;
            let now = Utc::now().timestamp();
            let mut arrivals = 0;
            let mut alerts = Alerts::default();
            for h in &page.rows {
                tx.execute("DELETE FROM reconcile WHERE a=? AND id=?", params![a, h.id])?;
                if h.received < state.since || !rules.allows(&h.labels) {
                    if s.needs_known_flags() {
                        tx.execute(
                            "INSERT OR REPLACE INTO imap_skipped VALUES(?,?,?)",
                            params![a, h.id, policy],
                        )?;
                    }
                    // An archive can move a message outside an inbox-only filter.
                    tx.execute(
                        "DELETE FROM inbox_bodies WHERE a=? AND id=?",
                        params![a, h.id],
                    )?;
                    continue;
                }
                let notify = !archive && state.ready && h.unread && h.received >= state.started;
                let recent =
                    !archive && rules.body_days > 0 && h.received > now - rules.body_days * 86400;
                let incoming = tracking
                    && !archive
                    && state.ready
                    && h.received >= state.started
                    && !h.references.is_empty();
                let new = (notify || recent || incoming)
                    && !tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM headers WHERE a=? AND id=?)",
                        params![a, h.id],
                        |r| r.get::<_, bool>(0),
                    )?;
                tx.execute("INSERT INTO headers VALUES(?,?,?,?,?,?,?) ON CONFLICT(a,id) DO UPDATE SET sender=excluded.sender,subject=excluded.subject,unread=excluded.unread,labels=excluded.labels",params![a,h.id,h.received,h.sender,h.subject,h.unread,json!(h.labels).to_string()])?;
                tx.execute(
                    "INSERT OR REPLACE INTO reply_headers VALUES(?,?,?,?)",
                    params![a, h.id, h.reply_to, h.recipients],
                )?;
                if let Some(key) = h.conversation_key() {
                    tx.execute(
                        "INSERT OR REPLACE INTO conversation_keys VALUES(?,?,?)",
                        params![a, h.id, key],
                    )?;
                } else {
                    tx.execute(
                        "DELETE FROM conversation_keys WHERE a=? AND id=?",
                        params![a, h.id],
                    )?;
                }
                Self::set_star(&tx, a, &h.id, h.starred)?;
                if h.message_id.contains("@plunder.invalid") {
                    tx.execute("UPDATE sent_actions SET anchor=? WHERE a=? AND mid=?
                        AND NOT EXISTS(SELECT 1 FROM local_sent WHERE a=sent_actions.a AND id=anchor)
                        AND EXISTS(SELECT 1 FROM mail_view WHERE owner=? AND id=? AND sent)",
                        params![h.id,a,h.message_id.trim(),a,h.id])?;
                }
                if tracking {
                    self.observe_follow_up(a, h, new && incoming)?;
                }
                if new && recent {
                    Self::queue_body(&tx, a, &h.id, h.received.min(now), rules.body_days)?;
                }
                if new && notify {
                    let added = tx.execute(
                        "INSERT OR IGNORE INTO arrivals VALUES(?,?)",
                        params![a, h.id],
                    )?;
                    arrivals += added;
                    if added > 0 {
                        let before = alerts.ids.len();
                        alerts.record_arrival(&mode, &folders, focus.as_ref(), muted.as_deref(), h);
                        if mode == "smart" && !folders.is_empty() && before == alerts.ids.len() {
                            let mut eligible = Alerts::default();
                            eligible.record_arrival(
                                "all",
                                &[],
                                focus.as_ref(),
                                muted.as_deref(),
                                h,
                            );
                            if !eligible.ids.is_empty() {
                                self.defer_matches(a, &h.id, now)?;
                            }
                        }
                    }
                }
                if !h.unread {
                    tx.execute(
                        "DELETE FROM local_seen WHERE a=? AND id=?",
                        params![a, h.id],
                    )?;
                    tx.execute("DELETE FROM arrivals WHERE a=? AND id=?", params![a, h.id])?;
                }
            }
            if page.done {
                if s.needs_known_flags() && state.mark.is_none() {
                    tx.execute(
                        "DELETE FROM imap_marks WHERE a=? AND archive=?",
                        params![a, archive],
                    )?;
                }
                if let Some((prefix, seq)) = &state.mark {
                    tx.execute(
                        "INSERT OR REPLACE INTO imap_marks VALUES(?,?,?,?,?)",
                        params![
                            a,
                            archive,
                            prefix,
                            seq.to_string(),
                            state.older_offset[usize::from(archive)]
                        ],
                    )?;
                }
                if s.needs_known_flags() {
                    tx.execute("DELETE FROM imap_skipped WHERE rowid IN (SELECT rowid FROM imap_skipped WHERE a=? ORDER BY rowid DESC LIMIT -1 OFFSET 5000)",[a])?;
                }
                state.ready = true;
            }
            if !archive {
                tx.execute(
                    "UPDATE progress SET state=? WHERE a=?",
                    params![json!(state).to_string(), a],
                )?;
            }
            // Capture the connection identity under the same transaction as the arrival.
            let targets = if alerts.ids.is_empty() {
                Vec::new()
            } else {
                let connection = self.generation(a)?;
                alerts
                    .ids
                    .iter()
                    .map(|id| target(a, &connection, id))
                    .collect()
            };
            tx.commit()?;
            committed();
            // A vanished row in a bounded scan is not a deletion. Check the
            // provider explicitly and preserve outstanding checks on failure.
            if page.done {
                loop {
                    if self.change_pending(a)? {
                        return Ok(false);
                    }
                    let ids = self
                        .db
                        .prepare("SELECT id FROM reconcile WHERE a=? LIMIT 40")?
                        .query_map([a], |r| r.get(0))?
                        .collect::<rusqlite::Result<Vec<String>>>()?;
                    if ids.is_empty() {
                        break;
                    }
                    let missing = s.missing(&ids)?;
                    let tx = rusqlite::Transaction::new_unchecked(
                        &self.db,
                        rusqlite::TransactionBehavior::Immediate,
                    )?;
                    for id in ids {
                        if missing.contains(&id) {
                            tx.execute("DELETE FROM headers WHERE a=?1 AND id=?2 AND NOT EXISTS(SELECT 1 FROM sync_touched WHERE a=?1 AND id=?2 UNION SELECT 1 FROM pending_edits WHERE a=?1 AND id=?2)", params![a, id])?;
                            tx.execute("INSERT OR IGNORE INTO sync_conflicts SELECT a,id FROM headers WHERE a=? AND id=?",params![a,id])?;
                        }
                        tx.execute("DELETE FROM reconcile WHERE a=? AND id=?", params![a, id])?;
                    }
                    tx.commit()?;
                }
            }
            checked += page.rows.len() as u64;
            let mut progress = json!({"account":a,"headers":page.rows.len(),"arrivals":arrivals,"alerts":alerts.ids.len(),"complete":page.done});
            if std::env::var_os("PLUNDER_DESKTOP_PROGRESS").is_some() {
                progress["generation"] = json!(generation);
                progress["checked"] = json!(checked);
                if !was_incremental && !state.incremental && state.gmail_checked > 0 {
                    let (base, start) =
                        *timing.get_or_insert((state.gmail_checked, std::time::Instant::now()));
                    if let Some(total) = state.gmail_estimate.filter(|n| *n > state.gmail_checked) {
                        progress["estimate"] = json!(total);
                        let measured = state.gmail_checked.saturating_sub(base);
                        if measured > 0 {
                            let seconds = start.elapsed().as_secs_f64()
                                * (total - state.gmail_checked) as f64
                                / measured as f64;
                            progress["minutes"] = json!((seconds / 60.).ceil().max(1.) as u64);
                        }
                    }
                }
            }
            report(
                progress,
                alerts.latest,
                targets,
                alerts.latest.and_then(|_| self.mail_alert.take()),
            );
            if page.done {
                return Ok(!self.change_pending(a)?);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    pub struct Fake(pub VecDeque<Result<Page>>);
    impl Source for Fake {
        fn needs_known_flags(&self) -> bool {
            false
        }
        fn missing(&mut self, ids: &[String]) -> Result<Vec<String>> {
            Ok(ids.iter().filter(|x| *x == "deleted").cloned().collect())
        }
        fn page(&mut self, s: &mut State, _: &mut HashMap<String, (bool, bool)>) -> Result<Page> {
            let p = self.0.pop_front().unwrap()?;
            s.page = if p.done { String::new() } else { "next".into() };
            s.cursor = "cursor".into();
            s.incremental = p.done;
            Ok(p)
        }
    }
    pub fn profile() -> Profile {
        let p = Profile::init(Connection::open_in_memory().unwrap(), String::new()).unwrap();
        for a in ["a", "b"] {
            p.db.execute(
                "INSERT INTO accounts VALUES(?,'\"Gmail\"',?,'connected')",
                [a, a],
            )
            .unwrap();
            p.db.execute(
                "INSERT INTO progress(a,state) VALUES(?,'{\"since\":10}')",
                [a],
            )
            .unwrap();
        }
        p
    }
    pub fn row(subject: &str) -> Header {
        Header {
            id: "same".into(),
            received: 11,
            subject: subject.into(),
            unread: true,
            ..Header::default()
        }
    }
    pub fn complete(subject: &str) -> Fake {
        Fake(
            [Ok(Page {
                rows: vec![row(subject)],
                done: true,
                ..Page::default()
            })]
            .into(),
        )
    }
    #[test]
    fn only_flag_diff_sources_receive_saved_provider_state() {
        struct Probe(bool);
        impl Source for Probe {
            fn needs_known_flags(&self) -> bool {
                self.0
            }
            fn missing(&mut self, _: &[String]) -> Result<Vec<String>> {
                unreachable!()
            }
            fn page(
                &mut self,
                _: &mut State,
                known: &mut HashMap<String, (bool, bool)>,
            ) -> Result<Page> {
                if self.0 {
                    assert_eq!(*known, HashMap::from([("same".into(), (true, true))]));
                } else {
                    assert!(known.is_empty());
                }
                Ok(Page {
                    done: true,
                    ..Default::default()
                })
            }
        }
        let p = profile();
        p.pull("a", &mut complete("First")).unwrap();
        p.pull("b", &mut complete("Different account")).unwrap();
        Profile::set_star(&p.db, "a", "same", true).unwrap();
        p.pull("a", &mut Probe(false)).unwrap();
        p.pull("a", &mut Probe(true)).unwrap();
    }

    #[test]
    fn page_in_flight_cannot_resurrect_an_archived_message() {
        struct Interrupted<'a>(&'a Profile, usize);
        impl Source for Interrupted<'_> {
            fn needs_known_flags(&self) -> bool {
                false
            }
            fn missing(&mut self, _: &[String]) -> Result<Vec<String>> {
                unreachable!()
            }
            fn page(
                &mut self,
                _: &mut State,
                _: &mut HashMap<String, (bool, bool)>,
            ) -> Result<Page> {
                self.1 += 1;
                assert_eq!(self.1, 1);
                self.0.db.execute_batch(
                    "BEGIN;
                    INSERT INTO sync_touched VALUES('a','same');
                    DELETE FROM headers WHERE a='a' AND id='same';
                    COMMIT;",
                )?;
                Ok(Page {
                    rows: vec![
                        row("Stale inbox row"),
                        Header {
                            id: "other".into(),
                            ..row("New row")
                        },
                    ],
                    done: true,
                    ..Default::default()
                })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("readonly.sqlite");
        let open = || Profile::open_keyed(&path, String::new(), &[3; 32]).unwrap();
        let sync = open();
        sync.db
            .execute_batch(
                r#"INSERT INTO accounts VALUES('a','"Gmail"','a','connected');
            INSERT INTO progress(a,state) VALUES('a','{"since":10}');"#,
            )
            .unwrap();
        sync.pull("a", &mut complete("Original")).unwrap();
        let editor = open();
        let mut source = Interrupted(&editor, 0);
        sync.pull("a", &mut source).unwrap();
        assert_eq!(source.1, 1);
        let page = sync.headers("a", 0).unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["headers"][0]["id"], "other");
    }

    #[test]
    fn overlapping_reads_cannot_clear_throttling_or_revocation() {
        let p = profile();
        p.record::<()>("a", &Err(Error::Throttled(600))).unwrap();
        p.record("a", &Ok(())).unwrap();
        assert_eq!(p.account("a").unwrap().unwrap().2, "throttled");
        assert!(matches!(p.ticket("a"), Err(Error::Throttled(_))));
        p.record::<()>("a", &Err(Error::Authorization)).unwrap();
        p.record("a", &Ok(())).unwrap();
        assert!(matches!(p.ticket("a"), Err(Error::Authorization)));
    }

    #[test]
    fn committed_pages_are_visible_before_a_later_failure() {
        let p = profile();
        p.pull("b", &mut complete("Other account")).unwrap();
        let view: View = serde_json::from_value(json!({
            "account":"a","folder":"all","offset":0,"query":"Issue","unread":true
        }))
        .unwrap();
        let unified = View {
            account: "*".into(),
            query: String::new(),
            ..view.clone()
        };
        assert!(view.snapshot(&p, "b").is_none());
        let mut source = Fake(
            [
                Ok(Page {
                    rows: vec![row("Issue one")],
                    ..Page::default()
                }),
                Ok(Page {
                    rows: vec![
                        Header {
                            id: "second".into(),
                            received: 12,
                            ..row("Issue two")
                        },
                        Header {
                            id: "read".into(),
                            unread: false,
                            ..row("Issue three")
                        },
                        Header {
                            id: "other".into(),
                            ..row("Other")
                        },
                    ],
                    ..Page::default()
                }),
                Err(Error::Offline),
            ]
            .into(),
        );
        let mut snapshots = vec![];
        let result = p.pull_pages("a", &mut source, false, || {
            assert!(p.db.is_autocommit());
            snapshots.push(view.snapshot(&p, "a").unwrap());
        });
        assert_eq!(result, Err(Error::Offline));
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0]["total"], 1);
        assert_eq!(snapshots[0]["headers"][0]["subject"], "Issue one");
        assert_eq!(snapshots[1]["total"], 2);
        assert_eq!(snapshots[1]["headers"][0]["subject"], "Issue two");
        assert_eq!(snapshots[1]["headers"][1]["cached"], false);
        assert_eq!(unified.snapshot(&p, "a").unwrap()["total"], 4);
    }

    #[test]
    fn page_survives_failure_then_stale_cursor_replays_without_duplicates() {
        let p = profile();
        let mut failed = Fake(
            [
                Ok(Page {
                    rows: vec![row("original")],
                    ..Page::default()
                }),
                Err(Error::Offline),
            ]
            .into(),
        );
        assert_eq!(p.pull("a", &mut failed), Err(Error::Offline));
        let state: String =
            p.db.query_row("SELECT state FROM progress WHERE a='a'", [], |r| r.get(0))
                .unwrap();
        assert_eq!(serde_json::from_str::<State>(&state).unwrap().page, "next");
        let mut retry = complete("changed");
        retry.0.push_front(Err(Error::Stale));
        p.pull("a", &mut retry).unwrap();
        assert_eq!(
            p.db.query_row(
                "SELECT count(*) FROM headers WHERE subject='changed'",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
            1
        );
    }
}

#[test]
fn stale_history_requires_positive_deletion_evidence() {
    use fixtures::*;
    let p = profile();
    let mut initial = Fake(
        [Ok(Page {
            rows: vec![
                row("retained"),
                Header {
                    id: "deleted".into(),
                    ..row("gone")
                },
            ],
            done: true,
            ..Page::default()
        })]
        .into(),
    );
    p.pull("a", &mut initial).unwrap();
    p.pull(
        "a",
        &mut Fake(
            [
                Err(Error::Stale),
                Ok(Page {
                    done: true,
                    ..Page::default()
                }),
            ]
            .into(),
        ),
    )
    .unwrap();
    assert_eq!(p.hits("").unwrap().len(), 1);
    assert_eq!(p.hits("").unwrap()[0]["subject"], "retained");
}

#[test]
fn alerts_are_scoped_and_preserve_the_sync_policy() {
    let p = fixtures::profile();
    let mut v = json!({"generation":p.generation("a").unwrap(),"action":"alerts","mode":"starred"});
    p.manage("a", &v).unwrap();
    assert_eq!(p.alert_mode("a").unwrap(), "starred");
    assert_eq!(p.alert_mode("b").unwrap(), "all");
    assert_eq!(p.manage("b", &v), Err(Error::Stale));
    p.configure("a", "{}").unwrap();
    assert_eq!(p.alert_mode("a").unwrap(), "starred");
    v["mode"] = json!("invalid");
    assert_eq!(p.manage("a", &v), Err(Error::Invalid));
    p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
        .unwrap();
    assert_eq!(p.alert_mode("a").unwrap(), "all");
}

#[test]
fn preview_only_uses_the_latest_eligible_arrival() {
    let older = Header {
        received: 1,
        starred: true,
        ..Default::default()
    };
    let newer = Header {
        received: 2,
        labels: vec!["STARRED".into()],
        subject: "One\nmeeting".into(),
        ..Default::default()
    };
    let muted = Header {
        received: 3,
        subject: "Hidden".into(),
        ..Default::default()
    };
    let mut alerts = Alerts::default();
    alerts.record("off", None, &newer);
    alerts.record("starred", None, &muted);
    assert!(alerts.latest.is_none());
    alerts.record("starred", None, &newer);
    alerts.record("starred", None, &older);
    assert_eq!(alerts.ids.len(), 2);
    assert_eq!(
        notification_text(&alerts.latest.unwrap().subject, 180),
        "One meeting"
    );
    assert_eq!(notification_text("🌕🌕🌕", 2), "🌕🌕");
}

#[test]
fn sender_mute_keeps_the_latest_other_notification() {
    let p = fixtures::profile();
    let mut rule = json!({"action":"mute-sender","generation":p.generation("a").unwrap(),"address":"bad address"});
    assert_eq!(p.manage("a", &rule), Err(Error::Invalid));
    rule["address"] = json!("Robot@example.invalid");
    p.manage("a", &rule).unwrap();
    let mute = p.muted_sender("a").unwrap();
    assert_eq!(mute.as_deref(), Some("robot@example.invalid"));
    assert_eq!(p.muted_sender("b").unwrap(), None);
    let robot = Header {
        sender: "Build robot <ROBOT@example.invalid>".into(),
        received: 2,
        starred: true,
        ..Default::default()
    };
    let person = Header {
        sender: "Alex <alex@example.invalid>".into(),
        received: 1,
        ..Default::default()
    };
    let mut alerts = Alerts::default();
    alerts.record("all", mute.as_deref(), &person);
    alerts.record("starred", mute.as_deref(), &robot);
    assert_eq!(alerts.ids.len(), 1);
    assert_eq!(alerts.latest.unwrap().sender, person.sender);
    rule["address"] = json!("");
    p.manage("a", &rule).unwrap();
    alerts.record("all", p.muted_sender("a").unwrap().as_deref(), &robot);
    assert_eq!(alerts.ids.len(), 2);
    assert_eq!(alerts.latest.unwrap().sender, robot.sender);
}

#[test]
fn smart_alerts_match_each_arrival_once_and_respect_sender_mutes() {
    let p = fixtures::profile();
    let generation = p.generation("a").unwrap();
    p.manage(
        "a",
        &json!({"action":"alerts","mode":"smart","generation":generation}),
    )
    .unwrap();
    assert_eq!(p.effective_alert_mode("a").unwrap(), "smart");
    let row = Header {
        subject: "Field Notes".into(),
        sender: "Maya <maya@example.invalid>".into(),
        unread: true,
        ..Default::default()
    };
    let mut alerts = Alerts::default();
    let folders = ["subject:notes".to_owned(), "from:maya".to_owned()];
    for query in ["from:notes", "subject:maya", "body:notes", "file:notes"] {
        alerts.record_arrival("smart", &[query.to_owned()], None, None, &row);
    }
    alerts.record_arrival("smart", &[], None, None, &row);
    alerts.record_arrival("smart", &folders, None, Some("maya@example.invalid"), &row);
    alerts.record_arrival("smart", &["absent".into()], None, None, &row);
    assert_eq!(alerts.ids.len(), 0);
    alerts.record_arrival("smart", &folders, None, None, &row);
    assert_eq!(alerts.ids.len(), 1);
    alerts.record_arrival("smart", &[String::new()], None, None, &row);
    assert_eq!(alerts.ids.len(), 2);
}

#[test]
fn focus_filters_arrivals_before_smart_folder_and_mute_rules() {
    let row = Header {
        sender: "Maya <maya@example.invalid>".into(),
        ..Default::default()
    };
    let mut alerts = Alerts::default();
    let mut filter = ("other@example.invalid".to_owned(), String::new());
    alerts.record_arrival("all", &[], Some(&filter), None, &row);
    filter.0 = "MAYA@example.invalid".into();
    filter.1 = "Travel".into();
    alerts.record_arrival("all", &[], Some(&filter), None, &row);
    filter.1.clear();
    alerts.record_arrival(
        "all",
        &[],
        Some(&filter),
        Some("maya@example.invalid"),
        &row,
    );
    assert_eq!(alerts.ids.len(), 0);
    alerts.record_arrival("smart", &["maya".into()], Some(&filter), None, &row);
    assert_eq!(alerts.ids.len(), 1);
}

#[test]
fn settings_yield_only_the_target_after_a_committed_page() {
    use fixtures::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = profile();
    p.namespace = dir.path().to_str().unwrap().into();
    let active = p.account_work("a").unwrap().unwrap();
    let b_change = p.change_account("b").unwrap().unwrap();
    assert!(p.account_work("b").unwrap().is_none());
    assert!(!p.change_pending("a").unwrap());
    drop(b_change);

    let mut source = Fake(
        [
            Ok(Page {
                rows: vec![row("First page")],
                ..Page::default()
            }),
            Err(Error::Offline),
        ]
        .into(),
    );
    let mut intent = None;
    let finished = p
        .pull_pages("a", &mut source, false, || {
            let file = p.work_file(&p.generation("a").unwrap(), "change").unwrap();
            file.try_lock().unwrap();
            intent = Some(file);
        })
        .unwrap();
    assert!(!finished);
    assert_eq!(source.0.len(), 1);
    let state: String =
        p.db.query_row("SELECT state FROM progress WHERE a='a'", [], |r| r.get(0))
            .unwrap();
    assert_eq!(serde_json::from_str::<State>(&state).unwrap().page, "next");
    assert!(p.account_work("b").unwrap().is_some());
    drop(active);
    drop(intent);
    let generation = p.generation("a").unwrap();
    p.manage("a",&json!({"action":"configure","generation":generation,"days":90,"mode":"manual","minutes":5})).unwrap();
    assert!(p.account_work("a").unwrap().is_some());
    assert_eq!(p.schedule_state("a").unwrap().1, None);
    p.sync_account("a", None, true).unwrap();
    p.sync_account("removed", None, true).unwrap();
}
