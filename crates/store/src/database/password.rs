//! A password profile has its own public salt and no keyring fallback.
//! Derivation and SQLCipher open precede the service socket and all workers.
use super::{Database, unavailable};
use crate::Store;
use plunder_mail::{Message, SampleTime};
use ring::pbkdf2;
use std::{
    fs,
    io::{self, Write},
    num::NonZeroU32,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use zeroize::Zeroizing;

pub(super) fn key(dir: &Path, password: &[u8], fresh: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    if password.is_empty() {
        return Err(io::Error::other("empty profile password"));
    }
    let path = dir.join("password.salt");
    if fresh && !path.try_exists()? {
        let mut salt = [0; 32];
        getrandom::fill(&mut salt).map_err(unavailable)?;
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(&salt)?;
        file.sync_all()?;
        fs::File::open(dir)?.sync_all()?;
    }
    if !path.symlink_metadata()?.is_file() || path.metadata()?.len() != 32 {
        return Err(io::Error::other("invalid password salt"));
    }
    let salt = fs::read(path)?;
    let mut key = Zeroizing::new(vec![0; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        &salt,
        password,
        &mut key,
    );
    Ok(key)
}

impl Store {
    pub fn unlock(
        dir: &Path,
        password: &[u8],
        messages: Vec<Message>,
        now: SampleTime,
        limit: usize,
    ) -> io::Result<Self> {
        Self::load(
            Database::with_key(dir, |fresh| key(dir, password, fresh))?,
            messages,
            now,
            limit,
        )
    }
}
