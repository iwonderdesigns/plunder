//! Plunder's entries in the OS credential store.
//!
//! Entries once used `org.plunder` service names. An old key is moved to its
//! new name when it is first read. Mailbox keys have no other copy, so any
//! failure to read the old name is an error and never looks like a missing key.
use keyring::Entry;
pub use keyring::Error;
use zeroize::Zeroizing;

pub type Result<T> = keyring::Result<T>;

/// What an entry protects. Changing a name strands saved secrets.
#[derive(Clone, Copy, Debug)]
pub enum Service {
    /// The shared profile key for sample and connected databases.
    Mailbox,
    /// Legacy connected database key, for migration only.
    ConnectedMailbox,
    /// Legacy sign-in secrets, for migration only.
    Account,
}

impl Service {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Mailbox => ("com.iwonderdesigns.plunder.mailbox", "org.plunder.preview"),
            Self::ConnectedMailbox => (
                "com.iwonderdesigns.plunder.connected-mailbox",
                "org.plunder.readonly.key",
            ),
            Self::Account => ("com.iwonderdesigns.plunder.account", "org.plunder.readonly"),
        }
    }
}

pub struct Secret {
    entry: Entry,
    legacy: Entry,
}

impl Secret {
    pub fn new(service: Service, user: &str) -> Result<Self> {
        let (name, legacy) = service.names();
        Ok(Self {
            entry: Entry::new(name, user)?,
            legacy: Entry::new(legacy, user)?,
        })
    }

    /// `Error::NoEntry` means that neither name holds a secret.
    pub fn get(&self) -> Result<Zeroizing<Vec<u8>>> {
        self.get_key(false)
    }

    fn get_key(&self, check_duplicate: bool) -> Result<Zeroizing<Vec<u8>>> {
        match self.entry.get_secret() {
            Ok(bytes) if check_duplicate && bytes.len() == 32 => {
                let key = Zeroizing::new(bytes);
                self.remove_duplicate(&key);
                Ok(key)
            }
            Err(Error::NoEntry) => {
                let secret = Zeroizing::new(self.legacy.get_secret()?);
                // Leave the original intact if the new write fails.
                let _ = self.set(&secret);
                Ok(secret)
            }
            result => result.map(Zeroizing::new),
        }
    }

    // Older builds intentionally retained a second copy after renaming.
    // Only remove an identical key when the current entry was readable.
    fn remove_duplicate(&self, key: &[u8]) {
        if let Ok(old) = self.legacy.get_secret().map(Zeroizing::new)
            && old.as_slice() == key
        {
            let _ = self.legacy.delete_credential();
        }
    }

    /// Read without making another copy during migration.
    pub fn read_old(&self) -> Result<Zeroizing<Vec<u8>>> {
        match self.entry.get_secret() {
            Err(Error::NoEntry) => self.legacy.get_secret(),
            result => result,
        }
        .map(Zeroizing::new)
    }

    pub fn get_text(&self) -> Result<String> {
        String::from_utf8(std::mem::take(&mut *self.read_old()?))
            .map_err(|e| Error::BadEncoding(e.into_bytes()))
    }

    pub fn set(&self, secret: &[u8]) -> Result<()> {
        self.entry.set_secret(secret)?;
        // The old value is out of date now. The new name wins even if it stays.
        let _ = self.legacy.delete_credential();
        Ok(())
    }

    /// Removes both names, or a removed secret would come back from the old one.
    pub fn delete(&self) -> Result<()> {
        let legacy = self.legacy.delete_credential();
        if !matches!(legacy, Ok(()) | Err(Error::NoEntry)) {
            return legacy;
        }
        match self.entry.delete_credential() {
            Err(Error::NoEntry) => legacy,
            result => result,
        }
    }
}

