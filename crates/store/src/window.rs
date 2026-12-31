//! A disposable index of matching positions, invalidated on every commit.
//! Only a viewport and the selected header cross the desktop connection.
use crate::Store;
use plunder_domain::{AccountId, Folder, HeaderWindow, MessageKey};
use plunder_mail::Message;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) const LIMIT: usize = 96;
const VIEWS: [&str; 11] = [
    "inbox",
    "stars",
    "drafts",
    "sent",
    "archive",
    "trash",
    "account:work",
    "account:personal",
    "Studio",
    "Travel",
    "Receipts",
];

pub(super) struct Navigation {
    view: String,
    unread: bool,
    query: String,
    rows: Vec<usize>,
    counts: Value,
}

impl Store {
    fn matches_view(&self, m: &Message, view: &str) -> bool {
        if m.snooze_until.is_some() && (view == "inbox" || view.starts_with("account:")) {
            return false;
        }
        match view {
            "inbox" => {
                m.folder == Folder::Inbox
                    && self
                        .mailbox
                        .accounts()
                        .iter()
                        .any(|a| a.account_id == m.key.account_id && a.unified)
            }
            "stars" => m.starred && m.folder != Folder::Trash,
            "drafts" => m.folder == Folder::Drafts,
            "sent" => m.folder == Folder::Sent,
            "archive" => m.folder == Folder::Archive,
            "trash" => m.folder == Folder::Trash,
            "account:work" => m.folder == Folder::Inbox && m.key.account_id == AccountId::Work,
            "account:personal" => {
                m.folder == Folder::Inbox && m.key.account_id == AccountId::Personal
            }
            _ => m.folder != Folder::Trash && m.label == view,
        }
    }

    fn matching_rows(
        &self,
        view: &str,
        unread: bool,
        query: &str,
    ) -> Result<Vec<usize>, &'static str> {
        let mut hits = HashSet::new();
        if !query.is_empty() {
            let mut cursor = 0;
            loop {
                let (keys, next) = self
                    .database
                    .search(self.mailbox.accounts(), self.revision, cursor, query)
                    .map_err(|_| "cannot search mailbox")?;
                hits.extend(keys);
                let Some(next) = next else { break };
                cursor = next;
            }
        }
        Ok(self
            .mailbox
            .messages()
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                ((!unread || m.unread)
                    && self.matches_view(m, view)
                    && (query.is_empty() || hits.contains(&m.key)))
                .then_some(i)
            })
            .collect())
    }

    pub fn window(&mut self, request: HeaderWindow) -> Result<Value, &'static str> {
        if !VIEWS.contains(&request.view.as_str()) {
            return Err("unknown mailbox view");
        }
        let messages = self.mailbox.messages();
        if !self.navigation.as_ref().is_some_and(|n| {
            n.view == request.view && n.unread == request.unread && n.query == request.query
        }) {
            let mut counts = json!({});
            for view in VIEWS {
                counts[view] = json!(
                    messages
                        .iter()
                        .filter(|m| (m.unread || view == "drafts") && self.matches_view(m, view))
                        .count()
                );
            }
            self.navigation = Some(Navigation {
                rows: self.matching_rows(&request.view, request.unread, &request.query)?,
                view: request.view,
                unread: request.unread,
                query: request.query,
                counts,
            });
        }
        let nav = self.navigation.as_ref().unwrap();
        let rows = &nav.rows;
        let total = rows.len();
        let position = request
            .selected
            .and_then(|key| {
                if rows
                    .get(request.position)
                    .is_some_and(|&i| messages[i].key == key)
                {
                    Some(request.position)
                } else {
                    rows.iter().position(|&i| messages[i].key == key)
                }
            })
            .unwrap_or(request.position)
            .min(total.saturating_sub(1));
        let center = request
            .center
            .unwrap_or(position)
            .min(total.saturating_sub(1));
        let mut start = center
            .saturating_sub(LIMIT / 2)
            .min(total.saturating_sub(LIMIT));
        let mut end = (start + LIMIT).min(total);
        let read = |m: &Message| {
            self.database
                .header_at(m)
                .map_err(|_| "cannot read mailbox header")
        };
        let mut page = self.page_metadata();
        page["counts"] = nav.counts.clone();
        page["total"] = json!(total);
        page["position"] = json!(position);
        page["selected"] = rows
            .get(position)
            .map(|&i| read(&messages[i]))
            .transpose()?
            .unwrap_or_default();
        page["reminderMail"] = messages
            .iter()
            .find(|m| {
                m.key
                    == MessageKey {
                        account_id: AccountId::Work,
                        id: 1,
                    }
            })
            .map(read)
            .transpose()?
            .unwrap_or_default();
        // Agenda messages can fall outside the visible page or active filter.
        // Pin only the short fields used by the workspace, never a full body.
        if !request.reminders.is_empty() {
            let keys: HashSet<_> = request.reminders.into_iter().collect();
            let mut pins = vec![];
            let mut bytes = 0;
            for m in messages.iter().filter(|m| keys.contains(&m.key)) {
                let pin = json!({"accountId":m.key.account_id,"id":m.key.id,"account":m.account,
                    "sender":m.sender,"subject":m.subject,"preview":m.preview,"folder":m.folder});
                bytes += pin.to_string().len() + 1;
                if bytes > self.max_bytes / 8 {
                    break;
                }
                pins.push(pin);
            }
            page["reminderMails"] = Value::Array(pins);
        }
        if let Some(query) = request.preview {
            let count = if query == nav.query {
                total
            } else {
                self.matching_rows(&nav.view, nav.unread, &query)?.len()
            };
            page["found"] = json!(count);
        }
        // Each header fits one eighth of the frame. Shrink an unusually
        // large viewport around its center, leaving space for pinned rows.
        loop {
            let mut items = Vec::new();
            let mut bytes = 0;
            for &i in &rows[start..end] {
                let item = read(&messages[i])?;
                bytes += item.to_string().len() + 1;
                if bytes > self.max_bytes / 2 && end - start > 4 {
                    break;
                }
                items.push(item);
            }
            if items.len() == end - start {
                page["start"] = json!(start);
                page["messages"] = Value::Array(items);
                return Ok(page);
            }
            let width = (end - start) / 2;
            start = center.saturating_sub(width / 2).min(total - width);
            end = start + width;
        }
    }
}
