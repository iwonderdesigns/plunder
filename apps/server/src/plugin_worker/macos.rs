//! App Sandbox is applied by macOS at exec. The service stays outside it.
use std::{env, ffi::c_void, io, os::unix::process::CommandExt, path::PathBuf, process::Command};

const EXECUTABLE: &str = "PlunderWorker";

pub(super) fn helper() -> io::Result<PathBuf> {
    let mut dir = env::current_exe()?;
    dir.pop();
    if dir.ends_with("Contents/MacOS") {
        dir.pop();
        dir.push("Helpers");
    }
    Ok(dir
        .join("PlunderWorker.app/Contents/MacOS")
        .join(EXECUTABLE))
}

pub(crate) fn is_helper() -> io::Result<bool> {
    Ok(env::current_exe()?
        .file_name()
        .is_some_and(|name| name == EXECUTABLE))
}

// Preserve the standalone command's pipes without reading any plugin input.
pub(super) fn launch() -> io::Result<()> {
    Err(Command::new(helper()?)
        .args(env::args_os().skip(1))
        .env_clear()
        .current_dir("/")
        .exec())
}

type Ref = *const c_void;
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTaskCreateFromSelf(allocator: Ref) -> Ref;
    fn SecTaskCopyValueForEntitlement(task: Ref, key: Ref, error: *mut Ref) -> Ref;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: Ref,
        string: *const std::ffi::c_char,
        encoding: u32,
    ) -> Ref;
    fn CFRelease(object: Ref);
    static kCFBooleanTrue: Ref;
}

fn sandboxed() -> bool {
    use std::ptr::{null, null_mut};
    // SAFETY: constant UTF-8 key, default allocators, no error out-pointer.
    // Each non-null Create/Copy result is owned and released exactly once.
    unsafe {
        let task = SecTaskCreateFromSelf(null());
        if task.is_null() {
            return false;
        }
        let key = CFStringCreateWithCString(
            null(),
            c"com.apple.security.app-sandbox".as_ptr(),
            0x08000100,
        );
        if key.is_null() {
            CFRelease(task);
            return false;
        }
        let value = SecTaskCopyValueForEntitlement(task, key, null_mut());
        CFRelease(key);
        CFRelease(task);
        if value.is_null() {
            return false;
        }
        let enabled = value == kCFBooleanTrue;
        CFRelease(value);
        enabled
    }
}

pub(super) fn confine() -> io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    if !sandboxed() {
        return Err(io::Error::other("Missing worker App Sandbox entitlement"));
    }
    // Verify denial independently of the descriptor limit. Unexpected errors
    // (including exhaustion) cannot serve as evidence of sandboxing.
    if !matches!(std::net::TcpListener::bind(("127.0.0.1", 0)), Err(err) if err.kind() == io::ErrorKind::PermissionDenied)
    {
        return Err(io::Error::other("Worker network access was not denied"));
    }
    // App Sandbox allows some system reads and a private container. These
    // callbacks need only inherited pipes, no new descriptors or processes.
    for resource in [Resource::Nproc, Resource::Nofile] {
        setrlimit(
            resource,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )?;
    }
    if std::fs::File::open("/etc/hosts").is_ok()
        || std::net::TcpListener::bind(("127.0.0.1", 0)).is_ok()
    {
        return Err(io::Error::other("Worker isolation check failed"));
    }
    Ok(())
}

#[test]
fn ordinary_service_cannot_claim_worker_confinement() {
    assert!(!sandboxed());
    assert!(!is_helper().unwrap());
    assert!(std::fs::File::open("/etc/hosts").is_ok());
    assert!(std::net::TcpListener::bind(("127.0.0.1", 0)).is_ok());
}
