use super::*;
pub(super) mod batch;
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
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub enum Config {
    Gmail,
    Imap {
        host: String,
        port: u16,
        user: String,
    },
    Jmap {
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        basic_user: Option<String>,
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
            "jmap" => Ok(Self::Jmap {
                host: host()?,
                basic_user: v
                    .get("basic_user")
                    .map(|_| {
                        let user = field(v, "basic_user")?;
                        if user.contains(':') || user.chars().any(char::is_control) {
                            return Err(Error::Invalid);
                        }
                        Ok(user.to_owned())
                    })
                    .transpose()?,
            }),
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
    build_agent(None)
}

fn build_agent(tls: Option<ureq::tls::TlsConfig>) -> ureq::Agent {
    let config = ureq::Agent::config_builder();
    #[cfg(test)]
    let config = config.proxy(None);
    let config = match tls {
        Some(tls) => config.tls_config(tls).proxy(None),
        None => config,
    };
    config
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(TIME))
        .build()
        .into()
}
fn bearer(token: &str) -> Zeroizing<String> {
    Zeroizing::new(format!("Bearer {token}"))
}

fn jmap_authorization(user: Option<&str>, secret: &str) -> Zeroizing<String> {
    let Some(user) = user else {
        return bearer(secret);
    };
    let pair = Zeroizing::new(format!("{user}:{secret}"));
    let mut header = Zeroizing::new(String::from("Basic "));
    base64::engine::general_purpose::STANDARD.encode_string(pair.as_bytes(), &mut header);
    header
}

fn jmap_agent() -> Result<ureq::Agent> {
    use ureq::tls::{Certificate, RootCerts, TlsConfig};
    let Some(path) = std::env::var_os("PLUNDER_JMAP_CA_FILE") else {
        return Ok(agent());
    };
    let pem = std::fs::read(path).map_err(storage)?;
    let ca = Certificate::from_pem(&pem).map_err(invalid)?;
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&[ca]))
        .build();
    Ok(build_agent(Some(tls)))
}

