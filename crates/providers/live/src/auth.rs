use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use url::Url;

pub fn encode(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}
pub(super) fn random() -> Result<String> {
    let mut b = [0; 32];
    getrandom::fill(&mut b).map_err(storage)?;
    Ok(encode(&b))
}
const TIME: Duration = Duration::from_secs(25);
pub const GMAIL: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
pub const MAIL: &str = "urn:ietf:params:jmap:mail";
#[derive(Serialize, Deserialize, PartialEq)]
pub enum Config {
    Gmail,
    Imap {
        host: String,
        port: u16,
        user: String,
    },
    Jmap {
        host: String,
    },
}
impl Config {
    pub fn parse(v: &Value) -> Result<Self> {
        let host = || {
            let h = field(v, "host")?;
            if !h
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            {
                return Err(Error::Invalid);
            }
            Ok(h.to_ascii_lowercase())
        };
        match field(v, "provider")? {
            "gmail" => Ok(Self::Gmail),
            "imap" => Ok(Self::Imap {
                host: host()?,
                user: field(v, "user")?.into(),
                port: match v.get("port") {
                    None => 993,
                    Some(n) => n
                        .as_u64()
                        .filter(|n| (1..=65535).contains(n))
                        .ok_or(Error::Invalid)? as u16,
                },
            }),
            "jmap" => Ok(Self::Jmap { host: host()? }),
            _ => Err(Error::Invalid),
        }
    }
    pub fn credentials(&self, v: &Value, write: bool) -> Result<Zeroizing<String>> {
        Ok(Zeroizing::new(match self {
            Self::Gmail => authorize(field(v, "client_id")?, field(v, "client_secret")?, write)?,
            _ => {
                let secret = field(v, "secret")?;
                if secret.chars().any(char::is_control) {
                    return Err(Error::Invalid);
                }
                secret.to_owned()
            }
        }))
    }
}
fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder();
    #[cfg(test)]
    let config = config.proxy(None);
    config
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(TIME))
        .build()
        .into()
}
fn http(_: ureq::Error) -> Error {
    Error::Offline
}
fn check(r: &ureq::http::Response<ureq::Body>) -> Result<()> {
    match r.status().as_u16() {
        200..=299 => Ok(()),
        401 | 403 => Err(Error::Authorization),
        404 => Err(Error::Missing),
        429 | 503 => Err(Error::Throttled(
            r.headers()
                .get("Retry-After")
                .and_then(|s| s.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(60)
                .clamp(1, 86400),
        )),
        500..=599 => Err(Error::Offline),
        _ => Err(Error::Invalid),
    }
}
fn response(mut r: ureq::http::Response<ureq::Body>) -> Result<Value> {
    check(&r)?;
    r.body_mut()
        .with_config()
        .limit(24 * 1024 * 1024)
        .read_json()
        .map_err(offline)
}
fn exchange(data: &[(&str, &str)]) -> Result<Value> {
    let r = agent()
        .post("https://oauth2.googleapis.com/token")
        .send_form(data.iter().copied())
        .map_err(http)?;
    if r.status() == 400 {
        return Err(Error::Authorization);
    }
    response(r)
}
fn callback(line: &str, state: &str) -> Result<String> {
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return Err(Error::Invalid);
    }
    let path = parts
        .next()
        .filter(|p| p.starts_with("/?"))
        .ok_or(Error::Invalid)?;
    let url = Url::parse(&format!("http://127.0.0.1{path}")).map_err(invalid)?;
    let get = |key: &str| {
        let mut pairs = url.query_pairs().filter(|(k, _)| k == key);
        let v = pairs.next().ok_or(Error::Authorization)?.1.into_owned();
        if v.is_empty() || pairs.next().is_some() {
            return Err(Error::Authorization);
        }
        Ok(v)
    };
    if get("state")? != state {
        return Err(Error::Authorization);
    }
    get("code")
}
fn gmail_scope(write: bool) -> &'static str {
    if write {
        "https://www.googleapis.com/auth/gmail.modify"
    } else {
        "https://www.googleapis.com/auth/gmail.readonly"
    }
}
fn authorize(id: &str, secret: &str, write: bool) -> Result<String> {
    let server = TcpListener::bind("127.0.0.1:0").map_err(offline)?;
    server.set_nonblocking(true).map_err(offline)?;
    let redirect = format!("http://{}/", server.local_addr().map_err(offline)?);
    let state = random()?;
    let verifier = random()?;
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", id),
        ("redirect_uri", &redirect),
        ("scope", gmail_scope(write)),
        ("response_type", "code"),
        ("state", &state),
        ("code_challenge_method", "S256"),
        (
            "code_challenge",
            &encode(&Sha256::digest(verifier.as_bytes())),
        ),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]);
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if !std::process::Command::new(opener)
        .arg(url.as_str())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(offline)?
        .wait()
        .map_err(offline)?
        .success()
    {
        return Err(Error::Offline);
    }
    let start = Instant::now();
    let mut socket = loop {
        match server.accept() {
            Ok((s, _)) => break s,
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(180) =>
            {
                std::thread::sleep(Duration::from_millis(100))
            }
            _ => return Err(Error::Authorization),
        }
    };
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(offline)?;
    let mut line = String::new();
    BufReader::new((&socket).take(8192))
        .read_line(&mut line)
        .map_err(invalid)?;
    let code = callback(&line, &state)?;
    let _=socket.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\n\r\nReturn to Plunder.");
    let token = exchange(&[
        ("client_id", id),
        ("client_secret", secret),
        ("code", &code),
        ("code_verifier", &verifier),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
    ])?;
    if field(&token, "scope")? != gmail_scope(write) {
        return Err(Error::Authorization);
    }
    Ok(
        json!({"id":id,"secret":secret,"refresh":field(&token,"refresh_token")?,"modify":write})
            .to_string(),
    )
}
#[derive(Debug)]
pub(super) enum SendFailure {
    Blocked,
    Rejected,
    Uncertain,
}

