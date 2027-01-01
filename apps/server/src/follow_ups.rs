//! One serial consumer for the reviewed sample accounts. Outstanding work lives
//! in the encrypted journal across worker and service restarts.
use super::Service;
use plunder_ipc::{AccountId, FollowUps, Reply};
use plunder_plugin_host::{Capability, Grant, Operation, Plugin};
use plunder_store::FollowUpJob;
use serde_json::{Value, json};
use std::{io, sync::Arc, time::Duration};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Worker {
    pub wake: Notify,
    cancel: Notify,
    cancel_personal: Notify,
}

impl Worker {
    fn cancellation(&self, account: AccountId) -> &Notify {
        match account {
            AccountId::Work => &self.cancel,
            AccountId::Personal => &self.cancel_personal,
        }
    }
}

fn valid_time(time: i64) -> bool {
    // After the sample clock and within the four-digit calendar.
    (1_798_454_700_001..253_402_300_800_000).contains(&time)
}

fn safe_mode() -> bool {
    std::env::var_os("PLUNDER_SAFE_MODE").is_some()
}

impl Service {
    pub fn watch_update(&self) -> io::Result<Value> {
        let store = self.mailbox()?;
        let mut update = store.latest().clone();
        update["draftChecksEnabled"] = json!(!safe_mode());
        let mut accounts = json!({});
        let mut rows = vec![];
        let mut sidebar = false;
        for account in [AccountId::Work, AccountId::Personal] {
            let mut prefs = store.follow_up_preferences_for(account)?;
            let paused = safe_mode() || store.follow_ups_paused_for(account)?;
            prefs["paused"] = json!(paused);
            if !paused && prefs["enabled"] == true {
                if account == AccountId::Work {
                    update["followUpsEnabled"] = prefs["options"]["action"].clone();
                }
                if prefs["options"]["sidebar"] == true {
                    sidebar = true;
                    if let Some(mut agenda) = store.agenda_for(account)? {
                        rows.append(agenda["rows"].as_array_mut().unwrap());
                    }
                    if account == AccountId::Work {
                        update["agenda"] = json!(store.agenda()?);
                    }
                }
            }
            accounts[account.as_str()] = prefs;
        }
        if sidebar {
            rows.sort_by_key(|r| r["time"].as_i64());
            update["followUpAgenda"] = json!({"rows":rows});
        }
        update["followUpPreferences"] = accounts["work"].clone();
        update["followUpAccounts"] = accounts;
        Ok(update)
    }

    pub fn follow_ups(&self, action: FollowUps) -> io::Result<Reply> {
        let mut store = self.mailbox()?;
        if safe_mode()
            && !matches!(
                action,
                FollowUps::Status
                    | FollowUps::AccountStatus(_)
                    | FollowUps::DisableWork
                    | FollowUps::Disable(_)
            )
        {
            return Ok(Err("Plugins disabled in safe mode".into()));
        }
        let account = match &action {
            FollowUps::AccountStatus(a)
            | FollowUps::Enable(a)
            | FollowUps::Disable(a)
            | FollowUps::ConfigureAccount { account: a, .. }
            | FollowUps::EditAccount { account: a, .. }
            | FollowUps::Set { account: a, .. } => *a,
            FollowUps::Remind(key) | FollowUps::Schedule { key, .. } => key.account_id,
            _ => AccountId::Work,
        };
        let details = matches!(action, FollowUps::AccountStatus(_) | FollowUps::Set { .. });
        match action {
            FollowUps::Status | FollowUps::AccountStatus(_) => (),
            FollowUps::Set { key, value, .. } => {
                let prefs = store.follow_up_preferences_for(account)?;
                if !matches!(key.as_str(), "automatic" | "time" | "cancel")
                    || !store.configure_follow_ups_for(
                        account,
                        prefs["version"].as_u64().unwrap(),
                        &key,
                        value,
                    )?
                {
                    return Ok(Err("Enable Follow-ups first and choose a half-hour time or a true/false switch".into()));
                }
                self.changes.send_replace(());
            }
            FollowUps::ConfigureAccount {
                version,
                key,
                value,
                ..
            }
            | FollowUps::Configure {
                version,
                key,
                value,
            } => {
                let cancel = key == "clear" || (key == "enabled" && value == false);
                if !store.configure_follow_ups_for(account, version, &key, value)? {
                    return Ok(Err("Follow-ups settings changed or unavailable".into()));
                }
                if cancel {
                    self.worker.cancellation(account).notify_waiters();
                }
                if key == "enabled" || key == "clear" {
                    self.worker.wake.notify_one();
                }
                self.changes.send_replace(());
            }
            FollowUps::EditAccount { version, time, .. } => {
                if store.follow_ups_paused_for(account)?
                    || time.is_some_and(|t| !valid_time(t))
                    || !store.edit_reminder_for(account, &version, time)?
                {
                    return Ok(Err("Reminder unavailable or changed".into()));
                }
                self.changes.send_replace(());
                self.worker.wake.notify_one();
            }
            FollowUps::Edit { version, time } => {
                if store.follow_ups_paused()?
                    || time.is_some_and(|t| !valid_time(t))
                    || !store.edit_reminder(&version, time)?
                {
                    return Ok(Err("Reminder unavailable or changed".into()));
                }
                self.worker.wake.notify_one();
            }
            FollowUps::EnableWork
            | FollowUps::DisableWork
            | FollowUps::Enable(_)
            | FollowUps::Disable(_) => {
                let enable = matches!(action, FollowUps::EnableWork | FollowUps::Enable(_));
                store.enable_follow_ups_for(account, enable)?;
                if !enable {
                    self.worker.cancellation(account).notify_waiters();
                }
                self.changes.send_replace(());
                self.worker.wake.notify_one();
            }
            FollowUps::Remind(key) | FollowUps::Schedule { key, .. } => {
                let reminder = match action {
                    FollowUps::Schedule { time, cancel, .. } => {
                        if !valid_time(time) {
                            return Ok(Err("choose a future reminder time".into()));
                        }
                        Some((time, cancel))
                    }
                    _ => None,
                };
                if store.follow_ups_paused_for(account)? {
                    return Ok(Err(format!(
                        "Follow-ups paused. Run follow-ups enable {} to retry",
                        account.as_str()
                    )));
                }
                if reminder.is_some()
                    && store.follow_up_preferences_for(account)?["options"]["action"] != true
                {
                    return Ok(Err("Follow-ups message action hidden".into()));
                }
                if !store.remind(key, reminder)? {
                    return Ok(Err(format!(
                        "enable Follow-ups for {} first and select an existing message",
                        account.name()
                    )));
                }
                self.worker.wake.notify_one();
            }
        }
        let mut status = store.reminder_summary(account, details)?;
        status["paused"] = json!(safe_mode() || store.follow_ups_paused_for(account)?);
        Ok(Ok(status))
    }

