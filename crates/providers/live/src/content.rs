use super::*;

use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use imap_proto::{BodyStructure, ContentEncoding, SectionPath};
use pages::safe_id;
const LIMIT: usize = 16 * 1024 * 1024;
// Only publish byte counts. A failed or over-limit read never reaches the cache.
pub fn download(mut stream: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut chunk = [0; 32768];
    let mut data = vec![];
    let mut next = 0;
    loop {
        let n = stream.read(&mut chunk).map_err(offline)?;
        if n == 0 {
            return Ok(data);
        }
        if data.len() + n > limit {
            return Err(Error::Invalid);
        }
        data.extend_from_slice(&chunk[..n]);
        if data.len() >= next {
            eprintln!("{}", json!({"receivedBytes":data.len()}));
            next = data.len() + 256 * 1024;
        }
    }
}

fn file(files: &mut Vec<Value>, name: Option<&str>, size: Option<u64>) {
    if files.len() >= 128 {
        return;
    }
    let name: String = name
        .unwrap_or("")
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c,'/'|'\\'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(180)
        .collect();
    let part = files.len() + 1;
    let name = if name.trim_matches([' ', '.']).is_empty() {
        format!("attachment-{part}")
    } else {
        name
    };
    files.push(json!({"part":part,"name":name,"size":size}));
}
fn gmail_files(v: &Value, files: &mut Vec<Value>) {
    if v["filename"].as_str().is_some_and(|n| !n.is_empty()) {
        if files.len() >= 128 {
            return;
        }
        file(files, v["filename"].as_str(), v["body"]["size"].as_u64());
        if let Some(token) = v["body"]["attachmentId"]
            .as_str()
            .filter(|t| safe_id(t).is_ok())
        {
            files.last_mut().unwrap()["_ref"] = json!({"gmail":token});
        }
    } else {
        for sub in v["parts"].as_array().into_iter().flatten() {
            gmail_files(sub, files);
        }
    }
}
fn imap_name<'a>(common: &'a imap_proto::BodyContentCommon<'_>) -> Option<&'a str> {
    common
        .disposition
        .as_ref()
        .and_then(|d| d.params.as_ref())
        .into_iter()
        .flatten()
        .chain(common.ty.params.iter().flatten())
        .find(|(k, _)| k.eq_ignore_ascii_case("filename") || k.eq_ignore_ascii_case("name"))
        .map(|(_, n)| n.as_ref())
}

#[derive(Clone, Copy, PartialEq)]
enum ImapKind {
    Plain,
    Html,
    File,
}

fn imap_kind(common: &imap_proto::BodyContentCommon<'_>, legacy: bool) -> ImapKind {
    if !common.ty.ty.eq_ignore_ascii_case("text") {
        return ImapKind::File;
    }
    // Older manifests counted HTML and inline text as numbered downloads.
    // Preserve that mapping for exports even if a part isn't cached yet.
    if legacy {
        return if common.ty.subtype.eq_ignore_ascii_case("plain") && common.disposition.is_none() {
            ImapKind::Plain
        } else {
            ImapKind::File
        };
    }
    if imap_name(common).is_some()
        || common
            .disposition
            .as_ref()
            .is_some_and(|d| !d.ty.eq_ignore_ascii_case("inline"))
    {
        ImapKind::File
    } else if common.ty.subtype.eq_ignore_ascii_case("plain") {
        ImapKind::Plain
    } else if common.ty.subtype.eq_ignore_ascii_case("html") {
        ImapKind::Html
    } else {
        ImapKind::File
    }
}