const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
pub struct Web {
    #[cfg(test)]
    gmail_fixture: Option<String>,
    upload: Option<String>,
    editable: bool,
    token: Zeroizing<String>,
    pub download: String,
}
impl Web {
    fn gmail_base(&self) -> &str {
        #[cfg(test)]
        if let Some(base) = &self.gmail_fixture {
            return base;
        }
        GMAIL
    }

    pub fn call(&self, url: &str, id: &str, method: &str, args: Value) -> Result<Value> {
        if !matches!(
            method,
            "Email/get" | "Email/query" | "Email/changes" | "Mailbox/get"
        ) {
            return Err(Error::Invalid);
        }
        self.jmap(url, id, method, args)
    }

    pub fn set_email(&self, url: &str, account: &str, args: Value) -> Result<Value> {
        if !self.editable {
            return Err(Error::Authorization);
        }
        self.jmap(url, account, "Email/set", args)
    }

    pub fn modify(&self, id: &str, method: &str, args: Value) -> Result<Value> {
        if !self.editable || !matches!(method, "modify" | "trash" | "untrash") {
            return Err(Error::Authorization);
        }
        let id = super::pages::safe_id(id)?;
        let request = agent()
            .post(format!("{GMAIL}/messages/{id}/{method}"))
            .header("Authorization", format!("Bearer {}", self.token.as_str()));
        response(
            if method == "modify" {
                request.send_json(&args)
            } else {
                request.send_empty()
            }
            .map_err(http)?,
        )
    }

