//! One rolling window per Google project and verified user in a profile.
//! The random file name is mapped only inside the encrypted database.
//! No lock is held while sleeping or talking to Google.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs::OpenOptions,
    io::{Seek, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    time::Duration,
};

const TOTAL: u32 = 5700;
const BACKGROUND: u32 = 4500;
const BURST: i64 = 900;
const PER_SECOND: i64 = 73;

#[derive(Clone, Default)]
pub(super) struct Budget {
    path: Option<PathBuf>,
    pub background: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Window {
    seconds: std::collections::VecDeque<(i64, u32)>,
    next_ms: i64,
    until: i64,
    strikes: u32,
}

impl Window {
    fn reserve(&mut self, now: i64, cost: u32, background: bool) -> Result<u64> {
        if self.until > now {
            return Err(Error::Throttled(((self.until - now) as u64).div_ceil(1000)));
        }
        while self
            .seconds
            .front()
            .is_some_and(|(start, _)| *start + 61000 <= now)
        {
            self.seconds.pop_front();
        }
        let used: u32 = self.seconds.iter().map(|s| s.1).sum();
        let limit = if background { BACKGROUND } else { TOTAL };
        if used + cost > limit {
            let delay = (self.seconds.front().ok_or(Error::Invalid)?.0 + 61000 - now)
                .clamp(1, 61000) as u64;
            return if background {
                Ok(delay)
            } else {
                Err(Error::Throttled(delay.div_ceil(1000)))
            };
        }
        if background {
            let next = self.next_ms.max(now) + (cost as i64 * 1000 + PER_SECOND - 1) / PER_SECOND;
            let delay = next - now - BURST * 1000 / PER_SECOND;
            if delay > 0 {
                return Ok(delay as u64);
            }
            self.next_ms = next;
        }
        let bucket = now / 1000 * 1000;
        match self.seconds.back_mut() {
            Some((time, n)) if *time == bucket => *n += cost,
            _ => self.seconds.push_back((bucket, cost)),
        }
        Ok(0)
    }

    fn pause(&mut self, now: i64, seconds: u64, jitter: u64) -> u64 {
        if self.until <= now {
            if now - self.until > 900_000 {
                self.strikes = 0;
            }
            let extra = if self.strikes == 0 {
                0
            } else {
                (1u64 << self.strikes.min(9)) + jitter
            };
            self.until = now + seconds.saturating_add(extra).min(86400) as i64 * 1000;
            self.strikes = self.strikes.saturating_add(1);
        }
        self.until = self.until.max(now + seconds.min(86400) as i64 * 1000);
        ((self.until - now) as u64).div_ceil(1000)
    }
}

impl Budget {
    pub fn for_account(p: &Profile, identity: &str, secret: &str) -> Result<Self> {
        if p.namespace.is_empty() {
            return Ok(Self::default());
        }
        let v: Value = serde_json::from_str(secret).map_err(storage)?;
        let client = field(&v, "id")?;
        let project = client.split_once('-').map_or(client, |pair| pair.0);
        let args = params![identity, project];
        p.db.execute(
            "INSERT OR IGNORE INTO gmail_budgets(identity,project) VALUES(?,?)",
            args,
        )?;
        let key: String = p.db.query_row(
            "SELECT token FROM gmail_budgets WHERE identity=? AND project=?",
            args,
            |r| r.get(0),
        )?;
        if key.len() != 32 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Storage);
        }
        Ok(Self {
            path: Some(Path::new(&p.namespace).join(format!("quota-{key}"))),
            background: false,
        })
    }

    fn update(&self, change: impl FnOnce(&mut Window, i64) -> Result<u64>) -> Result<u64> {
        let Some(path) = &self.path else { return Ok(0) };
        let mut f = OpenOptions::new()
            .mode(0o600)
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(storage)?;
        f.lock().map_err(storage)?;
        let mut bytes = Vec::new();
        (&f).take(8192).read_to_end(&mut bytes).map_err(storage)?;
        let now = chrono::Utc::now().timestamp_millis();
        let mut state: Window = serde_json::from_slice(&bytes).unwrap_or_default();
        if state.seconds.back().is_some_and(|(time, _)| *time > now) {
            state = Window::default();
        }
        let value = change(&mut state, now)?;
        let data = serde_json::to_vec(&state).map_err(storage)?;
        f.rewind().map_err(storage)?;
        f.write_all(&data).map_err(storage)?;
        f.set_len(data.len() as u64).map_err(storage)?;
        Ok(value)
    }
    pub fn charge(&self, cost: u32) -> Result<()> {
        loop {
            let delay = self.update(|w, now| w.reserve(now, cost, self.background))?;
            if delay == 0 {
                connections::count("gmail_units", u64::from(cost));
                return Ok(());
            }
            connections::count("pacing_ms", delay.min(1000));
            std::thread::sleep(Duration::from_millis(delay.min(1000)));
        }
    }
    pub fn observe<T>(&self, result: Result<T>) -> Result<T> {
        if let Err(Error::Throttled(seconds)) = result
            && self.path.is_some()
        {
            let jitter = getrandom::u32().unwrap_or_default() as u64 % 5;
            let wait = self
                .update(|w, now| Ok(w.pause(now, seconds, jitter)))
                .unwrap_or(seconds);
            connections::count("retry_seconds", wait);
            return Err(Error::Throttled(wait));
        }
        result
    }
}

