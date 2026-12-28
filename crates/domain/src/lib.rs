//! Qt-independent types shared by the service and its clients.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Folder {
    #[default]
    Inbox,
    Archive,
    Trash,
    Drafts,
    Sent,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Command {
    Star,
    Read,
    Archive,
    Trash,
    Restore,
    Label {
        label: String,
    },
    Undo {
        revision: Option<u32>,
    },
    Save {
        recipient: String,
        subject: String,
        account: String,
        body: String,
    },
}