fn imap_files(b: &BodyStructure, files: &mut Vec<Value>, legacy: bool) {
    let (common, other) = match b {
        BodyStructure::Multipart { bodies, .. } => {
            for sub in bodies {
                imap_files(sub, files, legacy);
            }
            return;
        }
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => (common, other),
    };
    if imap_kind(common, legacy) == ImapKind::File && files.len() < 128 {
        file(files, imap_name(common), Some(other.octets.into()));
        if !legacy {
            files.last_mut().unwrap()["imapVersion"] = json!(2);
        }
    }
}
fn gmail_html(v: &Value) -> Option<&Value> {
    if v["filename"].as_str().is_some_and(|n| !n.is_empty()) {
        return None;
    }
    if v["mimeType"] == "text/html" {
        return Some(&v["body"]);
    }
    v["parts"].as_array()?.iter().find_map(gmail_html)
}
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
    kind: ImapKind,
    path: &mut Vec<u32>,
    legacy: bool,
) -> Result<Option<(&'static str, usize)>> {
    let (common, other) = match b {
        BodyStructure::Multipart { bodies, .. } => {
            for (i, sub) in bodies.iter().enumerate() {
                path.push(i as u32 + 1);
                if let Some(enc) = imap_part(sub, part, kind, path, legacy)? {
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
    if imap_kind(common, legacy && kind == ImapKind::File) != kind {
        return Ok(None);
    }
    if kind == ImapKind::File {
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
    Ok(Some((
        match other.transfer_encoding {
            ContentEncoding::Base64 => "base64",
            ContentEncoding::QuotedPrintable => "quoted-printable",
            _ => "binary",
        },
        other.octets as usize,
    )))
}
// Only metadata can establish that a message has attachments but no body.
// Missing bytes from a selected part must instead leave the cache retryable.
fn no_body(files: &[Value]) -> Result<Vec<u8>> {
    if files.is_empty() {
        Err(Error::Missing)
    } else {
        Ok(Vec::new())
    }
}

// Some providers include the MIME part headers in the returned bytes.
// Only decode a complete, explicitly typed text envelope, never an arbitrary
// message containing a colon, or a multipart tree supplied by a sender.
fn text_part<'a>(data: &'a [u8], expected: &str) -> std::borrow::Cow<'a, [u8]> {
    use mailparse::MailHeaderMap;
    let original = std::borrow::Cow::Borrowed(data);
    if !data
        .get(..13)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"content-type:"))
    {
        return original;
    }
    let Ok((headers, offset)) = mailparse::parse_headers(&data[..data.len().min(8192)]) else {
        return original;
    };
    if offset >= 8192
        || offset >= data.len()
        || !data[..offset].ends_with(b"\n\n") && !data[..offset].ends_with(b"\r\n\r\n")
        || headers
            .get_first_value("Content-Transfer-Encoding")
            .is_none()
        || !headers.get_first_value("Content-Type").is_some_and(|ty| {
            mailparse::parse_content_type(&ty)
                .mimetype
                .eq_ignore_ascii_case(expected)
        })
        || headers.get_all_values("Content-Type").len() != 1
    {
        return original;
    }
    mailparse::parse_mail(data)
        .and_then(|part| part.get_body_raw())
        .map(std::borrow::Cow::Owned)
        .unwrap_or(original)
}

fn sanitized(data: &[u8]) -> Option<plunder_mail::reader::Document> {
    let body = text_part(data, "text/html");
    plunder_mail::reader::sanitize(std::str::from_utf8(&body).ok()?)
}

fn jmap_html(message: &Value) -> Option<&Value> {
    message["htmlBody"]
        .as_array()?
        .iter()
        .find(|p| p["type"] == "text/html" && p["disposition"] != "attachment")
}

fn jmap_value(message: &Value, part: &Value) -> Option<Vec<u8>> {
    let value = &message["bodyValues"][part["partId"].as_str()?];
    if value["isTruncated"] == true || value["isEncodingProblem"] == true {
        return None;
    }
    Some(value["value"].as_str()?.as_bytes().to_vec())
}

enum HtmlBody {
    Absent,
    Only,
    Alternative(Vec<u8>),
}

// Missing plain bytes must not prevent a valid HTML alternative from opening.
fn with_alternative(
    primary: Result<Vec<u8>>,
    html: &mut HtmlBody,
    data: Vec<u8>,
) -> Result<Vec<u8>> {
    if matches!(&primary, Err(Error::Missing)) || primary.as_ref().is_ok_and(Vec::is_empty) {
        *html = HtmlBody::Only;
        return Ok(data);
    }
    *html = HtmlBody::Alternative(data);
    primary
}

fn imap_section<T: Read + io::Write>(
    c: &mut imap::Session<T>,
    uid: u32,
    path: Vec<u32>,
    encoding: &str,
    size: usize,
) -> Result<Vec<u8>> {
    if path.is_empty()
        || path.contains(&0)
        || path.len() > 128
        || size > LIMIT
        || !matches!(encoding, "binary" | "base64" | "quoted-printable")
    {
        return Err(Error::Invalid);
    }
    let number = path
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(".");
    let mut bytes = Vec::with_capacity(size);
    let section = SectionPath::Part(path, None);
    while bytes.len() < size {
        let offset = bytes.len();
        let count = (size - offset).min(256 * 1024);
        connections::count("section", 1);
        let fetched = c
            .uid_fetch(
                uid.to_string(),
                format!("(UID BODY.PEEK[{number}]<{offset}.{count}>)"),
            )
            .map_err(offline)?;
        let chunk = fetched
            .iter()
            .find(|f| f.uid == Some(uid))
            .and_then(|f| f.section(&section))
            .ok_or(Error::Missing)?;
        if chunk.is_empty() || chunk.len() > count {
            return Err(Error::Invalid);
        }
        bytes.extend_from_slice(chunk);
        eprintln!("{}", json!({"receivedBytes":bytes.len(),"totalBytes":size}));
    }
    let mut raw = format!("Content-Transfer-Encoding: {encoding}\r\n\r\n").into_bytes();
    raw.extend(bytes);
    mailparse::parse_mail(&raw)
        .map_err(invalid)?
        .get_body_raw()
        .map_err(invalid)
}

fn jmap_args(ids: &[&str], body: bool, html_only: bool) -> Value {
    let mut args = json!({"ids":ids,"properties":["id","textBody","htmlBody","attachments"]});
    if body {
        args["properties"]
            .as_array_mut()
            .unwrap()
            .push(json!("bodyValues"));
        args["fetchHTMLBodyValues"] = json!(true);
        args["fetchTextBodyValues"] = json!(!html_only);
        args["maxBodyValueBytes"] = json!(plunder_mail::reader::MAX_SOURCE);
    }
    args
}

fn jmap_content(
    (w, url, a): (&auth::Web, &str, &str),
    m: &Value,
    part: usize,
    files: &mut Vec<Value>,
    html: &mut HtmlBody,
    html_only: bool,
) -> Result<Vec<u8>> {
    let body = part == 0;
    for att in m["attachments"].as_array().into_iter().flatten().take(128) {
        file(files, att["name"].as_str(), att["size"].as_u64());
        if let Some(token) = att["blobId"].as_str().filter(|t| safe_id(t).is_ok()) {
            files.last_mut().unwrap()["_ref"] = json!({"jmap":token});
        }
    }
    let alternative = jmap_html(m);
    let fetch = |part: &Value| {
        if body && let Some(bytes) = jmap_value(m, part) {
            return Ok(bytes);
        }
        w.blob(url, a, field(part, "blobId")?)
    };
    if html_only {
        *html = HtmlBody::Only;
        return alternative.map_or_else(|| Ok(vec![]), fetch);
    }
    let p = if body {
        let Some(data) = m["textBody"]
            .as_array()
            .and_then(|xs| xs.iter().find(|p| p["type"] == "text/plain"))
            .or(alternative)
        else {
            return no_body(files);
        };
        if data["type"] == "text/html" {
            *html = HtmlBody::Only;
        }
        data
    } else {
        &m["attachments"][part - 1]
    };
    let primary = fetch(p);
    if body
        && matches!(&primary, Ok(_) | Err(Error::Missing))
        && matches!(html, HtmlBody::Absent)
        && let Some(alt) = alternative
        && alt["size"].as_u64().unwrap_or(0) <= plunder_mail::reader::MAX_SOURCE as u64
        && let Ok(data) = fetch(alt)
    {
        return with_alternative(primary, html, data);
    }
    primary
}

impl<T: Read + io::Write> Session<T> {
    fn referenced(&mut self, id: &str, r: &Value) -> Result<Vec<u8>> {
        match self {
            Self::Gmail(w) => {
                let token = safe_id(field(r, "gmail")?)?;
                let reply = w.attachment(&format!(
                    "{}/messages/{}/attachments/{token}",
                    w.gmail_base(),
                    safe_id(id)?
                ))?;
                let data = field(&reply, "data")?;
                URL_SAFE
                    .decode(data)
                    .or_else(|_| URL_SAFE_NO_PAD.decode(data))
                    .map_err(invalid)
            }
            Self::Jmap(w, url, a) => w.blob(url, a, safe_id(field(r, "jmap")?)?),
            Self::Imap(c, epoch, folder, ..) => {
                let uid = pages::imap_uid(id, folder, *epoch)?;
                imap_section(
                    c,
                    uid,
                    serde_json::from_value(r["section"].clone()).map_err(invalid)?,
                    field(r, "encoding")?,
                    r["length"].as_u64().ok_or(Error::Invalid)? as usize,
                )
            }
        }
    }
    fn content(
        &mut self,
        id: &str,
        mut part: usize,
        files: &mut Vec<Value>,
        html: &mut HtmlBody,
        legacy: bool,
        html_only: bool,
    ) -> Result<Vec<u8>> {
        let body = part == 0;
        match self {
            Self::Gmail(w) => {
                let url = format!("{}/messages/{}", w.gmail_base(), safe_id(id)?);
                let m = w.get(&format!("{url}?format=full"))?;
                if m["id"] != id {
                    return Err(Error::Invalid);
                }
                gmail_files(&m["payload"], files);
                let b = if html_only {
                    let Some(alt) = gmail_html(&m["payload"]) else {
                        return Ok(vec![]);
                    };
                    *html = HtmlBody::Only;
                    alt
                } else {
                    match gmail_part(&m["payload"], &mut part, body) {
                        Some(b) => b,
                        None if body => {
                            let Some(data) = gmail_html(&m["payload"]) else {
                                return no_body(files);
                            };
                            *html = HtmlBody::Only;
                            data
                        }
                        _ => return Err(Error::Missing),
                    }
                };
                let download = |b: &Value| -> Result<Vec<u8>> {
                    let attachment;
                    let data = if let Some(a) = b["attachmentId"].as_str() {
                        attachment = w.attachment(&format!("{url}/attachments/{}", safe_id(a)?))?;
                        &attachment
                    } else {
                        b
                    };
                    let bytes = data["data"].as_str().ok_or(Error::Missing)?;
                    URL_SAFE
                        .decode(bytes)
                        .or_else(|_| URL_SAFE_NO_PAD.decode(bytes))
                        .map_err(invalid)
                };
                let primary = download(b);
                if body
                    && matches!(&primary, Ok(_) | Err(Error::Missing))
                    && matches!(html, HtmlBody::Absent)
                    && let Some(alt) = gmail_html(&m["payload"])
                    && alt["size"].as_u64().unwrap_or(0) <= plunder_mail::reader::MAX_SOURCE as u64
                    && let Ok(data) = download(alt)
                {
                    return with_alternative(primary, html, data);
                }
                primary
            }
            Self::Jmap(w, url, a) => {
                let args = jmap_args(&[id], body, html_only);
                let v = w.call(url, a, "Email/get", args)?;
                let m = &v["list"][0];
                if m["id"] != id {
                    return Err(Error::Missing);
                }
                jmap_content((w, url, a), m, part, files, html, html_only)
            }
            Self::Imap(c, epoch, folder, ..) => {
                let uid = pages::imap_uid(id, folder, *epoch)?;
                connections::count("structure", 1);
                let fetched = c
                    .uid_fetch(uid.to_string(), "(UID BODYSTRUCTURE)")
                    .map_err(offline)?;
                let b = fetched
                    .iter()
                    .find(|f| f.uid == Some(uid))
                    .and_then(|f| f.bodystructure())
                    .ok_or(Error::Missing)?;
                let mut path = vec![];
                imap_files(b, files, legacy);
                if body {
                    for (index, file) in files.iter_mut().enumerate() {
                        let mut section = Vec::new();
                        if let Ok(Some((enc, len))) =
                            imap_part(b, &mut (index + 1), ImapKind::File, &mut section, legacy)
                        {
                            file["_ref"] = json!({"section":section,"encoding":enc,"length":len});
                        }
                    }
                }
                let (encoding, size) = match imap_part(
                    b,
                    &mut part,
                    if html_only {
                        ImapKind::Html
                    } else if body {
                        ImapKind::Plain
                    } else {
                        ImapKind::File
                    },
                    &mut path,
                    legacy,
                )? {
                    Some(data) => data,
                    None if html_only => return Ok(vec![]),
                    None if body => {
                        let Some(data) = imap_part(b, &mut part, ImapKind::Html, &mut path, false)?
                        else {
                            return no_body(files);
                        };
                        *html = HtmlBody::Only;
                        data
                    }
                    _ => return Err(Error::Missing),
                };
                let mut download = |path: Vec<u32>, encoding: &str, size: usize| {
                    imap_section(c, uid, path, encoding, size)
                };
                if html_only {
                    return download(path, encoding, size);
                }
                let primary = download(path, encoding, size);
                let mut alt = vec![];
                if body
                    && matches!(&primary, Ok(_) | Err(Error::Missing))
                    && matches!(html, HtmlBody::Absent)
                    && let Ok(Some((encoding, size))) =
                        imap_part(b, &mut part, ImapKind::Html, &mut alt, false)
                    && size <= plunder_mail::reader::MAX_SOURCE
                    && let Ok(data) = download(alt, encoding, size)
                {
                    return with_alternative(primary, html, data);
                }
                primary
            }
        }
    }
}
// Only an opaque digest with an encrypted random salt reaches the filesystem.
// Background work skips busy parts. Foreground reads recheck after acquiring.
struct Download {
    file: std::fs::File,
    path: std::path::PathBuf,
}
impl Drop for Download {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(open), Ok(path)) = (self.file.metadata(), self.path.symlink_metadata())
            && open.ino() == path.ino()
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
fn split_refs(files: &mut [Value]) -> Vec<Value> {
    files
        .iter_mut()
        .map(|file| {
            file.as_object_mut()
                .and_then(|o| o.remove("_ref"))
                .unwrap_or(Value::Null)
        })
        .collect()
}

impl Profile {
    fn download_lock(
        &self,
        a: &str,
        id: &str,
        part: usize,
        foreground: bool,
    ) -> Result<Option<Download>> {
        use sha2::{Digest, Sha256};
        use std::os::unix::fs::OpenOptionsExt;
        if self.namespace.is_empty() {
            return Ok(None);
        }
        self.db
            .execute("INSERT OR IGNORE INTO download_keys(a) VALUES(?)", [a])?;
        let salt: Vec<u8> =
            self.db
                .query_row("SELECT salt FROM download_keys WHERE a=?", [a], |r| {
                    r.get(0)
                })?;
        let hash = Sha256::new()
            .chain_update(salt)
            .chain_update(id)
            .chain_update(part.to_be_bytes())
            .finalize();
        let path = Path::new(&self.namespace).join(format!("download-{hash:x}"));
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(storage)?;
        if foreground {
            file.lock().map_err(storage)?
        } else if file.try_lock().is_err() {
            return Ok(None);
        }
        Ok(Some(Download { file, path }))
    }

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
    fn legacy_parts(&self, a: &str, id: &str, part: usize) -> Result<bool> {
        // Direct CLI downloads can precede a manifest. Preserve their numbering
        // when the body is subsequently fetched and the manifest is written.
        Ok(self.db.query_row(
            "SELECT coalesce((SELECT json_extract(files,'$[0].imapVersion') IS NOT 2
                FROM manifests WHERE a=?1 AND id=?2),
                ?3 OR EXISTS(SELECT 1 FROM parts WHERE a=?1 AND id=?2 AND part>0))",
            params![a, id, part > 0],
            |r| r.get(0),
        )?)
    }
    pub(super) fn part_bytes(
        &self,
        a: &str,
        id: &str,
        part: usize,
        refresh: bool,
    ) -> Result<Vec<u8>> {
        let cached = self.cached(a, id, part)?;
        if !refresh && let Some(data) = cached {
            connections::cache_hit(self, a);
            return Ok(data);
        }
        let _download = self.download_lock(a, id, part, true)?;
        if !refresh
            && _download.is_some()
            && let Some(data) = self.cached(a, id, part)?
        {
            return Ok(data);
        }
        let html_only = refresh && part == 0 && cached.is_some();
        if !self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM provider_headers WHERE a=? AND id=?)",
            params![a, id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Missing);
        }
        eprintln!("Fetching requested part");
        let mut files = vec![];
        let mut html = HtmlBody::Absent;
        let legacy = self.legacy_parts(a, id, part)?;
        #[cfg(test)]
        if let Some(connect) = self.test_imap {
            assert!(!html_only && part == 0);
            let result = connect().content(id, part, &mut files, &mut html, legacy, false);
            return self.cache_download(a, id, part, files, html, result);
        }
        let expected = if part > 0 {
            self.manifest(a, id)?.0[part - 1].clone()
        } else {
            Value::Null
        };
        let reference = if !expected.is_null() {
            let refs:Option<String>=self.db.query_row(
                "SELECT refs FROM part_refs JOIN connections USING(a,generation) WHERE a=? AND id=?",
                params![a,id],|r|r.get(0)).optional()?;
            refs.and_then(|v| serde_json::from_str::<Value>(&v).ok())
                .map(|v| v[part - 1].clone())
                .unwrap_or_default()
        } else {
            Value::Null
        };
        let result = self.online(a, connections::Operation::Download, |s| {
            s.select_message(id, false)?;
            if !reference.is_null() {
                match s.referenced(id, &reference) {
                    Ok(data)
                        if reference.get("section").is_some()
                            || expected["size"]
                                .as_u64()
                                .is_none_or(|n| n == data.len() as u64) =>
                    {
                        return Ok(data);
                    }
                    Ok(_) | Err(Error::Missing | Error::Invalid) => (),
                    Err(e) => return Err(e),
                }
            }
            let data = s.content(id, part, &mut files, &mut html, legacy, html_only)?;
            if !expected.is_null() {
                let mut actual = files.get(part - 1).cloned().ok_or(Error::Missing)?;
                actual.as_object_mut().ok_or(Error::Invalid)?.remove("_ref");
                if actual != expected {
                    return Err(Error::Stale);
                }
            }
            Ok(data)
        });
        if html_only && let Some(plain) = cached {
            self.cache_html(a, id, &files, &result?)?;
            return Ok(plain);
        }
        self.cache_download(a, id, part, files, html, result)
    }
    // A refresh must not depend on a second successful plain-text fetch or
    // renumber files in an existing manifest.
    fn cache_html(&self, a: &str, id: &str, files: &[Value], bytes: &[u8]) -> Result<()> {
        let mut files = files.to_vec();
        split_refs(&mut files);
        let document = sanitized(bytes);
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO manifests VALUES(?,?,?,0)",
            params![a, id, json!(files).to_string()],
        )?;
        Self::store_document(&tx, a, id, document)?;
        Self::record_body_size(&tx, a, id)?;
        tx.commit()?;
        Ok(())
    }
    // Finish the header pass first, then reuse the authenticated session.
    // Leave the remaining queue for the next sync and never hold a database
    // transaction while waiting for a provider.
    pub(super) fn prefetch_bodies<T: Read + io::Write>(
        &self,
        a: &str,
        session: &mut Session<T>,
    ) -> Result<()> {
        let start = std::time::Instant::now();
        let ids=self.db.prepare("SELECT id FROM inbox_bodies WHERE a=? AND bytes IS NULL AND expires>unixepoch() ORDER BY received DESC LIMIT 12")?
            .query_map([a],|r|r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let size = match session {
            Session::Jmap(w, ..) => w.limits.get.min(4),
            _ => 1,
        };
        for group in ids.chunks(size) {
            if start.elapsed() >= std::time::Duration::from_secs(3) {
                break;
            }
            let mut work = Vec::new();
            for id in group {
                let guard = self.download_lock(a, id, 0, false)?;
                if guard.is_none() && !self.namespace.is_empty() {
                    continue;
                }
                if self.cached(a, id, 0)?.is_none() {
                    work.push((id.as_str(), guard))
                }
            }
            if work.is_empty() {
                continue;
            }
            let response = if let Session::Jmap(w, url, account) = session {
                let ids = work.iter().map(|(id, _)| *id).collect::<Vec<_>>();
                Some(w.call(url, account, "Email/get", jmap_args(&ids, true, false))?)
            } else {
                None
            };
            for (id, _guard) in work {
                let mut files = vec![];
                let mut html = HtmlBody::Absent;
                let result =
                    if let (Session::Jmap(w, url, account), Some(v)) = (&mut *session, &response) {
                        match v["list"]
                            .as_array()
                            .ok_or(Error::Invalid)?
                            .iter()
                            .find(|m| m["id"] == id)
                        {
                            Some(m) => {
                                jmap_content((w, url, account), m, 0, &mut files, &mut html, false)
                            }
                            None if v["notFound"]
                                .as_array()
                                .is_some_and(|list| list.iter().any(|v| v == id)) =>
                            {
                                Err(Error::Missing)
                            }
                            None => return Err(Error::Invalid),
                        }
                    } else {
                        session.content(
                            id,
                            0,
                            &mut files,
                            &mut html,
                            self.legacy_parts(a, id, 0)?,
                            false,
                        )
                    };
                match self.store_download(a, id, None, files, html, result) {
                    Ok(_) => (),
                    Err(Error::Invalid | Error::Missing) => {
                        self.db.execute(
                            "DELETE FROM inbox_bodies WHERE a=? AND id=? AND bytes IS NULL",
                            params![a, id],
                        )?;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }

    fn cache_download(
        &self,
        a: &str,
        id: &str,
        part: usize,
        files: Vec<Value>,
        source: HtmlBody,
        result: Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        self.store_download(a, id, Some(part), files, source, result)
    }
    // None denotes a speculative body. A foreground read always wins.
    fn store_download(
        &self,
        a: &str,
        id: &str,
        requested: Option<usize>,
        files: Vec<Value>,
        source: HtmlBody,
        result: Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let mut files = files;
        let refs = split_refs(&mut files);
        let part = requested.unwrap_or(0);
        let d = result?;
        let html = matches!(source, HtmlBody::Only);
        let d = if part == 0 {
            match text_part(&d, if html { "text/html" } else { "text/plain" }) {
                std::borrow::Cow::Owned(decoded) => decoded,
                std::borrow::Cow::Borrowed(_) => d,
            }
        } else {
            d
        };
        let document = match &source {
            HtmlBody::Absent => None,
            HtmlBody::Only => Some(&d),
            HtmlBody::Alternative(bytes) => Some(bytes),
        }
        .and_then(|bytes| sanitized(bytes));
        let sheet = (part == 0 && html)
            .then(|| plunder_mail::sheet::newsletter(&String::from_utf8_lossy(&d)))
            .flatten();
        let d = if html && !d.is_empty() {
            plunder_mail::sheet::readable(&String::from_utf8_lossy(&d))
                .ok_or(Error::Invalid)?
                .into_bytes()
        } else {
            d
        };
        if d.len() > LIMIT {
            return Err(Error::Invalid);
        }
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if requested.is_none() && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox_bodies WHERE a=? AND id=? AND bytes IS NULL AND expires>unixepoch())",
            params![a,id], |r| r.get::<_,bool>(0))? {
            return Ok(d);
        }
        if part == 0 {
            tx.execute(
                "DELETE FROM reader_sheets WHERE a=? AND id=?",
                params![a, id],
            )?;
            Self::store_document(&tx, a, id, document)?;
            if let Some(sheet) = sheet {
                tx.execute(
                    "INSERT INTO reader_sheets VALUES(?,?,?)",
                    params![a, id, json!(sheet).to_string()],
                )?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO manifests VALUES(?,?,?,?)",
                params![a, id, json!(files).to_string(), html],
            )?;
        }
        if refs.iter().any(|v| !v.is_null()) {
            tx.execute("INSERT OR REPLACE INTO part_refs SELECT a,id,generation,? FROM manifests JOIN connections USING(a) WHERE a=? AND id=? AND files=?",
                params![json!(refs).to_string(),a,id,json!(files).to_string()])?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO parts VALUES(?,?,?,?)",
            params![a, id, part, d],
        )?;
        if part == 0 {
            Self::record_body_size(&tx, a, id)?;
        }
        tx.commit()?;
        eprintln!("Cached {} bytes", d.len());
        Ok(d)
    }
    fn reader_sheet(&self, a: &str, id: &str) -> Result<Option<Value>> {
        let source: Option<String> = self
            .db
            .query_row(
                "SELECT sheet FROM reader_sheets WHERE a=? AND id=?",
                params![a, id],
                |r| r.get(0),
            )
            .optional()?;
        source
            .map(|s| serde_json::from_str(&s).map_err(storage))
            .transpose()
    }
    pub(super) fn manifest(&self, a: &str, id: &str) -> Result<(Value, bool)> {
        let row: Option<(String, bool)> = self
            .db
            .query_row(
                "SELECT files,html FROM manifests WHERE a=? AND id=?",
                params![a, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((files, html)) => Ok((serde_json::from_str(&files).map_err(storage)?, html)),
            None => Ok((json!([]), false)),
        }
    }
    pub(super) fn selected_part(&self, a: &str, v: &Value) -> Result<(usize, Value)> {
        self.check_generation(a, v)?;
        let id = field(v, "id")?;
        let part = v["part"]
            .as_u64()
            .filter(|p| (1..=128).contains(p))
            .ok_or(Error::Invalid)? as usize;
        let file = self.manifest(a, id)?.0[part - 1].clone();
        if file["part"] != part {
            return Err(Error::Invalid);
        }
        Ok((part, file))
    }

    pub(super) fn preview_part(&self, a: &str, v: &Value) -> Result<Value> {
        let (part, _) = self.selected_part(a, v)?;
        let data = self.part_bytes(a, field(v, "id")?, part, false)?;
        let png = images::thumbnail(&data).ok_or(Error::Invalid)?;
        Ok(
            json!({"part":part,"generation":v["generation"],"png":base64::engine::general_purpose::STANDARD.encode(png)}),
        )
    }

    pub(super) fn export_part(&self, a: &str, v: &Value) -> Result<()> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let (part, _) = self.selected_part(a, v)?;
        let id = field(v, "id")?;
        let path = Path::new(field(v, "path")?);
        if !path.is_absolute() {
            return Err(Error::Invalid);
        }
        let data = self.part_bytes(a, id, part, false)?;
        let mut out = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(storage)?;
        if out.write_all(&data).and_then(|_| out.sync_all()).is_err() {
            let _ = std::fs::remove_file(path);
            return Err(Error::Storage);
        }
        Ok(())
    }
    fn store_document(
        tx: &Connection,
        a: &str,
        id: &str,
        doc: Option<plunder_mail::reader::Document>,
    ) -> Result<()> {
        let refs = doc
            .as_ref()
            .map(|d| json!(d.images).to_string())
            .unwrap_or_else(|| "[]".into());
        tx.execute(
            "INSERT OR REPLACE INTO reader_images VALUES(?,?,?)",
            params![a, id, refs],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO reader_html VALUES(?,?,?)",
            params![a, id, doc.map(|d| d.markup)],
        )?;
        Ok(())
    }
    pub(super) fn document(&self, a: &str, id: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT document FROM reader_html WHERE a=? AND id=? AND document IS NOT NULL",
                params![a, id],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub(super) fn refresh_body(&self, a: &str, id: &str) -> Result<()> {
        if self.document(a, id)?.is_none() {
            self.part_bytes(a, id, 0, true)?;
        }
        Ok(())
    }
    pub fn read(&self, a: &str, id: &str, part: usize) -> Result<()> {
        println!("{}", self.part_result(a, id, part, false)?);
        Ok(())
    }
    pub(super) fn part_result(
        &self,
        a: &str,
        id: &str,
        part: usize,
        desktop: bool,
    ) -> Result<Value> {
        let data = self.part_bytes(a, id, part, false)?;
        if part == 0 {
            let data = text_part(&data, "text/plain");
            let document = if desktop { self.document(a, id)? } else { None };
            let count: Option<i64> = if document.is_some() {
                self.db
                    .query_row(
                        "SELECT json_array_length(refs) FROM reader_images WHERE a=? AND id=?",
                        params![a, id],
                        |r| r.get(0),
                    )
                    .optional()?
            } else {
                Some(0)
            };
            let (files, html) = self.manifest(a, id)?;
            let legacy: bool = self.db.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM manifests WHERE a=? AND id=?)",
                params![a, id],
                |r| r.get(0),
            )?;
            let remote: bool = self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM provider_headers WHERE a=? AND id=?)",
                params![a, id],
                |r| r.get(0),
            )?;
            let (reply, cc, identity) = self.reply_context(a, id)?;
            let mut result = json!({"imageCount":count.unwrap_or(-1),"document":document,"refreshHtml":desktop && remote && document.is_none(),"sheet":self.reader_sheet(a,id)?,"legacy":legacy,"files":files,"html":html,"text":String::from_utf8_lossy(&data),"reply":reply,"cc":cc});
            if desktop && let Some(identity) = identity {
                result["replyIdentity"] = json!(identity);
            }
            Ok(result)
        } else {
            Ok(json!({"bytes":data.len(),"base64url":auth::encode(&data)}))
        }
    }
}