    fn jmap(&self, url: &str, id: &str, method: &str, mut args: Value) -> Result<Value> {
        args["accountId"] = json!(id);
        let mut using = vec!["urn:ietf:params:jmap:core", MAIL];
        if matches!(method, "Identity/get" | "EmailSubmission/set") {
            using.push(SUBMISSION);
        }
        let data = json!({"using":using,"methodCalls":[[method,args,"p"]]});
        let v = response(
            agent()
                .post(url)
                .header("Authorization", format!("Bearer {}", self.token.as_str()))
                .send_json(&data)
                .map_err(http)?,
        )?;
        // Submission may also return an implicit Email/set response. Two
        // responses for the submission itself cannot confirm one attempt.
        if method == "EmailSubmission/set"
            && v["methodResponses"]
                .as_array()
                .is_none_or(|rows| rows.iter().skip(1).any(|row| row[0] == method))
        {
            return Err(Error::Invalid);
        }
        let r = &v["methodResponses"][0];
        if r[0] == "error"
            && matches!(
                r[1]["type"].as_str(),
                Some("cannotCalculateChanges" | "stateMismatch")
            )
        {
            return Err(Error::Stale);
        }
        if r[0] != method || r[1]["accountId"] != id || r[2] != "p" {
            return Err(Error::Invalid);
        }
        Ok(r[1].clone())
    }