    pub async fn run_follow_ups(self: Arc<Self>) {
        if safe_mode() {
            return;
        }
        loop {
            match self.next_follow_up().await {
                Ok(false) => self.worker.wake.notified().await,
                Ok(true) => (),
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    }

    async fn next_follow_up(&self) -> io::Result<bool> {
        #[cfg(test)]
        let run = |job| async move { execute(job) };
        #[cfg(not(test))]
        let run = dispatch;
        self.deliver_follow_up(run).await
    }

    async fn deliver_follow_up<F>(&self, run: impl FnOnce(FollowUpJob) -> F) -> io::Result<bool>
    where
        F: Future<Output = Option<Value>>,
    {
        // Subscribe under the mailbox lock so clearing the queue cannot
        // race the initial lookup. Never hold the lock while awaiting JS.
        let (job, cancelled) = {
            let store = self.mailbox()?;
            let Some(job) = store.follow_up_job()? else {
                return Ok(false);
            };
            let cancelled = self.worker.cancellation(job.account).notified();
            (job, cancelled)
        };
        let id = job.id;
        let result = tokio::select! {
            biased;
            _ = cancelled => return Ok(true),
            result = run(job) => result,
        };
        let mut store = self.mailbox()?;
        if let Some(items) = result
            && let Ok(applied) = store.finish_follow_up(id, &items)
        {
            // A revoked or already acknowledged job changed no user state.
            if applied {
                self.changes.send_replace(());
            }
            return Ok(true);
        }
        if store.fail_follow_up(id)? {
            self.changes.send_replace(());
            eprintln!("Follow-ups paused after three failures");
        }
        Err(io::Error::other("Follow-ups delivery failed"))
    }
}

pub(super) const SOURCE: &str = concat!(
    include_str!("../../../plugins/follow-ups/bundle.js"),
    "\nconst reviewed = ",
    include_str!("../../../plugins/follow-ups/manifest.json"),
    ";\n",
    include_str!("sdk_adapter.js"),
    include_str!("follow_ups.js"),
);

#[cfg(not(test))]
async fn dispatch(job: FollowUpJob) -> Option<Value> {
    validate(
        job.account,
        &crate::plugin_worker::invoke(crate::plugin_worker::Worker::FollowUps, request(job)?)
            .await?,
    )
}

#[cfg(test)]
fn execute(job: FollowUpJob) -> Option<Value> {
    validate(
        job.account,
        &crate::plugin_worker::Worker::FollowUps.run(request(job)?)?,
    )
}

fn request(job: FollowUpJob) -> Option<String> {
    let operation = if job.header.get("edit").is_some() {
        Operation::EditReminder
    } else if job.received {
        Operation::AfterReceive
    } else if job.header.get("sent").is_some() {
        Operation::AfterSend
    } else {
        Operation::Remind
    };
    let account = job.account.as_str();
    let grant = Grant {
        account,
        generation: None,
        scope: &job.scope,
    };
    let permit = grant.authorize(
        Plugin::FollowUps,
        job.header["account"].as_str()?,
        None,
        operation,
    )?;
    if !permit.allows(Capability::Storage) || !valid_storage(job.account.as_str(), &job.items) {
        return None;
    }
    // Validate the captured options before any persisted data crosses the pipe.
    let settings = &job.header["settings"];
    if !settings.is_null()
        && !settings
            .as_object()?
            .iter()
            .all(|(key, value)| match key.as_str() {
                "time" => value
                    .as_str()
                    .is_some_and(plunder_store::valid_follow_up_time),
                "action" | "sidebar" | "automatic" | "cancel" => value.is_boolean(),
                _ => false,
            })
    {
        return None;
    }
    if let Some(reminder) = job.header.get("reminder")
        && (job.received
            || job.header.get("sent").is_some()
            || job.header.get("edit").is_some()
            || reminder.as_object()?.len() != 2
            || !reminder["checked"].is_boolean()
            || !valid_time(reminder["time"].as_i64()?))
    {
        return None;
    }
    let input = if let Some(edit) = job.header.get("edit") {
        let indexed = edit.get("index").is_some();
        if job.received
            || job.header.get("sent").is_some()
            || edit.as_object()?.len() != if indexed { 2 } else { 1 }
            || (!indexed && job.account != AccountId::Work)
            || (indexed && edit["index"].as_u64()? >= job.items.as_array()?.len() as u64)
            || !(edit.get("time")?.is_null() || valid_time(edit["time"].as_i64()?))
        {
            return None;
        }
        let mut input = json!({"items":job.items,"edit":edit,"settings":job.header["settings"]});
        if indexed {
            input["account"] = json!(account);
        }
        input
    } else {
        if !permit.allows(Capability::Headers) {
            return None;
        }
        let mail = plunder_fake::follow_up_headers(&job.header)?;
        let sent = job.header.get("sent").is_some();
        if sent && (job.received || !job.header["sent"].is_string()) {
            return None;
        }
        // The sample provider projects the original outbox operation as the
        // outgoing ID. Worker attempts and journal positions are not receipts.
        let event = if sent || job.received {
            let kind = if sent { "afterSend" } else { "afterReceive" };
            let occurrence = mail["id"].as_str().filter(|id| !id.is_empty())?;
            let id = serde_json::to_string(&(kind, account, occurrence)).ok()?;
            json!({"apiVersion":1,"kind":kind,"account":account,"id":id})
        } else {
            Value::Null
        };
        json!({"account":account,"mail":mail,"items":job.items,"received":job.received,"sent":sent,
            "event":event,"reminder":job.header["reminder"],"settings":job.header["settings"]})
    }
    .to_string();
    Some(input)
}

// The standalone worker can also be invoked without the service broker.
pub fn connected(input: &str) -> Option<String> {
    if safe_mode() {
        return None;
    }
    tokio::runtime::Handle::current().block_on(crate::plugin_worker::invoke(
        crate::plugin_worker::Worker::FollowUps,
        input.to_owned(),
    ))
}

pub(super) fn worker_account(input: &str) -> Option<String> {
    let request: Value = serde_json::from_str(input).ok()?;
    let account = request.get("account").map_or(Some("work"), Value::as_str)?;
    // Connected actions receive a fresh, single-message workspace.
    if account == "connected" {
        if !request["reminder"].is_object() || request["items"] != json!([]) {
            return None;
        }
    } else if account == "connected-event" {
        let rows = request["items"].as_array()?;
        let sent = request["sent"] == true;
        if sent == (request["received"] == true)
            || rows.len() != usize::from(!sent)
            || request["mail"]["to"].as_array()?.len() != usize::from(sent)
            || (!sent
                && (rows[0]["thread"] != request["mail"]["thread"]
                    || rows[0]["contact"] != request["mail"]["from"]))
        {
            return None;
        }
    } else {
        serde_json::from_value::<AccountId>(json!(account)).ok()?;
    }
    valid_storage(account, &request["items"]).then(|| account.to_owned())
}

fn valid_storage(account: &str, items: &Value) -> bool {
    // A no-op must be able to return unchanged state.
    valid_items(account, items)
        && serde_json::to_vec(items)
            .is_ok_and(|bytes| bytes.len() <= crate::plugin_worker::Worker::FollowUps.reply_limit())
}

pub(super) fn validate(account: AccountId, output: &str) -> Option<Value> {
    validate_for(account.as_str(), output)
}

pub(super) fn validate_for(account: &str, output: &str) -> Option<Value> {
    if output.len() > crate::plugin_worker::Worker::FollowUps.reply_limit() {
        return None;
    }
    let items: Value = serde_json::from_str(output).ok()?;
    valid_items(account, &items).then_some(items)
}

// Apply the same account boundary before and after the callback. Corrupt
// persisted state must never be projected into another account's worker.
fn valid_items(account: &str, items: &Value) -> bool {
    // Older reminders may be past due. Their timestamps must still
    // round-trip exactly through JS Date and the four-digit calendar.
    let timestamp = |v: &Value| {
        v.as_i64()
            .is_some_and(|ms| (-62_135_596_800_000..253_402_300_800_000).contains(&ms))
    };
    items.as_array().is_some_and(|rows| {
        let mut ids = std::collections::HashSet::new();
        rows.iter().all(|row| {
            let Some(id) = row["id"].as_str() else {
                return false;
            };
            row.as_object().is_some_and(|fields| fields.len() == 10)
                && row["account"] == account
                && row["thread"].as_str().is_some_and(|s| !s.is_empty())
                && row["contact"].is_string()
                && row["subtitle"] == row["contact"]
                && row["title"].is_string()
                && timestamp(&row["since"])
                && timestamp(&row["time"])
                && row["cancel"].is_boolean()
                && row["done"].is_boolean()
                && serde_json::to_string(&(account, &row["thread"], &row["contact"]))
                    .is_ok_and(|key| key == id)
                && ids.insert(id)
        })
    })
}

#[cfg(test)]
pub(super) fn manifest_test_input() -> String {
    request(tests::event(true)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn event(received: bool) -> FollowUpJob {
        FollowUpJob {
            account: plunder_ipc::AccountId::Work,
            scope: Plugin::FollowUps.scope().into(),
            id: 1,
            received,
            header: json!({"account":"work","id":if received {"16"} else {"1"},
                "from":"maya@example.invalid","subject":"A \"quote\" and `code`",
                "providerId":if received {Some("sample-winter-proofs-reply")} else {None}}),
            items: json!([]),
        }
    }

    #[test]
    fn grant_is_separate_from_mail_and_edit_omits_headers() {
        let mut job = event(false);
        job.scope = Plugin::Subject.scope().into();
        job.header["scope"] = json!(Plugin::FollowUps.scope());
        assert!(request(job).is_none());
        let mut edit = event(false);
        edit.header["edit"] = json!({"time":null});
        let request: Value = serde_json::from_str(&request(edit).unwrap()).unwrap();
        assert_eq!(
            request,
            json!({"items":[],"edit":{"time":null},"settings":null})
        );
    }

    #[test]
    fn committed_metadata_matches_sdk_and_excludes_manual_actions() {
        let fixtures: Value =
            serde_json::from_str(include_str!("../../../sdk/conformance.json")).unwrap();
        let metadata =
            |job| serde_json::from_str::<Value>(&request(job).unwrap()).unwrap()["event"].take();
        assert_eq!(metadata(event(false)), Value::Null);
        let mut incoming = event(true);
        incoming.header["id"] = json!("m1");
        assert_eq!(metadata(incoming), fixtures["committed"]);
        let mut sent = event(false);
        sent.header["sent"] = json!("m1");
        sent.header["to"] = json!("reader@example.invalid");
        assert_eq!(metadata(sent), fixtures["accepted"]);
        let mut ambiguous = event(true);
        ambiguous.header["sent"] = json!("m1");
        ambiguous.header["to"] = json!("reader@example.invalid");
        assert!(request(ambiguous).is_none());
    }

    #[test]
    fn worker_rejects_undeclared_fields_and_accepts_optional_defaults() {
        let worker = crate::plugin_worker::Worker::FollowUps;
        let input: Value = serde_json::from_str(&request(event(true)).unwrap()).unwrap();
        assert!(worker.run(input.to_string()).is_some());
        let mut compact = input.clone();
        for key in ["sent", "reminder", "settings"] {
            compact.as_object_mut().unwrap().remove(key);
        }
        assert!(worker.run(compact.to_string()).is_some());
        for key in ["body", "bcc", "edit"] {
            let mut invalid = input.clone();
            invalid[key] = Value::Null;
            assert!(worker.run(invalid.to_string()).is_none());
        }
        for key in ["mail", "items", "event", "received"] {
            let mut invalid = input.clone();
            invalid.as_object_mut().unwrap().remove(key);
            assert!(worker.run(invalid.to_string()).is_none());
        }
    }

    #[test]
    fn worker_rejects_receipts_from_another_callback_or_account() {
        let input: Value = serde_json::from_str(&request(event(true)).unwrap()).unwrap();
        for (key, bad) in [
            ("account", json!("personal")),
            ("kind", json!("afterSend")),
            ("apiVersion", json!(2)),
            ("id", json!("unrelated")),
        ] {
            let mut invalid = input.clone();
            invalid["event"][key] = bad;
            assert!(
                crate::plugin_worker::Worker::FollowUps
                    .run(invalid.to_string())
                    .is_none()
            );
        }
    }

    #[test]
    fn reviewed_action_and_hook_run_in_fresh_contexts() {
        let scheduled = execute(event(false)).unwrap();
        assert_eq!(scheduled[0]["done"], false);
        assert_eq!(scheduled[0]["title"], "A \"quote\" and `code`");
        let mut unrelated = event(true);
        unrelated.header["from"] = json!("other@example.invalid");
        unrelated.items = scheduled.clone();
        assert_eq!(execute(unrelated).unwrap(), scheduled);
        let mut reply = event(true);
        reply.items = scheduled;
        let completed = execute(reply).unwrap();
        assert_eq!(completed[0]["done"], true);
        assert_eq!(completed.as_array().unwrap().len(), 1);
    }

    #[test]
    fn selected_time_and_opt_out_survive_a_reply() {
        let messages = plunder_fake::messages();
        let key = messages
            .iter()
            .find(|m| m.key.id == 1 && m.key.account_id.as_str() == "work")
            .unwrap()
            .key;
        let store =
            plunder_store::Store::disposable(messages, plunder_fake::NOW, plunder_ipc::MAX_PAYLOAD)
                .unwrap();
        let service = Service {
            mailbox: std::sync::Mutex::new(store).into(),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|_| {}),
            worker: Worker::default(),
        };
        let schedule = |time| {
            service
                .follow_ups(FollowUps::Schedule {
                    key,
                    time,
                    cancel: false,
                })
                .unwrap()
        };
        let later = 1_798_470_000_000;
        assert!(schedule(later).is_err());
        service.follow_ups(FollowUps::EnableWork).unwrap().unwrap();
        assert!(schedule(1_798_454_700_000).is_err());
        schedule(later).unwrap();
        let action = service.mailbox().unwrap().follow_up_job().unwrap().unwrap();
        let scheduled = execute(action).unwrap();
        assert_eq!(scheduled[0]["time"], later);
        assert_eq!(scheduled[0]["cancel"], false);
        let mut reply = event(true);
        reply.header["from"] = scheduled[0]["contact"].clone();
        reply.items = scheduled.clone();
        assert_eq!(execute(reply).unwrap(), scheduled);
    }

    #[test]
    fn invalid_options_never_cross_the_worker_pipe() {
        for settings in [
            json!({"body":"private"}),
            json!({"time":"09:01"}),
            json!({"automatic":"true"}),
            json!([]),
        ] {
            let mut job = event(false);
            job.header["settings"] = settings;
            assert!(request(job).is_none());
        }
    }

    #[test]
    fn worker_uses_the_defaults_captured_when_queued() {
        let mut job = event(false);
        job.header["settings"] =
            json!({"time":"14:30","cancel":false,"action":true,"sidebar":false,"automatic":false});
        let items = execute(job).unwrap();
        assert_eq!(items[0]["time"], 1_798_554_600_000_i64);
        assert_eq!(items[0]["cancel"], false);
    }

    #[tokio::test]
    async fn agenda_edits_only_the_selected_account_and_thread() {
        let messages = plunder_fake::messages();
        let keys: Vec<_> = messages
            .iter()
            .filter(|m| m.key.id == 3 || m.key.id == 1)
            .map(|m| m.key)
            .collect();
        assert_eq!(keys.len(), 3);
        let store =
            plunder_store::Store::disposable(messages, plunder_fake::NOW, plunder_ipc::MAX_PAYLOAD)
                .unwrap();
        let service = Service {
            mailbox: std::sync::Mutex::new(store).into(),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|_| {}),
            worker: Worker::default(),
        };
        let run = |op| service.follow_ups(op).unwrap();
        let rows = || {
            service.watch_update().unwrap()["followUpAgenda"]["rows"]
                .as_array()
                .unwrap()
                .clone()
        };
        for account in [AccountId::Work, AccountId::Personal] {
            run(FollowUps::Enable(account)).unwrap();
        }
        for key in keys {
            run(FollowUps::Remind(key)).unwrap();
            assert!(service.next_follow_up().await.unwrap());
        }
        let initial = rows();
        assert_eq!(initial.len(), 3);
        assert!(!serde_json::to_string(&initial).unwrap().contains('@'));
        let personal = initial.iter().find(|r| r["account"] == "personal").unwrap();
        let change = |account| {
            run(FollowUps::EditAccount {
                account,
                version: personal["version"].as_str().unwrap().into(),
                time: Some(1_798_470_000_000),
            })
        };
        assert!(change(AccountId::Work).is_err());
        change(AccountId::Personal).unwrap();
        assert!(change(AccountId::Personal).is_err());
        assert!(service.next_follow_up().await.unwrap());
        assert!(change(AccountId::Personal).is_err());
        let after = rows();
        assert_eq!(after[0]["account"], "personal");
        assert_eq!(after[0]["time"], 1_798_470_000_000_i64);
        let work = after
            .iter()
            .find(|r| r["account"] == "work" && r["thread"] == "3")
            .unwrap();
        run(FollowUps::EditAccount {
            account: AccountId::Work,
            version: work["version"].as_str().unwrap().into(),
            time: None,
        })
        .unwrap();
        assert!(service.next_follow_up().await.unwrap());
        run(FollowUps::Disable(AccountId::Personal)).unwrap();
        let remaining = rows();
        assert_eq!(remaining.len(), 2);
        for row in remaining {
            assert_eq!(row["account"], "work");
            assert_eq!(row["done"], row["thread"] == "3");
        }
    }

    #[tokio::test]
    async fn agenda_rejects_stale_and_revoked_actions() {
        let messages = plunder_fake::messages();
        let key = messages
            .iter()
            .find(|m| m.key.account_id.as_str() == "work" && m.key.id == 1)
            .unwrap()
            .key;
        let store =
            plunder_store::Store::disposable(messages, plunder_fake::NOW, plunder_ipc::MAX_PAYLOAD)
                .unwrap();
        let service = Service {
            mailbox: std::sync::Mutex::new(store).into(),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|_| {}),
            worker: Worker::default(),
        };
        let run = |op| service.follow_ups(op).unwrap();
        run(FollowUps::EnableWork).unwrap();
        run(FollowUps::Remind(key)).unwrap();
        assert!(service.next_follow_up().await.unwrap());
        let row = service.watch_update().unwrap()["agenda"]["row"].clone();
        assert_eq!(row.as_object().unwrap().len(), 3);
        let version = row["version"].as_str().unwrap();
        let complete = || {
            run(FollowUps::Edit {
                version: version.into(),
                time: None,
            })
        };
        run(FollowUps::Edit {
            version: version.into(),
            time: Some(1_798_470_000_000),
        })
        .unwrap();
        assert!(complete().is_err());
        assert!(service.next_follow_up().await.unwrap());
        assert!(complete().is_err());
        let updated = service.watch_update().unwrap()["agenda"]["row"].clone();
        assert_eq!(updated["done"], false);
        assert_eq!(updated["time"], 1_798_470_000_000_i64);
        run(FollowUps::DisableWork).unwrap();
        assert!(service.watch_update().unwrap().get("agenda").is_none());
        run(FollowUps::EnableWork).unwrap();
        run(FollowUps::Remind(key)).unwrap();
        assert!(service.next_follow_up().await.unwrap());
        assert!(complete().is_err());
    }

