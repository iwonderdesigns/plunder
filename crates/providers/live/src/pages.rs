use super::{auth::GMAIL, sync::*, *};
use chrono::DateTime;
use mailparse::MailHeaderMap;
use std::collections::{BTreeSet, HashMap};
use url::Url;
pub fn safe_id(id: &str) -> Result<&str> {
    if !id.is_empty()
        && id.len() <= 255
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(id)
    } else {
        Err(Error::Invalid)
    }
}
fn strings(v: &Value) -> Result<Vec<String>> {
    v.as_array()
        .ok_or(Error::Invalid)?
        .iter()
        .map(|v| Ok(v.as_str().ok_or(Error::Invalid)?.to_owned()))
        .collect()
}
fn gmail_header(v: &Value) -> Result<Header> {
    let labels = if v["labelIds"].is_null() {
        vec![]
    } else {
        strings(&v["labelIds"])?
    };
    let get = |key: &str| {
        v["payload"]["headers"]
            .as_array()
            .and_then(|hs| {
                hs.iter().find(|h| {
                    h["name"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(key))
                })
            })
            .and_then(|h| h["value"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    Ok(Header {
        thread_id: v["threadId"].as_str().unwrap_or_default().to_owned(),
        id: safe_id(field(v, "id")?)?.into(),
        received: field(v, "internalDate")?.parse::<i64>().map_err(invalid)? / 1000,
        message_id: get("message-id"),
        references: format!("{} {}", get("references"), get("in-reply-to")),
        sender: get("from"),
        reply_to: get("reply-to"),
        recipients: format!("{}, {}", get("to"), get("cc"))
            .trim_matches([',', ' '])
            .to_owned(),
        subject: get("subject"),
        starred: labels.iter().any(|s| s == "STARRED"),
        unread: labels.iter().any(|s| s == "UNREAD"),
        labels,
    })
}
fn gmail(mut get: impl FnMut(&str) -> Result<Value>, s: &mut State) -> Result<Page> {
    let mut page = Page::default();
    if s.cursor.is_empty() {
        s.cursor = field(&get(&format!("{GMAIL}/profile"))?, "historyId")?.into()
    }
    let mut url = Url::parse(&format!(
        "{GMAIL}/{}",
        if s.incremental { "history" } else { "messages" }
    ))
    .unwrap();
    url.query_pairs_mut().append_pair("maxResults", "40");
    if s.incremental {
        url.query_pairs_mut()
            .append_pair("startHistoryId", &s.cursor);
    } else if s.since != i64::MIN {
        url.query_pairs_mut()
            .append_pair("q", &format!("after:{}", s.since - 1));
    }
    if !s.page.is_empty() {
        url.query_pairs_mut().append_pair("pageToken", &s.page);
    }
    let v = get(url.as_str()).map_err(|e| {
        if e == Error::Missing || e == Error::Invalid && !s.page.is_empty() {
            Error::Stale
        } else {
            e
        }
    })?;
    let mut ids = BTreeSet::new();
    let mut add = |m: &Value| -> Result<()> {
        ids.insert(safe_id(field(m, "id")?)?.to_owned());
        Ok(())
    };
    if s.incremental {
        for h in v["history"].as_array().into_iter().flatten() {
            for m in h["messages"].as_array().into_iter().flatten() {
                add(m)?
            }
            for k in [
                "messagesAdded",
                "messagesDeleted",
                "labelsAdded",
                "labelsRemoved",
            ] {
                for change in h[k].as_array().into_iter().flatten() {
                    add(&change["message"])?
                }
            }
        }
    } else {
        for m in v["messages"].as_array().into_iter().flatten() {
            add(m)?
        }
    }
    for id in ids {
        match get(&format!(
            "{GMAIL}/messages/{id}?format=metadata&metadataHeaders=Subject&metadataHeaders=From&metadataHeaders=Reply-To&metadataHeaders=To&metadataHeaders=Cc&metadataHeaders=Message-ID&metadataHeaders=In-Reply-To&metadataHeaders=References"
        )) {
            Ok(v) => {
                let row = gmail_header(&v)?;
                if row.id != id {
                    return Err(Error::Invalid);
                }
                page.rows.push(row)
            }
            Err(Error::Missing) => page.deleted.push(id),
            Err(e) => return Err(e),
        }
    }
    s.page = v["nextPageToken"].as_str().unwrap_or_default().into();
    if s.page.is_empty() {
        if s.incremental {
            s.cursor = field(&v, "historyId")?.into();
            page.done = true
        }
        s.incremental = true
    }
    Ok(page)
}
fn jmap(mut call: impl FnMut(&str, Value) -> Result<Value>, s: &mut State) -> Result<Page> {
    let mut page = Page::default();
    let ids = if s.incremental {
        let v = call(
            "Email/changes",
            json!({"sinceState":s.cursor,"maxChanges":40}),
        )?;
        let mut ids = strings(&v["created"])?;
        ids.extend(strings(&v["updated"])?);
        page.deleted = strings(&v["destroyed"])?;
        s.cursor = field(&v, "newState")?.into();
        page.done = !v["hasMoreChanges"].as_bool().ok_or(Error::Invalid)?;
        ids
    } else {
        if s.cursor.is_empty() {
            s.cursor = field(
                &call("Email/get", json!({"ids":[],"properties":["id"]}))?,
                "state",
            )?
            .into()
        }
        let position = s.page.parse::<usize>().unwrap_or(0);
        let filter = if s.since == i64::MIN {
            Value::Null
        } else {
            let date = DateTime::from_timestamp(s.since, 0).ok_or(Error::Invalid)?;
            json!({"after":date.format("%FT%TZ").to_string()})
        };
        let v = call(
            "Email/query",
            json!({"filter":filter,"sort":[{"property":"receivedAt","isAscending":false}],"limit":40,"position":position}),
        )?;
        let ids = strings(&v["ids"])?;
        s.page = (position + ids.len()).to_string();
        if ids.is_empty() {
            s.incremental = true;
            s.page.clear()
        }
        ids
    };
    if !ids.is_empty() {
        let v = call(
            "Email/get",
            json!({"ids":ids,"properties":["id","threadId","receivedAt","subject","messageId","inReplyTo","references","from","replyTo","to","cc","mailboxIds","keywords"]}),
        )?;
        page.deleted.extend(strings(&v["notFound"])?);
        for m in v["list"].as_array().ok_or(Error::Invalid)? {
            let id = field(m, "id")?;
            if !ids.iter().any(|i| i == id) {
                return Err(Error::Invalid);
            }
            let addresses = |key: &str| {
                m[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|address| address["email"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            page.rows.push(Header {
                id: id.into(),
                thread_id: m["threadId"].as_str().unwrap_or_default().to_owned(),
                message_id: m["messageId"][0]
                    .as_str()
                    .map(|s| format!("<{s}>"))
                    .unwrap_or_default(),
                references: ["references", "inReplyTo"]
                    .iter()
                    .flat_map(|key| m[*key].as_array().into_iter().flatten())
                    .filter_map(Value::as_str)
                    .map(|s| format!("<{s}>"))
                    .collect::<Vec<_>>()
                    .join(" "),
                reply_to: addresses("replyTo"),
                recipients: format!("{}, {}", addresses("to"), addresses("cc"))
                    .trim_matches([',', ' '])
                    .to_owned(),
                received: DateTime::parse_from_rfc3339(field(m, "receivedAt")?)
                    .map_err(invalid)?
                    .timestamp(),
                sender: m["from"][0]["email"].as_str().unwrap_or_default().into(),
                subject: m["subject"].as_str().unwrap_or_default().into(),
                starred: m["keywords"]["$flagged"] == true,
                unread: m["keywords"]["$seen"] != true,
                labels: m["mailboxIds"]
                    .as_object()
                    .ok_or(Error::Invalid)?
                    .keys()
                    .cloned()
                    .collect(),
            })
        }
    }
    Ok(page)
}
// The IMAP crate returns noncanonical spellings of system flags as
// Custom. Both sync and edit readback must interpret them identically.
pub(super) fn imap_flags(flags: &[imap::types::Flag<'_>]) -> (bool, bool) {
    use imap::types::Flag;
    let mut unread = true;
    let mut starred = false;
    for flag in flags {
        match flag {
            Flag::Seen => unread = false,
            Flag::Flagged => starred = true,
            Flag::Custom(name) if name.eq_ignore_ascii_case(r"\Seen") => unread = false,
            Flag::Custom(name) if name.eq_ignore_ascii_case(r"\Flagged") => starred = true,
            _ => (),
        }
    }
    (unread, starred)
}

// Inbox keeps its original identity. UIDs and UIDVALIDITY are mailbox-local.
pub(super) fn imap_prefix(folder: &str, epoch: u32) -> String {
    use sha2::{Digest, Sha256};
    if folder == "INBOX" {
        epoch.to_string()
    } else {
        format!("arc{:x}_{epoch}", Sha256::digest(folder.as_bytes()))
    }
}

pub(super) fn imap_uid(id: &str, folder: &str, epoch: u32) -> Result<u32> {
    let (prefix, number) = id.split_once('-').ok_or(Error::Invalid)?;
    let uid = number.parse::<u32>().map_err(invalid)?;
    if prefix != imap_prefix(folder, epoch) || uid == 0 || uid.to_string() != number {
        return Err(Error::Stale);
    }
    Ok(uid)
}

// Gmail All Mail includes the Inbox. Use the same membership predicate
// for import and eviction so an external restore removes the archive row.
fn imap_membership(query: &str, gmail_archive: bool) -> String {
    if gmail_archive {
        format!(r#"{query} X-GM-RAW "-in:inbox -in:drafts -in:sent -in:spam -in:trash""#)
    } else {
        query.to_string()
    }
}

fn imap_page<T: io::Read + io::Write>(
    client: &mut imap::Session<T>,
    epoch: u32,
    folder: &str,
    s: &mut State,
    known: &mut HashMap<String, (bool, bool)>,
) -> Result<Page> {
    let mut page = Page::default();
    let namespace = imap_prefix(folder, epoch);
    let key = |uid: u32| format!("{namespace}-{uid}");
    if s.imap_pending.is_none() {
        let query = if s.since == i64::MIN {
            "ALL".into()
        } else {
            let date =
                DateTime::from_timestamp(s.since.saturating_sub(86400), 0).ok_or(Error::Invalid)?;
            format!("SINCE {}", date.format("%d-%b-%Y"))
        };
        let search = |q: &str| imap_membership(q, s.gmail_archive);
        let ids = client.uid_search(search(&query)).map_err(offline)?;
        let flags = |flag: &str| {
            if query == "ALL" {
                flag.to_owned()
            } else {
                format!("{query} {flag}")
            }
        };
        let unseen = client.uid_search(flags("UNSEEN")).map_err(offline)?;
        let flagged = client.uid_search(flags("FLAGGED")).map_err(offline)?;
        let mut pending = ids
            .iter()
            .copied()
            .filter(|uid| {
                known.get(&key(*uid)) != Some(&(unseen.contains(uid), flagged.contains(uid)))
            })
            .collect::<Vec<_>>();
        pending.sort_unstable();
        // A row absent from SINCE may simply have aged out. Verify only
        // missing cached UIDs, with the same Gmail membership filter.
        let mut missing = Vec::new();
        for k in known
            .keys()
            .filter(|k| k.starts_with("arc") == (folder != "INBOX"))
        {
            let (prefix, uid) = k.split_once('-').ok_or(Error::Invalid)?;
            let uid: u32 = uid.parse().map_err(invalid)?;
            if prefix != namespace || (query == "ALL" && !ids.contains(&uid)) {
                page.deleted.push(k.clone());
            } else if !ids.contains(&uid) {
                missing.push(uid);
            }
        }
        for chunk in missing.chunks(250) {
            let set = chunk
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let found = client
                .uid_search(search(&format!("UID {set}")))
                .map_err(offline)?;
            page.deleted.extend(
                chunk
                    .iter()
                    .filter(|uid| !found.contains(uid))
                    .map(|uid| key(*uid)),
            );
        }
        s.imap_pending = Some(pending);
    }
    let pending = s.imap_pending.as_mut().unwrap();
    let batch = pending.split_off(pending.len().saturating_sub(40));
    page.done = pending.is_empty();
    if !batch.is_empty() {
        let set = batch
            .iter()
            .rev()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetched = client
            .uid_fetch(set, "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER])")
            .map_err(offline)?;
        for f in fetched.iter() {
            let Some(uid) = f.uid else { continue };
            let Some(header) = f.header() else { continue };
            let (h, _) = mailparse::parse_headers(header).map_err(invalid)?;
            let id = key(uid);
            let (unread, starred) = imap_flags(f.flags());
            page.rows.push(Header {
                starred,
                thread_id: String::new(),
                id,
                received: f.internal_date().ok_or(Error::Invalid)?.timestamp(),
                reply_to: h.get_first_value("Reply-To").unwrap_or_default(),
                recipients: h
                    .get_all_values("To")
                    .into_iter()
                    .chain(h.get_all_values("Cc"))
                    .collect::<Vec<_>>()
                    .join(", "),
                message_id: h.get_first_value("Message-ID").unwrap_or_default(),
                references: format!(
                    "{} {}",
                    h.get_first_value("References").unwrap_or_default(),
                    h.get_first_value("In-Reply-To").unwrap_or_default()
                ),
                sender: h.get_first_value("From").unwrap_or_default(),
                subject: h.get_first_value("Subject").unwrap_or_default(),
                unread,
                labels: vec![folder.into()],
            });
        }
        // A UID can disappear after SEARCH. The next pass will reconcile it.
        if page.rows.is_empty() && !fetched.is_empty() {
            return Err(Error::Offline);
        }
    }
    s.cursor = epoch.to_string();
    s.incremental = true;
    Ok(page)
}
impl Source for Session {
    fn archive_scan(&self) -> bool {
        matches!(self,Session::Imap(_,_,folder) if folder!="INBOX")
    }
    fn needs_known_flags(&self) -> bool {
        matches!(self, Session::Imap(..))
    }

    fn missing(&mut self, ids: &[String]) -> Result<Vec<String>> {
        match self {
            Session::Gmail(w) => {
                let mut gone = vec![];
                for id in ids {
                    match w.get(&format!("{GMAIL}/messages/{}?format=minimal", safe_id(id)?)) {
                        Err(Error::Missing) => gone.push(id.clone()),
                        Err(e) => return Err(e),
                        Ok(_) => (),
                    }
                }
                Ok(gone)
            }
            Session::Jmap(w, url, a) => strings(
                &w.call(url, a, "Email/get", json!({"ids":ids,"properties":["id"]}))?["notFound"],
            ),
            Session::Imap(..) => Ok(vec![]),
        }
    }

    fn page(
        &mut self,
        state: &mut State,
        known: &mut HashMap<String, (bool, bool)>,
    ) -> Result<Page> {
        match self {
            Session::Gmail(w) => gmail(|u| w.get(u), state),
            Session::Jmap(w, url, a) => jmap(|m, v| w.call(url, a, m, v), state),
            Session::Imap(c, epoch, folder) => imap_page(c, *epoch, folder, state, known),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gmail_replays_from_initial_history_and_removes_confirmed_deletion() {
        let mut s = State {
            since: 10,
            ..State::default()
        };
        let first=gmail(|url|{
 if url.ends_with("/profile"){return Ok(json!({"historyId":"42"}))}
 if url.contains("format=metadata"){return Ok(json!({"id":"abc","internalDate":"12000","labelIds":["UNREAD"],"payload":{"headers":[{"name":"Subject","value":"synthetic"}]}}))}
 assert!(url.contains("after%3A9"));Ok(json!({"messages":[{"id":"abc"}]}))
 },&mut s).unwrap();
        assert_eq!(first.rows[0].subject, "synthetic");
        assert!(!first.done);
        let replay=gmail(|url|{
 if url.contains("/history?"){assert!(url.contains("startHistoryId=42"));return Ok(json!({"historyId":"44","history":[{"messagesDeleted":[{"message":{"id":"abc"}}]}]}))}
 Err(Error::Missing)
 },&mut s).unwrap();
        assert!(replay.done);
        assert_eq!(replay.deleted, ["abc"]);
        assert_eq!(s.cursor, "44");
        assert!(matches!(
            gmail(|_| Err(Error::Missing), &mut s),
            Err(Error::Stale)
        ));
    }
    #[test]
    fn jmap_uses_email_state_and_carries_memberships() {
        let mut s = State::default();
        let first=jmap(|m,v|match m{
 "Email/query"=>Ok(json!({"ids":["abc"]})),
 "Email/get" if v["ids"]==json!([])=>Ok(json!({"state":"start"})),
 "Email/get"=>Ok(json!({"notFound":[],"list":[{"id":"abc","keywords":{"$seen":true},"mailboxIds":{"one":true,"two":true},"receivedAt":"2025-01-01T00:00:00Z"}]})),
 _=>panic!()
 },&mut s).unwrap();
        assert_eq!(first.rows[0].labels, ["one", "two"]);
        assert!(!first.rows[0].unread);
        jmap(|_, _| Ok(json!({"ids":[]})), &mut s).unwrap();
        let changes=jmap(|m,v|{
 assert_eq!(m,"Email/changes");assert_eq!(v["sinceState"],"start");
 Ok(json!({"created":[],"updated":[],"destroyed":["abc"],"newState":"end","hasMoreChanges":false}))
 },&mut s).unwrap();
        assert!(changes.done);
        assert_eq!(changes.deleted, ["abc"]);
        assert_eq!(s.cursor, "end");
    }
    #[test]
    fn gmail_archive_filters_both_import_and_reconciliation() {
        for query in ["ALL", "SINCE 01-Jan-2026"] {
            assert_eq!(imap_membership(query, false), query);
            let membership = imap_membership(query, true);
            assert!(membership.starts_with(query));
            assert!(membership.contains("X-GM-RAW"));
            assert!(membership.contains("-in:inbox"));
        }
    }

    #[test]
    fn imap_uids_are_scoped_to_folder_and_validity() {
        let id = format!("{}-7", imap_prefix("Archive", 42));
        assert_eq!(imap_uid(&id, "Archive", 42).unwrap(), 7);
        for (folder, epoch) in [("INBOX", 42), ("Archive", 43), ("Other", 42)] {
            assert_eq!(imap_uid(&id, folder, epoch), Err(Error::Stale));
        }
        assert_eq!(imap_uid("42-7", "INBOX", 42).unwrap(), 7);
        assert_eq!(imap_uid("42-7", "Archive", 42), Err(Error::Stale));
    }

    struct Wire(
        io::Cursor<Vec<u8>>,
        std::rc::Rc<std::cell::RefCell<Vec<u8>>>,
    );
    impl io::Read for Wire {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.0.read(b)
        }
    }
    impl io::Write for Wire {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.1.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn gmail_archive_search_is_bounded_and_shared_across_pages() {
        let ids = (1..=41)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let mut script = format!(
            "* OK ready\r\na1 OK login\r\n* SEARCH {ids}\r\na2 OK search\r\n* SEARCH\r\na3 OK search\r\n* SEARCH\r\na4 OK search\r\n* SEARCH 90\r\na5 OK search\r\n"
        );
        let header = "Subject: Synthetic\r\n\r\n";
        for uid in (1..=41).rev() {
            script.push_str(&format!("* {uid} FETCH (UID {uid} FLAGS (\\Seen) INTERNALDATE \"01-Jan-2026 00:00:00 +0000\" BODY[HEADER] {{{}}}\r\n{header})\r\n", header.len()));
            if uid == 2 {
                script.push_str("a6 OK fetch\r\n");
            }
        }
        script.push_str("a7 OK fetch\r\n");
        let sent = std::rc::Rc::default();
        let mut client = imap::Client::new(Wire(
            io::Cursor::new(script.into_bytes()),
            std::rc::Rc::clone(&sent),
        ));
        client.read_greeting().unwrap();
        let mut session = client.login("sample", "test").map_err(|_| ()).unwrap();
        let folder = "All Mail";
        let mut state = State {
            gmail_archive: true,
            since: 1767225600,
            ..Default::default()
        };
        let mut known = HashMap::from([(format!("{}-90", imap_prefix(folder, 2)), (false, false))]);
        let first = imap_page(&mut session, 2, folder, &mut state, &mut known).unwrap();
        assert_eq!(first.rows.len(), 40);
        assert!(!first.done && first.deleted.is_empty());
        assert!(!json!(state).to_string().contains("imap_pending"));
        let last = imap_page(&mut session, 2, folder, &mut state, &mut known).unwrap();
        assert!(last.done && last.rows.len() == 1 && last.rows[0].id.ends_with("-1"));
        let wire = String::from_utf8(sent.borrow().clone()).unwrap();
        assert_eq!(wire.matches("UID SEARCH").count(), 4);
        assert_eq!(wire.matches("UID SEARCH SINCE 31-Dec-2025").count(), 3);
        assert!(wire.contains("UID SEARCH UID 90 X-GM-RAW"));
        assert!(!wire.contains("UID SEARCH ALL"));
    }

    #[test]
    fn imap_inbox_is_read_only_and_reused_uid_changes_identity() {
        let header = "Subject: synthetic\r\n\r\n";
        let script = format!(
            "* OK ready\r\na1 OK login\r\n* SEARCH 7\r\na2 OK search\r\n* SEARCH\r\na3 OK search\r\n* SEARCH 7\r\na4 OK search\r\n* 1 FETCH (UID 7 FLAGS (\\seen \\FLAGGED) INTERNALDATE \"01-Jan-2025 00:00:00 +0000\" BODY[HEADER] {{{}}}\r\n{header})\r\na5 OK fetch\r\n",
            header.len()
        );
        let mut client = imap::Client::new(Wire(
            io::Cursor::new(script.into_bytes()),
            Default::default(),
        ));
        client.read_greeting().unwrap();
        let mut inbox = client.login("sample", "test").map_err(|_| ()).unwrap();
        let mut s = State {
            since: i64::MIN,
            ..State::default()
        };
        let p = imap_page(
            &mut inbox,
            2,
            "INBOX",
            &mut s,
            &mut HashMap::from([("1-7".into(), (true, false))]),
        )
        .unwrap();
        assert_eq!(p.deleted, ["1-7"]);
        assert_eq!(p.rows[0].id, "2-7");
        assert!(p.rows[0].starred);
        assert!(!p.rows[0].unread);
        assert_eq!(p.rows[0].subject, "synthetic");
    }
}
