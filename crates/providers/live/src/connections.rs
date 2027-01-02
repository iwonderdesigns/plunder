//! Desktop workers own their sessions. No process-wide lock spans a network
//! call, and an idle worker holds neither a transaction nor a profile lock.
use super::*;
use std::{
    cell::RefCell,
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    time::{Duration, Instant},
};

const LIMIT: u64 = 1024 * 1024;
const FILES: usize = 5;

fn append(dir: &Path, line: &[u8], limit: u64) -> io::Result<()> {
    let open = |path| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)
    };
    let lock = open(dir.join("connections.lock"))?;
    lock.lock()?;
    let path = dir.join("connections.log");
    let size = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => meta.len(),
        Ok(_) => return Err(io::Error::other("invalid log")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e),
    };
    if size + line.len() as u64 > limit {
        for n in (1..FILES).rev() {
            let src = if n == 1 {
                path.clone()
            } else {
                dir.join(format!("connections.log.{}", n - 1))
            };
            if let Err(e) = fs::rename(src, dir.join(format!("connections.log.{n}")))
                && e.kind() != io::ErrorKind::NotFound
            {
                return Err(e);
            }
        }
    }
    open(path)?.write_all(line)
}

// A worker executes one request at a time. Drain at each login, reuse
// and operation boundary. Keys are fixed at compile time, never provider data.
thread_local! {
    static COUNTS:RefCell<std::collections::BTreeMap<&'static str,u64>>=const {RefCell::new(std::collections::BTreeMap::new())};
}
pub(super) fn count(key: &'static str, n: u64) {
    COUNTS.with_borrow_mut(|counts| *counts.entry(key).or_default() += n);
}
pub(super) fn cache_hit(p: &Profile, a: &str) {
    // Avoid a log write on the hot local path unless explicitly requested.
    if std::env::var_os("PLUNDER_REQUEST_COUNTS").is_some()
        && let Ok(Some((config, ..))) = p.account(a)
    {
        log(&p.namespace, &config, "cache-hit", Instant::now(), &Ok(()));
    }
}

// Only fixed operation names and typed errors go to disk. Logging failures
// must never change a confirmed result or cause an edit to be replayed.
pub(super) fn log<T>(
    dir: &str,
    config: &Config,
    event: &'static str,
    start: Instant,
    result: &Result<T>,
) {
    let counts = COUNTS.take();
    if dir.is_empty() {
        return;
    }
    let protocol = match config {
        Config::Imap { .. } => "imap",
        Config::Gmail => "gmail",
        Config::Jmap { .. } => "jmap",
    };
    let outcome = match result {
        Ok(_) => "ok",
        Err(Error::Storage) => "storage",
        Err(Error::Invalid) => "invalid",
        Err(Error::Offline) => "offline",
        Err(Error::Authorization) => "authorization",
        Err(Error::SessionExpired) => "session-expired",
        Err(Error::Throttled(_)) => "throttled",
        Err(Error::Missing) => "missing",
        Err(Error::Stale) => "stale",
    };
    let row = json!({"counts":counts,"time":chrono::Utc::now().to_rfc3339(),"pid":std::process::id(),"protocol":protocol,"event":event,"elapsed_us":start.elapsed().as_micros() as u64,"result":outcome});
    let _ = append(Path::new(dir), format!("{row}\n").as_bytes(), LIMIT);
}

struct Idle {
    account: String,
    generation: String,
    opened: Instant,
    returned: Instant,
    session: Session,
}

#[derive(Default)]
pub(super) struct Pool {
    pub enabled: bool,
    idle: RefCell<Option<Idle>>,
    pub peer: RefCell<Option<Box<Profile>>>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Operation {
    Edit,
    EditWorker,
    Download,
    Sync,
    Folders,
}
impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::EditWorker => "edit-worker",
            Self::Download => "download",
            Self::Sync => "sync",
            Self::Folders => "folders",
        }
    }

    fn prepare(self, session: &mut Session, reused: bool) -> Result<()> {
        // IMAP SELECT already checks liveness and mailbox write access.
        // Avoid an additional NOOP round trip on every edit.
        if matches!(self, Self::Edit | Self::EditWorker) {
            return session.check_access();
        }
        if reused && let Session::Imap(client, ..) = session {
            client.noop().map_err(offline)?;
        }
        Ok(())
    }
}