fn same_origin(base: &Url, target: &Url) -> Result<()> {
    if target.origin() != base.origin()
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

// Only session discovery may redirect. Never forward credentials to a new origin.
fn discover(agent: &ureq::Agent, url: &Url, auth: Option<&str>) -> Result<Value> {
    let get = |target: &Url| {
        let request = agent.get(target.as_str());
        let request = match auth {
            Some(value) => request.header("Authorization", value),
            None => request,
        };
        request.call().map_err(http)
    };
    let first = get(url)?;
    if !matches!(first.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return response(first);
    }
    let location = first
        .headers()
        .get("Location")
        .ok_or(Error::Invalid)?
        .to_str()
        .map_err(invalid)?;
    let target = url.join(location).map_err(invalid)?;
    same_origin(url, &target)?;
    drop(first);
    response(get(&target)?)
}

fn imap_client(host: &str, port: u16) -> Result<imap::Client<native_tls::TlsStream<TcpStream>>> {
    let tcp = (host, port)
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
    Ok(client)
}

pub(super) fn probe(config: Config) -> Result<()> {
    match config {
        Config::Imap { host, port, .. } => {
            imap_client(&host, port)?.capabilities().map_err(offline)?;
            Ok(())
        }
        Config::Jmap { host, .. } => {
            let url = Url::parse(&format!("https://{host}/.well-known/jmap")).map_err(invalid)?;
            let v = discover(&jmap_agent()?, &url, None)?;
            if !v["capabilities"]["urn:ietf:params:jmap:core"].is_object() {
                return Err(Error::Invalid);
            }
            same_origin(&url, &Url::parse(field(&v, "apiUrl")?).map_err(invalid)?)
        }
        Config::Gmail => Err(Error::Invalid),
    }
}

fn http(_: ureq::Error) -> Error {
    Error::Offline
}
fn throttled(r: &ureq::http::Response<ureq::Body>) -> Error {
    Error::Throttled(
        r.headers()
            .get("Retry-After")
            .and_then(|s| {
                let value = s.to_str().ok()?;
                value.parse::<u64>().ok().or_else(|| {
                    let until = chrono::DateTime::parse_from_rfc2822(value).ok()?;
                    Some((until.timestamp() - chrono::Utc::now().timestamp()).max(1) as u64)
                })
            })
            .unwrap_or(60)
            .clamp(1, 86400),
    )
}
fn check(r: &ureq::http::Response<ureq::Body>) -> Result<()> {
    match r.status().as_u16() {
        200..=299 => Ok(()),
        401 | 403 => Err(Error::Authorization),
        404 => Err(Error::Missing),
        429 | 503 => Err(throttled(r)),
        500..=599 => Err(Error::Offline),
        _ => Err(Error::Invalid),
    }
}
fn response(mut r: ureq::http::Response<ureq::Body>) -> Result<Value> {
    check(&r)?;
    read_json(r.body_mut())
}
fn read_json(body: &mut ureq::Body) -> Result<Value> {
    body.with_config()
        .limit(24 * 1024 * 1024)
        .read_json()
        .map_err(offline)
}
// Gmail also reports quota exhaustion as 403. Inspect only structured
// codes, never log the reply or infer permissions from the message.
fn gmail_quota(error: &Value) -> bool {
    error["status"] == "RESOURCE_EXHAUSTED"
        || error["errors"].as_array().into_iter().flatten().any(|e| {
            matches!(
                e["reason"].as_str(),
                Some(
                    "userRateLimitExceeded"
                        | "rateLimitExceeded"
                        | "dailyLimitExceeded"
                        | "quotaExceeded"
                )
            )
        })
        || error["details"].as_array().into_iter().flatten().any(|e| {
            matches!(
                e["reason"].as_str(),
                Some("RATE_LIMIT_EXCEEDED" | "QUOTA_EXCEEDED")
            )
        })
}

fn gmail_check(r: &mut ureq::http::Response<ureq::Body>) -> Result<()> {
    // A bearer token can expire during a long sync. Discard the session
    // and let the next operation refresh it, without replaying any writes.
    if r.status() == 401 {
        return Err(Error::SessionExpired);
    }
    if r.status() == 403 {
        let reply = r
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_json::<Value>()
            .map_err(|_| Error::Authorization)?;
        if gmail_quota(&reply["error"]) {
            return Err(throttled(r));
        }
    }
    check(r)
}

fn gmail_response(mut r: ureq::http::Response<ureq::Body>) -> Result<Value> {
    gmail_check(&mut r)?;
    read_json(r.body_mut())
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
#[derive(Clone)]
pub(super) struct Limits {
    pub calls: usize,
    pub get: usize,
    pub set: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            calls: 2,
            get: 100,
            set: 100,
        }
    }
}
impl Limits {
    fn discover(v: &Value) -> Self {
        let core = &v["capabilities"]["urn:ietf:params:jmap:core"];
        let limit = |name: &str| core[name].as_u64().unwrap_or(1).clamp(1, 100) as usize;
        Self {
            calls: limit("maxCallsInRequest"),
            get: limit("maxObjectsInGet"),
            set: limit("maxObjectsInSet"),
        }
    }
}
#[derive(Clone)]
pub struct Web {
    pub(super) budget: quota::Budget,
    pub(super) limits: Limits,
    pub(super) history: Option<String>,
    #[cfg(test)]
    gmail_fixture: Option<String>,
    upload: Option<String>,
    editable: bool,
    authorization: Zeroizing<String>,
    agent: ureq::Agent,
    pub download: String,
}
impl Web {
    pub(super) fn gmail_base(&self) -> &str {
        #[cfg(test)]
        if let Some(base) = &self.gmail_fixture {
            return base;
        }
        GMAIL
    }

