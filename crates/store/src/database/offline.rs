//! Only a byte-for-byte match to a replaceable fixture can enter retention.
//! Pin membership follows current headers, including moves and label changes.
use super::{records, unavailable};
use crate::Store;
use plunder_domain::{AccountId, Folder, MessageKey, Offline, Pin, Retention};
use plunder_mail::Message;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;

#[derive(Default, Serialize, Deserialize)]
struct Policy {
    retention: Retention,
    pins: Vec<Pin>,
}

impl Policy {
    fn pinned(&self, row: &Message) -> bool {
        self.pins.iter().any(|pin| match pin {
            Pin::Account => true,
            Pin::Message(id) => row.key.id == *id,
            Pin::Label(label) => row.label == *label,
            Pin::Folder(folder) => row.folder == *folder,
        })
    }
}

fn source<'a>(fixtures: &'a [Message], row: &Message) -> Option<&'a Message> {
    fixtures.iter().find(|m| {
        m.key == row.key
            && m.content_revision == row.content_revision
            && m.folder == Folder::Inbox
            && m.subject == row.subject
            && m.address == row.address
            && m.provider_id == row.provider_id
            && !m.body.is_empty()
    })
}

impl Store {
    pub fn has_retention(&self, account: AccountId) -> io::Result<bool> {
        self.database
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM offline WHERE account=?1)",
                [account.as_str()],
                |r| r.get(0),
            )
            .map_err(unavailable)
    }

    pub fn offline(
        &mut self,
        account: AccountId,
        action: Offline,
        fixtures: &[Message],
        now: i64,
    ) -> io::Result<Value> {
        self.sweep(account, action, fixtures, now, None)
    }

    pub fn read_body(
        &mut self,
        target: MessageKey,
        fixtures: &[Message],
        now: i64,
    ) -> Result<Value, &'static str> {
        let mut detail = self.detail(target)?;
        if detail["folder"] == "drafts" {
            return Ok(detail);
        }
        let db = &self.database.connection;
        let missing=db.execute("UPDATE body_access SET touched=?3 WHERE account=?1 AND message=?2 AND missing IS NULL",
            (target.account_id.as_str(),target.id,now)).map_err(|_|"could not update access time")?==0;
        if missing && detail["body"] == "" {
            let row = self
                .mailbox
                .messages()
                .iter()
                .find(|m| m.key == target)
                .ok_or("unknown message ID")?;
            let expected:Option<Vec<u8>>=db.query_row("SELECT missing FROM body_access WHERE account=?1 AND message=?2 AND missing IS NOT NULL",
                (target.account_id.as_str(),target.id),|r|r.get(0)).optional().map_err(|_|"cache unavailable")?;
            if let Some(hash) = expected {
                let original = source(fixtures, row)
                    .filter(|m| Sha256::digest(m.body.as_bytes()).as_slice() == hash)
                    .ok_or("body unavailable offline")?;
                detail["body"] = json!(original.body);
                self.sweep(
                    target.account_id,
                    Offline::Status,
                    fixtures,
                    now,
                    Some(target.id),
                )
                .map_err(|_| "could not refresh body")?;
            }
        } else if missing {
            db.execute(
                "INSERT OR IGNORE INTO body_access VALUES(?1,?2,?3,NULL)",
                (target.account_id.as_str(), target.id, now),
            )
            .map_err(|_| "could not record access")?;
        }
        Ok(detail)
    }

    fn sweep(
        &mut self,
        account: AccountId,
        action: Offline,
        fixtures: &[Message],
        now: i64,
        read: Option<u32>,
    ) -> io::Result<Value> {
        let name = account.as_str();
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        let bytes: Option<Vec<u8>> = tx
            .query_row(
                "SELECT options FROM offline WHERE account=?1",
                [name],
                |r| r.get(0),
            )
            .optional()
            .map_err(unavailable)?;
        let mut policy: Policy = bytes
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()?
            .unwrap_or_default();
        let changed = !matches!(action, Offline::Status);
        match action {
            Offline::Retain(Retention::Days(0)) => {
                return Err(io::Error::other("expected positive days"));
            }
            Offline::Retain(mode) => policy.retention = mode,
            Offline::Pin(pin, on) => {
                if matches!(&pin,Pin::Label(l) if l.is_empty() || l.len()>128)
                    || matches!(pin,Pin::Message(id) if !self.mailbox.messages().iter().any(|m|m.key==MessageKey{account_id:account,id}))
                {
                    return Err(io::Error::other("invalid offline target"));
                }
                policy.pins.retain(|p| p != &pin);
                if on {
                    policy.pins.push(pin);
                }
            }
            Offline::Status => (),
        }
        if changed {
            tx.execute(
                "INSERT OR REPLACE INTO offline VALUES(?1,?2)",
                (name, serde_json::to_vec(&policy)?),
            )
            .map_err(unavailable)?;
        }
        let mut candidates = Vec::new();
        let mut failed = 0;
        let mut pinned = 0;
        let mut bytes = 0u64;
        for (index, row) in self.mailbox.messages().iter().enumerate() {
            if row.key.account_id != account || row.origin.unwrap_or(row.folder) != Folder::Inbox {
                continue;
            }
            let id = row.key.id;
            let access: Option<(i64, Option<Vec<u8>>)> = tx
                .query_row(
                    "SELECT touched,missing FROM body_access WHERE account=?1 AND message=?2",
                    (name, id),
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(unavailable)?;
            let (mut touched, hash) = access.unwrap_or((now, None));
            let pin = policy.pinned(row);
            let Some(original) = source(fixtures, row).filter(|m| match &hash {
                Some(h) => row.body.is_empty() && Sha256::digest(m.body.as_bytes()).as_slice() == h,
                None => row.body == m.body,
            }) else {
                if pin && row.body.is_empty() {
                    failed += 1;
                }
                continue;
            };
            if read == Some(id) || (pin && hash.is_some()) {
                touched = now;
            }
            let size = original.body.len() as u64;
            let keep = pin
                || read == Some(id)
                || (hash.is_none()
                    && !matches!(policy.retention,Retention::Days(days) if now.saturating_sub(touched)>=i64::from(days)*86_400_000));
            if pin {
                pinned += 1;
            }
            if keep {
                bytes += size;
            }
            candidates.push((touched, index, pin, keep, original));
        }
        candidates.sort_by_key(|c| (c.0, c.1));
        let mut edits = Vec::new();
        let mut cached = 0;
        for (touched, index, pin, mut keep, original) in candidates {
            let row = &self.mailbox.messages()[index];
            if keep && !pin && matches!(policy.retention,Retention::Bytes(limit) if bytes>limit) {
                keep = false;
                bytes -= original.body.len() as u64;
            }
            cached += usize::from(keep);
            if keep == row.body.is_empty() {
                edits.push((
                    index,
                    if keep {
                        original.body.clone()
                    } else {
                        String::new()
                    },
                ));
            }
            let hash = (!keep).then(|| Sha256::digest(original.body.as_bytes()).to_vec());
            tx.execute(
                "INSERT INTO body_access VALUES(?1,?2,?3,?4) ON CONFLICT(account,message)
                DO UPDATE SET touched=excluded.touched,missing=excluded.missing
                WHERE touched<>excluded.touched OR missing IS NOT excluded.missing",
                (name, row.key.id, touched, hash),
            )
            .map_err(unavailable)?;
        }
        let mut staged = None;
        if !edits.is_empty() {
            let mut next = self.mailbox.clone();
            let revision = self
                .revision
                .checked_add(1)
                .ok_or_else(|| io::Error::other("revision exhausted"))?;
            for (index, body) in edits {
                next.set_cached_body(next.messages()[index].key, body)
                    .map_err(io::Error::other)?;
                records::write(&tx, &next.messages()[index], false, false, revision)?;
            }
            tx.execute("UPDATE mailbox SET revision=?1 WHERE id=1", [revision])
                .map_err(unavailable)?;
            staged = Some((revision, next));
        }
        tx.commit().map_err(unavailable)?;
        if let Some((revision, next)) = staged {
            self.mailbox = next;
            self.revision = revision;
            self.navigation = None;
            self.latest = self.metadata();
        }
        Ok(
            json!({"account":account,"policy":policy,"cached":cached,"pinned":pinned,"failed":failed,
            "bytes":bytes,"overBudget":matches!(policy.retention,Retention::Bytes(limit) if bytes>limit)}),
        )
    }
}
