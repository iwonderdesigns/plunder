//! A translated folder name is never evidence of its purpose.
use super::*;
use imap_proto::NameAttribute;

// Cover two ordinary five-minute polls. Moves always resolve roles afresh.
const ROLE_TTL: i64 = 15 * 60;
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
pub(super) fn jmap_roles(v: &Value, writable: bool) -> Result<Roles> {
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
        let Self::Imap(_, _, current, ..) = self else {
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
            Session::Imap(c, _, _, features) => {
                let (gmail_labels, moves, create) = match features.roles {
                    Some(roles) => roles,
                    None => imap_delta::Features::roles(&c.capabilities().map_err(offline)?),
                };
                if !moves && !gmail_labels {
                    return Ok(Roles::default());
                }
                connections::count("list", 1);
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
                    && create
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
        let _work = self.account_work(a)?.ok_or(Error::Stale)?;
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

    pub(super) fn sync_roles(&self, a: &str, s: &mut Session) -> Result<Roles> {
        let epoch = match s {
            Session::Gmail(_) => return Ok(Roles::default()),
            Session::Imap(_, epoch, _, features) => {
                let (g, m, c) = features.roles.unwrap_or_default();
                i64::from(*epoch) * 8 + i64::from(g) * 4 + i64::from(m) * 2 + i64::from(c)
            }
            _ => 0,
        };
        let generation = self.generation(a)?;
        let now = chrono::Utc::now().timestamp();
        let cached:Option<String>=self.db.query_row(
            "SELECT roles FROM mailbox_roles JOIN role_cache USING(a) WHERE a=? AND generation=? AND epoch=? AND expires BETWEEN ? AND ?",
            params![a,generation,epoch,now,now+ROLE_TTL],|r|r.get(0)).optional()?;
        if let Some(roles) = cached {
            return serde_json::from_str(&roles).map_err(storage);
        }
        let roles = if let Session::Jmap(w, url, account) = s {
            let args = json!({"properties":["id","role"]});
            let raw: String =
                self.db
                    .query_row("SELECT state FROM progress WHERE a=?", [a], |r| r.get(0))?;
            let state: sync::State = serde_json::from_str(&raw).map_err(storage)?;
            let v = if state.cursor.is_empty() && w.limits.calls >= 2 {
                let (v, start) = w.pair(
                    url,
                    account,
                    "Mailbox/get",
                    args,
                    json!({"ids":[],"properties":["id"]}),
                )?;
                w.history = Some(field(&start, "state")?.to_string());
                v
            } else {
                w.call(url, account, "Mailbox/get", args)?
            };
            let roles = jmap_roles(&v, false)?;
            self.db.execute(
                "INSERT OR REPLACE INTO mailbox_roles VALUES(?,?)",
                params![a, json!(roles).to_string()],
            )?;
            roles
        } else {
            self.refresh_imap_roles(a, s)?
        };
        self.db.execute(
            "INSERT OR REPLACE INTO role_cache VALUES(?,?,?,?)",
            params![a, generation, epoch, now + ROLE_TTL],
        )?;
        Ok(roles)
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
