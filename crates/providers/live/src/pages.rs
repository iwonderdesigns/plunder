use super::{
    auth::{GMAIL, Inbox, Web},
    sync::*,
    *,
};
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
    let labels = strings(&v["labelIds"])?;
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
        id: safe_id(field(v, "id")?)?.into(),
        received: field(v, "internalDate")?.parse::<i64>().map_err(invalid)? / 1000,
        sender: get("from"),
        subject: get("subject"),
        unread: labels.iter().any(|s| s == "UNREAD"),
        labels,
    })
}
fn gmail(w: &Web, s: &mut State) -> Result<Page> {
    let mut page = Page::default();
    if s.cursor.is_empty() {
        s.cursor = field(&w.get(&format!("{GMAIL}/profile"))?, "historyId")?.into()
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
    let v = w.get(url.as_str()).map_err(|e| {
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
        match w.get(&format!(
            "{GMAIL}/messages/{id}?format=metadata&metadataHeaders=Subject&metadataHeaders=From"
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
fn jmap(w: &Web, url: &str, account: &str, s: &mut State) -> Result<Page> {
    let call = |method: &str, args| w.call(url, account, method, args);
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
            json!({"ids":ids,"properties":["id","receivedAt","subject","from","mailboxIds","keywords"]}),
        )?;
        page.deleted.extend(strings(&v["notFound"])?);
        for m in v["list"].as_array().ok_or(Error::Invalid)? {
            let id = field(m, "id")?;
            if !ids.iter().any(|i| i == id) {
                return Err(Error::Invalid);
            }
            page.rows.push(Header {
                id: id.into(),
                received: DateTime::parse_from_rfc3339(field(m, "receivedAt")?)
                    .map_err(invalid)?
                    .timestamp(),
                sender: m["from"][0]["email"].as_str().unwrap_or_default().into(),
                subject: m["subject"].as_str().unwrap_or_default().into(),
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
fn imap_page(
    client: &mut Inbox,
    epoch: u32,
    s: &mut State,
    known: &mut HashMap<String, bool>,
) -> Result<Page> {
    let mut page = Page::default();
    let query = if s.since == i64::MIN {
        "ALL".into()
    } else {
        let date =
            DateTime::from_timestamp(s.since.saturating_sub(86400), 0).ok_or(Error::Invalid)?;
        format!("SINCE {}", date.format("%d-%b-%Y"))
    };
    let ids = client.uid_search(query).map_err(offline)?;
    // Absence from a narrower import window is never a tombstone.
    let all = if s.since != i64::MIN && !known.is_empty() {
        Some(client.uid_search("ALL").map_err(offline)?)
    } else {
        None
    };
    let membership = all.as_ref().unwrap_or(&ids);
    let unseen = client.uid_search("UNSEEN").map_err(offline)?;
    let key = |uid: u32| format!("{epoch}-{uid}");
    let mut pending = ids
        .iter()
        .copied()
        .filter(|uid| known.get(&key(*uid)) != Some(&unseen.contains(uid)))
        .collect::<Vec<_>>();
    pending.sort_unstable_by(|a, b| b.cmp(a));
    for k in known.keys() {
        let (prefix, uid) = k.split_once('-').ok_or(Error::Invalid)?;
        if prefix != epoch.to_string() || !membership.contains(&uid.parse().map_err(invalid)?) {
            page.deleted.push(k.clone())
        }
    }
    known.retain(|k, _| !page.deleted.contains(k));
    page.done = pending.len() <= 40;
    if !pending.is_empty() {
        let set = pending
            .iter()
            .take(40)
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
            let unread = !f.flags().contains(&imap::types::Flag::Seen);
            page.rows.push(Header {
                id: id.clone(),
                received: f.internal_date().ok_or(Error::Invalid)?.timestamp(),
                sender: h.get_first_value("From").unwrap_or_default(),
                subject: h.get_first_value("Subject").unwrap_or_default(),
                unread,
                labels: vec!["INBOX".into()],
            });
            known.insert(id, unread);
        }
        if page.rows.is_empty() {
            return Err(Error::Offline);
        }
    }
    s.cursor = epoch.to_string();
    s.incremental = true;
    Ok(page)
}
impl Source for Session {
    fn page(&mut self, state: &mut State, known: &mut HashMap<String, bool>) -> Result<Page> {
        match self {
            Session::Gmail(w) => gmail(w, state),
            Session::Jmap(w, url, a) => jmap(w, url, a, state),
            Session::Imap(c, epoch) => imap_page(c, *epoch, state, known),
        }
    }
}
