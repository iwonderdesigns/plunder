//! Read-only Sent discovery shared by SMTP recovery and server filing.
//! Use this last in a session: EXAMINE changes the selected mailbox.
use super::*;
mod filing;
use imap_proto::{
    AttributeValue, MailboxDatum, MessageSection, NameAttribute, Response, SectionPath,
};
use mailparse::MailHeaderMap;
use std::io::Write;

#[derive(Debug, PartialEq)]
pub(super) enum Lookup {
    Found(String),
    Missing { folder: String, epoch: u32 },
    Ambiguous,
}

impl Lookup {
    pub fn receipt(self) -> Option<String> {
        match self {
            Self::Found(id) => Some(id),
            _ => None,
        }
    }
}

pub(super) fn lookup<T: Read + Write>(client: &mut imap::Session<T>, mid: &str) -> Result<Lookup> {
    let token = mid
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix("@plunder.invalid>"))
        .ok_or(Error::Invalid)?;
    pages::safe_id(token)?;
    let names = client.list(None, Some("*")).map_err(offline)?;
    let mut candidates = names
        .iter()
        .filter(|n| n.attributes().contains(&NameAttribute::Sent));
    let Some(name) = candidates.next() else {
        return Ok(Lookup::Ambiguous);
    };
    let folder = name.name();
    if candidates.next().is_some()
        || folder.is_empty()
        || folder.eq_ignore_ascii_case("INBOX")
        || folder
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\\'))
        || name.attributes().iter().any(|a| {
            matches!(
                a,
                NameAttribute::NoSelect
                    | NameAttribute::Drafts
                    | NameAttribute::Trash
                    | NameAttribute::Junk
                    | NameAttribute::All
                    | NameAttribute::Archive
            )
        })
    {
        return Ok(Lookup::Ambiguous);
    }
    let selected = client.examine(folder).map_err(offline)?;
    let Some(epoch) = selected.uid_validity.filter(|v| *v != 0) else {
        return Ok(Lookup::Ambiguous);
    };

    // uid_search collapses a missing SEARCH response and an explicit empty
    // result. Only the latter can authorize a subsequent APPEND.
    let bytes = client
        .run_command_and_read_response(format!("UID SEARCH HEADER Message-ID \"{mid}\""))
        .map_err(offline)?;
    let Ok(([], Response::MailboxData(MailboxDatum::Search(ids)))) = Response::from_bytes(&bytes)
    else {
        return Ok(Lookup::Ambiguous);
    };
    match ids.as_slice() {
        [] => Ok(Lookup::Missing {
            folder: folder.to_owned(),
            epoch,
        }),
        [uid] if *uid != 0 => {
            let bytes = client
                .run_command_and_read_response(format!(
                    "UID FETCH {uid} (UID FLAGS BODY.PEEK[HEADER])"
                ))
                .map_err(offline)?;
            if exact_header(&bytes, *uid, mid) {
                Ok(Lookup::Found(format!("sent-{epoch}-{uid}")))
            } else {
                Ok(Lookup::Ambiguous)
            }
        }
        _ => Ok(Lookup::Ambiguous),
    }
}

fn exact_header(bytes: &[u8], uid: u32, mid: &str) -> bool {
    let Ok(([], Response::Fetch(_, attrs))) = Response::from_bytes(bytes) else {
        return false;
    };
    let (mut id, mut flags, mut header) = (None, None, None);
    for attr in attrs {
        match attr {
            AttributeValue::Uid(value) if id.is_none() => id = Some(value),
            AttributeValue::Flags(values) if flags.is_none() => flags = Some(values),
            AttributeValue::BodySection {
                section: Some(SectionPath::Full(MessageSection::Header)),
                index: None,
                data: Some(data),
            } if header.is_none() => header = Some(data),
            _ => return false,
        }
    }
    id == Some(uid)
        && flags.is_some_and(|f| {
            !f.iter()
                .any(|s| s.eq_ignore_ascii_case(r"\Draft") || s.eq_ignore_ascii_case(r"\Deleted"))
        })
        && header.is_some_and(|h| {
            mailparse::parse_headers(&h)
                .is_ok_and(|(headers, _)| headers.get_all_values("Message-ID") == [mid])
        })
}

#[cfg(test)]
pub(super) mod fixture {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    pub struct Wire(io::Cursor<Vec<u8>>, Rc<RefCell<Vec<u8>>>);
    impl Read for Wire {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Write for Wire {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.1.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    pub fn found(mid: &str, flags: &str) -> String {
        let header = format!("Message-ID: {mid}\r\n\r\n");
        format!(
            "* 1 FETCH (UID 7 FLAGS ({flags}) BODY[HEADER] {{{}}}\r\n{header})\r\na5 OK fetch\r\n",
            header.len()
        )
    }
    pub fn session(ids: &str, tail: &str) -> (imap::Session<Wire>, Rc<RefCell<Vec<u8>>>) {
        let search = if ids == "missing" {
            String::new()
        } else {
            format!(
                "* SEARCH{sep}{ids}\r\n",
                sep = if ids.is_empty() { "" } else { " " }
            )
        };
        let script = format!(
            "* OK ready\r\na1 OK login\r\n* LIST (\\Sent) \"/\" \"Enviados\"\r\na2 OK list\r\n* OK [UIDVALIDITY 42] valid\r\na3 OK [READ-ONLY] examine\r\n{search}a4 OK search\r\n{tail}"
        );
        let bytes = Rc::new(RefCell::new(Vec::new()));
        let mut client =
            imap::Client::new(Wire(io::Cursor::new(script.into_bytes()), bytes.clone()));
        client.read_greeting().unwrap();
        (
            client.login("fixture", "test").map_err(|_| ()).unwrap(),
            bytes,
        )
    }
    #[test]
    fn absence_requires_an_explicit_empty_search() {
        let mid = "<test@plunder.invalid>";
        let (mut client, _) = session("", "");
        assert_eq!(
            lookup(&mut client, mid).unwrap(),
            Lookup::Missing {
                folder: "Enviados".into(),
                epoch: 42
            }
        );
        for (ids, tail) in [
            ("missing", String::new()),
            ("7 8", String::new()),
            ("7", found(mid, r"\Draft")),
            ("7", found(mid, r"\deleted")),
            ("7", found(mid, "").replace("FLAGS () ", "")),
            ("7", found(mid, "").replace("UID 7", "UID 8")),
            ("7", found(&format!("{mid}\r\nMessage-ID: {mid}"), "")),
        ] {
            let (mut client, written) = session(ids, &tail);
            assert_eq!(lookup(&mut client, mid).unwrap(), Lookup::Ambiguous);
            let log = String::from_utf8(written.borrow().clone()).unwrap();
            assert!(!log.contains(" SELECT ") && !log.contains("BODY[") && !log.contains("APPEND"));
        }
    }
}