#[test]
fn missing_download_is_retryable_even_with_attachments() {
    let p = sync::fixtures::profile();
    p.db.execute("INSERT INTO headers VALUES('a','m',0,'','',0,'[]')", [])
        .unwrap();
    let files = vec![json!({"name":"proof.pdf","part":1})];
    assert_eq!(
        p.cache_download(
            "a",
            "m",
            0,
            files.clone(),
            HtmlBody::Absent,
            Err(Error::Missing)
        ),
        Err(Error::Missing)
    );
    assert!(p.cached("a", "m", 0).unwrap().is_none());
    assert_eq!(p.manifest("a", "m").unwrap().0, json!([]));
    p.cache_download(
        "a",
        "m",
        0,
        files.clone(),
        HtmlBody::Absent,
        Ok(b"retry".to_vec()),
    )
    .unwrap();
    assert_eq!(p.cached("a", "m", 0).unwrap().unwrap(), b"retry");
    assert_eq!(no_body(&files), Ok(vec![]));
    assert_eq!(no_body(&[]), Err(Error::Missing));
}

#[test]
fn imap_separates_inline_alternatives_from_named_files() {
    let wire = concat!(
        "* 1 FETCH (BODYSTRUCTURE (",
        "(\"TEXT\" \"PLAIN\" (\"NAME\" \"notes.txt\") NIL NIL \"7BIT\" 7 1)",
        "(\"TEXT\" \"HTML\" NIL NIL NIL \"7BIT\" 12 1 NIL (\"INLINE\" NIL))",
        "(\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 11 1 NIL (\"INLINE\" NIL))",
        "(\"TEXT\" \"HTML\" NIL NIL NIL \"7BIT\" 8 1 NIL (\"ATTACHMENT\" (\"FILENAME\" \"page.html\")))",
        " \"MIXED\"))\r\n"
    );
    let (_, imap_proto::Response::Fetch(_, attrs)) =
        imap_proto::parser::parse_response(wire.as_bytes()).unwrap()
    else {
        panic!()
    };
    let imap_proto::AttributeValue::BodyStructure(b) = &attrs[0] else {
        panic!()
    };
    let mut files = vec![];
    imap_files(b, &mut files, false);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["name"], "notes.txt");
    assert_eq!(files[1]["name"], "page.html");
    for (mut part, html, section) in [(0, false, 3), (0, true, 2), (1, false, 1), (2, false, 4)] {
        let mut path = vec![];
        let kind = if part > 0 {
            ImapKind::File
        } else if html {
            ImapKind::Html
        } else {
            ImapKind::Plain
        };
        assert!(
            imap_part(b, &mut part, kind, &mut path, false)
                .unwrap()
                .is_some()
        );
        assert_eq!(path, [section]);
    }
    let mut path = vec![];
    imap_part(b, &mut 1, ImapKind::File, &mut path, true)
        .unwrap()
        .unwrap();
    assert_eq!(path, [2]);
    let p = sync::fixtures::profile();
    p.db.execute("INSERT INTO headers VALUES('a','m',0,'','',0,'[]')", [])
        .unwrap();
    assert!(!p.legacy_parts("a", "m", 0).unwrap());
    assert!(p.legacy_parts("a", "m", 1).unwrap());
    p.db.execute(
        "INSERT INTO manifests VALUES('a','m',?,0)",
        [json!(files).to_string()],
    )
    .unwrap();
    assert!(!p.legacy_parts("a", "m", 1).unwrap());
    p.db.execute("UPDATE manifests SET files='[{}]'", [])
        .unwrap();
    assert!(p.legacy_parts("a", "m", 1).unwrap());
}

