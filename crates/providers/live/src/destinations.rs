//! A translated folder name is never evidence of its purpose.
use super::*;
use imap_proto::NameAttribute;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Default, PartialEq)]
pub(super) struct Roles {
    pub inbox: Option<String>,
    #[serde(default)]
    pub sent: Option<String>,
    #[serde(default)]
    pub create_archive: bool,
    #[serde(default)]
    pub gmail_labels: bool,
    pub archive: Option<String>,
    pub trash: Option<String>,
}

pub(super) fn unique(mut names: impl Iterator<Item = String>) -> Option<String> {
    let name = names.next()?;
    (!name.is_empty() && !name.chars().any(char::is_control) && names.next().is_none())
        .then_some(name)
}
fn jmap_roles(v: &Value, writable: bool) -> Result<Roles> {
    let boxes = v["list"].as_array().ok_or(Error::Invalid)?;
    let find = |role: &str| {
        unique(
            boxes
                .iter()
                .filter(|b| {
                    b["role"] == role
                        && (!writable
                            || (b["myRights"]["mayAddItems"] == true
                                && b["myRights"]["mayRemoveItems"] == true))
                })
                .filter_map(|b| pages::safe_id(b["id"].as_str()?).ok().map(str::to_owned)),
        )
    };
    Ok(Roles {
        inbox: find("inbox"),
        sent: find("sent"),
        create_archive: false,
        gmail_labels: false,
        archive: find("archive"),
        trash: find("trash"),
    })
}
impl<T: Read + io::Write> Session<T> {
    pub(super) fn select_message(&mut self, id: &str, write: bool) -> Result<()> {
        let Self::Imap(_, _, current) = self else {
            return Ok(());
        };
        let archived = id.starts_with("arc");
        if archived == (current != "INBOX") {
            return Ok(());
        }
        if archived {
            let roles = self.destinations()?;
            if roles.create_archive {
                return Err(Error::Stale);
            }
            self.select_folder(&roles.archive.ok_or(Error::Stale)?, write)
        } else {
            self.select_folder("INBOX", write)
        }
    }

    pub(super) fn read_roles(&self) -> Result<Option<Roles>> {
        if let Session::Jmap(w, url, account) = self {
            let v = w.call(
                url,
                account,
                "Mailbox/get",
                json!({"properties":["id","role"]}),
            )?;
            return Ok(Some(jmap_roles(&v, false)?));
        }
        Ok(None)
    }
    pub(super) fn destinations(&mut self) -> Result<Roles> {
        match self {
            Session::Gmail(_) => Ok(Roles::default()),
            Session::Jmap(w, url, account) => jmap_roles(
                &w.call(
                    url,
                    account,
                    "Mailbox/get",
                    json!({"properties":["id","role","myRights"]}),
                )?,
                true,
            ),
            Session::Imap(c, ..) => {
                let caps = c.capabilities().map_err(offline)?;
                let gmail_labels = caps.has_str("X-GM-EXT-1");
                let moves = caps.has_str("MOVE");
                if !moves && !gmail_labels {
                    return Ok(Roles::default());
                }
                let names = c.list(None, Some("*")).map_err(offline)?;
                let find = |role| {
                    unique(
                        names
                            .iter()
                            .filter(|n| {
                                n.attributes().contains(&role)
                                    && !n.attributes().contains(&NameAttribute::NoSelect)
                                    && !n.name().eq_ignore_ascii_case("INBOX")
                            })
                            .map(|n| n.name().to_owned()),
                    )
                };
                // Never commandeer an ordinary folder or resolve an ambiguous role by name.
                let create_archive = !gmail_labels
                    && caps.has_str("CREATE-SPECIAL-USE")
                    && !names.iter().any(|n| {
                        n.attributes().contains(&NameAttribute::Archive)
                            || n.name().eq_ignore_ascii_case("Archive")
                    });
                Ok(Roles {
                    create_archive,
                    gmail_labels,
                    inbox: Some("INBOX".into()),
                    sent: None,
                    archive: if gmail_labels {
                        find(NameAttribute::All)
                    } else if create_archive {
                        Some("Archive".into())
                    } else {
                        find(NameAttribute::Archive)
                    },
                    trash: if moves {
                        find(NameAttribute::Trash)
                    } else {
                        None
                    },
                })
            }
        }
    }
}
impl Profile {
    // Upgrade a cached profile without waiting for a complete mailbox sync.
    // Recheck the grant and account under the same worker lock as normal sync.
    pub(super) fn discover_archive(&self, a: &str, generation: &str) -> Result<()> {
        if self.generation(a)? != generation || !self.writable(a)? {
            return Err(Error::Stale);
        }
        if !matches!(self.account(a)?, Some((Config::Imap { .. }, _, _))) {
            return Err(Error::Invalid);
        }
        if self.destinations(a)?.archive.is_some() {
            return Ok(());
        }
        self.online(a, connections::Operation::Folders, |session| {
            self.refresh_imap_roles(a, session).map(|_| ())
        })
    }

    pub(super) fn refresh_imap_roles<T: io::Read + io::Write>(
        &self,
        a: &str,
        s: &mut Session<T>,
    ) -> Result<Roles> {
        let roles = s.destinations()?;
        if self.writable(a)? {
            self.db.execute(
                "INSERT OR REPLACE INTO destinations VALUES(?,?)",
                params![a, json!(roles).to_string()],
            )?;
        }
        self.db.execute(
            "INSERT OR REPLACE INTO mailbox_roles VALUES(?,?)",
            params![a, json!(roles).to_string()],
        )?;
        Ok(roles)
    }

    pub(super) fn destinations(&self, a: &str) -> Result<Roles> {
        let data: Option<String> = self
            .db
            .query_row("SELECT roles FROM destinations WHERE a=?", [a], |r| {
                r.get(0)
            })
            .optional()?;
        data.map(|s| serde_json::from_str(&s).map_err(storage))
            .unwrap_or(Ok(Roles::default()))
    }
}

#[test]
fn require_unique_writable_provider_roles() {
    let mailbox = |id: &str, role: &str, write: bool| json!({"id":id,"role":role,"myRights":{"mayAddItems":write,"mayRemoveItems":true}});
    let v = json!({"list":[mailbox("i","inbox",true),mailbox("a","archive",true),mailbox("b","archive",true),mailbox("t","trash",false)]});
    assert_eq!(jmap_roles(&v, false).unwrap().trash.as_deref(), Some("t"));
    let roles = jmap_roles(&v, true).unwrap();
    assert_eq!(roles.inbox.as_deref(), Some("i"));
    assert!(roles.archive.is_none() && roles.trash.is_none());
}
