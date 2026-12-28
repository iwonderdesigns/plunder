//! Volatile preview storage. No mail or drafts are written to disk.
use plunder_core::Mailbox;
use plunder_domain::Command;
use plunder_mail::{Message, MessageKey, SampleTime};
use serde_json::{Value, json};

const PAGE_SIZE: usize = 8;

pub struct MemoryStore {
    mailbox: Mailbox,
    revision: u32,
    latest: Value,
    max_bytes: usize,
}

// Explicit allowlist: no body, earlier messages or attachment bytes on the list path.
fn header(m: &Message) -> Value {
    json!({
        "accountId": m.key.account_id, "id": m.key.id, "account": m.account,
        "sender": m.sender, "address": m.address, "subject": m.subject,
        "time": m.time, "date": m.date, "preview": m.preview,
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

impl MemoryStore {
    pub fn new(
        messages: Vec<Message>,
        now: SampleTime,
        max_bytes: usize,
    ) -> Result<Self, &'static str> {
        for message in &messages {
            check_size(message, max_bytes)?;
        }
        Ok(Self {
            mailbox: Mailbox::new(messages, now),
            revision: 0,
            latest: json!({"revision": 0}),
            max_bytes,
        })
    }

    pub fn latest(&self) -> &Value {
        &self.latest
    }

    fn metadata(&self) -> Value {
        json!({"revision": self.revision, "moveRevision": self.mailbox.move_revision(),
            "undo": self.mailbox.can_undo(), "accounts": self.mailbox.accounts(),
            "defaultSender": self.mailbox.default_sender()})
    }

    pub fn page(&self, offset: usize, query: Option<&str>) -> Value {
        let rows = self.mailbox.messages();
        let offset = offset.min(rows.len());
        let end = (offset + PAGE_SIZE).min(rows.len());
        let mut page = self.metadata();
        page["next"] = json!((end < rows.len()).then_some(end));
        // Search only the local sample. Return keys, never matching body text.
        page["messages"] = if let Some(query) = query {
            let wanted = query.to_lowercase();
            rows[offset..end]
                .iter()
                .filter(|m| {
                    [
                        &m.sender,
                        &m.address,
                        &m.subject,
                        &m.body,
                        &m.attachment,
                        &m.account,
                        &m.label,
                    ]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&wanted))
                })
                .map(|m| json!(m.key))
                .collect()
        } else {
            rows[offset..end].iter().map(header).collect()
        };
        page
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
        // Validate user-supplied text before publishing the new revision.
        let target = if matches!(
            command,
            Command::Save { .. }
                | Command::Label { .. }
                | Command::Account {
                    change: plunder_domain::AccountChange::Name(_),
                    ..
                }
        ) {
            let mut next = self.mailbox.clone();
            let key = next.apply(command)?;
            // Renaming can also grow existing headers near the frame limit.
            for row in next
                .messages()
                .iter()
                .filter(|m| key.is_none_or(|k| m.key == k))
            {
                check_size(row, self.max_bytes)?;
            }
            self.mailbox = next;
            key
        } else {
            self.mailbox.apply(command)?
        };
        self.revision += 1;
        self.latest = self.metadata();
        let Some(target) = target else { return Ok(()) };
        let (index, row) = self
            .mailbox
            .messages()
            .iter()
            .enumerate()
            .find(|(_, m)| m.key == target)
            .expect("accepted command has a row");
        self.latest["index"] = json!(index);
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
        let mut store = MemoryStore::new(vec![row], NOW, 8192).unwrap();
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
        assert_eq!(store.page(0, None)["messages"][0]["account"], "Office");
        assert_eq!(store.mailbox.messages()[0].key, key);
        assert_eq!(
            store.page(0, Some("office"))["messages"]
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
        let mut store = MemoryStore::new(messages, NOW, 8192).unwrap();
        let page = store.page(0, None);
        assert_eq!(page["messages"].as_array().unwrap().len(), 8);
        assert_eq!(page["next"], 8);
        assert_eq!(page["revision"], 0);
        let last = store.page(8, None);
        assert_eq!(last["messages"].as_array().unwrap().len(), 2);
        assert!(last["next"].is_null());
        assert_eq!(store.page(usize::MAX, None)["messages"], json!([]));
        let target = MessageKey {
            id: 10,
            ..Default::default()
        };
        assert_eq!(store.page(8, Some("body 10"))["messages"], json!([target]));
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
        assert_eq!(store.page(0, None)["revision"], 1);
    }

    #[test]
    fn oversize_draft_leaves_readable_state() {
        let mut store = MemoryStore::new(vec![], NOW, 8192).unwrap();
        let before = store.page(0, None);
        let draft = Command::Save {
            recipient: "test@example.com".into(),
            subject: "A large draft".into(),
            body: "x".repeat(8192),
            account: plunder_domain::AccountId::Work,
            target: None,
            original: None,
        };
        assert!(store.apply(draft).is_err());
        assert_eq!(store.page(0, None), before);
    }
}
