//! The preview publishes a mailbox revision only after its encrypted commit.
mod attachments;
mod database;
mod edits;
mod extraction;
mod follow_ups;
mod local;
mod notifications;
mod outbox;
pub use extraction::Document;
mod portable;
mod window;
use database::Database;
pub use database::selection::ArchivePlan;
pub use database::{migration_source, provider_connection};
pub use follow_ups::{FollowUpJob, valid_default_time as valid_follow_up_time};
use plunder_core::Mailbox;
use plunder_domain::Command;
use plunder_mail::{Message, MessageKey, SampleTime};
use serde_json::{Value, json};

const PAGE_SIZE: usize = 8;

pub struct Store {
    database: Database,
    mailbox: Mailbox,
    revision: u32,
    latest: Value,
    navigation: Option<window::Navigation>,
    notification_connections: Option<Vec<(String, String)>>,
    max_bytes: usize,
}

// Explicit allowlist: no body, earlier messages or attachment bytes on the list path.
fn header(m: &Message) -> Value {
    json!({
        "accountId": m.key.account_id, "id": m.key.id, "account": m.account,
        "sender": m.sender, "address": m.address, "subject": m.subject,
        "time": m.time, "date": m.date, "preview": m.preview,
        "snoozeUntil":m.snooze_until, "thread":m.thread, "category":m.category,
        "attachment": m.attachment, "label": m.label, "folder": m.folder,
        "origin": m.origin, "unread": m.unread, "starred": m.starred,
        "contentRevision": m.content_revision,
    })
}

fn check_size(message: &Message, max_bytes: usize) -> Result<(), &'static str> {
    // Allow room for later changes to flags, folder and origin.
    if header(message).to_string().len() + 64 > max_bytes / PAGE_SIZE
        || serde_json::to_vec(message)
            .map_err(|_| "cannot encode message")?
            .len()
            + 64
            > max_bytes
    {
        return Err("message exceeds the preview size limit");
    }
    Ok(())
}

fn recovery_command(bytes: &[u8]) -> Result<Command, &'static str> {
    let command = serde_json::from_slice(bytes).map_err(|_| "invalid recovery copy")?;
    if !matches!(
        command,
        Command::Save {
            target: None,
            original: None,
            ..
        }
    ) {
        return Err("invalid recovery target");
    }
    Ok(command)
}

impl Store {
    pub fn disposable(
        messages: Vec<Message>,
        now: SampleTime,
        max_bytes: usize,
    ) -> std::io::Result<Self> {
        Self::load(Database::disposable()?, messages, now, max_bytes)
    }

    pub fn open(
        dir: &std::path::Path,
        messages: Vec<Message>,
        now: SampleTime,
        max_bytes: usize,
    ) -> std::io::Result<Self> {
        Self::load(Database::open(dir)?, messages, now, max_bytes)
    }

    fn load(
        mut database: Database,
        messages: Vec<Message>,
        now: SampleTime,
        max_bytes: usize,
    ) -> std::io::Result<Self> {
        let (revision, mailbox) =
            database.load_or_seed(&Mailbox::new(messages, now), now, max_bytes)?;
        let mut store = Self {
            database,
            revision,
            mailbox,
            latest: Value::Null,
            navigation: None,
            notification_connections: None,
            max_bytes,
        };
        store.latest = store.metadata();
        Ok(store)
    }

    pub fn latest(&self) -> &Value {
        &self.latest
    }

    fn metadata(&self) -> Value {
        json!({"revision": self.revision, "unread": self.unified_unread(), "moveRevision": self.mailbox.move_revision(),
            "undo": self.mailbox.can_undo(), "accounts": self.mailbox.accounts(),
            "draftFormats": self.mailbox.accounts().iter().map(|a|(a.account_id.as_str().to_owned(),json!(self.mailbox.sending(a.account_id).format))).collect::<serde_json::Map<_,_>>(),
            "supportsEdits": true, "windowed": self.mailbox.messages().len() > window::LIMIT,
            "defaultSender": self.mailbox.default_sender()})
    }

    fn page_metadata(&self) -> Value {
        // Unread totals are computed once per committed revision. Exclude
        // the last mutation's delta from the page envelope.
        let mut page = self.latest.clone();
        if let Some(fields) = page.as_object_mut() {
            fields.remove("reloadHeaders");
            fields.remove("header");
            fields.remove("index");
        }
        page
    }

