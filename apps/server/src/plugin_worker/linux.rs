//! Install only in the disposable synchronous worker, before reading stdin.
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, SeccompCondition,
    SeccompFilter, SeccompRule,
};
use std::io;

fn policy() -> Result<BpfProgram, seccompiler::Error> {
    // The interpreter does not need filesystem, networking, process creation,
    // signals to other tasks, inspection of peers or changes to the policy.
    let mut rules: std::collections::BTreeMap<_, _> = [
        libc::SYS_brk,
        libc::SYS_mmap,
        libc::SYS_mprotect,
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
