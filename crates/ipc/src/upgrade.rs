//! Desktop startup only. The CLI never changes the running service.
use super::*;
use std::path::Path;

fn release(s: &str) -> Option<[u32; 3]> {
    let mut fields = s.split('.');
    let parts = [
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    ];
    fields.next().is_none().then_some(parts)
}

fn outdated(status: &Value, stamp: u64) -> bool {
    if status["subscribers"] != 0 || status["replaceable"] == false {
        return false;
    }
    let Some(local) = release(env!("CARGO_PKG_VERSION")) else {
        return false;
    };
    match status["appVersion"].as_str().and_then(release) {
        Some(remote) if remote != local => remote < local,
        Some(_) => status["buildStamp"].as_u64().unwrap_or(0) < stamp,
        None => status["appVersion"].is_null() && status["version"] == 5,
    }
}

// Pre-handoff v5 servers cannot attest to their startup mode. Only retire
// a plain, idle Linux process whose PID we can bind to the actual socket.
#[cfg(target_os = "linux")]
fn legacy(stream: &UnixStream, pid: u32) -> bool {
    if stream.peer_cred().ok().and_then(|c| c.pid()) != Some(pid as i32) {
        return false;
    }
    let Ok(args) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let Some(path) = args.strip_suffix(&[0]) else {
        return false;
    };
    !path.contains(&0) && (path == b"plunderd" || path.ends_with(b"/plunderd"))
}
#[cfg(not(target_os = "linux"))]
fn legacy(_: &UnixStream, _: u32) -> bool {
    false
}

/// Returns true only when the old listener has retired. A refused handoff
/// leaves the existing compatible server available for a normal subscription.
pub async fn retire_older(status: &Value, executable: &Path) -> io::Result<bool> {
    let path = socket_path()?;
    let Some(pid) = status["pid"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
        return Ok(false);
    };
    if status["subscribers"] != 0
        || status["replaceable"] == false
        || path.with_file_name("password.salt").try_exists()?
        || !outdated(status, build_stamp(executable)?)
    {
        return Ok(false);
    }
    let output = std::process::Command::new(executable)
        .arg("--version")
        .output()?;
    if !output.status.success()
        || output.stdout != concat!("plunderd ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    {
        return Err(io::Error::other(
            "the adjacent Plunder service does not match this desktop",
        ));
    }
    timeout(DEADLINE, async {
        let mut stream = UnixStream::connect(&path).await?;
        check_peer(&stream)?;
        let operation = if status["replaceable"] == true {
            Operation::Retire { pid }
        } else if path.with_file_name("mail.sqlite").is_file() && legacy(&stream, pid) {
            let latest = call(Operation::Status).await?;
            if latest["pid"] != pid || latest["subscribers"] != 0 {
                return Ok(false);
            }
            Operation::Shutdown
        } else {
            return Ok(false);
        };
        write(
            &mut stream,
            &Request {
                version: VERSION,
                operation,
            },
        )
        .await?;
        if receive(&mut stream).await?["stopped"] != true {
            return Ok(false);
        }
        // Wait for the old process to release the lock, not merely its reply.
        let lock = fs::File::open(path.with_extension("lock"))?;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(true),
                Err(fs::TryLockError::WouldBlock)
                    if path.exists()
                        && call(Operation::Status).await.is_ok_and(|s| s["pid"] != pid) =>
                {
                    return Ok(false);
                }
                Err(fs::TryLockError::WouldBlock) => {
                    tokio::time::sleep(Duration::from_millis(30)).await
                }
                Err(fs::TryLockError::Error(e)) => return Err(e),
            }
        }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_upgrade_older_idle_builds() {
        let mut status = json!({"version":5,"subscribers":0,"appVersion":env!("CARGO_PKG_VERSION"),"buildStamp":10,"replaceable":true});
        assert!(!outdated(&status, 10));
        assert!(!outdated(&status, 9));
        assert!(outdated(&status, 11));
        status["appVersion"] = json!("0.1.12");
        assert!(outdated(&status, 1));
        status["subscribers"] = json!(1);
        assert!(!outdated(&status, 11));
        status["subscribers"] = json!(0);
        status["replaceable"] = json!(false);
        assert!(!outdated(&status, 11));
        status["replaceable"] = json!(true);
        status["appVersion"] = json!("100.0.0");
        assert!(!outdated(&status, 11));
    }
}
