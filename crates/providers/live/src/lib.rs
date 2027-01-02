//! Connected mail defaults to read-only. A separate profile namespace prevents sample commands,
//! extensions and exports from acquiring access to controlled mail.
mod account_work;
mod activity;
#[cfg(test)]
mod archive_test;
mod attachment_index;
mod auth;
mod automation;
mod body_cache;
mod commands;
mod connections;
mod consolidation;
mod content;
mod credentials;
mod destinations;
mod draft_copy;
mod draft_review;
mod drafts;
mod edits;
mod extract;
mod favicons;
mod images;
mod imap_delta;
mod imap_gmail;
mod imap_sent;
#[cfg(test)]
mod latency;
mod macros;
mod mailbox;
mod pages;
mod policy;
mod query;
mod quota;
mod reader;
mod reminders;
mod search;
mod send_actions;
mod smart_alerts;
mod submission;
mod sync;
mod webdav;
use auth::{Config, Session};
use plunder_secrets::{Secret, Service};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    io::{self, IsTerminal, Read},
    path::Path,
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, PartialEq)]
enum Error {
    Storage,
    Invalid,
    Offline,
    Authorization,
    SessionExpired,
    Throttled(u64),
    Missing,
    Stale,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
fn storage<T>(_: T) -> Error {
    Error::Storage
}
fn invalid<T>(_: T) -> Error {
    Error::Invalid
}
fn offline<T>(_: T) -> Error {
    Error::Offline
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Invalid)
}
fn valid(alias: &str) -> bool {
    (1..=40).contains(&alias.len())
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
pub type GuardCallback = fn(&str) -> Option<bool>;

pub enum Notification {
    Mail(Value),
    Connections(Vec<(String, String)>),
}

struct Profile {
    mail_alert: std::cell::Cell<Option<fn(Notification)>>,
    pool: connections::Pool,
    db: Connection,
    namespace: String,
    draft_worker: Option<fn(&str) -> Option<String>>,
    reminder: Option<fn(&str) -> Option<String>>,
    guards: std::collections::HashMap<plunder_plugin_host::Plugin, GuardCallback>,
    #[cfg(test)]
    test_imap: Option<fn() -> Session<std::net::TcpStream>>,
    #[cfg(test)]
    test_password: Option<Zeroizing<String>>,
    #[cfg(test)]
    test_web: Option<std::net::SocketAddr>,
}
impl Profile {
    fn keyed_connection(path: &Path, key: &[u8]) -> Result<Connection> {
        if path.is_symlink() {
            return Err(Error::Storage);
        }
        let db = Connection::open(path)?;
        let pass = Zeroizing::new(auth::encode(key));
        db.pragma_update(None, "key", pass.as_str())?;
        db.query_row("PRAGMA cipher_version", [], |r| r.get::<_, String>(0))?;
        Ok(db)
    }
    #[cfg(test)]
    fn open_keyed(path: &Path, namespace: String, key: &[u8]) -> Result<Self> {
        Self::init(Self::keyed_connection(path, key)?, namespace)
    }
    fn init(db: Connection, namespace: String) -> Result<Self> {
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON; PRAGMA temp_store=MEMORY;
 CREATE TABLE IF NOT EXISTS accounts(alias TEXT PRIMARY KEY, config TEXT NOT NULL, identity TEXT NOT NULL, status TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS connections(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, generation TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))));
 INSERT OR IGNORE INTO connections(a) SELECT alias FROM accounts;
 CREATE TRIGGER IF NOT EXISTS new_connection AFTER INSERT ON accounts BEGIN INSERT INTO connections(a) VALUES(new.alias); END;
 CREATE TABLE IF NOT EXISTS edit_grants(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS mailbox_roles(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,roles TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS destinations(a TEXT PRIMARY KEY REFERENCES edit_grants ON DELETE CASCADE,roles TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS sender_mutes(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,generation TEXT NOT NULL,address TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS command_settings(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,generation TEXT NOT NULL,scope TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS alert_rules(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,mode TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS policies(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,rules TEXT,due INTEGER);
 CREATE TABLE IF NOT EXISTS gmail_budgets(identity TEXT COLLATE NOCASE,project TEXT,token TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),PRIMARY KEY(identity,project));
 CREATE TABLE IF NOT EXISTS progress(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, state TEXT NOT NULL DEFAULT '{}', retry INTEGER DEFAULT 0);
 CREATE TABLE IF NOT EXISTS headers(a TEXT REFERENCES accounts ON DELETE CASCADE,id TEXT,received INTEGER,sender TEXT,subject TEXT,unread INTEGER,labels TEXT,PRIMARY KEY(a,id));
 CREATE INDEX IF NOT EXISTS newest ON headers(a,received DESC);
 CREATE INDEX IF NOT EXISTS unified_newest ON headers(received DESC,a,id);
 CREATE TABLE IF NOT EXISTS reply_headers(a TEXT,id TEXT,reply_to TEXT,recipients TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS deleted_drafts(a TEXT REFERENCES accounts ON DELETE CASCADE,id TEXT,PRIMARY KEY(a,id));
 CREATE TABLE IF NOT EXISTS local_drafts(a TEXT REFERENCES accounts ON DELETE RESTRICT,id TEXT,revision INTEGER NOT NULL,saved TEXT,recovery TEXT,modified INTEGER NOT NULL,PRIMARY KEY(a,id));
 CREATE TABLE IF NOT EXISTS snippets(a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
    name TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY(a,name));
 CREATE TABLE IF NOT EXISTS writing(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,settings TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS subject_checks(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,generation TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS subject_approvals(
    a TEXT PRIMARY KEY REFERENCES subject_checks ON DELETE CASCADE,
    scope TEXT NOT NULL, approval TEXT NOT NULL UNIQUE);
 CREATE TABLE IF NOT EXISTS send_guards(
    a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, plugin TEXT NOT NULL,
    generation TEXT NOT NULL, scope TEXT NOT NULL, approval TEXT NOT NULL UNIQUE,
    PRIMARY KEY(a,plugin));
 CREATE TABLE IF NOT EXISTS send_guard_results(
    a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, plugin TEXT NOT NULL,
    approval TEXT, revision INTEGER NOT NULL, outcome TEXT NOT NULL, PRIMARY KEY(a,plugin));
 CREATE TABLE IF NOT EXISTS subject_decisions(
    seq INTEGER PRIMARY KEY,a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
    revision INTEGER NOT NULL, recorded INTEGER NOT NULL, outcome TEXT NOT NULL
    CHECK(outcome IN ('checking','allow','cancel','unavailable','review')));
 CREATE INDEX IF NOT EXISTS subject_history ON subject_decisions(a,seq);
 CREATE TABLE IF NOT EXISTS senders(a TEXT PRIMARY KEY REFERENCES edit_grants ON DELETE CASCADE,address TEXT NOT NULL,host TEXT,login TEXT);
 CREATE TABLE IF NOT EXISTS account_secrets(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, secret TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS smtp_secrets(a TEXT PRIMARY KEY REFERENCES senders ON DELETE CASCADE, secret TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS sender_aliases(a TEXT REFERENCES senders ON DELETE CASCADE,address TEXT NOT NULL,PRIMARY KEY(a,address));
 CREATE TABLE IF NOT EXISTS draft_copies(a TEXT,id TEXT,revision INTEGER NOT NULL,mid TEXT UNIQUE NOT NULL,remote TEXT,
 PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES local_drafts ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS draft_copy_conflicts(mid TEXT PRIMARY KEY REFERENCES draft_copies(mid) ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS draft_conflict_versions(mid TEXT PRIMARY KEY REFERENCES draft_copy_conflicts(mid) ON DELETE CASCADE,version TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS schedule_series(a TEXT,id TEXT,series TEXT,position INTEGER,total INTEGER,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES submissions ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS submissions(a TEXT,id TEXT,revision INTEGER,generation TEXT,mid TEXT UNIQUE,raw BLOB,recipients TEXT,due INTEGER,state TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES local_drafts ON DELETE RESTRICT);
 -- REPLACE does not reliably fire DELETE triggers. A newly installed
 -- sender must never inherit work reserved under earlier credentials.
 CREATE TRIGGER IF NOT EXISTS hold_replaced_sender AFTER INSERT ON senders BEGIN
    UPDATE submissions SET state='held' WHERE a=new.a AND state IN ('queued','scheduled','checking');
 END;
 CREATE TRIGGER IF NOT EXISTS hold_changed_sender AFTER UPDATE ON senders
 WHEN old.address IS NOT new.address OR old.host IS NOT new.host OR old.login IS NOT new.login BEGIN
    UPDATE submissions SET state='held' WHERE a=old.a AND state IN ('queued','scheduled','checking');
 END;
 CREATE TRIGGER IF NOT EXISTS hold_removed_sender AFTER DELETE ON senders BEGIN
    UPDATE submissions SET state='held' WHERE a=old.a AND state IN ('queued','scheduled','checking');
 END;
 CREATE TRIGGER IF NOT EXISTS hold_changed_alias AFTER UPDATE ON sender_aliases
 WHEN old.a IS NOT new.a OR old.address IS NOT new.address BEGIN
    UPDATE submissions SET state='held' WHERE a=old.a AND state IN ('queued','scheduled','checking')
        AND json_extract(recipients,'$[0]')=old.address;
 END;
 CREATE TRIGGER IF NOT EXISTS hold_removed_alias AFTER DELETE ON sender_aliases BEGIN
    UPDATE submissions SET state='held' WHERE a=old.a AND state IN ('queued','scheduled','checking')
        AND json_extract(recipients,'$[0]')=old.address;
 END;
 CREATE TABLE IF NOT EXISTS receipts(a TEXT REFERENCES accounts ON DELETE CASCADE,mid TEXT,provider_id TEXT,accepted INTEGER,draft_id TEXT,UNIQUE(a,draft_id),PRIMARY KEY(a,mid));
 CREATE TABLE IF NOT EXISTS after_send(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, a TEXT NOT NULL, mid TEXT NOT NULL,
    revision INTEGER NOT NULL, generation TEXT NOT NULL,
    UNIQUE(a,mid), FOREIGN KEY(a,mid) REFERENCES receipts ON DELETE CASCADE);
 CREATE INDEX IF NOT EXISTS after_send_account ON after_send(a,seq);
 CREATE TABLE IF NOT EXISTS smtp_copies(a TEXT,mid TEXT,raw BLOB NOT NULL,recipients TEXT NOT NULL,PRIMARY KEY(a,mid),FOREIGN KEY(a,mid) REFERENCES receipts ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS imap_filing(a TEXT PRIMARY KEY REFERENCES senders ON DELETE CASCADE,generation TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS sent_jobs(a TEXT REFERENCES imap_filing ON DELETE CASCADE,mid TEXT,state TEXT NOT NULL,due INTEGER NOT NULL,folder TEXT,epoch INTEGER,
 PRIMARY KEY(a,mid),FOREIGN KEY(a,mid) REFERENCES smtp_copies ON DELETE CASCADE);
 CREATE INDEX IF NOT EXISTS sent_jobs_due ON sent_jobs(a,due);
 CREATE TABLE IF NOT EXISTS draft_files(a TEXT,id TEXT,token TEXT,name TEXT NOT NULL,data BLOB NOT NULL,PRIMARY KEY(a,id,token),FOREIGN KEY(a,id) REFERENCES local_drafts ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED);
 CREATE TABLE IF NOT EXISTS edit_undo(a TEXT,id TEXT,generation TEXT NOT NULL,batch TEXT NOT NULL,
    inverse TEXT NOT NULL,expected TEXT NOT NULL,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE,
    FOREIGN KEY(a) REFERENCES edit_grants ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS sync_touched(a TEXT REFERENCES accounts ON DELETE CASCADE,id TEXT,PRIMARY KEY(a,id));
 CREATE TABLE IF NOT EXISTS sync_conflicts(a TEXT,id TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS imap_marks(a TEXT REFERENCES accounts ON DELETE CASCADE,archive INTEGER,prefix TEXT,seq TEXT,offset INTEGER,PRIMARY KEY(a,archive));
 CREATE TABLE IF NOT EXISTS imap_skipped(a TEXT REFERENCES accounts ON DELETE CASCADE,id TEXT,policy TEXT,PRIMARY KEY(a,id));
 CREATE TABLE IF NOT EXISTS role_cache(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,generation TEXT,epoch INTEGER,expires INTEGER);
 CREATE TABLE IF NOT EXISTS pending_edits(a TEXT,id TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS stars(a TEXT,id TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS reconcile(a TEXT,id TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS arrivals(a TEXT,id TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS reader_images(a TEXT,id TEXT,refs TEXT NOT NULL,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS sender_icons(domain TEXT PRIMARY KEY,a TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,expires INTEGER NOT NULL,png BLOB NOT NULL);
 CREATE TABLE IF NOT EXISTS reader_rasters(a TEXT,id TEXT,generation TEXT NOT NULL,protected INTEGER NOT NULL,data BLOB NOT NULL,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES reader_images ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS reader_html(a TEXT,id TEXT,document TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS reader_sheets(a TEXT,id TEXT,sheet TEXT NOT NULL,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS manifests(a TEXT,id TEXT,files TEXT NOT NULL,html INTEGER NOT NULL,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS part_refs(a TEXT,id TEXT,generation TEXT,refs TEXT NOT NULL,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES manifests ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS download_keys(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,salt BLOB DEFAULT(randomblob(32)));
 CREATE TABLE IF NOT EXISTS parts(a TEXT,id TEXT,part INTEGER,data BLOB NOT NULL,PRIMARY KEY(a,id,part),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);")?;
        if !cfg!(debug_assertions) {
            submission::migrate_release_outbox(&db)?;
        }
        Self::install_views(&db)?;
        Self::install_attachment_index(&db)?;
        Self::install_smart_alerts(&db)?;
        Self::install_macros(&db)?;
        Self::install_send_actions(&db)?;
        Self::install_body_cache(&db)?;
        Self::install_activity(&db)?;
        Ok(Self {
            pool: Default::default(),
            db,
            namespace,
            draft_worker: None,
            reminder: None,
            mail_alert: Default::default(),
            guards: Default::default(),
            #[cfg(test)]
            test_imap: None,
            #[cfg(test)]
            test_password: None,
            #[cfg(test)]
            test_web: None,
        })
    }
    fn account(&self, a: &str) -> Result<Option<(Config, String, String)>> {
        let row = self
            .db
            .query_row(
                "SELECT config,identity,status FROM accounts WHERE alias=?",
                [a],
                |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(c, i, s)| Ok((serde_json::from_str(&c).map_err(storage)?, i, s)))
            .transpose()
    }
    fn verify(&self, a: &str, c: &Config, id: &str, existing: bool) -> Result<()> {
        match self.account(a)? {
            None if !existing => Ok(()),
            Some((old, who, _)) if existing && old == *c && who == id => Ok(()),
            _ => Err(Error::Invalid),
        }
    }
    fn writable(&self, a: &str) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM edit_grants JOIN accounts ON alias=a WHERE a=? AND status NOT IN ('disconnected','revoked'))", [a], |r| r.get(0))?)
    }
    // Called inside the transaction changing the credential or local grant.
    // Rotate even on downgrade so other windows cannot replay stale actions.
    fn access(&self, a: &str, write: bool) -> Result<()> {
        if self.db.execute(
            "UPDATE connections SET generation=lower(hex(randomblob(16))) WHERE a=?",
            [a],
        )? != 1
        {
            return Err(Error::Missing);
        }
        self.clear_sender(a)?;
        self.db.execute("DELETE FROM edit_grants WHERE a=?", [a])?;
        if write {
            self.db.execute("INSERT INTO edit_grants VALUES(?)", [a])?;
        }
        Ok(())
    }
    fn forget(&self, a: &str, remove: bool) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        if remove && self.draft_count(a)? == 0 {
            self.clear_sender(a)?;
        }
        if tx.execute(
            if remove {
                "DELETE FROM accounts WHERE alias=?"
            } else {
                "UPDATE accounts SET status='disconnected' WHERE alias=?"
            },
            [a],
        )? != 1
        {
            return Err(Error::Missing);
        }
        if !remove {
            self.access(a, false)?;
        }
        tx.execute("DELETE FROM account_secrets WHERE a=?", [a])?;
        let mut forgotten = Vec::new();
        if remove {
            forgotten=tx.prepare("DELETE FROM gmail_budgets WHERE NOT EXISTS(
                SELECT 1 FROM accounts WHERE accounts.identity=gmail_budgets.identity COLLATE NOCASE) RETURNING token")?
                .query_map([],|row|row.get::<_,String>(0))?.collect::<rusqlite::Result<_>>()?;
        }
        tx.commit()?;
        for token in forgotten {
            if token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
                let _ =
                    std::fs::remove_file(Path::new(&self.namespace).join(format!("quota-{token}")));
            }
        }
        Ok(())
    }
    fn setup(&self, a: &str, existing: bool) -> Result<()> {
        let v = Self::input()?;
        let c = Config::parse(&v)?;
        let write = match v.get("access").map(Value::as_str) {
            None | Some(Some("read-only")) => false,
            Some(Some("edit")) if !existing => true,
            _ => return Err(Error::Invalid),
        };
        self.connect(a, existing, c, &v, write)
    }
    fn input() -> Result<Value> {
        Self::bounded_input(16384)
    }
    fn bounded_input(limit: usize) -> Result<Value> {
        if io::stdin().is_terminal() {
            return Err(Error::Invalid);
        }
        let mut input = Zeroizing::new(String::new());
        io::stdin()
            .take(limit as u64 + 1)
            .read_to_string(&mut input)
            .map_err(invalid)?;
        if input.len() > limit {
            return Err(Error::Invalid);
        }
        serde_json::from_str(&input).map_err(invalid)
    }
    fn notification_connections(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.db.prepare(
            "SELECT a,generation FROM connections JOIN accounts ON alias=a
             WHERE status NOT IN ('disconnected','revoked') ORDER BY a",
        )?;
        Ok(stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    fn generation(&self, a: &str) -> Result<String> {
        self.db
            .query_row("SELECT generation FROM connections WHERE a=?", [a], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or(Error::Missing)
    }
    fn check_generation(&self, a: &str, v: &Value) -> Result<()> {
        if self.generation(a)? != field(v, "generation")? {
            return Err(Error::Stale);
        }
        Ok(())
    }
    fn desktop_read(&self, a: &str, v: &Value) -> Result<Value> {
        self.check_generation(a, v)?;
        if v["refresh"] == true {
            self.refresh_body(a, field(v, "id")?)?;
        }
        let id = field(v, "id")?;
        let mut result = self.part_result(a, id, 0, true)?;
        if result["document"].is_string()
            && let Some(images) =
                self.saved_images(a, id, v["blockPixels"].as_bool().unwrap_or(true))?
        {
            result["images"] = images;
        }
        Ok(result)
    }
    fn manage(&self, a: &str, v: &Value) -> Result<()> {
        self.check_generation(a, v)?;
        let action = field(v, "action")?;
        let _change = if matches!(
            action,
            "configure"
                | "disconnect"
                | "remove"
                | "enable-edits"
                | "disable-edits"
                | "reauthorize"
                | "sender"
                | "imap-filing"
                | "send-guard"
                | "subject-check"
        ) {
            let guard = self.change_account(a)?;
            self.check_generation(a, v)?;
            guard
        } else {
            None
        };
        match action {
            "configure" => self.schedule(a, v),
            "snooze" => self.snooze(a, v),
            "privacy-report" => self.configure_privacy_report(a, v),
            "automatic-follow-ups" => self.configure_automation(a, v),
            "macro-list" | "macro-save" | "macro-remove" => {
                println!("{}", self.manage_macros(a, v)?);
                Ok(())
            }
            "follow-up-commands" => self.configure_commands(a, v),
            "follow-up" => self.follow_up(a, v),
            "attachment-index" => self.configure_index(a, v),
            "smart-folder" => self.smart_folder(a, v),
            "open-note" | "save-note" => {
                let note = self.private_note(a, v)?;
                println!("{note}");
                Ok(())
            }
            "pause-focus" => {
                let tx = self.db.unchecked_transaction()?;
                self.check_generation(a, v)?;
                let slot: i64 = tx
                    .query_row("SELECT slot FROM saved_focus WHERE a=?", [a], |r| r.get(0))
                    .optional()?
                    .ok_or(Error::Stale)?;
                if v["paused"].as_bool().ok_or(Error::Invalid)? {
                    tx.execute("INSERT OR IGNORE INTO focus_paused VALUES(?)", [slot])?;
                } else {
                    tx.execute("DELETE FROM focus_paused WHERE slot=?", [slot])?;
                }
                tx.commit()?;
                Ok(())
            }
            "focus" => {
                let tx = self.db.unchecked_transaction()?;
                self.check_generation(a, v)?;
                if v["enabled"].as_bool().ok_or(Error::Invalid)? {
                    let address = v["address"].as_str().unwrap_or_default().trim();
                    let label = v["label"].as_str().unwrap_or_default();
                    if (!address.is_empty()
                        && (address.len() > 320 || address.parse::<lettre::Address>().is_err()))
                        || !matches!(label, "" | "Studio" | "Travel" | "Receipts")
                    {
                        return Err(Error::Invalid);
                    }
                    tx.execute(
                        "INSERT OR REPLACE INTO focus_account VALUES(1,?,?)",
                        params![a, field(v, "generation")?],
                    )?;
                    tx.execute(
                        "INSERT INTO focus_filter VALUES(1,?,?)",
                        params![address, label],
                    )?;
                } else {
                    tx.execute(
                        "DELETE FROM focus_account WHERE a=? AND generation=?",
                        params![a, field(v, "generation")?],
                    )?;
                }
                tx.commit()?;
                Ok(())
            }
            "mute-sender" => {
                let address = v["address"].as_str().ok_or(Error::Invalid)?.trim();
                if address.is_empty() {
                    self.db.execute(
                        "DELETE FROM sender_mutes WHERE a=? AND generation=?",
                        params![a, field(v, "generation")?],
                    )?;
                } else {
                    if address.len() > 320 || address.parse::<lettre::Address>().is_err() {
                        return Err(Error::Invalid);
                    }
                    self.db.execute(
                        "INSERT OR REPLACE INTO sender_mutes VALUES(?,?,?)",
                        params![a, field(v, "generation")?, address.to_ascii_lowercase()],
                    )?;
                }
                Ok(())
            }
            "alerts" => {
                let mode = field(v, "mode")?;
                if !matches!(mode, "all" | "starred" | "smart" | "off") {
                    return Err(Error::Invalid);
                }
                self.db.execute(
                    "INSERT OR REPLACE INTO alert_rules VALUES(?,?)",
                    params![a, mode],
                )?;
                Ok(())
            }
            "snippet" => self.change_snippet(a, v),
            "writing" => self.set_writing(a, v),
            "imap-filing" => self.configure_filing(a, v),
            "subject-check" | "send-guard" => self.configure_send_guard(a, v),
            "sender" => self.configure_sender(a, v),
            "remove" => self.forget(a, true),
            "disconnect" => self.forget(a, false),
            "reauthorize" => {
                self.connect(a, true, self.account(a)?.ok_or(Error::Missing)?.0, v, false)
            }
            "enable-edits" => {
                self.connect(a, true, self.account(a)?.ok_or(Error::Missing)?.0, v, true)
            }
            "disable-edits" => {
                let tx = self.db.unchecked_transaction()?;
                self.access(a, false)?;
                tx.commit()?;
                Ok(())
            }
            _ => Err(Error::Invalid),
        }
    }
    fn connect(&self, a: &str, existing: bool, c: Config, v: &Value, write: bool) -> Result<()> {
        let old = self.account(a)?;
        if old.is_some() != existing || old.is_some_and(|(old, _, _)| old != c) {
            return Err(Error::Invalid);
        }
        let secret = c.credentials(v, write)?;
        let start = std::time::Instant::now();
        let login = Session::login(&c, &secret);
        connections::log(&self.namespace, &c, "connect", start, &login);
        let (mut session, id) = login?;
        if c == Config::Gmail
            && v["email"]
                .as_str()
                .is_some_and(|email| !email.eq_ignore_ascii_case(&id))
        {
            return Err(Error::Authorization);
        }

        self.verify(a, &c, &id, existing)?;
        let destinations = if write {
            session.check_access()?;
            Some(session.destinations()?)
        } else {
            None
        };
        let tx = self.db.unchecked_transaction()?;
        tx.execute("INSERT INTO accounts VALUES(?,?,?,'connected') ON CONFLICT(alias) DO UPDATE SET status='connected'",params![a,serde_json::to_string(&c).map_err(invalid)?,id])?;
        tx.execute("UPDATE progress SET retry=0 WHERE a=?", [a])?;
        tx.execute("UPDATE policies SET due=0 WHERE a=?", [a])?;
        self.access(a, write)?;
        if let Some(roles) = destinations {
            self.db.execute(
                "INSERT INTO destinations VALUES(?,?)",
                params![a, json!(roles).to_string()],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO account_secrets VALUES(?,?)",
            params![a, secret.as_str()],
        )?;
        tx.commit()?;
        Ok(())
    }
    fn command(&self, args: &[&str]) -> Result<()> {
        match args {
            ["manage", a] if valid(a) => self.manage(a, &Self::input()?),
            ["connect" | "reauthorize", a] if valid(a) => self.setup(a, args[0] == "reauthorize"),
            ["disconnect" | "remove", a] if valid(a) => self.forget(a, args[0] == "remove"),
            ["configure", a, rules] => self.configure(a, rules),
            ["poll"] => self.poll(None),
            ["poll", "--desktop"] => self.poll(Some(&sync::View::input()?)),
            ["tick"] => self.tick(None),
            ["tick", "--background"] => self.background_tick(),
            ["tick", "--desktop"] => self.tick(Some(&sync::View::input()?)),
            ["sync", a, "--desktop"] if valid(a) => {
                let view = sync::View::input()?;
                if view.account != *a {
                    return Err(Error::Invalid);
                }
                self.sync(a, Some(&view))
            }
            ["discover-archive", a, generation] if valid(a) => self.discover_archive(a, generation),
            ["sync", a] => self.sync(a, None),
            ["draft", a, "--local"] if valid(a) => {
                let input = Self::bounded_input(4 * 1024 * 1024)?;
                println!("{}", self.local_draft(a, &input)?);
                Ok(())
            }
            ["draft", a] if valid(a) || *a == "*" => {
                println!("{}", self.draft(a, &Self::bounded_input(4 * 1024 * 1024)?)?);
                Ok(())
            }
            ["activity", a] if valid(a) || *a == "*" => {
                println!("{}", self.activity(a, Self::input()?)?);
                Ok(())
            }
            ["edit", a] if valid(a) => {
                println!("{}", self.edit(a, &Self::input()?)?);
                Ok(())
            }
            ["viewed", a] if valid(a) => {
                let input = Self::input()?;
                let _writer =
                    lock_profile(Path::new(&self.namespace), &["edit", a]).map_err(offline)?;
                println!("{}", self.viewed(a, &input)?);
                Ok(())
            }
            ["local-label", a] if valid(a) => {
                let input = Self::input()?;
                println!("{}", self.local_label(a, &input)?);
                Ok(())
            }
            ["review-upload", a] if valid(a) => {
                let target = self.review_upload(a, &Self::input()?)?;
                println!("{}", json!({"target":target.as_str()}));
                Ok(())
            }
            ["upload-part", a] if valid(a) => {
                self.upload_part(a, &Self::input()?, webdav::put)?;
                println!("{{\"uploaded\":true}}");
                Ok(())
            }
            ["preview-part", a] if valid(a) => {
                println!("{}", self.preview_part(a, &Self::input()?)?);
                Ok(())
            }
            ["save-part", a] if valid(a) => {
                self.export_part(a, &Self::input()?)?;
                println!("{{\"saved\":true}}");
                Ok(())
            }
            ["desktop-images", a] if valid(a) => self.desktop_images(a, &Self::input()?),
            ["desktop-read", a] if valid(a) => {
                println!("{}", self.desktop_read(a, &Self::input()?)?);
                Ok(())
            }
            ["read", a, id] => self.read(a, id, 0),
            ["attachment", a, id, part] => self.read(a, id, part.parse().map_err(invalid)?),
            ["check-send-setup", a] if valid(a) => {
                println!("{}", self.send_setup_report(a)?);
                Ok(())
            }
            ["status"] => self.status(false),
            ["status", "--desktop"] => self.status(true),
            ["browse", a] if valid(a) || *a == "*" => {
                println!("{}", self.desktop_browse(a, &Self::input()?)?);
                Ok(())
            }
            ["headers", a, offset] => {
                println!("{}", self.headers(a, offset.parse().map_err(invalid)?)?);
                Ok(())
            }
            ["list"] => self.local(""),
            ["search", "--local", q] => self.search(q, true),
            ["search", q] if !q.starts_with("--") => self.search(q, false),
            ["notifications", a] => self.notifications(a),
            _ => Err(Error::Invalid),
        }
    }
}

// One reader, sync and interactive mailbox edit can share a profile.
// Desktop account commands exclude readers and writers. Sync yields per connection.
fn lock_profile(dir: &Path, args: &[&str]) -> io::Result<Vec<std::fs::File>> {
    let open = |name: &str| {
        std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(name))
    };
    let busy = |_| io::Error::other("Plunder service already running");
    let lock = open("readonly.lock")?;
    let worker = match args {
        ["manage" | "connect", _] => Some("readonly-account.lock"),
        ["edit" | "local-label", _] | ["draft", _, "--local"] => Some("readonly-writer.lock"),
        ["viewed", _]
        | ["discover-archive", _, _]
        | ["sync", _]
        | ["sync", _, "--desktop"]
        | ["tick" | "poll"]
        | ["tick", "--background"]
        | ["tick" | "poll", "--desktop"] => Some("readonly-sync-v2.lock"),
        ["desktop-favicons"] => Some("readonly-icons.lock"),
        ["desktop-reader"]
        | ["headers", _, _]
        | [
            "browse" | "desktop-read" | "desktop-images" | "save-part" | "review-upload"
            | "upload-part" | "preview-part" | "activity",
            _,
        ]
        | ["status", "--desktop"] => Some("readonly-reader.lock"),
        _ => None,
    };
    if let Some(name) = worker
        && dir.join("mail.sqlite").try_exists()?
        && !dir.join("readonly.sqlite").try_exists()?
    {
        lock.try_lock_shared().map_err(busy)?;
        let slot = open(name)?;
        slot.try_lock().map_err(busy)?;
        let mut locks = vec![lock, slot];
        // Older sync workers only take the original slot and cannot yield.
        if matches!(name, "readonly-account.lock" | "readonly-sync-v2.lock") {
            let legacy = open("readonly-sync.lock")?;
            legacy.try_lock_shared().map_err(busy)?;
            locks.push(legacy);
        }
        if name == "readonly-account.lock" {
            for other in ["readonly-reader.lock", "readonly-writer.lock"] {
                let file = open(other)?;
                file.try_lock().map_err(busy)?;
                locks.push(file);
            }
        }
        Ok(locks)
    } else {
        lock.try_lock().map_err(busy)?;
        Ok(vec![lock])
    }
}

pub fn has_connected_mail(dir: &Path) -> bool {
    dir.join("connected.profile").is_file() || dir.join("readonly.sqlite").is_file()
}

pub fn run(
    dir: &Path,
    args: &[std::path::PathBuf],
    draft_worker: Option<fn(&str) -> Option<String>>,
    reminder: Option<fn(&str) -> Option<String>>,
    guards: &[(plunder_plugin_host::Plugin, GuardCallback)],
    mail_alert: Option<fn(Notification)>,
) -> io::Result<()> {
    if std::env::var_os("PLUNDER_RUNTIME_DIR").is_none()
        || dir.join("password.salt").try_exists()?
    {
        return Err(io::Error::other(
            "use a dedicated PLUNDER_RUNTIME_DIR for the read-only alpha",
        ));
    }
    let args: Vec<_> = args
        .iter()
        .map(|v| v.to_str().unwrap_or_default())
        .collect();
    if args == ["desktop-favicons"] {
        return favicons::serve(dir);
    }
    if args == ["probe"] {
        return Profile::input()
            .and_then(|v| Config::parse(&v))
            .and_then(auth::probe)
            .map_err(|e| io::Error::other(format!("provider probe: {e:?}")));
    }
    if args == ["desktop-reader"] || args == ["desktop-writer"] {
        return reader::serve(dir, args[0] == "desktop-writer");
    }
    if args.first() == Some(&"check-send-setup") && !has_connected_mail(dir) {
        return Err(io::Error::other("No connected test profile here"));
    }
    let _locks = lock_profile(dir, &args)?;
    Profile::open(dir)
        .and_then(|mut p| {
            if args == ["tick", "--background"]
                && !matches!(dir.join("desktop.locked").symlink_metadata(), Err(e) if e.kind()==io::ErrorKind::NotFound)
            {
                return Ok(());
            }
            p.draft_worker=draft_worker; p.reminder=reminder; p.guards.extend(guards.iter().copied());
            if args != ["tick","--background"] && std::env::var_os("PLUNDER_DESKTOP_PROGRESS").is_some() {
                p.mail_alert.set(mail_alert);
            }
            // The registry lives in the service. Reconcile after account changes
            // and on background checks to catch changes made while it was down.
            let reconcile = || {
                if let Some(send) = mail_alert && let Ok(active) = p.notification_connections() {
                    send(Notification::Connections(active));
                }
            };
            if args == ["tick","--background"] {
                reconcile();
            }
            let result=p.command(&args);
            if result.is_ok() && matches!(args.as_slice(), ["manage"|"disconnect"|"remove"|"reauthorize",_]) {
                reconcile();
            }
            // Delivery is separate from the committed provider result. Never
            // turn a worker failure into a request to resend a message.
            if matches!(args.as_slice(),["tick"|"sync"|"poll",..]|["draft",_]) {
                let _=p.apply_sent_actions();
                let _=p.deliver_follow_ups();
            }
            if args==["tick","--background"]
                && std::env::var("PLUNDER_REMINDER_ALERTS").as_deref()==Ok("1")
                && std::env::var_os("PLUNDER_DESKTOP_PROGRESS").is_some()
                && matches!(dir.join("desktop.locked").symlink_metadata(), Err(e) if e.kind()==io::ErrorKind::NotFound)
                && p.claim_due_reminders(chrono::Utc::now().timestamp())? {
                sync::report(json!({"remindersDue":true}),None,Vec::new(),None);
            }
            if args==["tick","--background"] && !dir.join("desktop.locked").exists() {
                let _=p.index_one();
                if std::env::var_os("PLUNDER_DESKTOP_PROGRESS").is_some()
                    && let Ok(alerts)=p.claim_matches(chrono::Utc::now().timestamp())
                    && let Some((account,_,latest))=alerts.iter().max_by_key(|(_,_,h)|h.received) {
                    let targets=alerts.iter().map(|(a,g,h)|sync::target(a,g,&h.id)).collect();
                    sync::report(json!({"account":account,"headers":0,"arrivals":0,"alerts":alerts.len()}),Some(latest),targets,None);
                }
            }
            result
        })
        .map_err(|e| io::Error::other(format!("read-only provider: {e:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reauthorization_cannot_switch_accounts() {
        let p = Profile::init(Connection::open_in_memory().unwrap(), String::new()).unwrap();
        p.db.execute(
            "INSERT INTO accounts VALUES('a','\"Gmail\"','one','disconnected')",
            [],
        )
        .unwrap();
        assert!(p.verify("a", &Config::Gmail, "one", true).is_ok());
        assert!(p.verify("a", &Config::Gmail, "two", true).is_err());
        assert!(p.verify("a", &Config::Gmail, "one", false).is_err());
    }
}

#[test]
fn provider_commands_reject_mutations() {
    let p = sync::fixtures::profile();
    for command in [
        "send",
        "trash",
        "archive",
        "star",
        "mark-read",
        "label",
        "bulk",
        "unstar",
        "restore",
    ] {
        assert_eq!(p.command(&[command, "a", "same"]), Err(Error::Invalid));
    }
}

#[test]
fn sync_shares_profile_with_account_management_but_preserves_worker_slots() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let create = lock_profile(dir, &["sync", "a"]).unwrap();
    assert!(lock_profile(dir, &["headers", "a", "0"]).is_err());
    drop(create);
    let path = dir.join("mail.sqlite");
    let writer = Profile::open_keyed(&path, String::new(), &[5; 32]).unwrap();
    writer
        .db
        .execute(
            "INSERT INTO accounts VALUES('a','\"Gmail\"','a','connected')",
            [],
        )
        .unwrap();
    writer
        .db
        .execute(
            "INSERT INTO progress(a,state) VALUES('a','{\"since\":10}')",
            [],
        )
        .unwrap();
    let legacy = std::fs::File::create(dir.join("readonly-sync.lock")).unwrap();
    legacy.try_lock().unwrap();
    assert!(lock_profile(dir, &["manage", "a"]).is_err());
    drop(legacy);
    let sync = lock_profile(dir, &["sync", "a", "--desktop"]).unwrap();
    for command in ["manage", "connect"] {
        let _account = lock_profile(dir, &[command, "b"]).unwrap();
        assert!(lock_profile(dir, &["edit", "a"]).is_err());
        assert!(lock_profile(dir, &["manage", "a"]).is_err());
    }
    let read = lock_profile(dir, &["desktop-read", "a"]).unwrap();
    let edit = lock_profile(dir, &["edit", "a"]).unwrap();
    assert!(lock_profile(dir, &["local-label", "a"]).is_err());
    assert!(lock_profile(dir, &["remove", "a"]).is_err());
    assert!(lock_profile(dir, &["draft", "a", "--local"]).is_err());
    drop(edit);
    assert!(lock_profile(dir, &["draft", "a"]).is_err());
    {
        let _local = lock_profile(dir, &["draft", "a", "--local"]).unwrap();
        let drafts = Profile::open_keyed(&path, String::new(), &[5; 32]).unwrap();
        let mut input = json!({"action":"checkpoint","generation":writer.generation("a").unwrap(),
            "id":"reply","revision":0,"content":{"format":"plain","recipient":"to@example.invalid",
            "subject":"Re: First page","body":"In progress"}});
        let revision = drafts.local_draft("a", &input).unwrap()["revision"].clone();
        input["revision"] = revision;
        input["action"] = json!("queue");
        assert_eq!(drafts.local_draft("a", &input), Err(Error::Invalid));
        input["action"] = json!("save");
        drafts.local_draft("a", &input).unwrap();
        assert_eq!(writer.draft_count("a").unwrap(), 1);
        assert_eq!(drafts.local_draft("a", &input), Err(Error::Stale));
    }
    assert!(lock_profile(dir, &["poll", "--desktop"]).is_err());
    assert!(lock_profile(dir, &["tick", "--desktop"]).is_err());
    assert!(lock_profile(dir, &["browse", "*"]).is_err());
    let reader = Profile::open_keyed(&path, String::new(), &[5; 32]).unwrap();
    writer
        .pull("a", &mut sync::fixtures::complete("First page"))
        .unwrap();
    assert_eq!(
        reader.headers("a", 0).unwrap()["headers"][0]["subject"],
        "First page"
    );
    assert!(lock_profile(dir, &["activity", "a"]).is_err());
    drop(read);
    let history = lock_profile(dir, &["activity", "a"]).unwrap();
    assert_eq!(
        reader.activity("a", json!({})).unwrap()["entries"],
        json!([])
    );
    drop(sync);
    assert!(lock_profile(dir, &["remove", "a"]).is_err());
    drop(history);
    assert!(lock_profile(dir, &["remove", "a"]).is_ok());
}

#[test]
fn encrypted_search_and_partial_sync_survive_restart() {
    use sync::{Page, fixtures::*};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.sqlite");
    let open = |key| Profile::open_keyed(&path, dir.path().to_str().unwrap().into(), key);
    let key = [1; 32];
    {
        let p = open(&key).unwrap();
        p.db.execute(
            "INSERT INTO accounts VALUES('a','\"Gmail\"','fixture','disconnected')",
            [],
        )
        .unwrap();
        p.db.execute(
            "INSERT INTO progress(a,state) VALUES('a','{\"since\":10}')",
            [],
        )
        .unwrap();
        let mut interrupted = Fake(
            [
                Ok(Page {
                    rows: vec![row("synthetic subject")],
                    ..Page::default()
                }),
                Err(Error::Offline),
            ]
            .into(),
        );
        assert_eq!(p.pull("a", &mut interrupted), Err(Error::Offline));
        p.db.execute(
            "INSERT INTO parts VALUES('a','same',0,?)",
            [b"synthetic body".as_slice()],
        )
        .unwrap();
    }
    let file = std::fs::read(path.as_path()).unwrap();
    assert!(!file.windows(9).any(|bytes| bytes == b"synthetic"));
    assert!(open(&[2; 32]).is_err());
    let p = open(&key).unwrap();
    assert_eq!(p.hits("synthetic body").unwrap().len(), 1);
    assert_eq!(
        p.cached("a", "same", 0).unwrap().unwrap(),
        b"synthetic body"
    );
    assert_eq!(p.sync("a", None), Err(Error::Authorization));
}

#[test]
fn notification_connections_follow_current_access() {
    let p = sync::fixtures::profile();
    let old = p.generation("a").unwrap();
    assert_eq!(p.notification_connections().unwrap().len(), 2);
    p.access("a", true).unwrap();
    p.db.execute("UPDATE accounts SET status='revoked' WHERE alias='b'", [])
        .unwrap();
    let current = p.generation("a").unwrap();
    assert_ne!(old, current);
    assert_eq!(
        p.notification_connections().unwrap(),
        vec![("a".to_owned(), current)]
    );
    p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
        .unwrap();
    assert!(p.notification_connections().unwrap().is_empty());
}

#[test]
fn stale_confirmation_cannot_remove_reused_alias() {
    let p = sync::fixtures::profile();
    let old = p.generation("a").unwrap();
    p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
        .unwrap();
    p.db.execute(
        "INSERT INTO accounts VALUES('a','\"Gmail\"','replacement','connected')",
        [],
    )
    .unwrap();
    assert_eq!(
        p.desktop_read("a", &json!({"generation":old,"id":"reused"})),
        Err(Error::Stale)
    );
    assert_eq!(
        p.desktop_read("a", &json!({"id":"reused"})),
        Err(Error::Invalid)
    );
    for action in ["configure", "remove", "disconnect", "reauthorize"] {
        assert_eq!(
            p.manage("a", &json!({"generation":old,"action":action})),
            Err(Error::Stale)
        );
    }
    assert_eq!(p.account("a").unwrap().unwrap().1, "replacement");
}

#[test]
fn edit_access_is_explicit_scoped_and_invalidates_old_windows() {
    let p = sync::fixtures::profile();
    let old = json!({"generation":p.generation("a").unwrap()});
    assert!(!p.writable("a").unwrap());
    p.access("a", true).unwrap();
    assert!(p.writable("a").unwrap());
    assert!(!p.writable("b").unwrap());
    assert_eq!(p.check_generation("a", &old), Err(Error::Stale));
    let request = json!({"action":"disable-edits","generation":p.generation("a").unwrap()});
    p.manage("a", &request).unwrap();
    assert!(!p.writable("a").unwrap());
    assert_eq!(p.manage("a", &request), Err(Error::Stale));
    p.access("a", true).unwrap();
    p.db.execute("UPDATE accounts SET status='revoked'", [])
        .unwrap();
    assert!(!p.writable("a").unwrap());
}