    pub fn attachment(&self, url: &str) -> Result<Value> {
        let mut r = agent()
            .get(url)
            .header("Authorization", format!("Bearer {}", self.token.as_str()))
            .call()
            .map_err(http)?;
        check(&r)?;
        let bytes = super::content::download(r.body_mut().as_reader(), 24 * 1024 * 1024)?;
        serde_json::from_slice(&bytes).map_err(invalid)
    }
    pub fn get(&self, url: &str) -> Result<Value> {
        response(
            agent()
                .get(url)
                .header("Authorization", format!("Bearer {}", self.token.as_str()))
                .call()
                .map_err(http)?,
        )
    }
}
pub enum Session<T: Read + Write = native_tls::TlsStream<TcpStream>> {
    Gmail(Web),
    Imap(Box<imap::Session<T>>, u32),
    Jmap(Web, String, String),
}
impl<T: Read + Write> Session<T> {
    pub fn check_access(&mut self) -> Result<()> {
        match self {
            Self::Gmail(w) | Self::Jmap(w, ..) if w.editable => Ok(()),
            Self::Imap(client, epoch) => {
                let selected = client.select("INBOX").map_err(offline)?;
                if selected.uid_validity != Some(*epoch) {
                    return Err(Error::Stale);
                }
                if selected.is_read_only {
                    return Err(Error::Authorization);
                }
                Ok(())
            }
            _ => Err(Error::Authorization),
        }
    }
}
impl Session {
    pub fn login(c: &Config, s: &str) -> Result<(Self, String)> {
        match c {
            Config::Gmail => {
                let v: Value = serde_json::from_str(s).map_err(storage)?;
                let t = exchange(&[
                    ("client_id", field(&v, "id")?),
                    ("client_secret", field(&v, "secret")?),
                    ("refresh_token", field(&v, "refresh")?),
                    ("grant_type", "refresh_token"),
                ])?;
                let w = Web {
                    #[cfg(test)]
                    gmail_fixture: None,
                    upload: None,
                    editable: v["modify"] == true
                        && t["scope"].as_str().is_none_or(|s| s == gmail_scope(true)),
                    download: String::new(),
                    token: Zeroizing::new(field(&t, "access_token")?.to_owned()),
                };
                let id = field(&w.get(&format!("{GMAIL}/profile"))?, "emailAddress")?.to_owned();
                Ok((Self::Gmail(w), id))
            }
            Config::Jmap { host } => {
                let mut w = Web {
                    #[cfg(test)]
                    gmail_fixture: None,
                    upload: None,
                    editable: false,
                    download: String::new(),
                    token: Zeroizing::new(s.to_owned()),
                };
                let url =
                    Url::parse(&format!("https://{host}/.well-known/jmap")).map_err(invalid)?;
                let v = w.get(url.as_str())?;
                let id = field(&v["primaryAccounts"], MAIL)?;
                w.editable = v["accounts"][id]["isReadOnly"] == false;
                if !v["accounts"][id]["accountCapabilities"][SUBMISSION].is_null() {
                    w.upload = v["uploadUrl"].as_str().map(str::to_owned);
                }
                w.download = field(&v, "downloadUrl")?.to_string();
                let api = Url::parse(field(&v, "apiUrl")?).map_err(invalid)?;
                if api.origin() != url.origin()
                    || v["accounts"][id]["accountCapabilities"][MAIL].is_null()
                {
                    return Err(Error::Invalid);
                }
                Ok((Self::Jmap(w, api.to_string(), id.to_owned()), id.to_owned()))
            }
            Config::Imap { host, user, port } => {
                let tcp = (host.as_str(), *port)
                    .to_socket_addrs()
                    .map_err(offline)?
                    .find_map(|a| TcpStream::connect_timeout(&a, TIME).ok())
                    .ok_or(Error::Offline)?;
                tcp.set_read_timeout(Some(TIME)).map_err(offline)?;
                tcp.set_write_timeout(Some(TIME)).map_err(offline)?;
                let tls = native_tls::TlsConnector::new()
                    .map_err(offline)?
                    .connect(host, tcp)
                    .map_err(offline)?;
                let mut client = imap::Client::new(tls);
                client.read_greeting().map_err(offline)?;
                let mut imap = client.login(user, s).map_err(|_| Error::Authorization)?;
                let uid = imap
                    .examine("INBOX")
                    .map_err(offline)?
                    .uid_validity
                    .ok_or(Error::Invalid)?;
                Ok((Self::Imap(Box::new(imap), uid), user.clone()))
            }
        }
    }
}
#[test]
fn callback_requires_one_matching_state() {
    assert_eq!(
        callback("GET /?state=s&code=test HTTP/1.1", "s").unwrap(),
        "test"
    );
    for request in [
        "GET /?state=t&code=x",
        "GET /?state=s&state=t&code=x",
        "GET //example/?state=s&code=x",
        "GET /?state=s&error=no",
    ] {
        assert!(callback(request, "s").is_err())
    }
}
impl Web {
    pub fn blob(&self, api: &str, a: &str, id: &str) -> Result<Vec<u8>> {
        let url = Url::parse(
            &self
                .download
                .replace("{accountId}", super::pages::safe_id(a)?)
                .replace("{blobId}", super::pages::safe_id(id)?)
                .replace("{name}", "part")
                .replace("{type}", "application%2Foctet-stream"),
        )
        .map_err(invalid)?;
        if url.origin() != Url::parse(api).map_err(invalid)?.origin() {
            return Err(Error::Invalid);
        }
        let mut r = agent()
            .get(url.as_str())
            .header("Authorization", format!("Bearer {}", self.token.as_str()))
            .call()
            .map_err(http)?;
        check(&r)?;
        super::content::download(r.body_mut().as_reader(), 16 * 1024 * 1024)
    }
}

#[test]
fn refuse_cross_origin_download_and_writes_before_network() {
    let w = Web {
        gmail_fixture: None,
        upload: None,
        editable: false,
        token: Zeroizing::new("test".into()),
        download: "https://other.invalid/{blobId}".into(),
    };
    assert_eq!(
        w.call("https://test.invalid", "a", "Email/set", json!({})),
        Err(Error::Invalid)
    );
    assert_eq!(
        w.blob("https://test.invalid", "a", "test"),
        Err(Error::Invalid)
    );
    assert_eq!(format!("{:?}", offline("sensitive detail")), "Offline");
    let r = ureq::http::Response::builder()
        .status(429)
        .header("Retry-After", "240")
        .body(ureq::Body::builder().data("private"))
        .unwrap();
    assert_eq!(check(&r), Err(Error::Throttled(240)));
}