    pub(super) fn gmail_identity(&mut self) -> Result<String> {
        // Login already exchanged the stored grant for a new access token.
        // A rejection here requires sign-in even if a previous session worked.
        let profile = match self.get(&format!("{}/profile", self.gmail_base())) {
            Err(Error::SessionExpired) => return Err(Error::Authorization),
            result => result?,
        };
        self.history = profile["historyId"].as_str().map(str::to_owned);
        Ok(field(&profile, "emailAddress")?.to_owned())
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
        self.budget.charge(if method == "trash" { 20 } else { 5 })?;
        connections::count("modify", 1);
        let request = self
            .agent
            .post(format!("{}/messages/{id}/{method}", self.gmail_base()))
            .header("Authorization", self.authorization.as_str());
        self.budget.observe(gmail_response(
            if method == "modify" {
                request.send_json(&args)
            } else {
                request.send_empty()
            }
            .map_err(http)?,
        ))
    }

    pub(super) fn pair(
        &self,
        url: &str,
        id: &str,
        first: &str,
        mut args: Value,
        mut get: Value,
    ) -> Result<(Value, Value)> {
        if self.limits.calls < 2 || !matches!(first, "Mailbox/get" | "Email/query") {
            return Err(Error::Invalid);
        }
        args["accountId"] = json!(id);
        get["accountId"] = json!(id);
        connections::count(
            if first == "Email/query" {
                "query_get"
            } else {
                "roles_state"
            },
            1,
        );
        let data = json!({"using":["urn:ietf:params:jmap:core",MAIL],
            "methodCalls":[[first,args,"p"],["Email/get",get,"g"]]});
        let v = response(
            self.agent
                .post(url)
                .header("Authorization", self.authorization.as_str())
                .send_json(&data)
                .map_err(http)?,
        )?;
        let rows = v["methodResponses"].as_array().ok_or(Error::Invalid)?;
        if rows.len() != 2 {
            return Err(Error::Invalid);
        }
        for (r, method, tag) in [(&rows[0], first, "p"), (&rows[1], "Email/get", "g")] {
            if r[0] != method || r[1]["accountId"] != id || r[2] != tag {
                return Err(Error::Invalid);
            }
        }
        Ok((rows[0][1].clone(), rows[1][1].clone()))
    }
    pub(super) fn batch_modify(&self, ids: &[&str], mut args: Value) -> Result<()> {
        if !self.editable {
            return Err(Error::Authorization);
        }
        args["ids"] = json!(ids);
        self.budget.charge(50)?;
        connections::count("batch_modify", 1);
        let mut response = self
            .agent
            .post(format!("{}/messages/batchModify", self.gmail_base()))
            .header("Authorization", self.authorization.as_str())
            .send_json(&args)
            .map_err(http)?;
        self.budget.observe(gmail_check(&mut response))
    }

