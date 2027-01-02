//! Versioned local preview protocol. A connection carries one request and a
//! reply, or a stream of revisioned updates for a subscription.
pub mod settings;
mod upgrade;
pub use plunder_domain::{AccountId, Command, MailEdit, MessageKey, Offline, Outbox, Simulation};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    env, fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};
pub use upgrade::{restart_blocker, retire_current, retire_older};

pub const VERSION: u32 = 5;
pub const DEADLINE: Duration = Duration::from_secs(5);
const MAX_FRAME: usize = 8 * 1024 * 1024;
/// Reserve space for page metadata and the serialized reply envelope.
pub const MAX_PAYLOAD: usize = MAX_FRAME - 2048;

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub version: u32,
    pub operation: Operation,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUps {
    AccountStatus(AccountId),
    Enable(AccountId),
    Disable(AccountId),
    Set {
        account: AccountId,
        key: String,
        value: Value,
    },
    Status,
    EnableWork,
    DisableWork,
    Remind(MessageKey),
    ConfigureAccount {
        account: AccountId,
        version: u64,
        key: String,
        value: Value,
    },
    EditAccount {
        account: AccountId,
        version: String,
        time: Option<i64>,
    },
    Configure {
        version: u64,
        key: String,
        value: Value,
    },
    Edit {
        version: String,
        time: Option<i64>,
    },
    Schedule {
        key: MessageKey,
        time: i64,
        cancel: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentAction {
    Status,
    Fetch,
    Evict,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftAction {
    Check,
    Queue(String),
    Preview,
    Apply(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    DraftReview {
        target: MessageKey,
        action: DraftAction,
        file: Option<String>,
    },
    Search(plunder_domain::LocalSearch),
    Offline(plunder_domain::AccountId, plunder_domain::Offline),
    Outbox(Outbox),
    Edit(MailEdit),
    ImportDraft {
        original: Value,
        body: String,
    },
    Organize(MessageKey, plunder_domain::Organize),
    Compose(Option<AccountId>, Box<plunder_domain::Composition>),
    PreviewBulk {
        targets: Vec<MessageKey>,
        action: plunder_domain::BulkAction,
    },
    Bulk {
        base: u32,
        targets: Vec<MessageKey>,
        action: plunder_domain::BulkAction,
    },
    Window(plunder_domain::HeaderWindow),
    Attachment {
        target: MessageKey,
        action: AttachmentAction,
    },
    FollowUps(FollowUps),
    Status,
    ReceiveSample,
    Page {
        offset: usize,
        query: Option<String>,
    },
    Detail {
        target: MessageKey,
    },
    NotifyMail(Value),
    NotificationConnections(Vec<(String, String)>),
    NotificationResponse {
        token: String,
        dismissed: bool,
    },
    Watch {
        session: i64,
        #[serde(default)]
        desktop: bool,
    },
    Checkpoint {
        session: i64,
        draft: Option<Command>,
    },
    SaveDraft {
        session: i64,
        command: Command,
    },
    Apply {
        command: Command,
    },
    // Only the service that answered the startup probe may retire.
    Retire {
        pid: u32,
    },
    CheckMail,
    StopMail {
        run: u32,
    },
    Shutdown,
}

pub type Reply = Result<Value, String>;

/// Stat the packaged executable once at startup. A rebuild can replace it
/// without changing the release number. No hashing or process scan is needed.
pub fn build_stamp(path: &std::path::Path) -> io::Result<u64> {
    Ok(path
        .metadata()?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos() as u64)
}

pub fn socket_path() -> io::Result<PathBuf> {
    let dir = env::var_os("PLUNDER_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".plunder/preview")))
        .ok_or_else(|| io::Error::other("set HOME or PLUNDER_RUNTIME_DIR"))?;
    if !dir.is_absolute() {
        return Err(io::Error::other(
            "Plunder requires an absolute runtime directory",
        ));
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err(io::Error::other(
            "Plunder runtime directory must be private and owned by this user",
        ));
    }
    // The preview service outlives its client. A new protocol must not
    // contact or replace a previous version's in-memory mailbox. The server
    // derives its lock from this same filename.
    Ok(dir.join(format!("mail-v{VERSION}.sock")))
}

pub fn check_peer(stream: &UnixStream) -> io::Result<()> {
    if stream.peer_cred()?.uid() != rustix::process::geteuid().as_raw() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

pub async fn read<T: DeserializeOwned>(stream: &mut UnixStream) -> io::Result<T> {
    let size = stream.read_u32().await? as usize;
    if size > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized IPC frame",
        ));
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub async fn write(stream: &mut UnixStream, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "oversized IPC frame",
        ));
    }
    stream.write_u32(bytes.len() as u32).await?;
    stream.write_all(&bytes).await
}

async fn open(operation: Operation) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(socket_path()?).await?;
    check_peer(&stream)?;
    write(
        &mut stream,
        &Request {
            version: VERSION,
            operation,
        },
    )
    .await?;
    Ok(stream)
}

pub async fn receive(stream: &mut UnixStream) -> io::Result<Value> {
    read::<Reply>(stream).await?.map_err(io::Error::other)
}

pub async fn subscribe(session: i64) -> io::Result<UnixStream> {
    timeout(
        DEADLINE,
        open(Operation::Watch {
            session,
            desktop: true,
        }),
    )
    .await?
}

pub async fn call(operation: Operation) -> io::Result<Value> {
    request(operation).await?.map_err(io::Error::other)
}

/// Separate service rejections from a lost connection. A client can keep
/// receiving updates after a rejected command.
pub async fn request(operation: Operation) -> io::Result<Reply> {
    timeout(DEADLINE, async {
        let mut stream = open(operation).await?;
        read(&mut stream).await
    })
    .await?
}

/// Read a coherent set of small fixture headers (or search hits). Never
/// combine offsets from different revisions when a draft moves to the top.
pub async fn headers(query: Option<String>) -> io::Result<Value> {
    timeout(
        DEADLINE,
        collect_pages(|offset| {
            call(Operation::Page {
                offset,
                query: query.clone(),
            })
        }),
    )
    .await?
}

async fn collect_pages(
    mut fetch: impl AsyncFnMut(usize) -> io::Result<Value>,
) -> io::Result<Value> {
    let invalid = || io::Error::other("invalid header page");
    'restart: loop {
        let mut first = fetch(0).await?;
        let revision = first["revision"].as_u64().ok_or_else(invalid)?;
        let mut cursor = first["next"].take();
        let rows = first["messages"].as_array_mut().ok_or_else(invalid)?;
        let mut offset = 0;
        while !cursor.is_null() {
            let next = cursor
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n > offset)
                .ok_or_else(invalid)?;
            let mut page = fetch(next).await?;
            if page["revision"].as_u64() != Some(revision) {
                continue 'restart;
            }
            offset = next;
            cursor = page["next"].take();
            rows.append(page["messages"].as_array_mut().ok_or_else(invalid)?);
        }
        return Ok(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test(flavor = "current_thread")]
    async fn restarts_after_a_draft_moves_between_pages() {
        let mut pages = [
            (0, json!({"revision": 4, "messages": ["mail"], "next": 1})),
            (
                1,
                json!({"revision": 5, "messages": ["mail"], "next": null}),
            ),
            (0, json!({"revision": 5, "messages": ["draft"], "next": 1})),
            (
                1,
                json!({"revision": 5, "messages": ["mail"], "next": null}),
            ),
        ]
        .into_iter();
        let result = collect_pages(async |offset| {
            let (expected, page) = pages.next().unwrap();
            assert_eq!(offset, expected);
            Ok(page)
        })
        .await
        .unwrap();
        assert_eq!(result["messages"], json!(["draft", "mail"]));
        assert_eq!(result["revision"], 5);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rejects_oversized_prefix_before_reading_body() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        a.write_u32(u32::MAX).await.unwrap();
        assert_eq!(
            read::<Value>(&mut b).await.unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