impl Web {
    fn identity(&self, url: &str, account: &str, from: &str) -> Result<String> {
        if !self.editable || self.upload.is_none() {
            return Err(Error::Authorization);
        }
        let identities = self.jmap(url, account, "Identity/get", json!({}))?;
        let row = identities["list"]
            .as_array()
            .ok_or(Error::Invalid)?
            .iter()
            .find(|r| {
                r["email"]
                    .as_str()
                    .is_some_and(|addr| addr.eq_ignore_ascii_case(from))
            })
            .ok_or(Error::Authorization)?;
        Ok(field(row, "id")?.to_owned())
    }
    fn role(&self, url: &str, a: &str, role: &str) -> Result<String> {
        let data = self.call(
            url,
            a,
            "Mailbox/get",
            json!({"properties":["id","role","myRights"]}),
        )?;
        let folder = data["list"]
            .as_array()
            .ok_or(Error::Invalid)?
            .iter()
            .find(|r| r["role"] == role && r["myRights"]["mayAddItems"] == true)
            .ok_or(Error::Authorization)?;
        Ok(pages::safe_id(field(folder, "id")?)?.to_owned())
    }
    fn import_draft(&self, url: &str, a: &str, drafts: &str, raw: &[u8]) -> Result<String> {
        if !self.editable {
            return Err(Error::Authorization);
        }
        let upload = Url::parse(
            &self
                .upload
                .as_ref()
                .ok_or(Error::Authorization)?
                .replace("{accountId}", pages::safe_id(a)?),
        )
        .map_err(invalid)?;
        if upload.origin() != Url::parse(url).map_err(invalid)?.origin() {
            return Err(Error::Invalid);
        }
        let blob = response(
            agent()
                .post(upload.as_str())
                .header("Authorization", format!("Bearer {}", self.token.as_str()))
                .header("Content-Type", "message/rfc822")
                .send(raw)
                .map_err(http)?,
        )?;
        if blob["accountId"] != a {
            return Err(Error::Invalid);
        }
        let imported=self.jmap(url,a,"Email/import",json!({"emails":{"mail":{"blobId":field(&blob,"blobId")?,"mailboxIds":{(drafts):true},"keywords":{"$draft":true,"$seen":true}}}}))?;
        let id = field(&imported["created"]["mail"], "id")?;
        Ok(pages::safe_id(id)?.to_owned())
    }
    fn submit_jmap(
        &self,
        url: &str,
        a: &str,
        from: &str,
        to: &[String],
        raw: &[u8],
    ) -> std::result::Result<String, SendFailure> {
        use SendFailure::*;
        // Uploading a blob or importing a draft cannot submit mail. A
        // provider draft may remain if a later step fails.
        let identity = self.identity(url, a, from).map_err(|_| Blocked)?;
        let drafts = self.role(url, a, "drafts").map_err(|_| Blocked)?;
        let sent = self.role(url, a, "sent").map_err(|_| Blocked)?;
        if drafts == sent {
            return Err(Blocked);
        }
        let id = self
            .import_draft(url, a, &drafts, raw)
            .map_err(|_| Blocked)?;
        let rcpt: Vec<Value> = to.iter().map(|addr| json!({"email":addr})).collect();
        let args = json!({
            "create": {"send": {
                "identityId": identity, "emailId": id,
                "envelope": {"mailFrom": {"email": from}, "rcptTo": rcpt}
            }},
            "onSuccessUpdateEmail": {"#send": {
                (format!("mailboxIds/{drafts}")): null,
                (format!("mailboxIds/{sent}")): true,
                "keywords/$draft": null
            }}
        });
        let submitted = self
            .jmap(url, a, "EmailSubmission/set", args)
            .map_err(|_| Uncertain)?;
        let created = &submitted["created"]["send"];
        let refused = &submitted["notCreated"]["send"];
        if created.is_null() && field(refused, "type").is_ok() {
            return Err(Rejected);
        }
        if !refused.is_null() {
            return Err(Uncertain);
        }
        field(created, "id")
            .and_then(pages::safe_id)
            .map(str::to_owned)
            .map_err(|_| Uncertain)
    }
}
impl Session {
    pub(super) fn prepare_copy(&mut self, from: &str) -> Result<String> {
        self.check_sender(from)?;
        match self {
            Self::Gmail(_) => Ok(String::new()),
            Self::Jmap(w, url, a) => w.role(url, a, "drafts"),
            _ => Err(Error::Invalid),
        }
    }
    pub(super) fn create_copy(&mut self, folder: &str, raw: &[u8]) -> Result<String> {
        match self {
            Self::Gmail(w) if w.editable => {
                let response = response(
                    agent()
                        .post(format!("{GMAIL}/drafts"))
                        .header("Authorization", format!("Bearer {}", w.token.as_str()))
                        .send_json(json!({"message":{"raw":encode(raw)}}))
                        .map_err(http)?,
                )?;
                Ok(pages::safe_id(field(&response["message"], "id")?)?.to_owned())
            }
            Self::Jmap(w, url, a) => w.import_draft(url, a, folder, raw),
            _ => Err(Error::Authorization),
        }
    }
    pub(super) fn check_sender(&mut self, from: &str) -> Result<()> {
        match self {
            Self::Gmail(w) if w.editable => Ok(()),
            Self::Jmap(w, url, a) => w.identity(url, a, from).map(|_| ()),
            _ => Err(Error::Authorization),
        }
    }
    pub(super) fn submit(
        &self,
        from: &str,
        to: &[String],
        raw: &[u8],
    ) -> std::result::Result<String, SendFailure> {
        use SendFailure::*;
        match self {
            Self::Gmail(w) if w.editable => {
                let reply = agent()
                    .post(format!("{}/messages/send", w.gmail_base()))
                    .header("Authorization", format!("Bearer {}", w.token.as_str()))
                    .send_json(json!({"raw":encode(raw)}))
                    .map_err(|_| Uncertain)?;
                match reply.status().as_u16() {
                    400 | 401 | 403 | 404 | 413 | 429 => return Err(Rejected),
                    200 => (),
                    _ => return Err(Uncertain),
                }
                let sent = response(reply).map_err(|_| Uncertain)?;
                if !sent["error"].is_null() {
                    return Err(Uncertain);
                }
                field(&sent, "id")
                    .and_then(pages::safe_id)
                    .map(str::to_owned)
                    .map_err(|_| Uncertain)
            }
            Self::Jmap(w, url, a) => w.submit_jmap(url, a, from, to, raw),
            _ => Err(Blocked),
        }
    }
    pub(super) fn find_sent(&mut self, mid: &str) -> Result<Option<String>> {
        self.find_message(mid, false)
    }
    pub(super) fn find_draft(&mut self, mid: &str) -> Result<Option<String>> {
        self.find_message(mid, true)
    }
    fn find_message(&mut self, mid: &str, draft: bool) -> Result<Option<String>> {
        let token = mid
            .strip_prefix('<')
            .and_then(|s| s.strip_suffix("@plunder.invalid>"))
            .ok_or(Error::Invalid)?;
        pages::safe_id(token)?;
        let mid = mid.trim_matches(['<', '>']);
        match self {
            Self::Gmail(w) => {
                let mut url =
                    Url::parse(&format!("{}/messages", w.gmail_base())).map_err(invalid)?;
                url.query_pairs_mut().append_pair(
                    "q",
                    &format!(
                        "in:{} rfc822msgid:{mid}",
                        if draft { "drafts" } else { "sent" }
                    ),
                );
                let result = w.get(url.as_str())?;
                let Some(id) = result["messages"][0]["id"].as_str() else {
                    return Ok(None);
                };
                if result["messages"].as_array().is_none_or(|m| m.len() != 1)
                    || result["nextPageToken"].is_string()
                {
                    return Ok(None);
                }
                let message = w.get(&format!(
                    "{}/messages/{}?format=metadata&metadataHeaders=Message-ID",
                    w.gmail_base(),
                    pages::safe_id(id)?
                ))?;
                Ok(gmail_match(&message, id, mid, draft))
            }
            Self::Jmap(w, url, a) => {
                let sent = w.role(url, a, if draft { "drafts" } else { "sent" })?;
                let result = w.call(
                    url,
                    a,
                    "Email/query",
                    json!({"filter":{"inMailbox":sent,"header":["Message-ID",mid]},"calculateTotal":true}),
                )?;
                let Some(id) = result["ids"][0].as_str() else {
                    return Ok(None);
                };
                if result["total"] != 1 || result["ids"].as_array().is_none_or(|ids| ids.len() != 1)
                {
                    return Ok(None);
                }
                let message = w.call(
                    url,
                    a,
                    "Email/get",
                    json!({"ids":[id],"properties":["id","messageId","mailboxIds","keywords"]}),
                )?;
                if message["list"]
                    .as_array()
                    .is_none_or(|rows| rows.len() != 1)
                    || (message["list"][0]["keywords"]["$draft"] == true) != draft
                {
                    return Ok(None);
                }
                Ok(jmap_receipt(&message["list"][0], id, &sent, mid))
            }
            Self::Imap(_, _) if draft => Err(Error::Invalid),
            Self::Imap(client, _) => imap_receipt(client.as_mut(), mid),
        }
    }
}

