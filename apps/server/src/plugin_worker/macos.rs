//! macOS pilot for the two reviewed synchronous workers only.
//! Apple's named profile API is deprecated. Do not use this as the basis
//! for enabling third-party code. There is no unconfined fallback.
use std::{
    ffi::{c_char, c_int},
    io, ptr,
};

// sandbox.h exports the profile as a NUL-terminated char array, not a
// pointer variable. libSystem re-exports these symbols on macOS.
unsafe extern "C" {
    static kSBXProfilePureComputation: c_char;
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(error: *mut c_char);
}

pub(super) fn confine() -> io::Result<()> {
    const SANDBOX_NAMED: u64 = 1;
    let mut error = ptr::null_mut();
    // SAFETY: The system supplies the static profile. The output pointer
    // lives through the call and only the framework frees its diagnostic.
    let status = unsafe {
        let result = sandbox_init(
            &raw const kSBXProfilePureComputation,
            SANDBOX_NAMED,
            &mut error,
        );
        if !error.is_null() {
            sandbox_free_error(error);
        }
        result
    };
    if status != 0 {
        return Err(io::Error::other("Could not confine plugin worker"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, io::Write, net::TcpListener, process::Command};

    #[test]
    fn named_profile_blocks_new_files_and_sockets() {
        const CHILD: &str = "PLUNDER_TEST_MACOS_PROFILE";
        const MARKER: &[u8] = b"macOS worker probes passed";
        let open = || File::open("/etc/hosts");
        let bind = || TcpListener::bind(("127.0.0.1", 0));
        if std::env::var_os(CHILD).is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "plugin_worker::macos::tests::named_profile_blocks_new_files_and_sockets",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(output.stdout.ends_with(MARKER));
            // The parent process must retain its original access.
            open().unwrap();
            bind().unwrap();
            return;
        }

        // Do not lower file descriptor limits. Both operations must work
        // before confinement and fail with a permission error afterwards.
        open().unwrap();
        bind().unwrap();
        confine().unwrap();
        for err in [open().unwrap_err(), bind().unwrap_err()] {
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        io::stdout().write_all(MARKER).unwrap();
        io::stdout().flush().unwrap();
        std::process::exit(0);
    }
}