#[test]
fn body_selection_skips_named_text_attachments() {
    let m = json!({"parts":[{"filename":"file.txt","mimeType":"text/plain","body":{"data":"attachment"}},{"mimeType":"text/plain","body":{"data":"text"}}]});
    assert_eq!(gmail_part(&m, &mut 0, true).unwrap()["data"], "text");
    assert_eq!(gmail_part(&m, &mut 1, false).unwrap()["data"], "attachment");
}

#[test]
fn streamed_parts_obey_the_limit_even_without_content_length() {
    let data = vec![42u8; 65537];
    assert_eq!(download(&data[..], 65537).unwrap(), data);
    assert_eq!(download(&data[..], 65536), Err(Error::Invalid));
}

#[test]
fn export_is_scoped_and_never_replaces_an_existing_file() {
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Test")).unwrap();
    let mut files = vec![];
    gmail_files(
        &json!({"parts":[{"filename":"../note.txt","body":{"size":3}}]}),
        &mut files,
    );
    assert_eq!(files[0]["name"], "..note.txt");
    p.db.execute(
        "INSERT INTO manifests VALUES('a','same',?,0)",
        [json!(files).to_string()],
    )
    .unwrap();
    p.db.execute(
        "INSERT INTO parts VALUES('a','same',1,?)",
        [b"abc".as_slice()],
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output");
    let mut v = json!({"generation":"stale","id":"same","part":1,"path":path});
    assert_eq!(p.export_part("a", &v), Err(Error::Stale));
    v["generation"] = json!(p.generation("a").unwrap());
    p.export_part("a", &v).unwrap();
    assert!(p.export_part("a", &v).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"abc");
}

#[test]
fn newsletter_sheet_is_inert_scoped_and_replaced_with_body() {
    let p = sync::fixtures::profile();
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Sample")).unwrap();
    }
    let source=br#"<h1>Winter</h1><img src="https://example.invalid/pixel"><p><a href="file:///private">Review</a></p>"#;
    p.cache_download("a", "same", 0, vec![], HtmlBody::Only, Ok(source.to_vec()))
        .unwrap();
    assert_eq!(
        p.reader_sheet("a", "same").unwrap().unwrap(),
        json!({"heading":"Winter","paragraphs":["Review"],"imagesBlocked":true})
    );
    assert!(p.reader_sheet("b", "same").unwrap().is_none());
    assert!(p.document("b", "same").unwrap().is_none());
    assert!(p.document("a", "same").unwrap().is_some());
    let alt = HtmlBody::Alternative(b"<p onclick=x>Rich</p>".to_vec());
    assert_eq!(
        p.cache_download("a", "same", 0, vec![], alt, Ok(b"Plain".to_vec()))
            .unwrap(),
        b"Plain"
    );
    assert_eq!(p.document("a", "same").unwrap().unwrap(), "<p>Rich</p>");
    p.cache_download(
        "a",
        "same",
        0,
        vec![],
        HtmlBody::Absent,
        Ok(b"text".to_vec()),
    )
    .unwrap();
    // A cached plain-only body must remain eligible for a user-initiated retry.
    assert!(p.document("a", "same").unwrap().is_none());
    assert_eq!(p.part_bytes("a", "same", 0, false).unwrap(), b"text");
    assert!(p.reader_sheet("a", "same").unwrap().is_none());
}

