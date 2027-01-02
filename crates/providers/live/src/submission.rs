//! Delivery requires a writable account and an explicitly configured sender. A persisted dispatch fence is written
//! before transport I/O. Losing a reply must never cause automatic replay.
use super::*;
use lettre::{
    Message,
    address::Envelope,
    message::{Attachment, Mailbox, Mailboxes, MultiPart, SinglePart, header::ContentType},
    transport::smtp::{
        SUBMISSIONS_PORT,
        authentication::{Credentials, DEFAULT_MECHANISMS},
        client::{SmtpConnection, TlsParameters},
        extension::ClientId,
    },
};
use plunder_plugin_host::{Capability, Grant, Operation, Plugin};

pub(super) fn enabled() -> bool {
    // Development builds still need an explicit opt-in. Release builds
    // expose sender setup without any environment configuration.
    !cfg!(debug_assertions)
        || cfg!(test)
        || std::env::var("PLUNDER_TEST_SEND").as_deref() == Ok("1")
}

// Before the first sending-capable release, only development builds could
// queue mail. Never let an upgrade dispatch old test schedules. Mark the
// migration in the same transaction so later opens preserve new schedules.
pub(super) fn migrate_release_outbox(db: &Connection) -> Result<()> {
    if db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? != 0 {
        return Ok(());
    }
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
    if tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 0 {
        tx.execute(
            "UPDATE submissions SET state='held' WHERE state IN ('scheduled','queued','checking')",
            [],
        )?;
        tx.pragma_update(None, "user_version", 1)?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn recipients(value: &str) -> Result<Vec<Mailbox>> {
    if value.trim().is_empty() {
        return Ok(vec![]);
    }
    if value.len() > 8192 || value.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    let items = value.parse::<Mailboxes>().map_err(invalid)?;
    Ok(items.into_iter().collect())
}

fn smtp(host: &str, user: &str, password: &str) -> Result<SmtpConnection> {
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return Err(Error::Invalid);
    }
    let tls = TlsParameters::new(host.into()).map_err(invalid)?;
    connect_smtp((host, SUBMISSIONS_PORT), &tls, user, password)
}

// Keep connection setup distinct from MAIL/RCPT/DATA. An authentication
// failure here cannot mean that the server accepted a message.
fn connect_smtp(
    endpoint: (&str, u16),
    tls: &TlsParameters,
    user: &str,
    password: &str,
) -> Result<SmtpConnection> {
    let mut conn = SmtpConnection::connect(
        endpoint,
        Some(std::time::Duration::from_secs(25)),
        &ClientId::default(),
        Some(tls),
        None,
    )
    .map_err(offline)?;
    let reply = conn
        .auth(
            DEFAULT_MECHANISMS,
            &Credentials::new(user.into(), password.into()),
        )
        .map_err(offline)?;
    if !reply.has_code(235) {
        return Err(Error::Authorization);
    }
    Ok(conn)
}

#[derive(PartialEq)]
struct GuardGrant {
    plugin: Plugin,
    account: String,
    generation: String,
    scope: Option<String>,
    approval: Option<String>,
}
impl GuardGrant {
    fn current(&self, account: &str, generation: &str) -> bool {
        let Some(scope) = self.scope.as_deref() else {
            return false;
        };
        let grant = Grant {
            account: &self.account,
            generation: Some(&self.generation),
            scope,
        };
        self.approval.as_ref().is_some_and(|id| !id.is_empty())
            && grant
                .authorize(
                    self.plugin,
                    account,
                    Some(generation),
                    Operation::BeforeSend,
                )
                .is_some_and(|permit| {
                    permit.allows(Capability::Subject) && permit.allows(Capability::CancelSend)
                })
    }
}

impl Profile {
    fn run_guard(&self, plugin: Plugin, subject: &str) -> Option<bool> {
        self.guards.get(&plugin)?(subject)
    }

    pub(super) fn sender(&self, a: &str) -> Result<Option<String>> {
        if !enabled() || !self.writable(a)? {
            return Ok(None);
        }
        Ok(self
            .db
            .query_row("SELECT address FROM senders WHERE a=?", [a], |r| r.get(0))
            .optional()?)
    }
    pub(super) fn identities(&self, a: &str) -> Result<Vec<String>> {
        let Some(primary) = self.sender(a)? else {
            return Ok(vec![]);
        };
        let mut choices = vec![primary];
        let mut q = self
            .db
            .prepare("SELECT address FROM sender_aliases WHERE a=? ORDER BY address")?;
        for item in q.query_map([a], |r| r.get::<_, String>(0))? {
            choices.push(item?)
        }
        Ok(choices)
    }
    pub(super) fn clear_sender(&self, a: &str) -> Result<()> {
        if self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM senders WHERE a=? AND host IS NOT NULL)",
            [a],
            |r| r.get::<_, bool>(0),
        )? {
            match self.entry(&format!("{a}/smtp"))?.delete() {
                Ok(()) | Err(plunder_secrets::Error::NoEntry) => (),
                Err(_) => return Err(Error::Storage),
            }
        }
        self.db.execute("DELETE FROM senders WHERE a=?", [a])?;
        Ok(())
    }
    fn subject_grant(&self, a: &str) -> Result<Option<GuardGrant>> {
        // Legacy profiles have a requirement but no versioned consent.
        Ok(self.db.query_row(
            "SELECT generation,scope,approval,a FROM subject_checks LEFT JOIN subject_approvals USING(a) WHERE a=?",
            [a],
            |r|Ok(GuardGrant {plugin:Plugin::Subject,account:r.get(3)?,generation:r.get(0)?,scope:r.get(1)?,approval:r.get(2)?})
        ).optional()?)
    }

    fn guard_grants(&self, a: &str) -> Result<Vec<GuardGrant>> {
        // Keep existing and pre-versioned Subject check requirements intact.
        let mut guards: Vec<_> = self.subject_grant(a)?.into_iter().collect();
        let mut stmt = self.db.prepare(
            "SELECT plugin,generation,scope,approval FROM send_guards WHERE a=? ORDER BY plugin",
        )?;
        let mut rows = stmt.query([a])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let plugin = Plugin::SEND_GUARDS
                .into_iter()
                .find(|p| *p != Plugin::Subject && p.id() == id)
                .ok_or(Error::Invalid)?;
            guards.push(GuardGrant {
                plugin,
                account: a.into(),
                generation: row.get(1)?,
                scope: row.get(2)?,
                approval: row.get(3)?,
            });
        }
        Ok(guards)
    }

    pub(super) fn subject_status(&self, a: &str) -> Result<(&'static str, Option<String>)> {
        self.guard_status(a, Plugin::Subject)
    }

    fn guard_status(&self, a: &str, plugin: Plugin) -> Result<(&'static str, Option<String>)> {
        Ok(
            match self
                .guard_grants(a)?
                .into_iter()
                .find(|g| g.plugin == plugin)
            {
                None => ("off", None),
                Some(g) if g.current(a, &self.generation(a)?) => ("required", g.approval),
                Some(g) => ("review", g.approval),
            },
        )
    }

    #[cfg(test)]
    fn subject_policy(&self, a: &str) -> Result<&'static str> {
        Ok(self.subject_status(a)?.0)
    }

    pub(super) fn guard_summary(&self, a: &str) -> Result<Vec<Value>> {
        Plugin::SEND_GUARDS.into_iter().map(|plugin| {
            let (status, approval) = self.guard_status(a, plugin)?;
            let last = self.db.query_row(
                "SELECT revision,outcome FROM send_guard_results WHERE a=? AND plugin=? AND approval=?",
                params![a,plugin.id(),approval],
                |row| Ok(json!({"revision":row.get::<_,i64>(0)?,"outcome":row.get::<_,String>(1)?}))
            ).optional()?;
            Ok(json!({"plugin":plugin.id(), "permissions":plugin.permissions(), "status":status, "approval":approval, "lastDecision":last}))
        }).collect()
    }

    pub(super) fn configure_send_guard(&self, a: &str, v: &Value) -> Result<()> {
        if !enabled() {
            return Err(Error::Authorization);
        }
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let plugin = if v["action"] == "subject-check" {
            Plugin::Subject
        } else {
            let id = field(v, "plugin")?;
            if v.get("expectedApproval").is_none() {
                return Err(Error::Stale);
            }
            Plugin::SEND_GUARDS
                .into_iter()
                .find(|g| g.id() == id)
                .ok_or(Error::Invalid)?
        };
        let (status, approval) = self.guard_status(a, plugin)?;
        let replacing = status != "off";
        if let Some(expected) = v.get("expectedApproval")
            && *expected != json!(approval)
        {
            return Err(Error::Stale);
        }
        if v["required"].as_bool().ok_or(Error::Invalid)? {
            if !self.writable(a)? || v["permissions"] != json!(plugin.permissions()) {
                return Err(Error::Authorization);
            }
            let generation = self.generation(a)?;
            let approval = auth::random()?;
            if plugin == Plugin::Subject {
                tx.execute(
                    "INSERT OR REPLACE INTO subject_checks VALUES(?,?)",
                    params![a, generation],
                )?;
                tx.execute(
                    "INSERT INTO subject_approvals(a,scope,approval) VALUES(?,?,?)",
                    params![a, plugin.scope(), approval],
                )?;
            } else {
                tx.execute("INSERT OR REPLACE INTO send_guards(a,plugin,generation,scope,approval) VALUES(?,?,?,?,?)",
                    params![a, plugin.id(), generation, plugin.scope(), approval])?;
            }
        } else {
            if status != "required" || v["expectedApproval"].as_str() != approval.as_deref() {
                return Err(Error::Stale);
            }
            if plugin == Plugin::Subject {
                tx.execute("DELETE FROM subject_checks WHERE a=?", [a])?;
            } else {
                tx.execute(
                    "DELETE FROM send_guards WHERE a=? AND plugin=?",
                    params![a, plugin.id()],
                )?;
            }
        }
        if replacing {
            // A pending revision must retain its original required approval.
            // A first-time requirement still applies to already queued mail.
            tx.execute(
                "UPDATE submissions SET state='held' WHERE a=? AND state IN ('queued','scheduled','checking')",
                [a],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // Local readiness only. No provider login, transport secret lookup,
    // draft, tick or account identifiers in the report.
    pub(super) fn send_setup_report(&self, a: &str) -> Result<Value> {
        let (config, _, status) = self.account(a)?.ok_or(Error::Missing)?;
        let provider = match config {
            Config::Gmail => "gmail",
            Config::Jmap { .. } => "jmap",
            Config::Imap { .. } => "smtp-imap",
        };
        let connected = status == "connected";
        let writable = self.writable(a)?;
        let sender = self.sender(a)?.is_some();
        let (policy, _) = self.subject_status(a)?;
        let pending = self.pending_count(a)? > 0;
        let generation = self.generation(a)?;
        let guard = policy == "required"
            && self.guard_grants(a)?.iter().all(|grant| {
                let blocked = match grant.plugin {
                    Plugin::Subject => " ",
                    Plugin::Placeholders => "{{date}}",
                    Plugin::FollowUps => return false,
                };
                grant.current(a, &generation)
                    && self.run_guard(grant.plugin, "Synthetic check") == Some(true)
                    && self.run_guard(grant.plugin, blocked) == Some(false)
            });
        Ok(
            json!({"provider":provider,"sendingEnabled":enabled(),"connected":connected,
            "writable":writable,"senderConfigured":sender,"policy":policy,"guardVerified":guard,
            "pending":pending,"readyForControlledTest":enabled() && connected && writable && sender && guard && !pending}),
        )
    }

    pub(super) fn configure_sender(&self, a: &str, v: &Value) -> Result<()> {
        self.configure_sender_with(a, v, |h, user, password| {
            let mut connection = smtp(h, user, password)?;
            let ready = connection.test_connected();
            connection.abort();
            ready.then_some(()).ok_or(Error::Authorization)
        })
    }

    fn configure_sender_with(
        &self,
        a: &str,
        v: &Value,
        probe: impl FnOnce(&str, &str, &str) -> Result<()>,
    ) -> Result<()> {
        let original = self.identities(a)?;
        // The connection generation alone cannot detect a sender edit made
        // while the desktop confirmation sheet was open.
        if v["action"] == "sender" && v["expectedSenders"] != json!(original) {
            return Err(Error::Stale);
        }
        let validate = || {
            self.check_generation(a, v)?;
            if !enabled() || !self.writable(a)? {
                return Err(Error::Authorization);
            }
            if self.identities(a)? != original {
                return Err(Error::Stale);
            }
            if self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM submissions WHERE a=? AND state IN ('queued','scheduled','checking'))",
                [a],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error::Stale);
            }
            Ok(())
        };
        validate()?;
        if v["disable"] == true {
            let tx = rusqlite::Transaction::new_unchecked(
                &self.db,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            validate()?;
            self.clear_sender(a)?;
            tx.commit()?;
            return Ok(());
        }
        let mut addresses = Vec::new();
        for part in field(v, "address")?.split(',') {
            let address = part
                .trim()
                .parse::<lettre::Address>()
                .map_err(invalid)?
                .to_string();
            if addresses.len() >= 10
                || addresses
                    .iter()
                    .any(|value: &String| value.eq_ignore_ascii_case(&address))
                || address.len() > 320
            {
                return Err(Error::Invalid);
            }
            addresses.push(address);
        }
        let address = addresses.first().ok_or(Error::Invalid)?;
        let (config, identity, _) = self.account(a)?.ok_or(Error::Missing)?;
        if addresses.len() > 1 && !matches!(config, Config::Jmap { .. }) {
            return Err(Error::Authorization);
        }
        let mut verification = None;
        let mut host = None;
        let mut login = None;
        match config {
            Config::Gmail => {
                if !identity.eq_ignore_ascii_case(address) {
                    return Err(Error::Authorization);
                }
            }
            Config::Jmap { .. } => {
                let ticket = self.ticket(a)?;
                validate()?;
                verification = Some(ticket.login().and_then(|mut session| {
                    addresses.iter().try_for_each(|addr| {
                        validate()?;
                        session.check_sender(addr)
                    })
                }));
            }
            Config::Imap { .. } => {
                let h = field(v, "host")?;
                let user = field(v, "login")?;
                let password = field(v, "secret")?;
                validate()?;
                let result = probe(h, user, password);
                validate()?;
                result?;
                host = Some(h);
                login = Some(user);
            }
        }
        let tx = self.db.unchecked_transaction()?;
        validate()?;
        if let Some(result) = verification {
            self.stage_status(&tx, a, &result)?;
            if result.is_err() {
                tx.commit()?;
                return result;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO senders VALUES(?,?,?,?)",
            params![a, address, host, login],
        )?;
        for alias in addresses.iter().skip(1) {
            tx.execute("INSERT INTO sender_aliases VALUES(?,?)", params![a, alias])?;
        }
        // Hold the writer lock through credential replacement, never during SMTP I/O.
        if host.is_some() {
            self.entry(&format!("{a}/smtp"))?
                .set(field(v, "secret")?.as_bytes())
                .map_err(storage)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub(super) fn submission_state(&self, a: &str, id: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT CASE state WHEN 'checking' THEN 'held' ELSE state END FROM submissions WHERE a=? AND id=?",
                params![a, id],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub(super) fn draft_message(
        &self,
        a: &str,
        id: &str,
        text: &Value,
        sender: &str,
        mid: &str,
        keep_bcc: bool,
    ) -> Result<Message> {
        let subject = field(text, "subject")?;
        let body = field(text, "body")?;
        let mut builder = Message::builder()
            .message_id(Some(mid.to_owned()))
            .from(sender.parse().map_err(invalid)?)
            .subject(subject);
        let mut seen = std::collections::HashSet::new();
        for key in ["recipient", "cc", "bcc"] {
            let list = recipients(text[key].as_str().unwrap_or(""))?;
            if key == "recipient" && list.is_empty() {
                return Err(Error::Invalid);
            }
            for m in list {
                if !seen.insert(m.email.to_string().to_ascii_lowercase()) || seen.len() > 100 {
                    return Err(Error::Invalid);
                }
                builder = match key {
                    "recipient" => builder.to(m),
                    "cc" => builder.cc(m),
                    _ => builder.bcc(m),
                };
            }
        }
        if keep_bcc {
            builder = builder.keep_bcc();
        }
        let part = match field(text, "format")? {
            "plain" => SinglePart::plain(body.to_owned()),
            "markdown" => SinglePart::builder()
                .header(ContentType::parse("text/markdown; charset=utf-8").map_err(invalid)?)
                .body(body.to_owned()),
            "rich" => {
                let mut safe = body
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('\n', "<br>");
                for tag in ["b", "/b", "i", "/i"] {
                    safe = safe.replace(&format!("&lt;{tag}&gt;"), &format!("<{tag}>"));
                }
                SinglePart::html(safe)
            }
            _ => return Err(Error::Invalid),
        };
        let files = text["files"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if files.is_empty() {
            builder.singlepart(part)
        } else {
            let mut parts = MultiPart::mixed().singlepart(part);
            for f in files {
                let (name, bytes): (String, Vec<u8>) = self.db.query_row(
                    "SELECT name,data FROM draft_files WHERE a=? AND id=? AND token=?",
                    params![a, id, field(f, "token")?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                parts = parts.singlepart(Attachment::new(name).body(
                    bytes,
                    ContentType::parse("application/octet-stream").map_err(invalid)?,
                ));
            }
            builder.multipart(parts)
        }
        .map_err(invalid)
    }

    // Called inside the draft transaction. Each reviewed instant owns a
    // separate draft, message ID, guard check and delivery receipt.
    pub(super) fn queue_series(&self, a: &str, id: &str, revision: i64, v: &Value) -> Result<()> {
        let Some(repeat) = v.get("repeatAt") else {
            return self.queue(a, id, revision, v);
        };
        let dates = repeat.as_array().ok_or(Error::Invalid)?;
        if dates.is_empty() {
            return self.queue(a, id, revision, v);
        }
        if dates.len() > 3 {
            return Err(Error::Invalid);
        }
        let mut previous = v["scheduleAt"].as_i64().ok_or(Error::Invalid)?;
        self.queue(a, id, revision, v)?;
        let series = auth::random()?;
        let link = |draft: &str, position: usize| -> Result<()> {
            self.db.execute(
                "INSERT INTO schedule_series VALUES(?,?,?,?,?)",
                params![a, draft, series, position, dates.len() + 1],
            )?;
            Ok(())
        };
        link(id, 1)?;
        let mut copy = v.clone();
        for (index, date) in dates.iter().enumerate() {
            let due = date.as_i64().ok_or(Error::Invalid)?;
            if due <= previous {
                return Err(Error::Invalid);
            }
            previous = due;
            let sibling = auth::random()?;
            self.db.execute("INSERT INTO local_drafts SELECT a,?,1,saved,NULL,modified FROM local_drafts WHERE a=? AND id=?",params![sibling,a,id])?;
            self.db.execute("INSERT INTO draft_files SELECT a,?,token,name,data FROM draft_files WHERE a=? AND id=? AND token IN
                (SELECT json_extract(value,'$.token') FROM local_drafts,json_each(saved,'$.files') WHERE a=? AND local_drafts.id=?)",params![sibling,a,id,a,id])?;
            copy["scheduleAt"] = json!(due);
            self.queue(a, &sibling, 1, &copy)?;
            link(&sibling, index + 2)?;
        }
        Ok(())
    }

    pub(super) fn queue(&self, a: &str, id: &str, revision: i64, v: &Value) -> Result<()> {
        let sender = field(v, "sender")?.to_string();
        if !self.identities(a)?.contains(&sender)
            || v["content"]["identity"]
                .as_str()
                .is_some_and(|choice| !choice.is_empty() && choice != sender)
        {
            return Err(Error::Stale);
        }
        let gmail = matches!(self.account(a)?.ok_or(Error::Missing)?.0, Config::Gmail);
        let mid = format!("<{}@plunder.invalid>", auth::random()?);
        let text = &v["content"];
        let delay = self.writing(a)?["undo"].as_u64().ok_or(Error::Storage)?;
        let now = chrono::Utc::now().timestamp();
        let (due, state) = match v.get("scheduleAt") {
            None | Some(Value::Null) => (now + delay as i64, "queued"),
            Some(value) => {
                let at = value.as_i64().ok_or(Error::Invalid)?;
                if !(now + 60..=now + 366 * 86400).contains(&at) {
                    return Err(Error::Invalid);
                }
                (at, "scheduled")
            }
        };
        let msg = self.draft_message(a, id, text, &sender, &mid, gmail)?;
        let raw = msg.formatted();
        let recipients: Vec<_> = msg
            .envelope()
            .to()
            .iter()
            .map(ToString::to_string)
            .collect();
        self.db.execute(
            "INSERT INTO submissions VALUES(?,?,?,?,?,?,?,?,?)",
            params![
                a,
                id,
                revision,
                self.generation(a)?,
                mid,
                raw,
                json!([sender, recipients]).to_string(),
                due,
                state
            ],
        )?;
        if let Some(value) = v.get("afterSend") {
            let action = value
                .as_str()
                .filter(|s| send_actions::valid(s))
                .ok_or(Error::Invalid)?;
            if !action.is_empty() {
                self.db.execute(
                    "INSERT INTO queued_actions VALUES(?,?,?)",
                    params![a, id, action],
                )?;
            }
        }
        Ok(())
    }
    pub(super) fn scheduled_at(&self, a: &str, id: &str) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row(
                "SELECT due FROM submissions WHERE a=? AND id=? AND state='scheduled'",
                params![a, id],
                |r| r.get(0),
            )
            .optional()?)
    }

    // A tick may claim explicit schedules only. Ordinary Undo countdowns
    // require a foreground editor, even after their deadline passes.
    pub(super) fn due_schedules(&self) -> Result<Vec<(String, String, i64)>> {
        if !enabled() {
            return Ok(vec![]);
        }
        // Older profiles can contain schedules whose original sender is
        // no longer approved. Do not revive them when that address returns.
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "UPDATE submissions SET state='held' WHERE state='scheduled' AND due<=unixepoch()
             AND NOT EXISTS (SELECT 1 FROM senders s WHERE s.a=submissions.a AND
                (s.address=json_extract(submissions.recipients,'$[0]') OR EXISTS
                    (SELECT 1 FROM sender_aliases alt WHERE alt.a=s.a
                     AND alt.address=json_extract(submissions.recipients,'$[0]'))))",
            [],
        )?;
        let mut query = tx.prepare("SELECT s.a,s.id,s.revision FROM submissions s
            JOIN connections c ON c.a=s.a AND c.generation=s.generation
            JOIN edit_grants g ON g.a=s.a JOIN accounts acc ON acc.alias=s.a
            WHERE state='scheduled' AND due<=unixepoch() AND acc.status NOT IN ('revoked','disconnected')
            ORDER BY due,s.a,s.id")?;
        let due = query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(query);
        tx.commit()?;
        Ok(due)
    }

    pub(super) fn submission(&self, a: &str, id: &str, v: &Value) -> Result<Value> {
        let result = self.submit_with_smtp(a, id, v, |host, user| {
            let secret = Zeroizing::new(
                self.entry(&format!("{a}/smtp"))?
                    .get_text()
                    .map_err(storage)?,
            );
            smtp(host, user, &secret)
        });
        if v["action"] == "check-send"
            && match &result {
                Ok(status) => status["submission"] == "uncertain",
                Err(
                    Error::Stale | Error::Offline | Error::SessionExpired | Error::Throttled(_),
                ) => true,
                _ => false,
            }
        {
            return self.checked_receipt(a, id, v, result);
        }
        result
    }

    // Another window can remove the draft while this editor is still open.
    // Only the journal pins a receipt to the exact accepted revision.
    fn checked_receipt(
        &self,
        a: &str,
        id: &str,
        v: &Value,
        result: Result<Value>,
    ) -> Result<Value> {
        if !enabled() || !self.writable(a)? {
            return result;
        }
        let revision = v["revision"].as_i64().ok_or(Error::Invalid)?;
        let accepted: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM receipts r JOIN after_send e USING(a,mid)
             JOIN connections c USING(a) WHERE r.a=? AND r.draft_id=? AND e.revision=? AND c.generation=?)",
            params![a,id,revision,field(v,"generation")?], |row| row.get(0))?;
        if accepted {
            return Ok(
                json!({"id":id,"revision":revision,"submission":"accepted","alreadyConfirmed":true}),
            );
        }
        result
    }

    fn submit_with_smtp(
        &self,
        a: &str,
        id: &str,
        v: &Value,
        connect: impl FnOnce(&str, &str) -> Result<SmtpConnection>,
    ) -> Result<Value> {
        let revision = v["revision"].as_i64().ok_or(Error::Invalid)?;
        let action = field(v, "action")?;
        let state = self.submission_state(a, id)?.ok_or(Error::Stale)?;
        if action == "cancel-series" {
            let tx = self.db.unchecked_transaction()?;
            let series: String = tx
                .query_row(
                    "SELECT series FROM schedule_series JOIN submissions USING(a,id)
                WHERE a=? AND id=? AND revision=? AND generation=? AND state='scheduled'",
                    params![a, id, revision, field(v, "generation")?],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error::Stale)?;
            // Leave accepted, uncertain and already claimed sends alone.
            let count = tx.execute(
                "DELETE FROM submissions WHERE a=? AND state='scheduled'
                AND id IN (SELECT id FROM schedule_series WHERE a=? AND series=?)",
                params![a, a, series],
            )?;
            tx.commit()?;
            return Ok(json!({"id":id,"revision":revision,"canceled":count}));
        }
        if action == "undo-send" {
            if self.db.execute(
                "DELETE FROM submissions WHERE a=? AND id=? AND revision=? AND state IN ('queued','scheduled','checking','blocked','rejected','held','subject-required')",
                params![a, id, revision],
            )? != 1
            {
                return Err(Error::Stale);
            }
            return Ok(json!({"id":id,"revision":revision}));
        }
        if !enabled() {
            return Err(Error::Authorization);
        }
        let (mid,raw,envelope,generation,due):(String,Vec<u8>,String,String,bool)=self.db.query_row(
            "SELECT mid,raw,recipients,generation,due<=unixepoch() FROM submissions WHERE a=? AND id=? AND revision=?",params![a,id,revision],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?.ok_or(Error::Stale)?;
        let (from, to): (String, Vec<String>) = serde_json::from_str(&envelope).map_err(storage)?;
        if !self.identities(a)?.contains(&from)
            || (action != "check-send" && generation != self.generation(a)?)
        {
            return Err(Error::Stale);
        }
        if action == "check-send" && state == "uncertain" {
            let ticket = self.ticket(a)?;
            self.check_generation(a, v)?;
            let lookup = ticket.login().and_then(|mut session| {
                self.check_generation(a, v)?;
                session.find_sent(&mid)
            });
            // This is a read-only lookup, not a direct transport acceptance.
            // A new grant must perform its own check, even for the same sender.
            let tx = self.db.unchecked_transaction()?;
            self.check_generation(a, v)?;
            if !self.identities(a)?.contains(&from) {
                return Err(Error::Stale);
            }
            // Apply account status and receipt together under the original grant.
            self.stage_status(&tx, a, &lookup)?;
            let receipt = match lookup {
                Ok(Some(receipt)) => receipt,
                other => {
                    tx.commit()?;
                    return other
                        .map(|_| json!({"id":id,"revision":revision,"submission":"uncertain"}));
                }
            };
            self.stage_accept(&tx, a, id, revision, &receipt)?;
            tx.commit()?;
            return Ok(json!({"id":id,"revision":revision,"submission":"accepted"}));
        }
        let permitted = match (action, state.as_str()) {
            ("dispatch", "queued") => due || v["now"] == true,
            ("dispatch-scheduled", "scheduled") => due,
            _ => false,
        };
        if !permitted {
            return Err(Error::Stale);
        }
        let envelope = Envelope::new(
            Some(from.parse().map_err(invalid)?),
            to.iter()
                .map(|s| s.parse())
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(invalid)?,
        )
        .map_err(invalid)?;
        let (host, login): (Option<String>, Option<String>) =
            self.db
                .query_row("SELECT host,login FROM senders WHERE a=?", [a], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        if let Some(state) = self.claim(a, id, revision, &mid, |plugin, subject| {
            self.run_guard(plugin, subject)
        })? {
            return Ok(json!({"id":id,"revision":revision,"submission":state}));
        }
        // Only definite non-delivery permits editing the original draft.
        // A crash or ambiguous response leaves the durable fence intact.
        let hold = |state: &str| {
            if self.db.execute(
                "UPDATE submissions SET state=? WHERE a=? AND id=? AND revision=? AND mid=? AND state='uncertain'",
                params![state, a, id, revision, mid],
            )? != 1 {
                return Err(Error::Stale);
            }
            Ok(json!({"id":id,"revision":revision,"submission":state}))
        };
        if let (Some(h), Some(user)) = (host, login) {
            let Ok(mut conn) = connect(&h, &user) else {
                return hold("blocked");
            };
            let result = match conn.send(&envelope, &raw) {
                Ok(_) => self.accept(a, id, revision, &mid),
                Err(e) if e.is_permanent() || e.is_transient() => hold("rejected"),
                Err(_) => Ok(json!({"id":id,"revision":revision,"submission":"uncertain"})),
            };
            conn.abort();
            result
        } else {
            let Ok(session) = self.ticket(a).and_then(|ticket| ticket.login()) else {
                return hold("blocked");
            };
            match session.submit(&from, &to, &raw) {
                Ok(receipt) => self.accept(a, id, revision, &receipt),
                Err(auth::SendFailure::Blocked) => hold("blocked"),
                Err(auth::SendFailure::Rejected) => hold("rejected"),
                Err(auth::SendFailure::Uncertain) => {
                    Ok(json!({"id":id,"revision":revision,"submission":"uncertain"}))
                }
            }
        }
    }
    #[cfg(test)]
    pub(super) fn dispatch_once(
        &self,
        a: &str,
        id: &str,
        revision: i64,
        transport: impl FnOnce() -> Result<String>,
    ) -> Result<Value> {
        let mid: String = self
            .db
            .query_row(
                "SELECT mid FROM submissions WHERE a=? AND id=?",
                params![a, id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Stale)?;
        if let Some(state) = self.claim(a, id, revision, &mid, |plugin, subject| {
            self.run_guard(plugin, subject)
        })? {
            return Ok(json!({"id":id,"revision":revision,"submission":state}));
        }
        self.reconcile_submission(a, id, revision, transport().ok())
    }

    fn claim(
        &self,
        a: &str,
        id: &str,
        revision: i64,
        mid: &str,
        mut check: impl FnMut(Plugin, &str) -> Option<bool>,
    ) -> Result<Option<&'static str>> {
        // No database transaction spans a worker call. Only an approved,
        // current connection may disclose the subject of this exact revision.
        let grants = self.guard_grants(a)?;
        // Compare every approval in the same transaction as the state change.
        let transition = |next: &str, checked: bool, decisions: &[&str]| -> Result<()> {
            let tx = self.db.unchecked_transaction()?;
            if self.guard_grants(a)? != grants {
                return Err(Error::Stale);
            }
            if tx.execute(
                "UPDATE submissions SET state=? WHERE a=? AND id=? AND revision=? AND mid=?
            AND generation=(SELECT generation FROM connections WHERE a=submissions.a)
            AND EXISTS (SELECT 1 FROM local_drafts d
                WHERE d.a=submissions.a AND d.id=submissions.id AND d.revision=submissions.revision
                AND d.saved IS NOT NULL AND d.recovery IS NULL)
            AND EXISTS (SELECT 1 FROM senders s
                JOIN edit_grants g ON g.a=s.a JOIN accounts acc ON acc.alias=s.a
                WHERE s.a=submissions.a AND acc.status NOT IN ('revoked','disconnected')
                AND (s.address=json_extract(submissions.recipients,'$[0]')
                    OR EXISTS (SELECT 1 FROM sender_aliases alt WHERE alt.a=s.a
                        AND alt.address=json_extract(submissions.recipients,'$[0]'))))
            AND ((?6 AND state='checking') OR
                 (NOT ?6 AND (state='queued' OR (state='scheduled' AND due<=unixepoch()))))",
                params![next, a, id, revision, mid, checked],
            )? != 1
            {
                return Err(Error::Stale);
            }
            for (guard, outcome) in grants.iter().zip(decisions) {
                tx.execute("INSERT OR REPLACE INTO send_guard_results(a,plugin,approval,revision,outcome) VALUES(?,?,?,?,?)",
                    params![a,guard.plugin.id(),guard.approval,revision,outcome])?;
                if guard.plugin != Plugin::Subject {
                    continue;
                }
                tx.execute("INSERT INTO subject_decisions(a,revision,recorded,outcome) VALUES(?,?,unixepoch(),?)",params![a,revision,outcome])?;
                tx.execute("DELETE FROM subject_decisions WHERE a=?1 AND seq <=
                    (SELECT seq FROM subject_decisions WHERE a=?1 ORDER BY seq DESC LIMIT 1 OFFSET 100)",[a])?;
            }
            tx.commit()?;
            Ok(())
        };
        if grants.is_empty() {
            transition("uncertain", false, &[])?;
            return Ok(None);
        }
        let generation = self.generation(a)?;
        let mut outcomes = vec!["review"; grants.len()];
        if !self.writable(a)? || grants.iter().any(|g| !g.current(a, &generation)) {
            transition("held", false, &outcomes)?;
            return Ok(Some("held"));
        }
        outcomes.fill("checking");
        transition("checking", false, &outcomes)?;
        outcomes.fill("skipped");
        let mut held = None;
        for (grant, outcome) in grants.iter().zip(&mut outcomes) {
            // A change between callbacks must stop the next disclosure.
            let subject: String = {
                let tx = self.db.unchecked_transaction()?;
                if self.guard_grants(a)? != grants {
                    return Err(Error::Stale);
                }
                let subject = tx
                    .query_row(
                        "SELECT json_extract(d.saved,'$.subject') FROM submissions s
                     JOIN local_drafts d USING(a,id,revision)
                     JOIN connections c USING(a,generation)
                     WHERE s.a=? AND s.id=? AND s.revision=? AND s.mid=? AND d.recovery IS NULL
                     AND s.state='checking' AND s.generation=?",
                        params![a, id, revision, mid, generation],
                        |r| r.get(0),
                    )
                    .optional()?
                    .ok_or(Error::Stale)?;
                tx.commit()?;
                subject
            };
            let decision = check(grant.plugin, &subject);
            *outcome = match decision {
                Some(true) => "allow",
                Some(false) => "cancel",
                None => "unavailable",
            };
            match decision {
                Some(true) => continue,
                Some(false) if grant.plugin == Plugin::Subject => held = Some("subject-required"),
                _ => held = Some("held"),
            }
            break;
        }
        transition(held.unwrap_or("uncertain"), true, &outcomes)?;
        Ok(held)
    }

    // Called inside the acceptance transaction while the queued revision
    // and its files are still locked. Never include the private Bcc envelope
    // in the reader or Reply all targets.
    fn index_smtp_copy(&self, a: &str, draft: &str) -> Result<String> {
        let (saved, sender, received): (String, String, i64) = self.db.query_row(
            "SELECT d.saved,json_extract(s.recipients,'$[0]'),r.accepted
             FROM local_drafts d JOIN submissions s USING(a,id)
             JOIN receipts r USING(a,mid) WHERE d.a=? AND d.id=?",
            params![a, draft],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let text: Value = serde_json::from_str(&saved).map_err(storage)?;
        let id = format!("smtp-{}", auth::random()?);
        self.db.execute(
            "INSERT INTO headers VALUES(?,?,?,?,?,0,json_array('SENT'))",
            params![a, id, received, sender, field(&text, "subject")?],
        )?;
        self.db
            .execute("INSERT INTO local_sent VALUES(?,?)", params![a, id])?;
        self.db.execute(
            "INSERT INTO reply_headers VALUES(?,?,?,?)",
            params![
                a,
                id,
                field(&text, "recipient")?,
                text["cc"].as_str().unwrap_or_default()
            ],
        )?;
        self.db.execute(
            "INSERT INTO parts VALUES(?,?,0,?)",
            params![a, id, field(&text, "body")?.as_bytes()],
        )?;
        let mut files = vec![];
        for (i, f) in text["files"]
            .as_array()
            .ok_or(Error::Storage)?
            .iter()
            .enumerate()
        {
            let part = i + 1;
            if self.db.execute(
                "INSERT INTO parts SELECT a,?,?,data FROM draft_files
                  WHERE a=? AND id=? AND token=?",
                params![id, part, a, draft, field(f, "token")?],
            )? != 1
            {
                return Err(Error::Storage);
            }
            files.push(json!({"part":part,"name":f["name"],"size":f["size"]}));
        }
        self.db.execute(
            "INSERT INTO manifests VALUES(?,?,?,0)",
            params![a, id, json!(files).to_string()],
        )?;
        Ok(id)
    }
    #[cfg(test)]
    fn reconcile_submission(
        &self,
        a: &str,
        id: &str,
        revision: i64,
        receipt: Option<String>,
    ) -> Result<Value> {
        match receipt {
            Some(receipt) => self.accept(a, id, revision, &receipt),
            None => Ok(json!({"id":id,"revision":revision,"submission":"uncertain"})),
        }
    }

    fn accept(&self, a: &str, id: &str, revision: i64, receipt: &str) -> Result<Value> {
        let tx = self.db.unchecked_transaction()?;
        self.stage_accept(&tx, a, id, revision, receipt)?;
        tx.commit()?;
        Ok(json!({"id":id,"revision":revision,"submission":"accepted"}))
    }

    fn stage_accept(
        &self,
        tx: &rusqlite::Transaction<'_>,
        a: &str,
        id: &str,
        revision: i64,
        receipt: &str,
    ) -> Result<()> {
        if tx.execute(
            "INSERT INTO receipts SELECT a,mid,?,unixepoch(),id FROM submissions
             WHERE a=? AND id=? AND revision=? AND state='uncertain'",
            params![receipt, a, id, revision],
        )? != 1
        {
            return Err(Error::Stale);
        }
        // Direct acceptance and Check Sent share this commit. The profile-local
        // sequence identifies the event. The receipt owns its timestamp and
        // remote ID. Preserve the original generation even after reauthorization.
        if tx.execute(
            "INSERT INTO after_send(a,mid,revision,generation)
             SELECT a,mid,revision,generation FROM submissions WHERE a=? AND id=?",
            params![a, id],
        )? != 1
        {
            return Err(Error::Storage);
        }
        let mut anchor = receipt.to_owned();
        // SMTP acceptance does not guarantee a provider Sent copy. Archive the
        // exact payload and private envelope before deleting the local draft.
        if matches!(self.account(a)?, Some((Config::Imap { .. }, _, _))) {
            tx.execute(
                "INSERT INTO smtp_copies SELECT a,mid,raw,recipients FROM submissions WHERE a=? AND id=?",
                params![a, id],
            )?;
            anchor = self.index_smtp_copy(a, id)?;
            // A Check Sent receipt already identifies a server copy. Only
            // direct SMTP acceptance uses the original Message-ID as receipt.
            tx.execute(
                "INSERT INTO sent_jobs(a,mid,state,due)
                 SELECT s.a,s.mid,'pending',unixepoch() FROM submissions s
                 JOIN imap_filing f USING(a,generation)
                 WHERE s.a=? AND s.id=? AND s.mid=?",
                params![a, id, receipt],
            )?;
        }
        tx.execute(
            "INSERT INTO sent_actions SELECT s.a,s.mid,?,q.action FROM submissions s
            JOIN queued_actions q USING(a,id) WHERE s.a=? AND s.id=?",
            params![anchor, a, id],
        )?;
        self.track_acceptance(a, id, &anchor)?;
        tx.execute("DELETE FROM submissions WHERE a=? AND id=?", params![a, id])?;
        if tx.execute(
            "DELETE FROM local_drafts WHERE a=? AND id=? AND revision=?",
            params![a, id, revision],
        )? != 1
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Profile, Value) {
        let p = sync::fixtures::profile();
        p.access("a", true).unwrap();
        p.db.execute(
            "UPDATE accounts SET identity='lab@example.invalid' WHERE alias='a'",
            [],
        )
        .unwrap();
        p.configure_sender(
            "a",
            &json!({"generation":p.generation("a").unwrap(),"address":"lab@example.invalid"}),
        )
        .unwrap();
        let v = json!({"generation":p.generation("a").unwrap(),"action":"queue","id":"draft","sender":"lab@example.invalid","revision":0,
            "content":{"format":"plain","recipient":"Test <to@example.invalid>","cc":"cc@example.invalid","bcc":"blind@example.invalid","subject":"Résumé","body":"Hello"}});
        (p, v)
    }
    #[test]
    fn release_upgrade_holds_test_mail_once_and_preserves_uncertain_delivery() {
        let (p, mut draft) = setup();
        p.db.pragma_update(None, "user_version", 0).unwrap();
        for id in ["queued", "uncertain", "checking", "scheduled"] {
            draft["id"] = json!(id);
            if id == "scheduled" {
                draft["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
            }
            p.draft("a", &draft).unwrap();
        }
        p.db.execute("UPDATE submissions SET state=id,due=0", [])
            .unwrap();
        migrate_release_outbox(&p.db).unwrap();
        assert!(p.due_schedules().unwrap().is_empty());
        for id in ["queued", "checking", "scheduled"] {
            assert_eq!(
                p.submission_state("a", id).unwrap().as_deref(),
                Some("held")
            );
        }
        assert_eq!(
            p.submission_state("a", "uncertain").unwrap().as_deref(),
            Some("uncertain")
        );
        draft["id"] = json!("new");
        p.draft("a", &draft).unwrap();
        p.db.execute("UPDATE submissions SET due=0 WHERE id='new'", [])
            .unwrap();
        migrate_release_outbox(&p.db).unwrap();
        assert_eq!(
            p.due_schedules().unwrap(),
            vec![("a".into(), "new".into(), 1)]
        );
    }

    #[test]
    fn only_accepted_visible_nonself_recipients_are_tracked() {
        let (p, mut draft) = setup();
        let count = || {
            p.db.query_row("SELECT count(*) FROM follow_up_contacts", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
        };
        let mut rule = json!({"action":"automatic-follow-ups","generation":draft["generation"],"enabled":true,"time":"09:00","cancel":true,"scope":Plugin::connected_automation_scope()});
        p.manage("a", &rule).unwrap();
        draft["content"]["cc"] = json!("lab@example.invalid, cc@example.invalid");
        p.draft("a", &draft).unwrap();
        assert_eq!(count(), 0);
        p.dispatch_once("a", "draft", 1, || Ok("synthetic".into()))
            .unwrap();
        assert_eq!(count(), 2);
        let mut stmt =
            p.db.prepare("SELECT contact FROM follow_up_contacts ORDER BY contact")
                .unwrap();
        let addresses = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(addresses, ["cc@example.invalid", "to@example.invalid"]);
        rule["enabled"] = json!(false);
        p.manage("a", &rule).unwrap();
        assert_eq!(count(), 0);
    }

    #[test]
    fn connected_auto_retries_and_waits_for_each_matching_reply() {
        let (mut p, draft) = setup();
        let rule = json!({"action":"automatic-follow-ups","generation":draft["generation"],"enabled":true,"time":"13:30","cancel":true,"scope":Plugin::connected_automation_scope()});
        p.manage("a", &rule).unwrap();
        p.draft("a", &draft).unwrap();
        p.dispatch_once("a", "draft", 1, || Ok("sent".into()))
            .unwrap();
        let (mid, accepted): (String, i64) =
            p.db.query_row("SELECT mid,accepted FROM receipts", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let mut first = sync::fixtures::complete("Résumé");
        first.0[0].as_mut().unwrap().rows[0].id = "sent".into();
        p.pull("a", &mut first).unwrap();
        let list = |p: &Profile| p.browse("*", 0, "follow-ups", "", false).unwrap();
        p.reminder = Some(|_| None);
        p.deliver_follow_ups().unwrap();
        assert_eq!(list(&p)["total"], 0);
        p.reminder = Some(|input| {
            assert!(!input.contains("blind@") && !input.contains("Hello"));
            let input: Value = serde_json::from_str(input).unwrap();
            let mail = &input["mail"];
            let sent = input["sent"] == true;
            let contact = if sent { &mail["to"][0] } else { &mail["from"] };
            Some(json!([{"contact":contact,"account":mail["account"],"thread":mail["thread"],"done":!sent,"cancel":true}]).to_string())
        });
        p.deliver_follow_ups().unwrap();
        let page = list(&p);
        assert_eq!(page["total"], 1);
        let due =
            chrono::DateTime::from_timestamp(page["headers"][0]["reminder"].as_i64().unwrap(), 0)
                .unwrap()
                .with_timezone(&chrono::Local);
        assert_eq!(due.format("%H:%M").to_string(), "13:30");
        for (id, from, reference, count) in [
            ("wrong", "other", &mid, 1),
            ("other", "cc", &"unrelated".to_string(), 1),
            ("one", "cc", &mid, 1),
            ("two", "to", &mid, 0),
        ] {
            let mut page = sync::fixtures::complete("Re: Résumé");
            let h = &mut page.0[0].as_mut().unwrap().rows[0];
            h.id = id.into();
            h.sender = format!("Reply <{from}@example.invalid>");
            h.references = reference.clone();
            h.received = accepted + 60;
            h.unread = false;
            p.pull("a", &mut page).unwrap();
            p.deliver_follow_ups().unwrap();
            assert_eq!(list(&p)["total"], count, "{id}");
            assert_eq!(
                p.browse("*", 0, "waiting-for", "", false).unwrap()["total"],
                count,
                "{id}"
            );
            assert_eq!(
                p.db.query_row(
                    "SELECT count(*) FROM reminder_history WHERE by_reply AND id='sent'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                1 - count
            );
        }
    }

    #[test]
    #[ignore = "requires the built plunderd Follow-ups worker"]
    fn smtp_connected_follow_ups_built_worker() {
        use std::io::Write;
        let (mut p, mut draft) = setup();
        p.db.execute(
            "UPDATE accounts SET config=? WHERE alias='a'",
            [
                json!({"Imap":{"host":"imap.example.invalid","port":993,"user":"test"}})
                    .to_string(),
            ],
        )
        .unwrap();
        p.reminder = Some(|input| {
            use std::process::{Command, Stdio};
            let mut worker = Command::new(std::env::var_os("PLUNDER_TEST_GUARD_BIN").unwrap())
                .env_clear()
                .arg("--follow-ups-worker")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            worker
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            let output = worker.wait_with_output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).ok()
        });
        let mut rule = json!({"action":"automatic-follow-ups","generation":draft["generation"],"enabled":true,"time":"09:00","cancel":true,"scope":Plugin::connected_automation_scope()});
        p.manage("a", &rule).unwrap();
        draft["content"]["cc"] = json!("");
        p.draft("a", &draft).unwrap();
        p.dispatch_once("a", "draft", 1, || Ok("accepted".into()))
            .unwrap();
        p.deliver_follow_ups().unwrap();
        let list = || p.browse("*", 0, "follow-ups", "", false).unwrap();
        assert_eq!(list()["total"], 1);
        assert_eq!(
            list()["headers"][0]["id"],
            p.browse("a", 0, "sent", "", false).unwrap()["headers"][0]["id"]
        );
        rule["cancel"] = json!(false);
        p.manage("a", &rule).unwrap();
        let (mid, accepted): (String, i64) =
            p.db.query_row("SELECT mid,accepted FROM receipts", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let h = sync::Header {
            sender: "to@example.invalid".into(),
            references: mid,
            received: accepted + 1,
            ..Default::default()
        };
        p.observe_follow_up("b", &h, true).unwrap();
        p.observe_follow_up("a", &h, false).unwrap();
        p.deliver_follow_ups().unwrap();
        assert_eq!(list()["total"], 1);
        p.observe_follow_up("a", &h, true).unwrap();
        p.deliver_follow_ups().unwrap();
        assert_eq!(list()["total"], 0);
    }

    fn approve_both(p: &Profile, draft: &Value) {
        for plugin in Plugin::SEND_GUARDS {
            p.manage(
                "a",
                &json!({"action":"send-guard", "plugin":plugin.id(),
                "generation":draft["generation"], "expectedApproval":null, "required":true,
                "permissions":plugin.permissions()}),
            )
            .unwrap();
        }
    }

    #[test]
    fn independent_guards_require_every_allow_before_transport() {
        for (subject, expected, outcomes) in [
            ("Agenda", "accepted", ["allow", "allow"]),
            ("Agenda {{date}}", "held", ["allow", "cancel"]),
            (" ", "subject-required", ["cancel", "skipped"]),
            ("Offline", "held", ["allow", "unavailable"]),
        ] {
            let (mut p, mut draft) = setup();
            approve_both(&p, &draft);
            p.guards
                .insert(Plugin::Subject, |s| Some(!s.trim().is_empty()));
            if subject != "Offline" {
                p.guards
                    .insert(Plugin::Placeholders, |s| Some(!s.contains("{{")));
            }
            assert_eq!(
                p.send_setup_report("a").unwrap()["guardVerified"],
                subject != "Offline"
            );
            draft["content"]["subject"] = json!(subject);
            p.draft("a", &draft).unwrap();
            let mut calls = 0;
            let result = p
                .dispatch_once("a", "draft", 1, || {
                    calls += 1;
                    Ok("synthetic".into())
                })
                .unwrap();
            assert_eq!(result["submission"], expected);
            assert_eq!(calls, usize::from(expected == "accepted"));
            let summary = p.guard_summary("a").unwrap();
            assert_ne!(summary[0]["approval"], summary[1]["approval"]);
            for (guard, outcome) in summary.iter().zip(outcomes) {
                assert_eq!(
                    guard["lastDecision"],
                    json!({"revision":1,"outcome":outcome})
                );
            }
        }
    }

    #[test]
    fn independent_guards_revocation_during_check_prevents_next_disclosure() {
        let (p, draft) = setup();
        approve_both(&p, &draft);
        p.draft("a", &draft).unwrap();
        let summary = p.guard_summary("a").unwrap();
        let mut revoke = json!({"action":"send-guard","plugin":Plugin::Placeholders.id(),
            "generation":draft["generation"],"required":false,"expectedApproval":summary[0]["approval"]});
        assert_eq!(p.manage("a", &revoke), Err(Error::Stale));
        revoke["expectedApproval"] = summary[1]["approval"].clone();
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions WHERE a='a'", [], |r| r.get(0))
                .unwrap();
        let outcome = p.claim("a", "draft", 1, &mid, |plugin, _| {
            assert_eq!(plugin, Plugin::Subject);
            p.manage("a", &revoke).unwrap();
            Some(true)
        });
        assert_eq!(outcome, Err(Error::Stale));
        assert_eq!(
            p.submission_state("a", "draft").unwrap().as_deref(),
            Some("held")
        );
        let after = p.guard_summary("a").unwrap();
        assert_eq!(after[0]["approval"], summary[0]["approval"]);
        assert_eq!(after[1]["status"], "off");
    }

    #[test]
    #[ignore = "requires the built plunderd workers"]
    fn independent_guards_built_workers() {
        for (subject, expected) in [
            ("Agenda", "accepted"),
            ("{{name}}", "held"),
            (" ", "subject-required"),
        ] {
            let (mut p, mut draft) = setup();
            approve_both(&p, &draft);
            p.guards.insert(Plugin::Subject, built_guard);
            p.guards.insert(Plugin::Placeholders, |s| {
                built_worker("--placeholders-worker", s)
            });
            draft["content"]["subject"] = json!(subject);
            p.draft("a", &draft).unwrap();
            let result = p
                .dispatch_once("a", "draft", 1, || {
                    assert_eq!(expected, "accepted");
                    Ok("fake receipt".into())
                })
                .unwrap();
            assert_eq!(result["submission"], expected);
        }
    }

    #[test]
    fn sender_confirmation_binds_the_reviewed_list() {
        let (p, mut v) = setup();
        v["action"] = json!("sender");
        v["expectedSenders"] = json!([]);
        v["address"] = json!("lab@example.invalid");
        assert_eq!(p.manage("a", &v), Err(Error::Stale));
        v["expectedSenders"] = json!(p.identities("a").unwrap());
        v["disable"] = json!(true);
        p.db.execute(
            "INSERT INTO sender_aliases VALUES('a','other@example.invalid')",
            [],
        )
        .unwrap();
        assert_eq!(p.manage("a", &v), Err(Error::Stale));
        assert_eq!(p.identities("a").unwrap().len(), 2);
        v["expectedSenders"] = json!(p.identities("a").unwrap());
        p.manage("a", &v).unwrap();
        assert!(p.identities("a").unwrap().is_empty());
    }

    #[test]
    fn smtp_probe_must_still_own_the_account_before_storing_credentials() {
        for reply in [Ok(()), Err(Error::Authorization)] {
            let (p, mut v) = setup();
            let config = Config::Imap {
                host: "imap.invalid".into(),
                port: 993,
                user: "lab".into(),
            };
            p.db.execute(
                "UPDATE accounts SET config=? WHERE alias='a'",
                [json!(config).to_string()],
            )
            .unwrap();
            v["address"] = json!("lab@example.invalid");
            v["host"] = json!("smtp.invalid");
            v["login"] = json!("lab");
            v["secret"] = json!("synthetic");
            let result = p.configure_sender_with("a", &v, |_, _, _| {
                p.access("a", true).unwrap();
                reply
            });
            assert_eq!(result, Err(Error::Stale));
            assert!(p.identities("a").unwrap().is_empty());
        }
    }

    #[test]
    fn connected_default_identity_tracks_enabled_aliases() {
        let (p, _) = setup();
        let alias = "studio@example.invalid";
        let change = json!({"action":"writing","generation":p.generation("a").unwrap(),
            "defaultFrom":alias,"warn":true,"format":"plain","undo":10,"revision":0});
        assert_eq!(p.manage("a", &change), Err(Error::Stale));
        p.db.execute("INSERT INTO sender_aliases VALUES('a',?)", [alias])
            .unwrap();
        p.manage("a", &change).unwrap();
        assert_eq!(p.writing("a").unwrap()["defaultFrom"], alias);
        assert!(p.writing("b").unwrap()["defaultFrom"].is_null());
        p.db.execute("DELETE FROM sender_aliases WHERE a='a'", [])
            .unwrap();
        assert!(p.writing("a").unwrap()["defaultFrom"].is_null());
    }

    #[test]
    fn pending_preserves_removed_envelope_sender_without_a_saved_identity() {
        let (p, mut v) = setup();
        let alias = "alias@example.invalid";
        p.db.execute("INSERT INTO sender_aliases VALUES('a',?)", [alias])
            .unwrap();
        v["sender"] = json!(alias);
        p.draft("a", &v).unwrap();
        p.db.execute("DELETE FROM sender_aliases WHERE a='a'", [])
            .unwrap();
        v["revision"] = json!(1);
        v["action"] = json!("open");
        let opened = p.draft("a", &v).unwrap();
        assert_eq!(opened["content"]["identity"], alias);
        assert_eq!(opened["submission"], "held");
        assert_eq!(p.sender("a").unwrap().unwrap(), "lab@example.invalid");
        v["action"] = json!("dispatch");
        v["now"] = json!(true);
        v["sender"] = json!("lab@example.invalid");
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
    }

    #[test]
    fn local_actions_wait_for_acceptance_and_run_only_once() {
        for action in ["Travel", "day"] {
            let (p, mut v) = setup();
            v["afterSend"] = json!(action);
            p.draft("a", &v).unwrap();
            p.draft("a",&json!({"action":"undo-send","generation":v["generation"],"revision":1,"id":"draft"})).unwrap();
            assert_eq!(
                p.db.query_row("SELECT count(*) FROM queued_actions", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
            v["revision"] = json!(1);
            p.draft("a", &v).unwrap();
            p.dispatch_once("a", "draft", 2, || Ok("sent".into()))
                .unwrap();
            p.apply_sent_actions().unwrap();
            let mut page = sync::fixtures::complete("Test");
            let row = &mut page.0[0].as_mut().unwrap().rows[0];
            row.id = "sent".into();
            row.labels = vec!["SENT".into()];
            p.pull("a", &mut page).unwrap();
            let folder = if action == "day" {
                "follow-ups"
            } else {
                "label:Travel"
            };
            let count = || p.browse("*", 0, folder, "", false).unwrap()["total"].clone();
            assert_eq!(count(), 0);
            p.apply_sent_actions().unwrap();
            assert_eq!(count(), 1);
            p.db.execute_batch("DELETE FROM local_labels;DELETE FROM follow_up_reminders;")
                .unwrap();
            p.apply_sent_actions().unwrap();
            assert_eq!(count(), 0);
        }
    }

    #[test]
    fn recurring_schedules_commit_together_and_reject_replay() {
        let (p, mut v) = setup();
        let at = chrono::Utc::now().timestamp() + 3600;
        v["scheduleAt"] = json!(at);
        v["repeatAt"] = json!([at + 86400, at + 86400]);
        assert_eq!(p.draft("a", &v), Err(Error::Invalid));
        assert_eq!(p.pending_count("a").unwrap(), 0);
        assert_eq!(p.draft_count("a").unwrap(), 0);
        v["repeatAt"] = json!([at + 86400, at + 172800]);
        p.draft("a", &v).unwrap();
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        assert_eq!(p.pending_count("a").unwrap(), 3);
        let list = p
            .draft("*", &json!({"action":"list","pending":true}))
            .unwrap();
        let rows = list["headers"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for row in rows {
            assert_eq!(row["seriesTotal"], 3);
            assert_eq!(
                row["scheduleAt"],
                at + (row["position"].as_i64().unwrap() - 1) * 86400
            );
        }
        assert_eq!(p.draft_count("a").unwrap(), 3);
        assert!(p.due_schedules().unwrap().is_empty());
        assert_eq!(
            p.db.query_row(
                "SELECT count(DISTINCT mid) FROM submissions JOIN schedule_series USING(a,id)",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            3
        );
    }

    #[test]
    fn cancel_remaining_series_leaves_claimed_sends_and_saved_drafts() {
        let (p, mut v) = setup();
        let at = chrono::Utc::now().timestamp() + 3600;
        v["scheduleAt"] = json!(at);
        v["repeatAt"] = json!([at + 86400, at + 172800]);
        assert_eq!(p.draft("a", &v).unwrap()["series"], true);
        v["action"] = json!("open");
        v["revision"] = json!(1);
        assert_eq!(p.draft("a", &v).unwrap()["series"], true);
        p.db.execute(
            "UPDATE submissions SET state='uncertain' WHERE due=?",
            [at + 86400],
        )
        .unwrap();
        v["action"] = json!("cancel-series");
        assert_eq!(p.draft("a", &v).unwrap()["canceled"], 2);
        assert_eq!(p.pending_count("a").unwrap(), 1);
        assert_eq!(p.draft_count("a").unwrap(), 3);
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
    }

    #[test]
    fn schedules_are_cancelable_and_never_dispatched_early_or_replayed() {
        let (p, mut v) = setup();
        v["scheduleAt"] = json!(1);
        assert_eq!(p.draft("a", &v), Err(Error::Invalid));
        let at = chrono::Utc::now().timestamp() + 3600;
        v["scheduleAt"] = json!(at);
        assert_eq!(p.draft("a", &v).unwrap()["submission"], "scheduled");
        assert!(p.due_schedules().unwrap().is_empty());
        v["revision"] = json!(1);
        v["action"] = json!("open");
        assert_eq!(p.draft("a", &v).unwrap()["scheduleAt"], at);
        v["action"] = json!("dispatch");
        v["now"] = json!(true);
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        assert_eq!(
            p.dispatch_once("a", "draft", 1, || panic!()),
            Err(Error::Stale)
        );
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        v["action"] = json!("queue");
        p.draft("a", &v).unwrap();
        p.db.execute("UPDATE submissions SET due=0", []).unwrap();
        assert_eq!(
            p.due_schedules().unwrap(),
            vec![("a".into(), "draft".into(), 2)]
        );
        p.dispatch_once("a", "draft", 2, || Err(Error::Offline))
            .unwrap();
        assert!(p.due_schedules().unwrap().is_empty());
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!()),
            Err(Error::Stale)
        );
    }

    #[test]
    fn removing_one_alias_holds_only_its_unsent_work() {
        let (p, mut v) = setup();
        let alias = "alias@example.invalid";
        p.db.execute("INSERT INTO sender_aliases VALUES('a',?)", [alias])
            .unwrap();
        v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
        p.draft("a", &v).unwrap();
        v["sender"] = json!(alias);
        for id in ["later", "in-flight"] {
            v["id"] = json!(id);
            p.draft("a", &v).unwrap();
        }
        p.db.execute_batch(
            "UPDATE submissions SET state='uncertain' WHERE id='in-flight';
            DELETE FROM sender_aliases WHERE a='a'",
        )
        .unwrap();
        p.db.execute("INSERT INTO sender_aliases VALUES('a',?)", [alias])
            .unwrap();
        p.db.execute("UPDATE submissions SET due=0", []).unwrap();
        assert_eq!(
            p.due_schedules().unwrap(),
            vec![("a".into(), "draft".into(), 1)]
        );
        assert_eq!(
            p.submission_state("a", "later").unwrap().as_deref(),
            Some("held")
        );
        assert_eq!(
            p.submission_state("a", "in-flight").unwrap().as_deref(),
            Some("uncertain")
        );
    }

    #[test]
    fn overdue_schedule_with_missing_sender_requires_review_after_restoration() {
        let (p, mut v) = setup();
        v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
        p.draft("a", &v).unwrap();
        p.db.execute_batch(
            // Simulate a legacy schedule from before sender-change triggers.
            "UPDATE senders SET address='other@example.invalid';
            UPDATE submissions SET due=0,state='scheduled'",
        )
        .unwrap();
        assert!(p.due_schedules().unwrap().is_empty());
        assert_eq!(
            p.submission_state("a", "draft").unwrap().as_deref(),
            Some("held")
        );
        p.db.execute("UPDATE senders SET address='lab@example.invalid'", [])
            .unwrap();
        assert!(p.due_schedules().unwrap().is_empty());
        assert_eq!(
            p.dispatch_once("a", "draft", 1, || panic!()),
            Err(Error::Stale)
        );
        v["action"] = json!("undo-send");
        v["revision"] = json!(1);
        p.draft("a", &v).unwrap();
        v["action"] = json!("open");
        assert_eq!(p.draft("a", &v).unwrap()["content"]["body"], "Hello");
    }

    #[test]
    fn a_due_schedule_cannot_outlive_its_grant_or_trigger_an_ordinary_queue() {
        let (p, mut v) = setup();
        p.draft("a", &v).unwrap();
        v["id"] = json!("later");
        v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
        p.draft("a", &v).unwrap();
        p.db.execute("UPDATE submissions SET due=0", []).unwrap();
        assert_eq!(
            p.due_schedules().unwrap(),
            vec![("a".into(), "later".into(), 1)]
        );
        p.access("a", false).unwrap();
        assert!(p.due_schedules().unwrap().is_empty());
        assert_eq!(
            p.dispatch_once("a", "later", 1, || panic!()),
            Err(Error::Stale)
        );
        assert_eq!(p.pending_count("a").unwrap(), 2);
    }

    #[test]
    fn final_claim_rechecks_permissions_and_draft_after_queue_or_schedule() {
        for scheduled in [false, true] {
            for change in [
                "UPDATE accounts SET status='revoked'",
                "UPDATE accounts SET status='disconnected'",
                "DELETE FROM edit_grants",
                "UPDATE senders SET address='other@example.invalid'",
                "UPDATE local_drafts SET revision=revision+1",
                "UPDATE local_drafts SET recovery=saved",
            ] {
                let (p, mut v) = setup();
                if scheduled {
                    v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
                }
                p.draft("a", &v).unwrap();
                p.db.execute("UPDATE submissions SET due=0", []).unwrap();
                // Simulate a change after selection, before the durable dispatch fence.
                p.db.execute(change, []).unwrap();
                assert_eq!(
                    p.dispatch_once("a", "draft", 1, || panic!("transport after {change}")),
                    Err(Error::Stale)
                );
                let expected = if change == "DELETE FROM edit_grants"
                    || change.starts_with("UPDATE senders")
                {
                    "held"
                } else if scheduled {
                    "scheduled"
                } else {
                    "queued"
                };
                assert_eq!(
                    p.submission_state("a", "draft").unwrap().as_deref(),
                    Some(expected)
                );
                p.submission("a", "draft", &json!({"action":"undo-send","revision":1}))
                    .unwrap();
                assert_eq!(p.pending_count("a").unwrap(), 0);
                let saved: String =
                    p.db.query_row("SELECT saved FROM local_drafts", [], |r| r.get(0))
                        .unwrap();
                assert_eq!(
                    serde_json::from_str::<Value>(&saved).unwrap()["body"],
                    "Hello"
                );
            }
        }
    }

    #[test]
    fn missing_or_obsolete_consent_never_downgrades_a_required_check() {
        for legacy in [true, false] {
            let (mut p, v) = setup();
            let policy = json!({"action":"subject-check","generation":v["generation"],
                "required":true,"permissions":["mail.headers","send.cancel"]});
            p.manage("a", &policy).unwrap();
            assert_eq!(p.subject_policy("a").unwrap(), "required");
            p.draft("a", &v).unwrap();
            if legacy {
                p.db.execute("DELETE FROM subject_approvals", []).unwrap();
            } else {
                p.db.execute("UPDATE subject_approvals SET scope='old'", [])
                    .unwrap();
            }
            assert_eq!(p.subject_policy("a").unwrap(), "review");
            p.guards
                .insert(Plugin::Subject, |_| panic!("disclosed without consent"));
            assert_eq!(
                p.dispatch_once("a", "draft", 1, || panic!("transport"))
                    .unwrap()["submission"],
                "held"
            );
            p.manage("a", &policy).unwrap();
            assert_eq!(p.subject_policy("a").unwrap(), "required");
            assert_eq!(
                p.submission_state("a", "draft").unwrap().as_deref(),
                Some("held")
            );
        }
    }

    #[test]
    fn replacing_approval_holds_existing_schedules_and_inflight_checks() {
        let (p, mut v) = setup();
        let policy = json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers","send.cancel"]});
        p.manage("a", &policy).unwrap();
        p.draft("a", &v).unwrap();
        v["id"] = json!("later");
        v["scheduleAt"] = json!(chrono::Utc::now().timestamp() + 3600);
        p.draft("a", &v).unwrap();
        let mid: String =
            p.db.query_row("SELECT mid FROM submissions WHERE id='draft'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            p.claim("a", "draft", 1, &mid, |_, _| {
                p.manage("a", &policy).unwrap();
                Some(true)
            }),
            Err(Error::Stale)
        );
        for id in ["draft", "later"] {
            assert_eq!(
                p.submission_state("a", id).unwrap().as_deref(),
                Some("held")
            );
        }
    }

    #[test]
    fn old_dialog_cannot_revoke_a_replacement_guard() {
        let (p, v) = setup();
        let mut policy = json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers","send.cancel"]});
        p.manage("a", &policy).unwrap();
        let original = p.subject_status("a").unwrap().1;
        p.manage("a", &policy).unwrap();
        policy["required"] = json!(false);
        assert_eq!(p.manage("a", &policy), Err(Error::Stale));
        policy["expectedApproval"] = json!(original);
        assert_eq!(p.manage("a", &policy), Err(Error::Stale));
        assert_eq!(p.subject_policy("a").unwrap(), "required");
    }

    #[test]
    fn subject_grants_are_scoped_and_revocation_never_releases_queued_mail() {
        let (mut p, mut v) = setup();
        let mut grant = json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers"]});
        assert_eq!(p.manage("a", &grant), Err(Error::Authorization));
        grant["permissions"] = json!(["mail.headers", "send.cancel"]);
        p.manage("a", &grant).unwrap();
        assert_eq!(p.subject_policy("b").unwrap(), "off");
        p.draft("a", &v).unwrap();
        grant["required"] = json!(false);
        grant["expectedApproval"] = json!(p.subject_status("a").unwrap().1);
        p.manage("a", &grant).unwrap();
        grant["required"] = json!(true);
        grant["expectedApproval"] = Value::Null;
        p.manage("a", &grant).unwrap();
        assert_eq!(
            p.submission_state("a", "draft").unwrap().as_deref(),
            Some("held")
        );
        p.guards
            .insert(Plugin::Subject, |_| panic!("revoked approval"));
        assert_eq!(
            p.dispatch_once("a", "draft", 1, || panic!()),
            Err(Error::Stale)
        );
        p.access("a", true).unwrap();
        assert_eq!(p.manage("a", &grant), Err(Error::Stale));
        assert_eq!(p.subject_policy("a").unwrap(), "review");
        p.configure_sender(
            "a",
            &json!({"generation":p.generation("a").unwrap(),"address":"lab@example.invalid"}),
        )
        .unwrap();
        v["generation"] = json!(p.generation("a").unwrap());
        v["id"] = json!("other");
        p.draft("a", &v).unwrap();
        assert_eq!(
            p.dispatch_once("a", "other", 1, || panic!()).unwrap()["submission"],
            "held"
        );
    }

    #[test]
    fn setup_report_probes_only_fixed_subjects_and_never_dispatches() {
        let (mut p, v) = setup();
        p.guards.insert(Plugin::Subject, |_| panic!("no consent"));
        assert_eq!(
            p.send_setup_report("a").unwrap()["readyForControlledTest"],
            false
        );
        p.manage(
            "a",
            &json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers","send.cancel"]}),
        )
        .unwrap();
        p.guards.insert(Plugin::Subject, |_| None);
        assert_eq!(
            p.send_setup_report("a").unwrap()["readyForControlledTest"],
            false
        );
        p.guards.insert(Plugin::Subject, |s| match s {
            "Synthetic check" => Some(true),
            " " => Some(false),
            _ => panic!("private input"),
        });
        let report = p.send_setup_report("a").unwrap();
        assert_eq!(report["readyForControlledTest"], true);
        assert!(!report.to_string().contains('@'));
        p.draft("a", &v).unwrap();
        assert_eq!(
            p.send_setup_report("a").unwrap()["readyForControlledTest"],
            false
        );
        assert_eq!(
            p.submission_state("a", "draft").unwrap().as_deref(),
            Some("queued")
        );
    }

    #[test]
    fn decision_history_is_bounded_and_distinguishes_cancellation_from_failure() {
        for (decision, outcome) in [
            (Some(true), "allow"),
            (Some(false), "cancel"),
            (None, "unavailable"),
        ] {
            let (p, v) = setup();
            p.manage(
                "a",
                &json!({"action":"subject-check","generation":v["generation"],
                "required":true,"permissions":["mail.headers","send.cancel"]}),
            )
            .unwrap();
            p.draft("a", &v).unwrap();
            p.db.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<100)
                INSERT INTO subject_decisions(a,revision,recorded,outcome) SELECT 'a',i,0,'review' FROM n").unwrap();
            let mid: String =
                p.db.query_row("SELECT mid FROM submissions", [], |r| r.get(0))
                    .unwrap();
            p.claim("a", "draft", 1, &mid, |_, _| decision).unwrap();
            let count: i64 =
                p.db.query_row("SELECT count(*) FROM subject_decisions", [], |r| r.get(0))
                    .unwrap();
            assert_eq!(count, 100);
            let recent: String =
                p.db.query_row(
                    "SELECT group_concat(outcome) FROM
                (SELECT outcome FROM subject_decisions ORDER BY seq DESC LIMIT 2)",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(recent, format!("{outcome},checking"));
        }
    }

    #[test]
    fn cancellation_checks_the_saved_subject_and_never_calls_transport() {
        let (mut p, mut v) = setup();
        v["content"]["subject"] = json!("   ");
        p.draft("a", &v).unwrap();
        p.manage(
            "a",
            &json!({"action":"subject-check","generation":v["generation"],
            "required":true,"permissions":["mail.headers","send.cancel"]}),
        )
        .unwrap();
        p.guards.insert(Plugin::Subject, |subject| {
            assert_eq!(subject, "   ");
            Some(false)
        });
        assert_eq!(
            p.dispatch_once("a", "draft", 1, || panic!()).unwrap()["submission"],
            "subject-required"
        );
        assert_eq!(
            p.dispatch_once("a", "draft", 1, || panic!()),
            Err(Error::Stale)
        );
    }

    #[test]
    fn sender_selection_is_durable_scoped_and_revocable() {
        let (p, mut v) = setup();
        let alias = "alias@example.invalid";
        assert_eq!(
            p.configure_sender(
                "a",
                &json!({"generation":p.generation("a").unwrap(),"address":"lab@example.invalid,alias@example.invalid"})
            ),
            Err(Error::Authorization)
        );
        p.db.execute("INSERT INTO sender_aliases VALUES('a',?)", [alias])
            .unwrap();
        assert!(p.identities("b").unwrap().is_empty());
        v["content"]["identity"] = json!(alias);
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        v["sender"] = json!(alias);
        p.draft("a", &v).unwrap();
        v["revision"] = json!(1);
        v["action"] = json!("open");
        assert_eq!(p.draft("a", &v).unwrap()["content"]["identity"], alias);
        p.clear_sender("a").unwrap();
        v["action"] = json!("dispatch");
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        assert!(p.identities("a").unwrap().is_empty());
    }
    #[test]
    fn undo_requires_fresh_recipient_checks_and_replaces_the_envelope() {
        let (p, mut v) = setup();
        p.draft("a", &v).unwrap();
        v["revision"] = json!(1);
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        v["action"] = json!("queue");
        v["content"]["recipient"] = json!("new@example.invalid");
        for (field, invalid) in [
            ("recipient", ""),
            ("cc", "NEW@example.invalid"),
            ("bcc", "CC@example.invalid"),
            ("bcc", "bad address"),
            ("cc", "\r\n"),
        ] {
            let mut bad = v.clone();
            bad["content"][field] = json!(invalid);
            assert_eq!(
                p.draft("a", &bad),
                Err(Error::Invalid),
                "{field}: {invalid:?}"
            );
        }
        v["content"]["cc"] = json!("");
        v["content"]["bcc"] = json!("hidden@example.invalid");
        p.draft("a", &v).unwrap();
        assert_eq!(
            p.dispatch_once("a", "draft", 1, || panic!()),
            Err(Error::Stale)
        );
        let envelope: String =
            p.db.query_row(
                "SELECT recipients FROM submissions WHERE revision=2",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let (_, mut targets): (String, Vec<String>) = serde_json::from_str(&envelope).unwrap();
        targets.sort();
        assert_eq!(targets, ["hidden@example.invalid", "new@example.invalid"]);
        p.dispatch_once("a", "draft", 2, || Ok("accepted".into()))
            .unwrap();
        let events: (i64, i64) =
            p.db.query_row("SELECT count(*), max(revision) FROM after_send", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(events, (1, 2));
    }
    #[test]
    fn invalid_recipients_undo_and_lost_acceptance_never_replay() {
        let (p, mut v) = setup();
        let mut bad = v.clone();
        bad["content"]["cc"] = json!("not a mailbox");
        assert!(p.draft("a", &bad).is_err());
        assert_eq!(p.draft_count("a").unwrap(), 0);
        p.draft("a", &v).unwrap();
        let list = p
            .draft("*", &json!({"action":"list","pending":true}))
            .unwrap();
        assert_eq!(list["headers"][0]["submission"], "queued");
        assert_eq!(list["total"], 1);
        v["revision"] = json!(1);
        v["action"] = json!("dispatch");
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        v["action"] = json!("undo-send");
        p.draft("a", &v).unwrap();
        v["action"] = json!("queue");
        p.draft("a", &v).unwrap();
        let raw: Vec<u8> =
            p.db.query_row("SELECT raw FROM submissions", [], |r| r.get(0))
                .unwrap();
        assert!(String::from_utf8_lossy(&raw).contains("Bcc: blind@example.invalid"));
        let result = p
            .dispatch_once("a", "draft", 2, || Err(Error::Offline))
            .unwrap();
        assert_eq!(result["submission"], "uncertain");
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!()),
            Err(Error::Stale)
        );
        v["revision"] = json!(2);
        v["action"] = json!("delete");
        assert_eq!(p.draft("a", &v), Err(Error::Stale));
        p.accept("a", "draft", 2, "accepted").unwrap();
        for action in ["save", "checkpoint", "queue"] {
            v["action"] = json!(action);
            v["revision"] = json!(0);
            assert_eq!(p.draft("a", &v), Err(Error::Stale));
        }
        assert_eq!(p.draft_count("a").unwrap(), 0);
        assert_eq!(
            p.dispatch_once("a", "draft", 2, || panic!()),
            Err(Error::Stale)
        );
    }
    #[test]
    fn smtp_sent_is_readable_offline_and_never_a_provider_target() {
        let (p, mut v) = setup();
        p.db.execute(
            "UPDATE accounts SET config=? WHERE alias='a'",
            [
                json!({"Imap":{"host":"imap.example.invalid","port":993,"user":"test"}})
                    .to_string(),
            ],
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("notes.txt");
        std::fs::write(&path, b"private fixture").unwrap();
        v["action"] = json!("attach");
        v["path"] = json!(path);
        let file = p.draft("a", &v).unwrap()["added"].clone();
        std::fs::remove_file(&path).unwrap();
        v["revision"] = json!(1);
        v["content"]["files"] = json!([file]);
        v["action"] = json!("queue");
        p.draft("a", &v).unwrap();
        assert_eq!(p.browse("*", 0, "sent", "", false).unwrap()["total"], 0);
        p.dispatch_once("a", "draft", 2, || Ok("accepted".into()))
            .unwrap();
        // A stale IMAP cursor must not turn local Sent into a remote UID.
        struct Reset(bool);
        impl sync::Source for Reset {
            fn needs_known_flags(&self) -> bool {
                true
            }
            fn missing(&mut self, _: &[String]) -> Result<Vec<String>> {
                panic!("local message sent to provider for reconciliation")
            }
            fn page(
                &mut self,
                _: &mut sync::State,
                known: &mut std::collections::HashMap<String, (bool, bool)>,
            ) -> Result<sync::Page> {
                assert!(known.is_empty());
                if !self.0 {
                    self.0 = true;
                    return Err(Error::Stale);
                }
                Ok(sync::Page {
                    done: true,
                    ..Default::default()
                })
            }
        }
        p.pull("a", &mut Reset(false)).unwrap();
        let page = p.browse("*", 0, "sent", "Hello", false).unwrap();
        assert_eq!(page["total"], 1);
        let row = &page["headers"][0];
        let id = row["id"].as_str().unwrap();
        assert_eq!(row["account"], "a");
        assert_eq!(row["subject"], "Résumé");
        assert_eq!(row["writable"], false);
        assert_eq!(row["attachment"], true);
        assert!(!page.to_string().contains("blind@example.invalid"));
        assert_eq!(p.browse("b", 0, "sent", "", false).unwrap()["total"], 0);
        assert_eq!(p.browse("*", 0, "inbox", "", false).unwrap()["total"], 0);
        assert_eq!(p.cached("a", id, 0).unwrap().unwrap(), b"Hello");
        assert_eq!(
            p.reply_context("a", id).unwrap(),
            (
                "to@example.invalid".into(),
                "cc@example.invalid".into(),
                None
            )
        );
        let generation = p.generation("a").unwrap();
        p.export_part(
            "a",
            &json!({"generation":generation,"id":id,"part":1,"path":path}),
        )
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"private fixture");
        assert_eq!(
            p.edit(
                "a",
                &json!({"generation":generation,"action":"star","ids":[id]})
            ),
            Err(Error::Stale)
        );
        p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
            .unwrap();
        assert_eq!(p.browse("*", 0, "sent", "", false).unwrap()["total"], 0);
        assert!(p.cached("a", id, 1).unwrap().is_none());
    }
    #[test]
    fn smtp_envelope_includes_hidden_recipient_without_exposing_header() {
        let (p, mut v) = setup();
        v["content"]["cc"] = json!("");
        p.db.execute(
            "UPDATE accounts SET config=? WHERE alias='a'",
            [
                json!({"Imap":{"host":"imap.example.invalid","port":993,"user":"test"}})
                    .to_string(),
            ],
        )
        .unwrap();
        p.draft("a", &v).unwrap();
        let (raw, envelope): (Vec<u8>, String) =
            p.db.query_row("SELECT raw,recipients FROM submissions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("blind@example.invalid"));
        assert!(envelope.contains("blind@example.invalid"));
        p.dispatch_once("a", "draft", 1, || Ok("synthetic".into()))
            .unwrap();
        let copy: (Vec<u8>, String) = p.db.query_row(
            "SELECT raw, recipients FROM smtp_copies JOIN receipts USING(a,mid) WHERE draft_id='draft'", [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(copy, (raw, envelope));
        assert_eq!(p.draft_count("a").unwrap(), 0);
    }
}

// Explicit integration tests only. Exercise the built worker with synthetic
// subjects on stdin, never a real account, inherited credentials or arguments.
#[cfg(test)]
fn built_placeholders(subject: &str) -> Option<bool> {
    built_worker("--placeholders-worker", subject)
}

#[cfg(test)]
fn built_guard(subject: &str) -> Option<bool> {
    built_worker("--subject-worker", subject)
}

#[cfg(test)]
fn built_worker(flag: &str, subject: &str) -> Option<bool> {
    use std::process::{Command, Stdio};
    let program = std::path::PathBuf::from(
        std::env::var_os("PLUNDER_TEST_GUARD_BIN")
            .expect("point PLUNDER_TEST_GUARD_BIN at the built plunderd"),
    );
    assert!(program.is_absolute());
    let mut child = Command::new(program)
        .env_clear()
        .arg(flag)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), subject).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    match output.stdout.as_slice() {
        b"allow" => Some(true),
        b"cancel" => Some(false),
        _ => panic!("invalid worker decision"),
    }
}

#[cfg(test)]
fn assert_events(p: &Profile, a: &str, mid: &str, count: i64) {
    let events: (i64, i64) =
        p.db.query_row(
            "SELECT count(*),count(CASE WHEN mid=? THEN 1 END) FROM after_send WHERE a=?",
            params![mid, a],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(events, (count, count));
}

#[cfg(test)]
mod smtp_tests;

#[cfg(test)]
mod web_tests;

#[cfg(test)]
mod after_send_tests;

#[cfg(test)]
mod delivery;