#[test]
fn foreground_uses_reserved_capacity_while_backfill_waits() {
    let mut w = Window::default();
    let now = 1_000_000;
    assert_eq!(w.reserve(now, 800, true), Ok(0));
    assert!(w.reserve(now, 200, true).unwrap() > 0);
    assert_eq!(w.reserve(now, 60, false), Ok(0));
    assert_eq!(w.reserve(now + 2000, 200, true), Ok(0));
    assert_eq!(w.pause(now + 2000, 60, 2), 60);
    assert_eq!(w.reserve(now + 3000, 1, false), Err(Error::Throttled(59)));
    assert_eq!(w.pause(now + 62000, 60, 2), 64);
    assert_eq!(w.reserve(now + 126000, 20, false), Ok(0));
    assert_eq!(w.seconds.len(), 1);
}

#[test]
fn parallel_sessions_share_budget_and_cooldown_by_identity_and_project() {
    let dir = tempfile::tempdir().unwrap();
    let p = Profile::init(
        Connection::open_in_memory().unwrap(),
        dir.path().to_str().unwrap().into(),
    )
    .unwrap();
    let budget = |user: &str, project: &str| {
        Budget::for_account(&p, user, &json!({"id":project}).to_string()).unwrap()
    };
    let first = budget("lab", "123-client");
    let second = budget("LAB", "123-other");
    assert_eq!(first.path, second.path);
    first.charge(100).unwrap();
    second
        .update(|w, _| {
            assert_eq!(w.seconds.front().unwrap().1, 100);
            Ok(0)
        })
        .unwrap();
    assert_eq!(
        first.observe::<()>(Err(Error::Throttled(90))),
        Err(Error::Throttled(90))
    );
    assert!(matches!(second.charge(20), Err(Error::Throttled(_))));
    budget("lab", "234-client").charge(20).unwrap();
    budget("other", "123-client").charge(20).unwrap();
}

#[test]
fn sustained_metadata_batches_leave_foreground_capacity() {
    let mut window = Window::default();
    let mut now = 0;
    for _ in 0..52 {
        loop {
            let wait = window.reserve(now, 200, true).unwrap();
            if wait == 0 {
                break;
            }
            now += wait as i64;
        }
        assert!(window.seconds.iter().map(|s| s.1).sum::<u32>() <= BACKGROUND);
    }
    assert!((130_000..150_000).contains(&now), "{now}");
    assert_eq!(window.reserve(now, TOTAL - BACKGROUND, false), Ok(0));
}