#[test]
fn refresh_accepts_wrapped_html_without_replacing_cached_text_or_files() {
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Sample"))
        .unwrap();
    let plain =
        b"Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 7bit\r\n\r\nDigest";
    let files = vec![json!({"part":1,"name":"proof.pdf"})];
    p.cache_download(
        "a",
        "same",
        0,
        files.clone(),
        HtmlBody::Absent,
        Ok(plain.to_vec()),
    )
    .unwrap();
    let wrapped=b"Content-Type: text/html; charset=UTF-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p onclick=3Dx>Digest</p>";
    assert_eq!(p.cached("a", "same", 0).unwrap().unwrap(), b"Digest");
    // Recreate a legacy part stored before the decoding fix.
    p.db.execute(
        "UPDATE parts SET data=? WHERE a='a' AND id='same' AND part=0",
        [plain.as_slice()],
    )
    .unwrap();
    p.cache_html("a", "same", &[], wrapped).unwrap();
    assert_eq!(
        p.document("a", "same").unwrap().as_deref(),
        Some("<p>Digest</p>")
    );
    let cached = p.cached("a", "same", 0).unwrap().unwrap();
    assert_eq!(&*text_part(&cached, "text/plain"), b"Digest");
    assert_eq!(cached, plain);
    assert_eq!(p.manifest("a", "same").unwrap().0, json!(files));
    assert_eq!(
        &*text_part(b"Content-Type: text/plain\n\nExample", "text/plain"),
        b"Content-Type: text/plain\n\nExample"
    );
}