    #[tokio::test]
    async fn reconciled_send_wakes_worker_once_without_displacing_the_reader_agenda() {
        use plunder_ipc::Outbox;
        let messages = plunder_fake::messages();
        let key = |id| {
            messages
                .iter()
                .find(|m| m.key.id == id && m.key.account_id.as_str() == "work")
                .unwrap()
                .key
        };
        let original = key(1);
        let target = key(12);
        let store =
            plunder_store::Store::disposable(messages, plunder_fake::NOW, plunder_ipc::MAX_PAYLOAD)
                .unwrap();
        let service = Arc::new(Service {
            mailbox: std::sync::Mutex::new(store).into(),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|_| panic!("unexpected new mail notification")),
            worker: Worker::default(),
        });
        let plugin = |action| service.follow_ups(action).unwrap().unwrap();
        let run = |action| service.outbox(Some(action)).unwrap();
        plugin(FollowUps::EnableWork);
        plugin(FollowUps::Configure {
            version: 1,
            key: "automatic".into(),
            value: json!(true),
        });
        let worker = tokio::spawn(service.clone().run_follow_ups());
        tokio::task::yield_now().await;
        let queued = run(Outbox::Queue {
            scheduled: None,
            allow_missing: false,
            target,
            revision: 0,
            simulation: serde_json::from_value(json!("lost_reply")).unwrap(),
        });
        let op = queued["operation"].as_str().unwrap();
        assert_eq!(run(Outbox::Now(op.into()))["state"], "uncertain");
        assert_eq!(plugin(FollowUps::Status)["pending"], 0);
        for _ in 0..2 {
            assert_eq!(run(Outbox::Check(op.into()))["attempts"], 1);
        }
        assert_eq!(plugin(FollowUps::Status)["pending"], 1);
        let drained = || async {
            tokio::time::timeout(Duration::from_secs(3), async {
                while plugin(FollowUps::Status)["pending"] != 0 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        };
        drained().await;
        assert_eq!(plugin(FollowUps::Status)["active"], 1);
        let update = service.watch_update().unwrap();
        assert!(update["agenda"]["row"].is_null());
        let sent = &update["followUpAgenda"]["rows"][0];
        assert_eq!(sent["thread"], "sent:12");
        assert_eq!(sent["messageId"], target.id);
        assert_eq!(sent["account"], "work");
        plugin(FollowUps::Remind(original));
        drained().await;
        assert_eq!(plugin(FollowUps::Status)["active"], 2);
        assert_eq!(
            service.watch_update().unwrap()["agenda"]["row"]["done"],
            false
        );
        worker.abort();
    }

    fn service_with_pending_reply() -> Service {
        let mut store = plunder_store::Store::disposable(
            plunder_fake::messages(),
            plunder_fake::NOW,
            plunder_ipc::MAX_PAYLOAD,
        )
        .unwrap();
        store.enable_follow_ups(true).unwrap();
        store.receive(plunder_fake::reply()).unwrap();
        Service {
            mailbox: std::sync::Mutex::new(store).into(),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|_| {}),
            worker: Worker::default(),
        }
    }

