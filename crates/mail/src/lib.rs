//! Mail display data for the offline preview.
pub mod reader;
pub mod sheet;
use plunder_domain::Folder;
pub use plunder_domain::MessageKey;
use serde::{Deserialize, Serialize};

/// Display timestamp supplied by the fixture provider.
#[derive(Clone, Copy, Default)]
pub struct SampleTime {
    pub date: &'static str,
    pub time: &'static str,
}

/// The previous message in a conversation, collapsed in the reader.
#[derive(Clone, Deserialize, Serialize)]
pub struct Earlier {
    pub sender: String,
    pub time: String,
    pub body: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Message {
    #[serde(flatten)]
    pub key: MessageKey,
    /// Stable provider identity, independent of local row IDs and folders.
    #[serde(
        default,
        rename = "providerId",
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_id: Option<String>,
    pub sender: String,
    pub address: String,
    pub subject: String,
    pub time: String,
    pub date: String,
    pub account: String,
    #[serde(default, rename = "contentRevision")]
    pub content_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<plunder_domain::Envelope>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub earlier: Option<Earlier>,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub attachment: String,
    #[serde(default)]
    pub folder: Folder,
    /// Where Archive or Trash took the message from, so Restore can return it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Folder>,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub starred: bool,
    #[serde(
        default,
        rename = "snoozeUntil",
        skip_serializing_if = "Option::is_none"
    )]
    pub snooze_until: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
}

/// Provider part numbers are scoped to a single message content revision.
/// The display filename is never a storage key.
#[derive(Clone, Copy)]
pub struct Attachment {
    pub message: MessageKey,
    pub revision: u32,
    pub part: u32,
    pub size: usize,
}

pub mod privacy;