#[test]
fn jmap_uses_complete_decoded_html_even_when_plain_blob_is_missing() {
    let mut m = json!({"htmlBody":[{"type":"text/html","disposition":"attachment","partId":"1"},{"type":"text/html","partId":"2"}],"bodyValues":{"2":{"value":"<p>Digest</p>","isTruncated":false}}});
    assert_eq!(
        jmap_value(&m, jmap_html(&m).unwrap()).unwrap(),
        b"<p>Digest</p>"
    );
    m["bodyValues"]["2"]["isTruncated"] = json!(true);
    assert!(jmap_value(&m, jmap_html(&m).unwrap()).is_none());
}

#[test]
fn missing_plain_body_uses_html_on_first_open() {
    let mut html = HtmlBody::Absent;
    let bytes =
        with_alternative(Err(Error::Missing), &mut html, b"<p>Digest</p>".to_vec()).unwrap();
    assert!(matches!(html, HtmlBody::Only));
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Sample"))
        .unwrap();
    let plain = p
        .cache_download("a", "same", 0, vec![], html, Ok(bytes))
        .unwrap();
    assert_eq!(plain, b"Digest");
    assert_eq!(
        p.document("a", "same").unwrap().as_deref(),
        Some("<p>Digest</p>")
    );
}

#[test]
fn late_prefetch_preserves_opened_body_and_disabling_removes_it() {
    let p = sync::fixtures::profile();
    let mut f = sync::fixtures::complete("message");
    let h = &mut f.0[0].as_mut().unwrap().rows[0];
    h.received = chrono::Utc::now().timestamp();
    h.labels = vec!["INBOX".into()];
    p.pull("a", &mut f).unwrap();
    p.cache_download(
        "a",
        "same",
        0,
        vec![],
        HtmlBody::Alternative(b"<p>foreground</p>".to_vec()),
        Ok(b"opened".to_vec()),
    )
    .unwrap();
    p.store_download(
        "a",
        "same",
        None,
        vec![],
        HtmlBody::Absent,
        Ok(b"late".to_vec()),
    )
    .unwrap();
    assert_eq!(p.cached("a", "same", 0).unwrap().unwrap(), b"opened");
    assert!(
        p.document("a", "same")
            .unwrap()
            .unwrap()
            .contains("foreground")
    );
    p.configure("a", r#"{"bodyDays":0}"#).unwrap();
    assert!(p.cached("a", "same", 0).unwrap().is_none());
    assert!(p.document("a", "same").unwrap().is_none());
}

#[test]
fn held_download_only_blocks_the_same_message_part() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("readonly.sqlite");
    let open =
        || Profile::open_keyed(&path, dir.path().to_str().unwrap().into(), &[4; 32]).unwrap();
    let p = open();
    p.db.execute_batch(
        r#"INSERT INTO accounts VALUES('a','"Gmail"','lab','connected');
        INSERT INTO headers VALUES('a','one',1,'','',1,'[]');
        INSERT INTO headers VALUES('a','two',1,'','',1,'[]');"#,
    )
    .unwrap();
    let reader = open();
    let held = p.download_lock("a", "one", 0, false).unwrap().unwrap();
    assert!(
        reader
            .download_lock("a", "one", 0, false)
            .unwrap()
            .is_none()
    );
    assert!(reader.download_lock("a", "two", 0, true).unwrap().is_some());
    assert!(reader.download_lock("a", "one", 1, true).unwrap().is_some());
    std::thread::scope(|scope| {
        let (start, ready) = std::sync::mpsc::channel();
        let task = scope.spawn(move || {
            start.send(()).unwrap();
            reader.part_bytes("a", "one", 0, false)
        });
        ready.recv().unwrap();
        p.db.execute("INSERT INTO parts VALUES('a','one',0,x'6869')", [])
            .unwrap();
        drop(held);
        assert_eq!(task.join().unwrap().unwrap(), b"hi");
    });
}
