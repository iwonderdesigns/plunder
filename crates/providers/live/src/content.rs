use super::*;
use auth::GMAIL;
use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use imap_proto::{BodyStructure, ContentEncoding, SectionPath};
use pages::safe_id;
const LIMIT: usize = 16 * 1024 * 1024;
fn gmail_part<'a>(v: &'a Value, part: &mut usize, body: bool) -> Option<&'a Value> {
    if v["filename"].as_str().is_some_and(|s| !s.is_empty()) {
        if !body {
            *part -= 1;
            if *part == 0 {
                return Some(&v["body"]);
            }
        }
    } else if body && v["mimeType"] == "text/plain" {
        return Some(&v["body"]);
    } else {
        for sub in v["parts"].as_array().into_iter().flatten() {
            if let Some(found) = gmail_part(sub, part, body) {
                return Some(found);
            }
        }
    }
    None
}
fn imap_part(
    b: &BodyStructure,
    part: &mut usize,
    body: bool,
    path: &mut Vec<u32>,
) -> Result<Option<&'static str>> {
    let (common, other) = match b {
        BodyStructure::Multipart { bodies, .. } => {
            for (i, sub) in bodies.iter().enumerate() {
                path.push(i as u32 + 1);
                if let Some(enc) = imap_part(sub, part, body, path)? {
                    return Ok(Some(enc));
                }
                path.pop();
            }
            return Ok(None);
        }
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => (common, other),
    };
    let plain = common.ty.ty.eq_ignore_ascii_case("text")
        && common.ty.subtype.eq_ignore_ascii_case("plain")
        && common.disposition.is_none();
    if body != plain {
        return Ok(None);
    }
    if !body {
        *part -= 1;
        if *part != 0 {
            return Ok(None);
        }
    }
    if other.octets as usize > LIMIT {
        return Err(Error::Invalid);
    }
    if path.is_empty() {
        path.push(1)
    }
    Ok(Some(match other.transfer_encoding {
        ContentEncoding::Base64 => "base64",
        ContentEncoding::QuotedPrintable => "quoted-printable",
        _ => "binary",
    }))
}
impl Session {
    fn content(&mut self, id: &str, mut part: usize) -> Result<Vec<u8>> {
        let body = part == 0;
        match self {
            Self::Gmail(w) => {
                let url = format!("{GMAIL}/messages/{}", safe_id(id)?);
                let m = w.get(&format!("{url}?format=full"))?;
                if m["id"] != id {
                    return Err(Error::Invalid);
                }
                let b = gmail_part(&m["payload"], &mut part, body).ok_or(Error::Missing)?;
                let attachment;
                let data = if let Some(a) = b["attachmentId"].as_str() {
                    attachment = w.get(&format!("{url}/attachments/{}", safe_id(a)?))?;
                    &attachment
                } else {
                    b
                };
                let bytes = field(data, "data")?;
                URL_SAFE
                    .decode(bytes)
                    .or_else(|_| URL_SAFE_NO_PAD.decode(bytes))
                    .map_err(invalid)
            }
            Self::Jmap(w, url, a) => {
                let v = w.call(
                    url,
                    a,
                    "Email/get",
                    json!({"ids":[id],"properties":["id","textBody","attachments"]}),
                )?;
                let m = &v["list"][0];
                if m["id"] != id {
                    return Err(Error::Missing);
                }
                let p = if body {
                    m["textBody"]
                        .as_array()
                        .and_then(|xs| xs.iter().find(|p| p["type"] == "text/plain"))
                        .ok_or(Error::Missing)?
                } else {
                    &m["attachments"][part - 1]
                };
                w.blob(url, a, field(p, "blobId")?)
            }
            Self::Imap(c, epoch) => {
                let (prefix, n) = id.split_once('-').ok_or(Error::Invalid)?;
                if prefix != epoch.to_string() {
                    return Err(Error::Stale);
                }
                let uid = n.parse::<u32>().map_err(invalid)?;
                let fetched = c
                    .uid_fetch(uid.to_string(), "(UID BODYSTRUCTURE)")
                    .map_err(offline)?;
                let b = fetched
                    .iter()
                    .find(|f| f.uid == Some(uid))
                    .and_then(|f| f.bodystructure())
                    .ok_or(Error::Missing)?;
                let mut path = vec![];
                let encoding = imap_part(b, &mut part, body, &mut path)?.ok_or(Error::Missing)?;
                let number = path
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(".");
                let fetched = c
                    .uid_fetch(uid.to_string(), format!("(UID BODY.PEEK[{number}])"))
                    .map_err(offline)?;
                let bytes = fetched
                    .iter()
                    .find(|f| f.uid == Some(uid))
                    .and_then(|f| f.section(&SectionPath::Part(path, None)))
                    .ok_or(Error::Missing)?;
                let mut raw = format!("Content-Transfer-Encoding: {encoding}\r\n\r\n").into_bytes();
                raw.extend(bytes);
                mailparse::parse_mail(&raw)
                    .map_err(invalid)?
                    .get_body_raw()
                    .map_err(invalid)
            }
        }
    }
}
impl Profile {
    pub fn cached(&self, a: &str, id: &str, part: usize) -> Result<Option<Vec<u8>>> {
        Ok(self
            .db
            .query_row(
                "SELECT data FROM parts WHERE a=? AND id=? AND part=?",
                params![a, id, part],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn read(&self, a: &str, id: &str, part: usize) -> Result<()> {
        let data = match self.cached(a, id, part)? {
            Some(d) => d,
            None => {
                if !self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM headers WHERE a=? AND id=?)",
                    params![a, id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(Error::Missing);
                }
                eprintln!("Fetching requested part");
                let d = self.online(a, |s| s.content(id, part))?;
                if d.len() > LIMIT {
                    return Err(Error::Invalid);
                }
                self.db
                    .execute("INSERT INTO parts VALUES(?,?,?,?)", params![a, id, part, d])?;
                eprintln!("Cached {} bytes", d.len());
                d
            }
        };
        if part == 0 {
            println!("{}", json!({"text":String::from_utf8_lossy(&data)}))
        } else {
            println!(
                "{}",
                json!({"bytes":data.len(),"base64url":auth::encode(&data)})
            )
        }
        Ok(())
    }
}

#[test]
fn body_selection_skips_named_text_attachments() {
    let m = json!({"parts":[{"filename":"file.txt","mimeType":"text/plain","body":{"data":"attachment"}},{"mimeType":"text/plain","body":{"data":"text"}}]});
    assert_eq!(gmail_part(&m, &mut 0, true).unwrap()["data"], "text");
    assert_eq!(gmail_part(&m, &mut 1, false).unwrap()["data"], "attachment");
}