fn gmail_match(m: &Value, id: &str, mid: &str, draft: bool) -> Option<String> {
    let mut ids = m["payload"]["headers"].as_array()?.iter().filter(|h| {
        h["name"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("Message-ID"))
    });
    let header = ids.next()?["value"].as_str()?.trim();
    (m["id"] == id
        && m["labelIds"]
            .as_array()?
            .iter()
            .any(|v| v == if draft { "DRAFT" } else { "SENT" })
        && (draft || !m["labelIds"].as_array()?.iter().any(|v| v == "DRAFT"))
        && (!draft
            || !m["labelIds"]
                .as_array()?
                .iter()
                .any(|v| v == "SENT" || v == "TRASH"))
        && header == format!("<{mid}>")
        && ids.next().is_none())
    .then(|| id.to_owned())
}
fn jmap_receipt(m: &Value, id: &str, sent: &str, mid: &str) -> Option<String> {
    (m["id"] == id && m["messageId"] == json!([mid]) && m["mailboxIds"][sent] == true)
        .then(|| id.to_owned())
}

// The account session is discarded immediately after Check Sent. Never select
// a writable mailbox or use a translated folder name to infer the Sent role.
fn imap_receipt<T: Read + Write>(
    client: &mut imap::Session<T>,
    mid: &str,
) -> Result<Option<String>> {
    use imap_proto::NameAttribute;
    use mailparse::MailHeaderMap;
    let names = client.list(None, Some("*")).map_err(offline)?;
    let folder = destinations::unique(
        names
            .iter()
            .filter(|n| {
                n.attributes().contains(&NameAttribute::Sent)
                    && !n.attributes().contains(&NameAttribute::NoSelect)
                    && !n.name().eq_ignore_ascii_case("INBOX")
            })
            .map(|n| n.name().to_owned()),
    );
    let Some(folder) = folder else {
        return Ok(None);
    };
    let selected = client.examine(folder).map_err(offline)?;
    let ids = client
        .uid_search(format!("HEADER Message-ID \"<{mid}>\""))
        .map_err(offline)?;
    if ids.len() != 1 {
        return Ok(None);
    }
    let uid = *ids.iter().next().ok_or(Error::Missing)?;
    let rows = client
        .uid_fetch(uid.to_string(), "(UID BODY.PEEK[HEADER])")
        .map_err(offline)?;
    let Some(header) = rows
        .iter()
        .find(|r| r.uid == Some(uid))
        .and_then(|r| r.header())
    else {
        return Ok(None);
    };
    let (headers, _) = mailparse::parse_headers(header).map_err(invalid)?;
    if headers.get_all_values("Message-ID") != [format!("<{mid}>")] {
        return Ok(None);
    }
    Ok(selected
        .uid_validity
        .map(|epoch| format!("sent-{epoch}-{uid}")))
}

