//! Versioned local preview protocol. A connection carries one request and a
//! reply, or a stream of snapshots for a subscription.
pub use plunder_domain::Command;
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

pub const VERSION: u32 = 1;
pub const DEADLINE: Duration = Duration::from_secs(5);
const MAX_FRAME: usize = 8 * 1024 * 1024;
/// Leave space for the serialized reply envelope.
pub const MAX_SNAPSHOT: usize = MAX_FRAME - 64;

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub version: u32,
    pub operation: Operation,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Status,
    Snapshot,
    Watch,
    Apply { id: u32, command: Command },
    Shutdown,
}

pub type Reply = Result<Value, String>;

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
    Ok(dir.join("mail.sock"))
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

pub async fn subscribe() -> io::Result<UnixStream> {
    timeout(DEADLINE, open(Operation::Watch)).await?
}

pub async fn call(operation: Operation) -> io::Result<Value> {
    request(operation).await?.map_err(io::Error::other)
}

/// Separate service rejections from a lost connection. A client can keep
/// receiving snapshots after a rejected command.
pub async fn request(operation: Operation) -> io::Result<Reply> {
    timeout(DEADLINE, async {
        let mut stream = open(operation).await?;
        read(&mut stream).await
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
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
