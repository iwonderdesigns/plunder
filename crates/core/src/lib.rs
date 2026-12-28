//! Mailbox state transitions, independent of the desktop and transport.
use plunder_domain::{Command, Folder};
use plunder_mail::Message;
use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct Mailbox {
    messages: Vec<Message>,
    undo: Option<(u32, Folder)>,
    // A toast may be clicked after another client moved a different message.
    #[serde(rename = "moveRevision")]
    move_revision: u32,
}

impl Mailbox {
    pub fn new(messages: Vec<Message>) -> Self {
        Self {
            messages,
            undo: None,
            move_revision: 0,
        }
    }

    pub fn apply(&mut self, id: u32, command: Command) -> Result<(), &'static str> {
        match command {
            Command::Undo { revision } => {
                if revision.is_some_and(|expected| expected != self.move_revision) {
                    return Err("the last move changed");
                }
                if let Some((target, previous)) = self.undo.take()
                    && let Some(row) = self.messages.iter_mut().find(|row| row.id == target)
                {
                    row.folder = previous;
                    self.move_revision += 1;
                } else {
                    return Err("nothing to undo");
                }
            }
            Command::Save {
                recipient,
                subject,
                account,
                body,
            } => {
                // Put the saved draft at the top, preserving its identity and flags.
                let mut draft = if id == 0 {
                    Message {
                        id: self.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1,
                        folder: Folder::Drafts,
                        ..Default::default()
                    }
                } else if let Some(index) = self
                    .messages
                    .iter()
                    .position(|m| m.id == id && m.folder == Folder::Drafts)
                {
                    self.messages.remove(index)
                } else {
                    return Err("unknown draft ID");
                };
                if draft.address != recipient {
                    draft.sender.clone_from(&recipient);
                    draft.address = recipient;
                }
                draft.account = account;
                draft.subject = subject;
                draft.body = body;
                draft.time = "10:45 AM".into();
                draft.date = "Mon, Dec 28, 2026".into();
                self.messages.insert(0, draft);
            }
            other => {
                let Some(row) = self.messages.iter_mut().find(|row| row.id == id) else {
                    return Err("unknown message ID");
                };
                match other {
                    Command::Star => row.starred = !row.starred,
                    Command::Read => row.unread = !row.unread,
                    Command::Label { label } => row.label = label,
                    Command::Archive | Command::Trash | Command::Restore => {
                        let stored = matches!(row.folder, Folder::Archive | Folder::Trash);
                        let destination = match other {
                            Command::Archive => Folder::Archive,
                            Command::Trash => Folder::Trash,
                            _ if stored => row.origin.unwrap_or_default(),
                            _ => row.folder,
                        };
                        // A repeated move must not replace the undo of the real one.
                        if destination == row.folder {
                            return Ok(());
                        }
                        if !stored {
                            row.origin = Some(row.folder);
                        }
                        self.move_revision += 1;
                        self.undo = Some((id, row.folder));
                        row.folder = destination;
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_targets_the_original_message_without_losing_flags() {
        let mut mailbox = Mailbox::new(plunder_fake::messages());
        assert_eq!(mailbox.messages.iter().filter(|m| m.unread).count(), 8);
        mailbox.apply(1, Command::Archive).unwrap();
        mailbox.apply(1, Command::Trash).unwrap();
        mailbox.apply(1, Command::Star).unwrap();
        mailbox.apply(2, Command::Undo { revision: None }).unwrap();
        assert_eq!(mailbox.messages[0].folder, Folder::Archive);
        assert!(mailbox.messages[0].starred);
    }

    #[test]
    fn stale_undo_does_not_reverse_another_clients_move() {
        let mut mailbox = Mailbox::new(plunder_fake::messages());
        mailbox.apply(1, Command::Archive).unwrap();
        let first = mailbox.move_revision;
        mailbox.apply(2, Command::Trash).unwrap();
        assert_eq!(
            mailbox.apply(
                0,
                Command::Undo {
                    revision: Some(first)
                }
            ),
            Err("the last move changed")
        );
        assert_eq!(mailbox.messages[1].folder, Folder::Trash);
        mailbox
            .apply(
                0,
                Command::Undo {
                    revision: Some(mailbox.move_revision),
                },
            )
            .unwrap();
        assert_eq!(mailbox.messages[1].folder, Folder::Inbox);
        assert_eq!(mailbox.messages[0].folder, Folder::Archive);
    }

    #[test]
    fn repeating_a_move_keeps_the_undo_of_the_real_one() {
        let mut mailbox = Mailbox::new(plunder_fake::messages());
        mailbox.apply(1, Command::Archive).unwrap();
        let revision = mailbox.move_revision;
        mailbox.apply(1, Command::Archive).unwrap();
        mailbox.apply(2, Command::Restore).unwrap();
        assert_eq!(mailbox.move_revision, revision);
        mailbox
            .apply(
                0,
                Command::Undo {
                    revision: Some(revision),
                },
            )
            .unwrap();
        assert_eq!(mailbox.messages[0].folder, Folder::Inbox);
    }

    #[test]
    fn restore_returns_a_message_to_its_original_folder() {
        let mut mailbox = Mailbox::new(plunder_fake::messages());
        for (id, home) in [(1, Folder::Inbox), (12, Folder::Drafts), (14, Folder::Sent)] {
            // Archive then Trash must still remember the first folder.
            mailbox.apply(id, Command::Archive).unwrap();
            mailbox.apply(id, Command::Trash).unwrap();
            mailbox.apply(id, Command::Restore).unwrap();
            let folder = |mailbox: &Mailbox| {
                let row = mailbox.messages.iter().find(|m| m.id == id);
                row.unwrap().folder
            };
            assert_eq!(folder(&mailbox), home);
            // Undoing the restore keeps the origin for the next one.
            mailbox.apply(0, Command::Undo { revision: None }).unwrap();
            assert_eq!(folder(&mailbox), Folder::Trash);
            mailbox.apply(id, Command::Restore).unwrap();
            assert_eq!(folder(&mailbox), home);
        }
        // Archived before this preview recorded origins.
        mailbox.apply(15, Command::Restore).unwrap();
        let row = mailbox.messages.iter().find(|m| m.id == 15).unwrap();
        assert_eq!(row.folder, Folder::Inbox);
    }

    #[test]
    fn updating_an_older_draft_preserves_flags_and_selects_it_first() {
        let mut mailbox = Mailbox::new(plunder_fake::messages());
        let count = mailbox.messages.len();
        mailbox.apply(13, Command::Star).unwrap();
        mailbox
            .apply(
                13,
                Command::Save {
                    recipient: "nora.ellis@example.com".into(),
                    subject: "Lunch".into(),
                    account: "Personal".into(),
                    body: "Noon".into(),
                },
            )
            .unwrap();
        assert_eq!(mailbox.messages.len(), count);
        assert_eq!(mailbox.messages[0].id, 13);
        assert_eq!(mailbox.messages[0].sender, "Nora Ellis");
        assert!(mailbox.messages[0].starred);
    }

    #[test]
    fn saving_a_draft_keeps_existing_message_ids() {
        let mut mailbox = Mailbox::new(plunder_fake::messages());
        let save = || Command::Save {
            recipient: "Maya".into(),
            subject: "Proof".into(),
            account: "Work".into(),
            body: "Ready".into(),
        };
        mailbox.apply(0, save()).unwrap();
        let id = mailbox.messages[0].id;
        mailbox.apply(id, save()).unwrap();
        assert_eq!(mailbox.apply(1, save()), Err("unknown draft ID"));
        assert_eq!(mailbox.messages[1].id, 1);
        assert_eq!(mailbox.messages[1].folder, Folder::Inbox);
        assert_eq!(mailbox.messages[0].folder, Folder::Drafts);
    }
}
