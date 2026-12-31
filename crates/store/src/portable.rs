//! The interchange file deliberately contains only portable presentation
//! and timing preferences. Grant decisions stay in the encrypted profile.
use crate::{Store, follow_ups::valid_default_time};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Options {
    time: String,
    cancel: bool,
    automatic: bool,
    action: bool,
    sidebar: bool,
}

fn invalid() -> io::Error {
    io::Error::other("invalid portable Follow-ups settings")
}
fn bytes(options: &Options) -> io::Result<Vec<u8>> {
    if !valid_default_time(&options.time) {
        return Err(invalid());
    }
    Ok(toml::to_string(options)
        .map_err(|_| invalid())?
        .into_bytes())
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        Ok(meta) if meta.is_file() && meta.len() <= 16384 => Ok(Some(fs::read(path)?)),
        _ => Err(invalid()),
    }
}

fn replace(path: &Path, old: Option<&[u8]>, data: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(invalid)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    if read(path)?.as_deref() != old {
        return Err(io::Error::other("settings changed during export"));
    }
    if old.is_some() {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    fs::File::open(parent)?.sync_all()
}

impl Store {
    pub fn portable(&self, dir: &Path, action: &str, path: &Path) -> io::Result<&'static str> {
        let path = std::path::absolute(path)?;
        let path = path
            .parent()
            .ok_or_else(invalid)?
            .canonicalize()?
            .join(path.file_name().ok_or_else(invalid)?);
        if path.starts_with(dir.canonicalize()?) {
            return Err(io::Error::other(
                "choose a settings file outside the profile",
            ));
        }
        let marker = dir.join(format!(
            "sync-{:x}",
            Sha256::digest(path.as_os_str().as_encoded_bytes())
        ));
        let previous = read(&marker)?;
        let prefs = self.follow_up_preferences()?;
        let options: Options =
            serde_json::from_value(prefs["options"].clone()).map_err(|_| invalid())?;
        let local = bytes(&options)?;
        let remote = read(&path)?;
        let incoming = remote
            .as_deref()
            .map(|s| {
                toml::from_str::<Options>(std::str::from_utf8(s).map_err(|_| invalid())?)
                    .map_err(|_| invalid())
            })
            .transpose()?;
        let canonical = incoming.as_ref().map(bytes).transpose()?;
        let digest = |data: &[u8]| Sha256::digest(data).to_vec();
        let equal = canonical.as_ref() == Some(&local);
        let baseline = previous.as_deref();
        let mut outcome = "unchanged";
        let mut current = digest(&local);
        let decision = match action {
            "diff" => return Ok(if equal { "unchanged" } else { "different" }),
            "export" | "import" => action,
            "sync" if equal => "same",
            "sync" if canonical.is_none() && baseline.is_none() => "export",
            "sync" if canonical.is_some() && baseline == Some(&current) => "import",
            "sync" if baseline.is_some() && canonical.as_deref().map(digest) == previous => {
                "export"
            }
            "sync" => {
                return Err(io::Error::other(
                    "settings conflict. Choose explicit import or export",
                ));
            }
            _ => return Err(invalid()),
        };
        if !equal && decision == "export" {
            replace(&path, remote.as_deref(), &local)?;
            outcome = "exported";
        } else if !equal && decision == "import" {
            let values = incoming.ok_or_else(invalid)?;
            current = digest(&bytes(&values)?);
            let changed=self.database.connection.execute(
                "UPDATE follow_up_preferences SET options=?1,version=version+1 WHERE id=1 AND version=?2",
                (serde_json::to_vec(&values)?,prefs["version"].as_u64().ok_or_else(invalid)?)
            ).map_err(crate::database::unavailable)?;
            if changed != 1 {
                return Err(io::Error::other("settings changed during import"));
            }
            outcome = "imported";
        }
        if baseline != Some(&current) {
            replace(&marker, baseline, &current)?;
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plunder_mail::SampleTime;
    use serde_json::json;

    #[test]
    fn portable_settings_are_allowlisted_and_conflicts_stop_sync() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("shared.toml");
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let fresh = || Store::disposable(vec![], SampleTime::default(), 65536).unwrap();
        let mut a = fresh();
        let mut b = fresh();
        a.enable_follow_ups(true).unwrap();
        a.configure_follow_ups(1, "time", json!("10:30")).unwrap();
        a.portable(first.path(), "export", &file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(toml::from_str::<toml::Table>(&text).unwrap().len(), 5);
        for forbidden in [
            "enabled",
            "credential",
            "key",
            "address",
            "work",
            "profile",
            "password",
            "token",
            "mail.sqlite",
        ] {
            assert!(!text.contains(forbidden));
        }
        assert!(b.portable(second.path(), "sync", &file).is_err());
        b.portable(second.path(), "import", &file).unwrap();
        let prefs = b.follow_up_preferences().unwrap();
        assert_eq!(
            b.follow_up_preferences_for(plunder_domain::AccountId::Personal)
                .unwrap()["options"]["time"],
            "09:00"
        );
        assert_eq!(prefs["enabled"], false);
        assert_eq!(prefs["options"]["time"], "10:30");
        b.enable_follow_ups(true).unwrap();
        b.configure_follow_ups(2, "cancel", json!(false)).unwrap();
        assert_eq!(
            b.portable(second.path(), "sync", &file).unwrap(),
            "exported"
        );
        assert_eq!(a.portable(first.path(), "sync", &file).unwrap(), "imported");
        a.configure_follow_ups(3, "sidebar", json!(false)).unwrap();
        b.configure_follow_ups(3, "time", json!("15:00")).unwrap();
        b.portable(second.path(), "sync", &file).unwrap();
        assert!(a.portable(first.path(), "sync", &file).is_err());
        assert_eq!(
            a.follow_up_preferences().unwrap()["options"]["sidebar"],
            false
        );
        fs::write(&file, format!("{text}\ncredential = 'test'")).unwrap();
        assert!(a.portable(first.path(), "import", &file).is_err());
        assert!(a.portable(first.path(), "export", &file).is_err());
    }
}