    fn jmap(&self, url: &str, id: &str, method: &str, mut args: Value) -> Result<Value> {
        args["accountId"] = json!(id);
        connections::count(
            match method {
                "Mailbox/get" => "roles",
                "Email/query" => "query",
                "Email/changes" => "changes",
                "Email/get" if args["fetchHTMLBodyValues"] == true => "body",
                "Email/get"
                    if args["properties"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|s| s == "receivedAt")) =>
                {
                    "metadata"
                }
                "Email/get" => "flags",
                "Email/set" => "set",
                _ => "other",
            },
            1,
        );
        let mut using = vec!["urn:ietf:params:jmap:core", MAIL];
        if matches!(method, "Identity/get" | "EmailSubmission/set") {
            using.push(SUBMISSION);
        }
        let data = json!({"using":using,"methodCalls":[[method,args,"p"]]});
        let v = response(
            self.agent
                .post(url)
                .header("Authorization", self.authorization.as_str())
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
        self.budget.charge(20)?;
        connections::count("attachment", 1);
        let mut r = self
            .agent
            .get(url)
            .header("Authorization", self.authorization.as_str())
            .call()
            .map_err(http)?;
        self.budget.observe(gmail_check(&mut r))?;
        let bytes = super::content::download(r.body_mut().as_reader(), 24 * 1024 * 1024)?;
        serde_json::from_slice(&bytes).map_err(invalid)
    }
    pub fn get(&self, url: &str) -> Result<Value> {
        let endpoint = url.strip_prefix(self.gmail_base()).ok_or(Error::Invalid)?;
        let cost = if endpoint == "/profile" {
            1
        } else if endpoint.starts_with("/history?") {
            2
        } else if endpoint.starts_with("/messages?") {
            5
        } else if endpoint.contains("?format=full") {
            60
        } else {
            20
        };
        self.budget.charge(cost)?;
        connections::count(
            match cost {
                1 => "profile",
                2 => "history",
                5 => "list",
                60 => "body",
                _ if endpoint.contains("?format=minimal") => "flags",
                _ => "metadata",
            },
            1,
        );
        self.budget.observe(gmail_response(
            self.agent
                .get(url)
                .header("Authorization", self.authorization.as_str())
                .call()
                .map_err(http)?,
        ))
    }
}
pub enum Session<T: Read + Write = native_tls::TlsStream<TcpStream>> {
    Gmail(Web),
    Imap(Box<imap::Session<T>>, u32, String, imap_delta::Features),
    Jmap(Web, String, String),
}
impl<T: Read + Write> Session<T> {
    pub(super) fn select_folder(&mut self, name: &str, write: bool) -> Result<()> {
        let Self::Imap(client, epoch, folder, features) = self else {
            return Err(Error::Invalid);
        };
        *epoch = if write {
            let selected = client.select(name).map_err(offline)?;
            if selected.is_read_only {
                return Err(Error::Authorization);
            }
            features.highest = selected.highest_mod_seq;
            selected.uid_validity.ok_or(Error::Invalid)?
        } else {
            features.examine(client, name)?
        };
        *folder = name.to_owned();
        Ok(())
    }

