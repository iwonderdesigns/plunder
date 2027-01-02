//! Gmail presents the same message under different UIDs in Inbox and All Mail.
//! Only change the Inbox label. Never MOVE, delete or expunge an All Mail row.
use super::*;
use imap_proto::{AttributeValue, Response};

fn message_id<T: Read + io::Write>(client: &mut imap::Session<T>, uid: u32) -> Result<u64> {
    let data = client
        .run_command_and_read_response(format!("UID FETCH {uid} (UID X-GM-MSGID)"))
        .map_err(offline)?;
    let mut remaining = data.as_slice();
    let mut found = None;
    while !remaining.is_empty() {
        let (rest, response) = Response::from_bytes(remaining).map_err(invalid)?;
        remaining = rest;
        if let Response::Fetch(_, fields) = response
            && fields.contains(&AttributeValue::Uid(uid))
        {
            for field in fields {
                if let AttributeValue::GmailMsgId(id) = field
                    && (id == 0 || found.replace(id).is_some())
                {
                    return Err(Error::Stale);
                }
            }
        }
    }
    found.ok_or(Error::Stale)
}

fn locate<T: Read + io::Write>(client: &mut imap::Session<T>, id: u64) -> Result<u32> {
    let hits = client
        .uid_search(format!("X-GM-MSGID {id}"))
        .map_err(offline)?;
    if hits.len() != 1 {
        return Err(Error::Stale);
    }
    hits.into_iter().find(|&uid| uid != 0).ok_or(Error::Stale)
}

fn in_inbox<T: Read + io::Write>(client: &mut imap::Session<T>, uid: u32) -> Result<bool> {
    let rows = client
        .uid_fetch(uid.to_string(), "(UID X-GM-LABELS)")
        .map_err(offline)?;
    let mut labels = rows
        .iter()
        .rev()
        .find(|r| r.uid == Some(uid))
        .and_then(|r| r.gmail_labels())
        .ok_or(Error::Stale)?;
    Ok(labels.any(|s| s.eq_ignore_ascii_case(r"\Inbox")))
}

impl<T: Read + io::Write> Session<T> {
    pub(super) fn gmail_inbox_label(&mut self, id: &str, from: &str, to: &str) -> Result<String> {
        let Self::Imap(client, epoch, folder, ..) = self else {
            return Err(Error::Invalid);
        };
        if folder != from || (from == "INBOX") == (to == "INBOX") {
            return Err(Error::Stale);
        }
        let uid = pages::imap_uid(id, folder, *epoch)?;
        let mid = message_id(client, uid)?;
        let restore = to == "INBOX";
        // All Mail remains selected and the UID stays valid across label changes.
        if !restore {
            self.select_folder(to, true)?;
        }
        let Self::Imap(client, ..) = self else {
            unreachable!()
        };
        let target = if restore { uid } else { locate(client, mid)? };
        if in_inbox(client, target)? != restore {
            let op = if restore { "+" } else { "-" };
            client
                .uid_store(target.to_string(), format!(r"{op}X-GM-LABELS (\Inbox)"))
                .map_err(offline)?;
            if in_inbox(client, target)? != restore {
                return Err(Error::Stale);
            }
        }
        if restore {
            self.select_folder("INBOX", true)?;
        }
        let Self::Imap(client, epoch, folder, ..) = self else {
            unreachable!()
        };
        let dest = if restore {
            locate(client, mid)?
        } else {
            target
        };
        Ok(format!("{}-{dest}", pages::imap_prefix(folder, *epoch)))
    }
}
