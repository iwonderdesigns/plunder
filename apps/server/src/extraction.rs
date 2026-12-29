//! Parse one bounded local document at a time, outside the mailbox lock.
use super::Service;
use plunder_store::Document;
use std::{
    io::{self, Read, Write},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    process::Command,
    time::{sleep, timeout},
};

pub fn pdf_child() -> io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    setrlimit(
        Resource::Cpu,
        Rlimit {
            current: Some(2),
            maximum: Some(2),
        },
    )?;
    #[cfg(target_os = "linux")]
    setrlimit(
        Resource::As,
        Rlimit {
            current: Some(512 * 1024 * 1024),
            maximum: Some(512 * 1024 * 1024),
        },
    )?;
    let mut input = Vec::new();
    io::stdin().take(1048577).read_to_end(&mut input)?;
    if input.len() > 1048576 {
        return Err(io::Error::other("document too large"));
    }
    let text = pdf_extract::extract_text_from_mem(&input)
        .map_err(|_| io::Error::other("unreadable document"))?;
    if text.len() > 262144 {
        return Err(io::Error::other("extracted text too long"));
    }
    io::stdout().write_all(text.as_bytes())
}

async fn extract(job: &Document) -> Option<String> {
    if !job.pdf {
        return std::str::from_utf8(&job.data).ok().map(str::to_owned);
    }
    let mut child = Command::new(std::env::current_exe().ok()?)
        .arg("--extract-pdf")
        .env_clear()
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(&job.data).await.ok()?;
    let result = child.wait_with_output().await.ok()?;
    if !result.status.success() {
        return None;
    }
    String::from_utf8(result.stdout).ok()
}

pub async fn run(service: Arc<Service>) {
    loop {
        sleep(Duration::from_millis(500)).await;
        let job = service
            .mailbox()
            .ok()
            .and_then(|s| s.next_document().ok().flatten());
        if let Some(job) = job {
            let text = timeout(Duration::from_secs(3), extract(&job))
                .await
                .ok()
                .flatten();
            if let Ok(store) = service.mailbox() {
                let _ = store.finish_document(&job, text.as_deref());
            }
        }
    }
}