    pub fn page(&self, offset: usize, query: Option<&str>) -> Result<Value, &'static str> {
        let mut page = self.page_metadata();
        if let Some(query) = query {
            let (hits, next) = self
                .database
                .search(self.mailbox.accounts(), self.revision, offset, query)
                .map_err(|_| "cannot search local mailbox")?;
            page["messages"] = json!(hits);
            page["next"] = json!(next);
        } else {
            let rows = self.mailbox.messages();
            let offset = offset.min(rows.len());
            let end = (offset + PAGE_SIZE).min(rows.len());
            page["next"] = json!((end < rows.len()).then_some(end));
            page["messages"] = self
                .database
                .headers(&rows[offset..end])
                .map_err(|_| "cannot read mailbox headers")?;
        }
        Ok(page)
    }

    pub fn detail(&self, target: MessageKey) -> Result<Value, &'static str> {
        self.mailbox
            .messages()
            .iter()
            .find(|m| m.key == target)
            .map(|m| json!(m))
            .ok_or("unknown message ID")
    }

    pub fn apply(&mut self, command: Command) -> Result<(), &'static str> {
        self.apply_for(command, None)
    }

    pub fn checkpoint(&self, session: i64, draft: Option<Command>) -> Result<(), &'static str> {
        let data = match draft {
            Some(
                cmd @ Command::Save {
                    target: None,
                    original: None,
                    ..
                },
            ) => {
                let encoded = serde_json::to_vec(&cmd).map_err(|_| "cannot encode draft")?;
                let mut next = self.mailbox.clone();
                next.apply(cmd)?;
                check_size(&next.messages()[0], self.max_bytes)?;
                Some(encoded)
            }
            Some(_) => return Err("invalid recovery draft"),
            None => None,
        };
        self.database
            .checkpoint(session, data)
            .map_err(|_| "cannot checkpoint draft")
    }

    // A recovery copy never targets an existing message, even if its ID is reused.
    pub fn recover(&mut self, session: i64) -> Result<bool, &'static str> {
        let Some(bytes) = self
            .database
            .read(session)
            .map_err(|_| "cannot read recovery copy")?
        else {
            return Ok(false);
        };
        let command = recovery_command(&bytes)?;
        self.apply_for(command, Some(session))?;
        Ok(true)
    }

    pub fn apply_for(
        &mut self,
        command: Command,
        session: Option<i64>,
    ) -> Result<(), &'static str> {
        if session.is_some() && !matches!(command, Command::Save { .. }) {
            return Err("invalid draft save");
        }
        // Stage a whole synthetic mailbox. Failed validation or commit leaves
        // readers, subscribers and the next command on the previous revision.
        let mut next = self.mailbox.clone();
        if matches!(command, Command::Undo { .. }) {
            let group = next.grouped_undo_targets();
            if !group.is_empty() {
                next.apply(command)?;
                return self.publish_batch(next, group);
            }
        }
        let target = next.apply(command)?;
        self.publish(next, target, session, false, None)
    }

    pub fn organize(
        &mut self,
        key: MessageKey,
        change: plunder_domain::Organize,
    ) -> Result<(), &'static str> {
        let mut next = self.mailbox.clone();
        next.organize(key, change)?;
        self.publish(next, Some(key), None, false, None)
    }

    pub fn wake_due(&mut self, now: i64) -> Result<bool, &'static str> {
        let keys: Vec<_> = self
            .mailbox
            .messages()
            .iter()
            .filter(|m| m.snooze_until.is_some_and(|at| at <= now))
            .map(|m| m.key)
            .collect();
        if keys.is_empty() {
            return Ok(false);
        }
        let mut next = self.mailbox.clone();
        for key in &keys {
            next.organize(*key, plunder_domain::Organize::Snooze(None))?;
        }
        self.publish_batch(next, keys)?;
        Ok(true)
    }

    // The exported snapshot is untrusted. Compare every saved field, including
    // account, recipient, format and attachment bytes, under the write lock.
    pub fn import_draft(
        &mut self,
        original: Value,
        body: String,
    ) -> Result<MessageKey, &'static str> {
        use plunder_domain::{DraftOriginal, Folder};
        let key: MessageKey =
            serde_json::from_value(original.clone()).map_err(|_| "invalid draft key")?;
        let current = self
            .mailbox
            .messages()
            .iter()
            .find(|row| row.key == key)
            .ok_or("draft removed")?;
        if current.folder != Folder::Drafts || json!(current) != original {
            return Err("draft changed, keep the external copy and review both versions");
        }
        if current.body == body {
            return Ok(key);
        }
        let command = Command::Save {
            target: Some(key),
            account: key.account_id,
            format: None,
            original: Some(DraftOriginal {
                address: current.address.clone(),
                subject: current.subject.clone(),
                body: current.body.clone(),
            }),
            recipient: current.address.clone(),
            subject: current.subject.clone(),
            body,
        };
        self.apply(command)?;
        Ok(key)
    }

    pub fn compose_as(
        &mut self,
        choice: Option<plunder_domain::AccountId>,
        request: plunder_domain::Composition,
    ) -> Result<MessageKey, &'static str> {
        let account = choice
            .or_else(|| {
                request
                    .reply_all
                    .or(request.forward)
                    .map(|key| key.account_id)
            })
            .unwrap_or(self.mailbox.default_sender());
        self.compose(account, request)
    }

    pub fn compose(
        &mut self,
        account: plunder_domain::AccountId,
        request: plunder_domain::Composition,
    ) -> Result<MessageKey, &'static str> {
        let mut next = self.mailbox.clone();
        let key = next.compose(account, request)?;
        self.publish(next, Some(key), None, false, None)?;
        Ok(key)
    }

    pub fn preview_bulk(
        &self,
        targets: &[MessageKey],
        action: plunder_domain::BulkAction,
    ) -> Result<Value, &'static str> {
        let mut copy = self.mailbox.clone();
        let affected = copy.bulk(targets, action)?;
        Ok(json!({"revision":self.revision,"affected":affected}))
    }

    pub fn bulk(
        &mut self,
        base: u32,
        targets: &[MessageKey],
        action: plunder_domain::BulkAction,
    ) -> Result<usize, &'static str> {
        if base != self.revision {
            return Err("mailbox changed, refresh the selection and retry");
        }
        let mut next = self.mailbox.clone();
        let changed = next.bulk(targets, action)?;
        let count = changed.len();
        if count > 0 {
            self.publish_batch(next, changed)?;
        }
        Ok(count)
    }

    fn publish_batch(&mut self, next: Mailbox, keys: Vec<MessageKey>) -> Result<(), &'static str> {
        let keys: std::collections::HashSet<_> = keys.into_iter().collect();
        let mut changes = Vec::new();
        for (index, row) in next.messages().iter().enumerate() {
            if keys.contains(&row.key) {
                check_size(row, self.max_bytes)?;
                changes.push(database::MessageChange {
                    index,
                    insert: false,
                    arrival: false,
                });
            }
        }
        self.commit_changes(next, None, &changes, None)
    }

    pub fn unified_unread(&self) -> usize {
        self.mailbox.unified_unread()
    }

    pub fn receive(&mut self, message: Message) -> Result<bool, &'static str> {
        Ok(self.receive_target(message)?.is_some())
    }

    pub fn receive_target(&mut self, message: Message) -> Result<Option<MessageKey>, &'static str> {
        let mut next = self.mailbox.clone();
        let Some(target) = next.receive(message)? else {
            return Ok(None);
        };
        self.publish(next, Some(target), None, true, None)?;
        Ok(Some(target))
    }

    fn publish(
        &mut self,
        next: Mailbox,
        target: Option<MessageKey>,
        session: Option<i64>,
        arrival: bool,
        accepted: Option<&str>,
    ) -> Result<(), &'static str> {
        let changed = if let Some(key) = target {
            let index = next
                .messages()
                .iter()
                .position(|row| row.key == key)
                .ok_or("missing changed message")?;
            check_size(&next.messages()[index], self.max_bytes)?;
            Some(database::MessageChange {
                index,
                insert: next.messages().len() > self.mailbox.messages().len(),
                arrival,
            })
        } else {
            // Renaming an account can change the size of every visible header.
            for row in next.messages() {
                check_size(row, self.max_bytes)?;
            }
            None
        };
        self.commit_changes(next, session, changed.as_slice(), accepted)
    }

    fn commit_changes(
        &mut self,
        next: Mailbox,
        session: Option<i64>,
        changed: &[database::MessageChange],
        accepted: Option<&str>,
    ) -> Result<(), &'static str> {
        let revision = self.revision.checked_add(1).ok_or("revision exhausted")?;
        self.database
            .commit(revision, &next, session, changed, accepted)
            .map_err(|_| "could not save mailbox")?;
        self.navigation = None;
        self.mailbox = next;
        self.revision = revision;
        self.latest = self.metadata();
        let [change] = changed else {
            if !changed.is_empty() {
                self.latest["reloadHeaders"] = json!(true);
            }
            return Ok(());
        };
        let row = &self.mailbox.messages()[change.index];
        self.latest["index"] = json!(change.index);
        self.latest["header"] = header(row);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: SampleTime = SampleTime {
        date: "fixture date",
        time: "fixture time",
    };

    #[test]
    fn account_edits_publish_metadata_without_changing_message_identity() {
        use plunder_domain::{AccountChange, AccountId};
        let row = Message {
            account: "Work".into(),
            ..Default::default()
        };
        let key = row.key;
        let mut store = Store::disposable(vec![row], NOW, 8192).unwrap();
        let rename = |value: &str| Command::Account {
            account: AccountId::Work,
            change: AccountChange::Name(value.into()),
        };
        for invalid in ["  ", "PERSONAL", "a\nb", &"x".repeat(33)] {
            assert!(store.apply(rename(invalid)).is_err());
        }
        assert_eq!(store.latest()["revision"], 0);
        store.apply(rename("  Office  ")).unwrap();
        assert_eq!(store.latest()["revision"], 1);
        assert!(store.latest().get("header").is_none());
        assert_eq!(store.latest()["accounts"][0]["name"], "Office");
        assert_eq!(
            store.page(0, None).unwrap()["messages"][0]["account"],
            "Office"
        );
        assert_eq!(store.mailbox.messages()[0].key, key);
        assert_eq!(
            store.page(0, Some("office")).unwrap()["messages"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn pages_and_updates_do_not_expose_details() {
        let messages = (1..=10)
            .map(|id| Message {
                key: MessageKey {
                    id,
                    ..Default::default()
                },
                body: format!("Body {id}"),
                ..Default::default()
            })
            .collect();
        let mut store = Store::disposable(messages, NOW, 8192).unwrap();
        let page = store.page(0, None).unwrap();
        assert_eq!(page["messages"].as_array().unwrap().len(), 8);
        assert_eq!(page["next"], 8);
        assert_eq!(page["revision"], 0);
        let last = store.page(8, None).unwrap();
        assert_eq!(last["messages"].as_array().unwrap().len(), 2);
        assert!(last["next"].is_null());
        assert_eq!(store.page(usize::MAX, None).unwrap()["messages"], json!([]));
        let target = MessageKey {
            id: 10,
            ..Default::default()
        };
        assert_eq!(
            store.page(8, Some("body 10")).unwrap()["messages"],
            json!([target])
        );
        assert_eq!(store.detail(target).unwrap()["body"], "Body 10");
        store.apply(Command::Star { target }).unwrap();
        let update = store.latest();
        assert_eq!(update["index"], 9);
        assert_eq!(update["revision"], 1);
        assert_eq!(update["header"]["starred"], true);
        assert!(update.get("messages").is_none());
        for row in [&last["messages"][1], &update["header"]] {
            assert!(row.get("body").is_none());
            assert!(row.get("earlier").is_none());
        }
        let label = Command::Label {
            target,
            label: "x".repeat(8192),
        };
        assert!(store.apply(label).is_err());
        assert_eq!(store.page(0, None).unwrap()["revision"], 1);
    }

    #[test]
    fn oversize_draft_leaves_readable_state() {
        let mut store = Store::disposable(vec![], NOW, 8192).unwrap();
        let before = store.page(0, None).unwrap();
        let draft = Command::Save {
            format: None,
            recipient: "test@example.com".into(),
            subject: "A large draft".into(),
            body: "x".repeat(8192),
            account: plunder_domain::AccountId::Work,
            target: None,
            original: None,
        };
        assert!(store.apply(draft).is_err());
        assert_eq!(store.page(0, None).unwrap(), before);
    }
}