    #[tokio::test]
    async fn revocation_or_clear_cancels_a_stalled_worker_without_charging_a_retry() {
        for action in [
            FollowUps::DisableWork,
            FollowUps::Configure {
                version: 1,
                key: "clear".into(),
                value: json!(true),
            },
            FollowUps::Configure {
                version: 1,
                key: "enabled".into(),
                value: json!(false),
            },
        ] {
            let service = service_with_pending_reply();
            let (started, ready) = tokio::sync::oneshot::channel();
            let attempt = service.deliver_follow_up(|_| async {
                started.send(()).unwrap();
                std::future::pending().await
            });
            let revoke = async {
                ready.await.unwrap();
                assert_eq!(
                    service.follow_ups(FollowUps::Status).unwrap().unwrap()["pending"],
                    1
                );
                service.follow_ups(action).unwrap().unwrap();
            };
            let (outcome, ()) = tokio::time::timeout(Duration::from_secs(1), async {
                tokio::join!(attempt, revoke)
            })
            .await
            .unwrap();
            assert!(outcome.unwrap());
            let status = service.follow_ups(FollowUps::EnableWork).unwrap().unwrap();
            assert_eq!(status["pending"], 0);
            assert_eq!(status["paused"], false);
        }
    }

    #[tokio::test]
    async fn timed_out_observer_retains_the_head_until_explicit_resume() {
        let service = service_with_pending_reply();
        let status = || service.follow_ups(FollowUps::Status).unwrap().unwrap();
        let head = || {
            service
                .mailbox()
                .unwrap()
                .follow_up_job()
                .unwrap()
                .unwrap()
                .id
        };
        let original = head();
        for attempt in 1..=3 {
            assert_eq!(head(), original);
            let result = service
                .deliver_follow_up(|_| async {
                    tokio::time::timeout(Duration::ZERO, std::future::pending::<Value>())
                        .await
                        .ok()
                })
                .await;
            assert!(result.is_err());
            assert_eq!(status()["pending"], 1);
            assert_eq!(status()["delivered"], 0);
            assert_eq!(status()["paused"], attempt == 3);
        }
        assert!(!service.next_follow_up().await.unwrap());
        service.follow_ups(FollowUps::EnableWork).unwrap().unwrap();
        assert_eq!(head(), original);
        assert!(service.next_follow_up().await.unwrap());
        assert!(!service.next_follow_up().await.unwrap());
        assert_eq!(status()["pending"], 0);
        assert_eq!(status()["delivered"], 1);
    }

