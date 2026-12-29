//! A translated folder name is never evidence of its purpose.
use super::*;
use imap_proto::NameAttribute;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Default, PartialEq)]
pub(super) struct Roles {
    pub inbox: Option<String>,
    pub archive: Option<String>,
    pub trash: Option<String>,
}

fn unique(mut names: impl Iterator<Item = String>) -> Option<String> {
    let name = names.next()?;
    (!name.is_empty() && !name.chars().any(char::is_control) && names.next().is_none())
        .then_some(name)
}
fn jmap_roles(v: &Value) -> Result<Roles> {
    let boxes = v["list"].as_array().ok_or(Error::Invalid)?;
    let find = |role: &str| {
        unique(
            boxes
                .iter()
                .filter(|b| {
                    b["role"] == role
                        && b["myRights"]["mayAddItems"] == true
                        && b["myRights"]["mayRemoveItems"] == true
                })
                .filter_map(|b| pages::safe_id(b["id"].as_str()?).ok().map(str::to_owned)),
        )
    };
    Ok(Roles {
        inbox: find("inbox"),
        archive: find("archive"),
        trash: find("trash"),
    })
}
impl Session {
    pub(super) fn destinations(&mut self) -> Result<Roles> {
        match self {
            Session::Gmail(_) => Ok(Roles::default()),
            Session::Jmap(w, url, account) => jmap_roles(&w.call(
                url,
                account,
                "Mailbox/get",
                json!({"properties":["id","role","myRights"]}),
            )?),
            Session::Imap(c, _) => {
                if !c.capabilities().map_err(offline)?.has_str("MOVE") {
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
                Ok(Roles {
                    inbox: Some("INBOX".into()),
                    archive: find(NameAttribute::Archive),
                    trash: find(NameAttribute::Trash),
                })
            }
        }
    }
}
impl Profile {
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
    let roles = jmap_roles(&v).unwrap();
    assert_eq!(roles.inbox.as_deref(), Some("i"));
    assert!(roles.archive.is_none() && roles.trash.is_none());
}