    pub fn check_access(&mut self) -> Result<()> {
        match self {
            Self::Gmail(w) | Self::Jmap(w, ..) if w.editable => Ok(()),
            Self::Imap(client, epoch, folder, ..) => {
                let selected = client.select(folder.as_str()).map_err(offline)?;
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
    // ureq Agent clones share the HTTP connection pool and the authenticated
    // session. IMAP's selected mailbox belongs to one physical connection.
    pub(super) fn shared_http(&self) -> Option<Self> {
        match self {
            Self::Gmail(web) => Some(Self::Gmail(web.clone())),
            Self::Jmap(web, url, account) => {
                Some(Self::Jmap(web.clone(), url.clone(), account.clone()))
            }
            Self::Imap(..) => None,
        }
    }
    pub fn login(c: &Config, s: &str) -> Result<(Self, String)> {
        Self::login_budget(c, s, quota::Budget::default(), None)
    }
    pub(super) fn login_budget(
        c: &Config,
        s: &str,
        budget: quota::Budget,
        operation: Option<connections::Operation>,
    ) -> Result<(Self, String)> {
        match c {
            Config::Gmail => {
                let v: Value = serde_json::from_str(s).map_err(storage)?;
                connections::count("oauth", 1);
                let t = exchange(&[
                    ("client_id", field(&v, "id")?),
                    ("client_secret", field(&v, "secret")?),
                    ("refresh_token", field(&v, "refresh")?),
                    ("grant_type", "refresh_token"),
                ])?;
                let mut w = Web {
                    budget,
                    history: None,
                    limits: Default::default(),
                    #[cfg(test)]
                    gmail_fixture: None,
                    upload: None,
                    editable: v["modify"] == true
                        && t["scope"].as_str().is_none_or(|s| s == gmail_scope(true)),
                    download: String::new(),
                    authorization: bearer(field(&t, "access_token")?),
                    agent: agent(),
                };
                let id = w.gmail_identity()?;
                Ok((Self::Gmail(w), id))
            }
            Config::Jmap { host, basic_user } => {
                let mut w = Web {
                    budget: Default::default(),
                    history: None,
                    limits: Default::default(),
                    #[cfg(test)]
                    gmail_fixture: None,
                    upload: None,
                    editable: false,
                    download: String::new(),
                    authorization: jmap_authorization(basic_user.as_deref(), s),
                    agent: jmap_agent()?,
                };
                let url =
                    Url::parse(&format!("https://{host}/.well-known/jmap")).map_err(invalid)?;
                connections::count("discovery", 1);
                let v = discover(&w.agent, &url, Some(w.authorization.as_str()))?;
                let id = field(&v["primaryAccounts"], MAIL)?;
                w.limits = Limits::discover(&v);
                w.editable = v["accounts"][id]["isReadOnly"] == false;
                if !v["accounts"][id]["accountCapabilities"][SUBMISSION].is_null() {
                    w.upload = v["uploadUrl"].as_str().map(str::to_owned);
                }
                w.download = field(&v, "downloadUrl")?.to_string();
                let api = Url::parse(field(&v, "apiUrl")?).map_err(invalid)?;
                same_origin(&url, &api)?;
                if v["accounts"][id]["accountCapabilities"][MAIL].is_null() {
                    return Err(Error::Invalid);
                }
                Ok((Self::Jmap(w, api.to_string(), id.to_owned()), id.to_owned()))
            }
            Config::Imap { host, user, port } => {
                let client = imap_client(host, *port)?;
                let mut imap = client.login(user, s).map_err(|_| Error::Authorization)?;
                let mut features = if operation == Some(connections::Operation::Sync) {
                    imap_delta::Features::negotiate(&mut imap)?
                } else {
                    Default::default()
                };
                let write = matches!(
                    operation,
                    Some(connections::Operation::Edit | connections::Operation::EditWorker)
                );
                let uid = if write {
                    let selected = imap.select("INBOX").map_err(offline)?;
                    if selected.is_read_only {
                        return Err(Error::Authorization);
                    }
                    selected.uid_validity.ok_or(Error::Invalid)?
                } else {
                    features.examine(&mut imap, "INBOX")?
                };
                Ok((
                    Self::Imap(Box::new(imap), uid, "INBOX".into(), features),
                    user.clone(),
                ))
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
        connections::count("blob", 1);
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
        let mut r = self
            .agent
            .get(url.as_str())
            .header("Authorization", self.authorization.as_str())
            .call()
            .map_err(http)?;
        check(&r)?;
        super::content::download(r.body_mut().as_reader(), 16 * 1024 * 1024)
    }
}

#[test]
fn only_gmail_quota_errors_turn_forbidden_into_backoff() {
    let forbidden = |body: String| {
        ureq::http::Response::builder()
            .status(403)
            .header("Retry-After", "240")
            .body(ureq::Body::builder().data(body))
            .unwrap()
    };
    for error in [
        json!({"errors":[{"reason":"rateLimitExceeded"}]}),
        json!({"errors":[{"reason":"dailyLimitExceeded"}]}),
        json!({"errors":[{"reason":"quotaExceeded"}]}),
        json!({"status":"RESOURCE_EXHAUSTED"}),
        json!({"details":[{"reason":"RATE_LIMIT_EXCEEDED"}]}),
    ] {
        let mut r = forbidden(json!({"error":error}).to_string());
        assert_eq!(check(&r), Err(Error::Authorization));
        assert_eq!(gmail_check(&mut r), Err(Error::Throttled(240)));
    }
    for body in [
        json!({"error":{"errors":[{"reason":"domainPolicy"}]}}).to_string(),
        json!({"error":{"errors":[{"reason":"insufficientPermissions"}],"message":"rateLimitExceeded"}}).to_string(),
        "invalid".to_owned(),
        " ".repeat(65537),
    ] {
        assert_eq!(gmail_check(&mut forbidden(body)), Err(Error::Authorization));
    }
}

#[test]
fn refuse_cross_origin_download_and_writes_before_network() {
    let w = Web {
        budget: Default::default(),
        history: None,
        limits: Default::default(),
        gmail_fixture: None,
        upload: None,
        editable: false,
        authorization: bearer("test"),
        agent: agent(),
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
            self.agent
                .post(upload.as_str())
                .header("Authorization", self.authorization.as_str())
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
                w.budget.charge(10)?;
                let response = w.budget.observe(gmail_response(
                    agent()
                        .post(format!("{}/drafts", w.gmail_base()))
                        .header("Authorization", w.authorization.as_str())
                        .send_json(json!({"message":{"raw":encode(raw)}}))
                        .map_err(http)?,
                ))?;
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
                w.budget.charge(100).map_err(|_| Blocked)?;
                let mut reply = agent()
                    .post(format!("{}/messages/send", w.gmail_base()))
                    .header("Authorization", w.authorization.as_str())
                    .send_json(json!({"raw":encode(raw)}))
                    .map_err(|_| Uncertain)?;
                if matches!(reply.status().as_u16(), 403 | 429 | 503) {
                    let _ = w.budget.observe(gmail_check(&mut reply));
                }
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
                    json!({"filter":{"inMailbox":sent,"header":["Message-ID",mid]},"calculateTotal":true,"limit":MAX_CANDIDATES}),
                )?;
                // Some servers return a broad set of header matches. Inspect only
                // a bounded, complete page. Keep the single-result draft policy.
                let Some(ids) = candidates(&result, draft) else {
                    return Ok(None);
                };
                let message = w.call(
                    url,
                    a,
                    "Email/get",
                    json!({"ids":ids,"properties":["id","messageId","mailboxIds","keywords"]}),
                )?;
                Ok(jmap_receipt(&message, ids, &sent, mid, draft))
            }
            Self::Imap(..) if draft => Err(Error::Invalid),
            Self::Imap(client, ..) => Ok(imap_sent::lookup(client, &format!("<{mid}>"))?.receipt()),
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
const MAX_CANDIDATES: usize = 16;

fn candidates(result: &Value, draft: bool) -> Option<&[Value]> {
    let ids = result["ids"].as_array()?;
    if ids.is_empty()
        || ids.len() > MAX_CANDIDATES
        || (draft && ids.len() != 1)
        || result["total"] != ids.len()
        || result.get("position").is_some_and(|pos| pos != 0)
        || ids
            .iter()
            .enumerate()
            .any(|(i, id)| id.as_str().is_none_or(str::is_empty) || ids[..i].contains(id))
    {
        return None;
    }
    Some(ids)
}

fn jmap_receipt(
    message: &Value,
    ids: &[Value],
    folder: &str,
    mid: &str,
    draft: bool,
) -> Option<String> {
    let rows = message["list"].as_array()?;
    if rows.len() != ids.len()
        || message
            .get("notFound")
            .is_some_and(|v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()))
    {
        return None;
    }
    let mut receipt = None;
    for id in ids {
        // Every requested ID must occur exactly once, even if returned out of order.
        let row = rows.iter().find(|row| row["id"] == *id)?;
        let [header] = row["messageId"].as_array()?.as_slice() else {
            return None;
        };
        if row["mailboxIds"][folder] != true
            || !row["keywords"].is_object()
            || row["keywords"]
                .get("$draft")
                .is_some_and(|value| !value.is_boolean())
            || (row["keywords"]["$draft"] == true) != draft
        {
            return None;
        }
        if header.as_str()? == mid {
            if receipt.is_some() {
                return None;
            }
            receipt = Some(id.as_str()?.to_owned());
        }
    }
    receipt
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
    let j = json!({"list":[{"id":"m","mailboxIds":{"s":true},"messageId":[mid],"keywords":{}}]});
    let ids = [json!("m")];
    assert_eq!(
        jmap_receipt(&j, &ids, "s", mid, false).as_deref(),
        Some("m")
    );
    assert!(jmap_receipt(&j, &ids, "draft", mid, false).is_none());
    assert!(jmap_receipt(&j, &[json!("other")], "s", mid, false).is_none());
}

#[cfg(test)]
pub(super) fn simulated_sent_lookup(mid: &str, observed: &str) -> Result<Option<String>> {
    let (mut session, _) =
        imap_sent::fixture::session("7", &imap_sent::fixture::found(observed, r"\Seen"));
    Ok(imap_sent::lookup(&mut session, mid)?.receipt())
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
        budget: Default::default(),
        history: None,
        limits: Default::default(),
        gmail_fixture: Some(base.clone()),
        authorization: bearer("synthetic"),
        agent: agent(),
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

#[test]
fn jmap_discovery_keeps_basic_auth_on_one_local_redirect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let url = Url::parse(&format!("http://{addr}/.well-known/jmap")).unwrap();
    let auth = jmap_authorization(Some("user"), "pass");
    assert_eq!(auth.as_str(), "Basic dXNlcjpwYXNz");
    let task = std::thread::spawn(move || discover(&agent(), &url, Some(&auth)));
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    for path in ["/.well-known/jmap", "/jmap/session"] {
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(3) =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut lines = BufReader::new(&socket).lines().map(|line| line.unwrap());
        assert_eq!(lines.next().unwrap(), format!("GET {path} HTTP/1.1"));
        let headers: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
        assert!(
            headers
                .iter()
                .any(|h| h.eq_ignore_ascii_case("authorization: Basic dXNlcjpwYXNz"))
        );
        if path == "/.well-known/jmap" {
            socket.write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /jmap/session\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        } else {
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
        }
    }
    assert_eq!(task.join().unwrap(), Ok(json!({})));
}

#[test]
fn jmap_discovery_rejects_changed_origins_and_credentials() {
    let base = Url::parse("https://mail.example/.well-known/jmap").unwrap();
    for location in [
        "//other.example/",
        "http://mail.example/",
        "https://mail.example:9443/",
        "https://user@mail.example/",
    ] {
        assert_eq!(
            same_origin(&base, &base.join(location).unwrap()),
            Err(Error::Invalid)
        );
    }
    assert!(
        Config::parse(&json!({"provider":"jmap","host":"localhost","basic_user":"a:b"})).is_err()
    );
    let old = json!({"Jmap":{"host":"mail.example"}});
    let parsed: Config = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(json!(parsed), old);
    assert_eq!(
        jmap_authorization(None, "synthetic").as_str(),
        "Bearer synthetic"
    );
}

#[test]
fn broad_jmap_results_require_one_exact_match_on_a_complete_page() {
    let query = json!({"ids":["a","b"],"total":2,"position":0});
    let ids = candidates(&query, false).unwrap();
    assert!(candidates(&query, true).is_none());
    for bad in [
        json!({"ids":["a","a"],"total":2}),
        json!({"ids":["a"],"total":2}),
        json!({"ids":["a"],"total":1,"position":1}),
        json!({"ids":(0..17).map(|i|i.to_string()).collect::<Vec<_>>(),"total":17}),
    ] {
        assert!(candidates(&bad, false).is_none());
    }
    let row = |id: &str, mid: &str| json!({"id":id,"messageId":[mid],"mailboxIds":{"s":true},"keywords":{}});
    let check = |message: Value| jmap_receipt(&message, ids, "s", "exact", false);
    let exact = row("b", "exact");
    let other = row("a", "other");
    assert_eq!(check(json!({"list":[exact,other]})).as_deref(), Some("b"));
    for bad in [
        json!({"list":[exact,row("a","exact")]}),
        json!({"list":[exact]}),
        json!({"list":[exact,exact]}),
        json!({"list":[exact,other],"notFound":["a"]}),
        json!({"list":[exact,row("c","other")]}),
    ] {
        assert_eq!(check(bad), None);
    }
}