    #[tokio::test]
    async fn pending_work_resumes_and_bad_input_pauses_only_the_plugin() {
        let mut store = plunder_store::Store::disposable(
            plunder_fake::messages(),
            plunder_fake::NOW,
            plunder_ipc::MAX_PAYLOAD,
        )
        .unwrap();
        store.enable_follow_ups(true).unwrap();
        let mut unknown = plunder_fake::reply();
        unknown.provider_id = Some("unmapped".into());
        store.receive(unknown).unwrap();
        let service = Arc::new(Service {
            mailbox: std::sync::Mutex::new(store).into(),
            changes: tokio::sync::watch::channel(()).0,
            stop: Notify::new(),
            new_mail: Box::new(|_| {}),
            worker: Worker::default(),
        });
        let task = tokio::spawn(service.clone().run_follow_ups());
        tokio::time::timeout(Duration::from_secs(3), async {
            while !service.mailbox().unwrap().follow_ups_paused().unwrap() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(service.receive_sample().unwrap()["received"], true);
        assert_eq!(
            service.follow_ups(FollowUps::Status).unwrap().unwrap()["pending"],
            2
        );
        service.follow_ups(FollowUps::DisableWork).unwrap().unwrap();
        let clean = service.follow_ups(FollowUps::EnableWork).unwrap().unwrap();
        assert_eq!(clean["pending"], 0);
        assert_eq!(clean["paused"], false);
        task.abort();
    }

    #[test]
    fn worker_storage_requires_unique_consistent_reminders_in_both_directions() {
        let valid = execute(event(false)).unwrap();
        let row = &valid[0];
        assert!(validate(AccountId::Work, &valid.to_string()).is_some());
        let mut cases = vec![json!([row, row])];
        for (key, value) in [
            ("body", json!("private")),
            ("thread", json!("other")),
            ("cancel", json!("true")),
            ("time", json!(null)),
            ("time", json!(253_402_300_800_000_i64)),
            ("since", json!(-62_135_596_800_001_i64)),
            ("since", json!(i64::MAX)),
            ("contact", json!("other")),
        ] {
            let mut corrupt = valid.clone();
            corrupt[0][key] = value;
            cases.push(corrupt);
        }
        for items in cases {
            let mut input: Value = serde_json::from_str(&request(event(true)).unwrap()).unwrap();
            input["items"] = items.clone();
            assert!(
                crate::plugin_worker::Worker::FollowUps
                    .run(input.to_string())
                    .is_none()
            );
            let mut job = event(true);
            job.items = items.clone();
            assert!(request(job).is_none());
            assert!(validate(AccountId::Work, &items.to_string()).is_none());
        }
    }

    #[test]
    fn stored_state_must_fit_the_worker_reply_even_on_a_no_op() {
        let mut items = execute(event(false)).unwrap();
        let limit = crate::plugin_worker::Worker::FollowUps.reply_limit();
        items[0]["title"] = json!("");
        let available = limit - items.to_string().len();
        for extra in [0, 1] {
            items[0]["title"] = json!("x".repeat(available + extra));
            let mut job = event(true);
            job.items = items.clone();
            assert_eq!(request(job).is_some(), extra == 0);
            assert_eq!(
                validate(AccountId::Work, &items.to_string()).is_some(),
                extra == 0
            );
        }
    }

    #[test]
    fn invalid_storage_never_becomes_a_new_empty_plugin_state() {
        let mut job = event(false);
        job.items = Value::Null;
        assert!(execute(job).is_none());
    }

    #[test]
    fn reminder_commands_only_project_one_valid_operation() {
        let time = 1_798_470_000_000_i64;
        for (key, value) in [
            ("edit", json!({"time":null,"body":"private"})),
            ("edit", json!({"other":null})),
            ("edit", json!({"time":0})),
            (
                "reminder",
                json!({"checked":true,"time":time,"body":"private"}),
            ),
            ("reminder", json!({"checked":false,"time":i64::MAX})),
            ("reminder", json!({"checked":"true","time":time})),
        ] {
            let mut job = event(false);
            job.header[key] = value;
            assert!(request(job).is_none());
        }
        let mut mixed = event(false);
        mixed.header["edit"] = json!({"time":null});
        mixed.header["reminder"] = json!({"time":time,"checked":true});
        assert!(request(mixed).is_none());
    }

    #[test]
    fn invalid_state_and_mixed_operations_never_reach_the_worker() {
        for items in [
            json!([{"account":"personal","done":false}]),
            json!([{"account":"work","done":1}]),
        ] {
            let mut job = event(true);
            job.items = items.clone();
            assert!(request(job).is_none());
            assert!(validate(AccountId::Work, &items.to_string()).is_none());
        }
        let mut mixed = event(true);
        mixed.header["edit"] = json!({"time":null});
        assert!(request(mixed).is_none());
    }

    #[test]
    fn personal_actions_and_receipts_are_bound_to_the_grant() {
        let mut job = event(false);
        job.account = AccountId::Personal;
        job.scope = Plugin::follow_up_scope("personal").unwrap().into();
        job.header["account"] = json!("personal");
        job.header["id"] = json!("3");
        let items = execute(job).unwrap();
        assert_eq!(items[0]["account"], "personal");
        assert_eq!(items[0]["thread"], "3");
        assert!(validate(AccountId::Work, &items.to_string()).is_none());
        let mut wrong = event(false);
        wrong.items = items;
        assert!(request(wrong).is_none());
        let mut sent = event(false);
        sent.account = AccountId::Personal;
        sent.scope = Plugin::follow_up_scope("personal").unwrap().into();
        sent.header = json!({"account":"personal","sent":"op","id":"3","to":"reader@example.invalid","subject":"test","settings":{"automatic":true}});
        let payload: Value = serde_json::from_str(&request(sent).unwrap()).unwrap();
        assert_eq!(
            payload["event"]["id"],
            json!(["afterSend", "personal", "op"]).to_string()
        );
        assert!(
            crate::plugin_worker::Worker::FollowUps
                .run(payload.to_string())
                .is_some()
        );
    }

    #[test]
    fn other_accounts_are_rejected() {
        let mut job = event(true);
        job.header["account"] = json!("personal");
        assert!(execute(job).is_none());
    }
}

#[test]
fn connected_action_runs_with_only_one_header() {
    let mut request = json!({"account":"connected","items":[],"mail":{"account":"connected","thread":"selected","id":"selected","from":"Alex","subject":"Notes","to":[],"timestamp":1000},"reminder":{"time":2000000000000_i64,"checked":false}});
    let reply = crate::plugin_worker::Worker::FollowUps
        .run(request.to_string())
        .unwrap();
    let rows = validate_for("connected", &reply).unwrap();
    assert_eq!(rows[0]["time"], 2000000000000_i64);
    assert_eq!(rows[0]["title"], "Notes");
    request["items"] = rows;
    assert!(worker_account(&request.to_string()).is_none());
}

#[test]
fn connected_worker_schedules_and_closes_one_recipient() {
    let account = "connected-event";
    let run = |sent: bool, items: Value| {
        let kind = if sent { "afterSend" } else { "afterReceive" };
        let id = if sent { "one" } else { "two" };
        let input = json!({"account":account,"sent":sent,"received":!sent,"items":items,
            "settings":{"automatic":true,"cancel":true,"time":"09:00"},
            "event":{"apiVersion":1,"kind":kind,"account":account,"id":json!([kind,account,id]).to_string()},
            "mail":{"account":account,"id":id,"thread":"one","from":if sent{"me"}else{"alex"},"to":if sent{vec!["alex"]}else{vec![]},
                "subject":"Notes","timestamp":if sent{1000}else{2000}}});
        crate::plugin_worker::Worker::FollowUps
            .run(input.to_string())
            .and_then(|s| validate_for(account, &s))
    };
    let rows = run(true, json!([])).unwrap();
    assert_eq!(rows[0]["done"], false);
    assert_eq!(run(false, rows).unwrap()[0]["done"], true);
}