/// Both programs can create the first database. Serialize key creation
/// across their independent mailbox locks, including connected-only upgrades.
pub fn profile_key(dir: &std::path::Path, create: bool) -> std::io::Result<Zeroizing<Vec<u8>>> {
    use std::{fs::File, io, os::unix::fs::OpenOptionsExt};
    let unavailable = || io::Error::other("mailbox key unavailable in OS credential store");
    let dir = dir.canonicalize()?;
    let name = dir.to_str().ok_or_else(unavailable)?;
    let entry = Secret::new(Service::Mailbox, name).map_err(|_| unavailable())?;
    let path = dir.join("profile-key.lock");
    let (lock, first) = match File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(file) => (file, true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            (File::options().write(true).open(path)?, false)
        }
        Err(e) => return Err(e),
    };
    lock.lock()?;
    match entry.get_key(first) {
        Ok(key) if key.len() == 32 => Ok(key),
        Err(Error::NoEntry) if create && !dir.join("mail.sqlite").try_exists()? => {
            let key = if dir.join("readonly.sqlite").try_exists()? {
                let old = Secret::new(Service::ConnectedMailbox, name)
                    .and_then(|e| e.read_old())
                    .map_err(|_| unavailable())?;
                if old.len() != 32 {
                    return Err(unavailable());
                }
                old
            } else {
                let mut key = Zeroizing::new(vec![0; 32]);
                getrandom::fill(&mut key).map_err(|_| unavailable())?;
                key
            };
            entry.set(&key).map_err(|_| unavailable())?;
            Ok(key)
        }
        _ => Err(unavailable()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyring::mock::MockCredential;

    fn secret() -> Secret {
        let entry = || Entry::new_with_credential(Box::new(MockCredential::default()));
        Secret {
            entry: entry(),
            legacy: entry(),
        }
    }
    fn fail(entry: &Entry) {
        let mock: &MockCredential = entry.get_credential().downcast_ref().unwrap();
        mock.set_error(Error::NoStorageAccess("denied".into()));
    }

    #[test]
    fn an_old_key_is_moved_to_one_entry() {
        let s = secret();
        s.legacy.set_secret(b"key").unwrap();
        assert_eq!(*s.get().unwrap(), b"key");
        assert_eq!(s.entry.get_secret().unwrap(), b"key");
        assert!(matches!(s.legacy.get_secret(), Err(Error::NoEntry)));
    }

    #[test]
    fn only_matching_legacy_copies_are_retired() {
        let s = secret();
        s.entry.set_secret(&[4; 32]).unwrap();
        s.legacy.set_secret(&[5; 32]).unwrap();
        s.get_key(true).unwrap();
        assert_eq!(s.legacy.get_secret().unwrap(), [5; 32]);
        s.legacy.set_secret(&[4; 32]).unwrap();
        s.get_key(true).unwrap();
        assert!(matches!(s.legacy.get_secret(), Err(Error::NoEntry)));
        assert_eq!(*s.get().unwrap(), [4; 32]);
    }

    #[test]
    fn a_refused_new_secret_does_not_fall_back_to_the_old_one() {
        let s = secret();
        s.legacy.set_secret(b"key").unwrap();
        fail(&s.entry);
        assert!(matches!(s.get(), Err(Error::NoStorageAccess(_))));
        assert_eq!(*s.get().unwrap(), b"key");
    }

    #[test]
    fn a_refused_old_secret_is_not_a_missing_one() {
        let s = secret();
        s.legacy.set_secret(b"key").unwrap();
        fail(&s.legacy);
        assert!(matches!(s.get(), Err(Error::NoStorageAccess(_))));
        assert!(matches!(s.entry.get_secret(), Err(Error::NoEntry)));
        assert!(matches!(secret().get(), Err(Error::NoEntry)));
    }

    #[test]
    fn the_new_secret_wins_and_replaces_the_old_one() {
        let s = secret();
        s.legacy.set_secret(b"old").unwrap();
        s.set(b"new").unwrap();
        assert_eq!(*s.get().unwrap(), b"new");
        assert!(matches!(s.legacy.get_secret(), Err(Error::NoEntry)));
    }

    #[test]
    fn a_deleted_secret_does_not_come_back() {
        let s = secret();
        s.legacy.set_secret(b"key").unwrap();
        s.get().unwrap();
        s.delete().unwrap();
        assert!(matches!(s.get(), Err(Error::NoEntry)));
        assert!(matches!(s.delete(), Err(Error::NoEntry)));
        s.legacy.set_secret(b"key").unwrap();
        s.delete().unwrap();
        assert!(matches!(s.get(), Err(Error::NoEntry)));
        // Report a refused removal instead of leaving a secret behind quietly.
        s.set(b"key").unwrap();
        fail(&s.legacy);
        assert!(s.delete().is_err());
        assert_eq!(*s.get().unwrap(), b"key");
    }

    #[test]
    fn names_are_distinct() {
        let names: std::collections::HashSet<_> = [
            Service::Mailbox,
            Service::ConnectedMailbox,
            Service::Account,
        ]
        .iter()
        .flat_map(|s| [s.names().0, s.names().1])
        .collect();
        assert_eq!(names.len(), 6);
    }
}