#[test]
fn only_exact_sent_receipts_confirm_delivery() {
    let mid = "test@plunder.invalid";
    let mut g = json!({"id":"m","labelIds":["SENT"],"payload":{"headers":[{"name":"Message-ID","value":"<test@plunder.invalid>"}]}});
    assert_eq!(gmail_match(&g, "m", mid, false).as_deref(), Some("m"));
    let mut draft = g.clone();
    assert_eq!(gmail_match(&draft, "m", mid, true), None);
    draft["labelIds"] = json!(["DRAFT"]);
    assert_eq!(gmail_match(&draft, "m", mid, true).as_deref(), Some("m"));
    assert_eq!(gmail_match(&draft, "m", mid, false), None);
    draft["labelIds"] = json!(["DRAFT", "TRASH"]);
    assert_eq!(gmail_match(&draft, "m", mid, true), None);
    assert!(gmail_match(&g, "m", "other", false).is_none());
    g["labelIds"] = json!(["DRAFT"]);
    assert!(gmail_match(&g, "m", mid, false).is_none());
    let j = json!({"id":"m","mailboxIds":{"s":true},"messageId":[mid]});
    assert_eq!(jmap_receipt(&j, "m", "s", mid).as_deref(), Some("m"));
    assert!(jmap_receipt(&j, "m", "draft", mid).is_none());
    assert!(jmap_receipt(&j, "other", "s", mid).is_none());
}

