//! Read-only alpha. A separate profile namespace prevents sample commands,
//! extensions and exports from acquiring access to controlled mail.
mod auth;
mod content;
mod mailbox;
mod pages;
mod policy;
mod sync;
use auth::{Config, Session};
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
struct Profile {
    db: Connection,
    namespace: String,
}
impl Profile {
    fn entry(&self, id: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(
            "org.plunder.readonly",
            &format!("{}/{}", self.namespace, id),
        )
        .map_err(storage)
    }
    fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("readonly.sqlite");
        let namespace = dir
            .canonicalize()
            .map_err(storage)?
            .to_str()
            .ok_or(Error::Storage)?
            .to_owned();
        let entry = keyring::Entry::new("org.plunder.readonly.key", &namespace).map_err(storage)?;
        let key = match entry.get_secret() {
            Ok(k) if k.len() == 32 => Zeroizing::new(k),
            Err(keyring::Error::NoEntry) if !path.try_exists().map_err(storage)? => {
                let mut k = Zeroizing::new(vec![0; 32]);
                getrandom::fill(&mut k).map_err(storage)?;
                entry.set_secret(&k).map_err(storage)?;
                k
            }
            _ => return Err(Error::Storage),
        };
        if path.is_symlink() {
            return Err(Error::Storage);
        }
        let db = Connection::open(path)?;
        let pass = Zeroizing::new(auth::encode(&key));
        db.pragma_update(None, "key", pass.as_str())?;
        db.query_row("PRAGMA cipher_version", [], |r| r.get::<_, String>(0))?;
        Self::init(db, namespace)
    }
    fn init(db: Connection, namespace: String) -> Result<Self> {
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON; PRAGMA temp_store=MEMORY;
 CREATE TABLE IF NOT EXISTS accounts(alias TEXT PRIMARY KEY, config TEXT NOT NULL, identity TEXT NOT NULL, status TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS policies(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,rules TEXT,due INTEGER);
 CREATE TABLE IF NOT EXISTS progress(a TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE, state TEXT NOT NULL DEFAULT '{}', retry INTEGER DEFAULT 0);
 CREATE TABLE IF NOT EXISTS headers(a TEXT REFERENCES accounts ON DELETE CASCADE,id TEXT,received INTEGER,sender TEXT,subject TEXT,unread INTEGER,labels TEXT,PRIMARY KEY(a,id));
 CREATE INDEX IF NOT EXISTS newest ON headers(a,received DESC);
 CREATE TABLE IF NOT EXISTS arrivals(a TEXT,id TEXT,PRIMARY KEY(a,id),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);
 CREATE TABLE IF NOT EXISTS parts(a TEXT,id TEXT,part INTEGER,data BLOB NOT NULL,PRIMARY KEY(a,id,part),FOREIGN KEY(a,id) REFERENCES headers ON DELETE CASCADE);")?;
        Ok(Self { db, namespace })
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
    fn forget(&self, a: &str, remove: bool) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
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
        match self.entry(a)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => (),
            _ => return Err(Error::Storage),
        }
        tx.commit()?;
        Ok(())
    }
    fn setup(&self, a: &str, existing: bool) -> Result<()> {
        if self.account(a)?.is_some() != existing || io::stdin().is_terminal() {
            return Err(Error::Invalid);
        }
        let mut input = Zeroizing::new(String::new());
        io::stdin()
            .take(16385)
            .read_to_string(&mut input)
            .map_err(invalid)?;
        if input.len() > 16384 {
            return Err(Error::Invalid);
        }
        let v: Value = serde_json::from_str(&input).map_err(invalid)?;
        let c = Config::parse(&v)?;
        if self.account(a)?.is_some_and(|(old, _, _)| old != c) {
            return Err(Error::Invalid);
        }
        let secret = c.credentials(&v)?;
        drop(v);
        let (_, id) = Session::login(&c, &secret)?;
        self.verify(a, &c, &id, existing)?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute("INSERT INTO accounts VALUES(?,?,?,'connected') ON CONFLICT(alias) DO UPDATE SET status='connected'",params![a,serde_json::to_string(&c).map_err(invalid)?,id])?;
        self.entry(a)?.set_password(&secret).map_err(storage)?;
        tx.commit()?;
        Ok(())
    }
    fn command(&self, args: &[&str]) -> Result<()> {
        match args {
            ["connect" | "reauthorize", a] if valid(a) => self.setup(a, args[0] == "reauthorize"),
            ["disconnect" | "remove", a] if valid(a) => self.forget(a, args[0] == "remove"),
            ["configure", a, rules] => self.configure(a, rules),
            ["tick"] => self.tick(),
            ["sync", a] => self.sync(a),
            ["read", a, id] => self.read(a, id, 0),
            ["attachment", a, id, part] => self.read(a, id, part.parse().map_err(invalid)?),
            ["status"] => self.status(),
            ["list"] => self.local(""),
            ["search", "--local", q] => self.local(q),
            ["notifications", a] => self.notifications(a),
            _ => Err(Error::Invalid),
        }
    }
}

pub fn run(dir: &Path, args: &[std::path::PathBuf]) -> io::Result<()> {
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
    Profile::open(dir)
        .and_then(|p| p.command(&args))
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
    for command in ["send", "trash", "archive", "star", "mark-read", "label"] {
        assert_eq!(p.command(&[command, "a", "same"]), Err(Error::Invalid));
    }
}
