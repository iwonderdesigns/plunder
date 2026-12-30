//! Install only in the disposable synchronous worker, before reading stdin.
use seccompiler::{
    BpfProgram, SeccompAction,
    SeccompCmpArgLen::Dword,
    SeccompCmpOp::{Eq, MaskedEq},
    SeccompCondition, SeccompFilter, SeccompRule,
};
use std::io;

fn policy() -> Result<BpfProgram, seccompiler::Error> {
    // The interpreter does not need filesystem, networking, process creation,
    // signals to other tasks, inspection of peers or changes to the policy.
    let mut rules: std::collections::BTreeMap<_, _> = [
        libc::SYS_brk,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_futex,
        libc::SYS_clock_gettime,
        libc::SYS_getrandom,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ]
    .into_iter()
    .map(|nr| (nr, Vec::new()))
    .collect();
    // The file descriptor limit prevents new opens, but does not revoke
    // inherited handles. Bind each direction to its own standard pipe.
    for (nr, fd) in [
        (libc::SYS_read, libc::STDIN_FILENO),
        (libc::SYS_write, libc::STDOUT_FILENO),
    ] {
        let descriptor = SeccompCondition::new(0, Dword, Eq, fd as u64)?;
        rules.insert(nr, vec![SeccompRule::new(vec![descriptor])?]);
    }
    // QuickJS has no JIT. Allocator mappings must be private, anonymous
    // and non-executable, including later changes to their protection.
    let no_exec = SeccompCondition::new(2, Dword, MaskedEq(libc::PROT_EXEC as u64), 0)?;
    let private = (libc::MAP_PRIVATE | libc::MAP_ANONYMOUS) as u64;
    let flags = SeccompCondition::new(
        3,
        Dword,
        MaskedEq(private | libc::MAP_SHARED as u64),
        private,
    )?;
    rules.insert(
        libc::SYS_mmap,
        vec![SeccompRule::new(vec![no_exec.clone(), flags])?],
    );
    rules.insert(libc::SYS_mprotect, vec![SeccompRule::new(vec![no_exec])?]);
    let arch = std::env::consts::ARCH.try_into()?;
    Ok(SeccompFilter::new(
        rules,
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        arch,
    )?
    .try_into()?)
}

pub(super) fn confine() -> io::Result<()> {
    let program = policy().map_err(io::Error::other)?;
    seccompiler::apply_filter_all_threads(&program).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn memory_probes() {
        use libc::{MAP_ANONYMOUS, MAP_PRIVATE, MAP_SHARED, PROT_EXEC, PROT_READ, PROT_WRITE};
        let map = |kind, protection| {
            // SAFETY: Anonymous mapping with a kernel-selected address, no
            // backing file or fixed replacement. Never execute its contents.
            unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    4096,
                    protection,
                    kind | MAP_ANONYMOUS,
                    -1,
                    0,
                )
            }
        };
        for (kind, protection) in [(MAP_SHARED, PROT_READ), (MAP_PRIVATE, PROT_EXEC)] {
            assert_eq!(map(kind, protection), libc::MAP_FAILED);
            assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::EPERM));
        }
        let page = map(MAP_PRIVATE, PROT_READ | PROT_WRITE);
        assert_ne!(page, libc::MAP_FAILED);
        // SAFETY: The mapping is exclusively owned here, with no borrowed
        // pointers, and released exactly once using the original length.
        unsafe {
            assert_eq!(libc::mprotect(page, 4096, PROT_READ), 0);
            assert_eq!(libc::mprotect(page, 4096, PROT_READ | PROT_EXEC), -1);
            assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::EPERM));
            assert_eq!(libc::munmap(page, 4096), 0);
        }
    }

    #[test]
    fn kernel_enforces_policy() {
        // Apply TSYNC only in an isolated copy of this test binary. Leave
        // descriptor and task limits untouched so they cannot mask a missing
        // filter. An explicit marker distinguishes success from a test skip.
        const FLAG: &str = "PLUNDER_SECCOMP_TEST_CHILD";
        const MARKER: &[u8] = b"kernel probes passed";
        if std::env::var_os(FLAG).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "plugin_worker::linux::tests::kernel_enforces_policy",
                ])
                .env(FLAG, "1")
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(output.stdout.ends_with(MARKER));
            return;
        }

        let pid = rustix::process::getpid();
        rustix::process::test_kill_process(pid).unwrap();
        std::fs::metadata("/").unwrap();
        std::os::unix::net::UnixStream::pair().unwrap();
        let input = std::fs::File::open("/dev/zero").unwrap();
        let output = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/null")
            .unwrap();
        let mut byte = [0_u8];
        assert_eq!(rustix::io::read(&input, &mut byte), Ok(1));
        assert_eq!(rustix::io::write(&output, &byte), Ok(1));
        confine().unwrap();
        memory_probes();
        // Already open descriptors survive RLIMIT_NOFILE. No callback should
        // be able to use them, including the process diagnostic stream.
        let denied = Err(rustix::io::Errno::PERM);
        assert_eq!(rustix::io::read(&input, &mut byte), denied);
        assert_eq!(rustix::io::write(&output, &byte), denied);
        assert_eq!(rustix::io::write(io::stderr(), &byte), denied);
        assert_eq!(rustix::io::write(io::stdin(), &byte), denied);
        assert_eq!(rustix::io::read(io::stdout(), &mut byte), denied);
        for err in [
            std::fs::metadata("/").unwrap_err(),
            std::fs::File::open("/dev/null").unwrap_err(),
            std::os::unix::net::UnixStream::pair().unwrap_err(),
            std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap_err(),
            std::env::set_current_dir("/").unwrap_err(),
        ] {
            assert_eq!(err.raw_os_error(), Some(libc::EPERM));
        }
        assert_eq!(
            rustix::process::test_kill_process(pid),
            Err(rustix::io::Errno::PERM)
        );
        io::stdout().write_all(MARKER).unwrap();
        io::stdout().flush().unwrap();
        std::process::exit(0);
    }
}