#[cfg(test)]
pub(super) fn simulated_sent_lookup(mid: &str, observed: &str) -> Result<Option<String>> {
    use std::io;
    struct Wire(io::Cursor<Vec<u8>>);
    impl Read for Wire {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Write for Wire {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let line = String::from_utf8_lossy(b);
            assert!(!line.contains(" SELECT ") && !line.contains("BODY["));
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let header = format!("Message-ID: {observed}\r\n\r\n");
    let script = format!(
        "* OK ready\r\na1 OK login\r\n* LIST (\\Sent) \"/\" \"Enviados\"\r\na2 OK list\r\n* OK [UIDVALIDITY 42] valid\r\na3 OK [READ-ONLY] examine\r\n* SEARCH 7\r\na4 OK search\r\n* 1 FETCH (UID 7 BODY[HEADER] {{{}}}\r\n{header})\r\na5 OK fetch\r\n",
        header.len()
    );
    let mut client = imap::Client::new(Wire(io::Cursor::new(script.into_bytes())));
    client.read_greeting().unwrap();
    let mut session = client.login("fixture", "test").map_err(|_| ()).unwrap();
    imap_receipt(&mut session, mid.trim_matches(['<', '>']))
}

#[test]
fn imap_checks_a_unique_sent_role_and_exact_header() {
    for (value, matched) in [("test", true), ("test-extra", false)] {
        let result = simulated_sent_lookup(
            "<test@plunder.invalid>",
            &format!("<{value}@plunder.invalid>"),
        )
        .unwrap();
        assert_eq!(result.as_deref(), matched.then_some("sent-42-7"));
    }
}

#[cfg(test)]
pub(super) fn loopback_session(addr: std::net::SocketAddr, gmail: bool) -> Session {
    assert!(addr.ip().is_loopback());
    let base = format!("http://{addr}");
    let web = Web {
        gmail_fixture: Some(base.clone()),
        token: Zeroizing::new("synthetic".into()),
        upload: Some(format!("{base}/upload/{{accountId}}")),
        download: String::new(),
        editable: true,
    };
    if gmail {
        Session::Gmail(web)
    } else {
        Session::Jmap(web, format!("{base}/api"), "lab".into())
    }
}
