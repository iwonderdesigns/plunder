//! Volatile preview storage. No mail or drafts are written to disk.
use plunder_core::Mailbox;
use plunder_domain::Command;
use plunder_mail::Message;
use serde_json::Value;

pub struct MemoryStore {
    mailbox: Mailbox,
    snapshot: Value,
    max_bytes: usize,
}

impl MemoryStore {
    pub fn new(messages: Vec<Message>, max_bytes: usize) -> Result<Self, &'static str> {
        Self::prepare(Mailbox::new(messages), max_bytes)
    }

    fn prepare(mailbox: Mailbox, max_bytes: usize) -> Result<Self, &'static str> {
        let snapshot = serde_json::to_value(&mailbox).map_err(|_| "cannot encode mailbox")?;
        if snapshot.to_string().len() > max_bytes {
            return Err("sample mailbox exceeds the preview size limit");
        }
        Ok(Self {
            mailbox,
            snapshot,
            max_bytes,
        })
    }

    pub fn snapshot(&self) -> &Value {
        &self.snapshot
    }

    pub fn apply(&mut self, command: Command) -> Result<(), &'static str> {
        // Copy-on-write is for the small preview. Reject updates that would
        // leave clients unable to read the next snapshot.
        let mut next = self.mailbox.clone();
        next.apply(command)?;
        *self = Self::prepare(next, self.max_bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversize_draft_leaves_readable_state() {
        let mut store = MemoryStore::new(vec![], 1024).unwrap();
        let before = store.snapshot().clone();
        let draft = Command::Save {
            recipient: "test@example.com".into(),
            subject: "A large draft".into(),
            body: "x".repeat(1024),
            account: plunder_domain::AccountId::Work,
            target: None,
        };
        assert!(store.apply(draft).is_err());
        assert_eq!(store.snapshot(), &before);
    }
}
