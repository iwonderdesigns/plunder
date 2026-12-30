//! Plunder's entries in the OS credential store.
//!
//! Entries once used `org.plunder` service names. An old entry is copied to its
//! new name when it is first read. Mailbox keys have no other copy, so any
//! failure to read the old name is an error and never looks like a missing key.
use keyring::Entry;
pub use keyring::Error;
use zeroize::Zeroizing;

pub type Result<T> = keyring::Result<T>;

/// What an entry protects. Changing a name strands saved secrets.
#[derive(Clone, Copy, Debug)]
pub enum Service {
    /// The key of the sample mailbox and its drafts.
    Mailbox,
    /// The key of the connected mail cache.
    ConnectedMailbox,
    /// Sign-in secrets of connected accounts.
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
        match self.entry.get_secret() {
            Err(Error::NoEntry) => {
                let secret = Zeroizing::new(self.legacy.get_secret()?);
                // Keep the old entry so an earlier version still opens the
                // profile. If the copy fails, the next read tries again.
                let _ = self.entry.set_secret(&secret);
                Ok(secret)
            }
            result => result.map(Zeroizing::new),
        }
    }

    /// The same for a secret that a person typed or a provider issued.
    pub fn get_text(&self) -> Result<String> {
        String::from_utf8(std::mem::take(&mut *self.get()?))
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
    fn an_old_secret_is_copied_and_kept() {
        let s = secret();
        s.legacy.set_secret(b"key").unwrap();
        assert_eq!(*s.get().unwrap(), b"key");
        assert_eq!(s.entry.get_secret().unwrap(), b"key");
        assert_eq!(s.legacy.get_secret().unwrap(), b"key");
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
