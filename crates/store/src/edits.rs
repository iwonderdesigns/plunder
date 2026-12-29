//! Resolve desktop intent under the same service lock as the encrypted write.
//! Unrelated mailbox updates must not cause a lost edit or a stale toggle.
use crate::Store;
use plunder_domain::{Command, EditChange, Folder, MailEdit};

impl Store {
    pub fn edit(&mut self, edit: MailEdit) -> Result<bool, &'static str> {
        let target = edit.target;
        let row = self
            .mailbox
            .messages()
            .iter()
            .find(|m| m.key == target)
            .ok_or("unknown message ID")?;
        if edit.base > self.revision || edit.content_revision != row.content_revision {
            return Err("message changed");
        }
        let command = match edit.change {
            EditChange::Starred(value) if value != row.starred => Command::Star { target },
            EditChange::Unread(value) if value != row.unread => Command::Read { target },
            EditChange::Starred(_) | EditChange::Unread(_) => return Ok(false),
            EditChange::Label { from, to } => {
                if to == row.label {
                    return Ok(false);
                }
                if from != row.label {
                    return Err("label changed");
                }
                Command::Label { target, label: to }
            }
            EditChange::Move { from, to } => {
                // A stale or repeated move may never acquire another edit's Undo.
                if row.folder != from || from == to {
                    return Err("message moved");
                }
                match to {
                    Folder::Archive => Command::Archive { target },
                    Folder::Trash => Command::Trash { target },
                    _ if matches!(from, Folder::Archive | Folder::Trash)
                        && row.origin.unwrap_or_default() == to =>
                    {
                        Command::Restore { target }
                    }
                    _ => return Err("invalid move"),
                }
            }
        };
        self.apply(command)?;
        Ok(true)
    }
}
