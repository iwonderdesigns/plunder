//! RFC 7162. Commit the selection's high water mark only after the entire
//! folder pass succeeds. An unsupported extension falls back to SEARCH.
use super::*;
use imap_proto::{AttributeValue, Response};

#[derive(Default)]
pub struct Features {
    pub roles: Option<(bool, bool, bool)>,
    pub condstore: bool,
    pub qresync: bool,
    pub highest: Option<u64>,
    explicit: bool,
}

#[derive(Default, Clone, Debug)]
pub struct Changes {
    pub flags: std::collections::HashMap<u32, (bool, bool)>,
    pub vanished: Vec<std::ops::RangeInclusive<u32>>,
}

impl Features {
    pub fn roles(caps: &imap::types::Capabilities) -> (bool, bool, bool) {
        (
            caps.has_str("X-GM-EXT-1"),
            caps.has_str("MOVE"),
            caps.has_str("CREATE-SPECIAL-USE"),
        )
    }
    pub fn negotiate<T: Read + io::Write>(c: &mut imap::Session<T>) -> Result<Self> {
        connections::count("capabilities", 1);
        let caps = c.capabilities().map_err(offline)?;
        let mut features = Self {
            roles: Some(Self::roles(&caps)),
            ..Default::default()
        };
        let extension = if caps.has_str("QRESYNC") {
            "QRESYNC"
        } else if caps.has_str("CONDSTORE") {
            "CONDSTORE"
        } else {
            return Ok(features);
        };
        if !caps.has_str("ENABLE") {
            features.condstore = true;
            features.explicit = true;
            return Ok(features);
        }
        let reply = match c.run_command_and_read_response(format!("ENABLE {extension}")) {
            Ok(r) => r,
            Err(imap::Error::No(_) | imap::Error::Bad(_)) => return Ok(features),
            Err(e) => return Err(offline(e)),
        };
        features.condstore = reply.split(|&b| b == b'\n').any(|line| {
            line.trim_ascii()
                .eq_ignore_ascii_case(format!("* ENABLED {extension}").as_bytes())
        });
        features.qresync = features.condstore && extension == "QRESYNC";
        Ok(features)
    }
    // Servers without ENABLE can still accept the CONDSTORE selection
    // parameter. A rejected extension must leave ordinary EXAMINE usable.
    pub fn examine<T: Read + io::Write>(
        &mut self,
        c: &mut imap::Session<T>,
        name: &str,
    ) -> Result<u32> {
        if self.explicit && !name.chars().any(char::is_control) {
            let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
            match c.run_command_and_read_response(format!(r#"EXAMINE "{escaped}" (CONDSTORE)"#)) {
                Ok(reply) => {
                    let mut bytes = reply.as_slice();
                    let mut epoch = None;
                    self.highest = None;
                    while !bytes.is_empty() {
                        let (rest, response) = Response::from_bytes(bytes).map_err(invalid)?;
                        bytes = rest;
                        if let Response::Data {
                            code: Some(code), ..
                        } = response
                        {
                            match code {
                                imap_proto::ResponseCode::UidValidity(n) => epoch = Some(n),
                                imap_proto::ResponseCode::HighestModSeq(n) => {
                                    self.highest = Some(n)
                                }
                                _ => (),
                            }
                        }
                    }
                    return epoch.ok_or(Error::Invalid);
                }
                Err(imap::Error::No(_) | imap::Error::Bad(_)) => self.explicit = false,
                Err(e) => return Err(offline(e)),
            }
        }
        let selected = c.examine(name).map_err(offline)?;
        self.highest = selected.highest_mod_seq;
        selected.uid_validity.ok_or(Error::Invalid)
    }
    pub fn changes<T: Read + io::Write>(
        &self,
        c: &mut imap::Session<T>,
        seq: u64,
    ) -> Result<Option<Changes>> {
        connections::count("changed_since", 1);
        let vanished = if self.qresync { " VANISHED" } else { "" };
        let reply = match c.run_command_and_read_response(format!(
            "UID FETCH 1:* (UID FLAGS) (CHANGEDSINCE {seq}{vanished})"
        )) {
            Ok(r) => r,
            Err(imap::Error::No(_) | imap::Error::Bad(_)) => return Ok(None),
            Err(e) => return Err(offline(e)),
        };
        Ok(parse(&reply))
    }
}
fn parse(mut bytes: &[u8]) -> Option<Changes> {
    let mut result = Changes::default();
    while !bytes.is_empty() {
        let (rest, response) = Response::from_bytes(bytes).ok()?;
        bytes = rest;
        match response {
            Response::Vanished { uids, .. } => result.vanished.extend(uids),
            Response::Fetch(_, attrs) => {
                let uid = attrs.iter().find_map(|a| {
                    if let AttributeValue::Uid(n) = a {
                        Some(*n)
                    } else {
                        None
                    }
                })?;
                let flags = attrs.iter().find_map(|a| {
                    if let AttributeValue::Flags(f) = a {
                        Some(f)
                    } else {
                        None
                    }
                })?;
                let has = |name: &str| flags.iter().any(|flag| flag.eq_ignore_ascii_case(name));
                result.flags.insert(uid, (!has(r"\Seen"), has(r"\Flagged")));
            }
            Response::Expunge(_) => return None,
            _ => (),
        }
    }
    Some(result)
}

#[test]
fn delta_keeps_uid_ranges_compact_and_rejects_ambiguous_fetches() {
    let changes=parse(b"* VANISHED (EARLIER) 1:50000000,54\r\n* 2 FETCH (UID 55555555 FLAGS (\\seen \\Flagged) MODSEQ (9))\r\n").unwrap();
    assert_eq!(changes.vanished.len(), 2);
    assert_eq!(changes.flags[&55555555], (false, true));
    assert!(parse(b"* 2 FETCH (FLAGS ())\r\n").is_none());
}
