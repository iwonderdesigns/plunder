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

/// Fixed account identifiers for the synthetic provider, independent of labels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountId {
    #[default]
    Work,
    Personal,
}

impl AccountId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Personal => "personal",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Work => "Work",
            Self::Personal => "Personal",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageKey {
    pub account_id: AccountId,
    pub id: u32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Hue {
    Blue,
    Purple,
    Teal,
    Orange,
    Pink,
    Gray,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub account_id: AccountId,
    pub name: String,
    pub hue: Hue,
    pub unified: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AccountChange {
    Name(String),
    Hue(Hue),
    Unified(bool),
    DefaultSender,
    Sending(Box<Sending>),
}

#[derive(Deserialize, Serialize)]
pub struct DraftOriginal {
    pub address: String,
    pub subject: String,
    pub body: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Command {
    Account {
        account: AccountId,
        change: AccountChange,
    },
    Star {
        target: MessageKey,
    },
    Read {
        target: MessageKey,
    },
    Archive {
        target: MessageKey,
    },
    Trash {
        target: MessageKey,
    },
    Restore {
        target: MessageKey,
    },
    Label {
        target: MessageKey,
        label: String,
    },
    Undo {
        revision: Option<u32>,
    },
    Save {
        #[serde(default)]
        format: Option<Format>,
        recipient: String,
        subject: String,
        target: Option<MessageKey>,
        original: Option<DraftOriginal>,
        account: AccountId,
        body: String,
    },
}

/// A desktop viewport in a filtered list. The selection can be offscreen.
#[derive(Clone, Serialize, Deserialize)]
pub struct HeaderWindow {
    #[serde(default)]
    pub reminders: Vec<MessageKey>,
    pub view: String,
    pub unread: bool,
    pub query: String,
    pub position: usize,
    pub selected: Option<MessageKey>,
    pub center: Option<usize>,
    pub preview: Option<String>,
}

/// Absolute edits for a selection in the sample mailbox.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkAction {
    Undo,
    Starred(bool),
    Unread(bool),
    Label(String),
    Archive,
    Trash,
}

/// Absolute desktop intent. A repeated flag request must never toggle the
/// flag back if another client already applied the requested state.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailEdit {
    pub token: u32,
    pub base: u32,
    pub target: MessageKey,
    pub content_revision: u32,
    pub change: EditChange,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditChange {
    Starred(bool),
    Unread(bool),
    Label { from: String, to: String },
    Move { from: Folder, to: Folder },
}

/// Outcomes of a local simulation. No transport here can contact a recipient.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Simulation {
    GuardHold,
    Accept,
    Reject,
    Offline,
    LostReply,
    Unknown,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outbox {
    List,
    Queue {
        #[serde(default)]
        scheduled: Option<i64>,
        #[serde(default)]
        allow_missing: bool,
        target: MessageKey,
        revision: u32,
        simulation: Simulation,
    },
    Cancel(String),
    Now(String),
    Check(String),
    RequeueWithDuplicateRisk(String),
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    #[default]
    Forever,
    Days(u32),
    Bytes(u64),
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pin {
    Account,
    Message(u32),
    Folder(Folder),
    Label(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Offline {
    Status,
    Retain(Retention),
    Pin(Pin, bool),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalSearch {
    Query {
        expression: String,
        private: bool,
    },
    History,
    Forget(i64),
    Limit(u32),
    Save {
        name: String,
        expression: String,
    },
    Folders,
    Remove(String),
    Run {
        name: String,
        params: std::collections::BTreeMap<String, String>,
    },
    Index,
    Pause(bool),
    Retry(MessageKey),
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Plain,
    Markdown,
    #[default]
    Rich,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Envelope {
    pub format: Format,
    pub cc: Vec<String>,
    pub files: Vec<DraftFile>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Composition {
    pub to: String,
    pub subject: String,
    pub body: String,
    pub signature: String,
    pub use_template: bool,
    pub use_defaults: bool,
    pub reply_all: Option<MessageKey>,
    pub forward: Option<MessageKey>,
    pub envelope: Envelope,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Organize {
    Snooze(Option<i64>),
    Thread(String),
    Category(String),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Sending {
    pub undo_seconds: u32,
    pub signature: String,
    pub signature_domain: String,
    pub template: String,
    pub format: Format,
}
impl Default for Sending {
    fn default() -> Self {
        Self {
            undo_seconds: 10,
            signature: String::new(),
            signature_domain: String::new(),
            template: String::new(),
            format: Format::Rich,
        }
    }
}