impl Profile {
    pub(super) fn online<T>(
        &self,
        a: &str,
        operation: Operation,
        work: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<T> {
        let start = Instant::now();
        let generation = self.generation(a)?;
        // Recheck revocation and backoff even on a hit. Read secrets only
        // when opening a new authenticated session.
        let account = self.checked_account(a);
        if account.is_err() {
            self.pool.idle.take();
            if let Ok(Some((config, ..))) = self.account(a) {
                log(&self.namespace, &config, "access", start, &account);
            }
        }
        let (config, identity) = account?;
        let cached = self.pool.idle.take().filter(|c| {
            c.account == a
                && c.generation == generation
                && c.returned.elapsed() < Duration::from_secs(60)
                && c.opened.elapsed() < Duration::from_secs(300)
        });
        // Only reconnect on a dead connection before dispatch. A failure
        // returned by work may represent a committed edit. Never retry it.
        let prepared = cached.and_then(|mut entry| {
            let ready = operation.prepare(&mut entry.session, true);
            log(&self.namespace, &config, "reuse", start, &ready);
            if ready == Err(Error::Offline) {
                None
            } else {
                Some(ready.map(|_| entry))
            }
        });
        let session = match prepared {
            Some(result) => result,
            None => {
                let ticket = self.issue_ticket(a, config.clone(), identity);
                if ticket.is_err() {
                    log(&self.namespace, &config, "ticket", start, &ticket);
                }
                ticket?.login_for(Some(operation)).and_then(|mut session| {
                    if !matches!(session, Session::Imap(..)) {
                        operation.prepare(&mut session, false)?;
                    }
                    Ok(Idle {
                        account: a.into(),
                        generation,
                        opened: Instant::now(),
                        returned: Instant::now(),
                        session,
                    })
                })
            }
        };
        let result = session.and_then(|mut entry| {
            if let Session::Gmail(w) = &mut entry.session {
                w.budget.background = operation == Operation::Sync;
            }
            let value = work(&mut entry.session)?;
            if let Session::Gmail(w) = &mut entry.session {
                w.budget.background = false;
            }
            if self.pool.enabled {
                entry.returned = Instant::now();
                self.pool.idle.replace(Some(entry));
            }
            Ok(value)
        });
        log(&self.namespace, &config, operation.name(), start, &result);
        if operation != Operation::EditWorker {
            self.record(a, &result)?;
        }
        result
    }
}

#[test]
fn rotating_log_is_bounded_and_private() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    for n in 10..19 {
        append(tmp.path(), format!("{n}\n").as_bytes(), 3).unwrap();
    }
    for n in 0..FILES {
        let path = tmp.path().join(if n == 0 {
            "connections.log".into()
        } else {
            format!("connections.log.{n}")
        });
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("{}\n", 18 - n));
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    assert!(!tmp.path().join("connections.log.5").exists());
}

#[test]
fn generation_error_and_expiry_retire_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Profile::init(
        Connection::open_in_memory().unwrap(),
        dir.path().to_str().unwrap().into(),
    )
    .unwrap();
    p.db.execute_batch(
        r#"INSERT INTO accounts VALUES('private','"Gmail"','secret@example.invalid','connected')"#,
    )
    .unwrap();
    p.pool.enabled = true;
    p.test_web = Some("127.0.0.1:12345".parse().unwrap());
    let access = |result: Result<()>| p.online("private", Operation::Download, |_| result);
    access(Ok(())).unwrap();
    access(Ok(())).unwrap();
    p.access("private", true).unwrap();
    access(Ok(())).unwrap();
    p.pool.idle.borrow_mut().as_mut().unwrap().returned -= Duration::from_secs(61);
    assert_eq!(access(Err(Error::Stale)), Err(Error::Stale));
    access(Ok(())).unwrap();
    p.db.execute("UPDATE accounts SET status='revoked'", [])
        .unwrap();
    assert_eq!(access(Ok(())), Err(Error::Authorization));
    assert!(p.pool.idle.borrow().is_none());
    let lines = fs::read_to_string(dir.path().join("connections.log")).unwrap();
    assert_eq!(lines.matches(r#""event":"login""#).count(), 4);
    assert_eq!(lines.matches(r#""event":"reuse""#).count(), 1);
    assert!(lines.contains(r#""result":"stale""#) && lines.contains(r#""result":"authorization""#));
    assert!(
        !lines.contains("private") && !lines.contains("secret") && !lines.contains("synthetic")
    );
}
