//! Only compiled-in, reviewed scripts run here. No third-party entry point.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
use rquickjs::{Context, Function, Runtime};
use std::{
    io,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worker {
    FollowUps,
    DraftTools,
    Subject,
    Placeholders,
}

impl Worker {
    fn flag(self) -> &'static str {
        match self {
            Self::FollowUps => "--follow-ups-worker",
            Self::DraftTools => "--draft-tools-worker",
            Self::Subject => "--subject-worker",
            Self::Placeholders => "--placeholders-worker",
        }
    }

    pub fn parse(args: &[std::path::PathBuf]) -> Option<Self> {
        let [arg] = args else { return None };
        [
            Self::FollowUps,
            Self::Subject,
            Self::Placeholders,
            Self::DraftTools,
        ]
        .into_iter()
        .find(|worker| arg.as_os_str() == worker.flag())
    }

    pub(super) fn reply_limit(self) -> usize {
        match self {
            Self::Subject | Self::Placeholders => "cancel".len(), // Only "allow" or "cancel".
            Self::FollowUps | Self::DraftTools => OUTPUT_LIMIT,
        }
    }

    fn accepts_reply(self, reply: &str) -> bool {
        match self {
            Self::Subject | Self::Placeholders => matches!(reply, "allow" | "cancel"),
            Self::FollowUps | Self::DraftTools => reply.len() <= self.reply_limit(),
        }
    }

    pub fn run(self, input: String) -> Option<String> {
        if input.len() > LIMIT {
            return None;
        }
        let account = if self == Self::FollowUps {
            Some(crate::follow_ups::worker_account(&input)?)
        } else {
            None
        };
        let source = match self {
            Self::FollowUps => crate::follow_ups::SOURCE,
            Self::DraftTools => include_str!("../../../plugins/draft-tools/bundle.js"),
            Self::Subject => crate::subject_check::SOURCE,
            Self::Placeholders => crate::subject_check::PLACEHOLDERS,
        };
        let reply = evaluate(self, source, input)?;
        match self {
            Self::FollowUps => {
                crate::follow_ups::validate_for(&account?, &reply)?;
            }
            Self::Subject | Self::Placeholders if !self.accepts_reply(&reply) => return None,
            Self::Subject | Self::Placeholders | Self::DraftTools => {}
        }
        Some(reply)
    }
}

// Only the supervisor protocol emits a readiness byte. Standalone guard
// diagnostics retain their exact, unframed reply format.
const READY: u8 = b'R';
pub const SUPERVISED: &str = "--supervised-plugin";

const LIMIT: usize = 131072;
const OUTPUT_LIMIT: usize = 65536;

// Enforce the reply budget in the parent even if the child misbehaves.
async fn read_reply(kind: Worker, reader: impl tokio::io::AsyncRead + Unpin) -> Option<String> {
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::new();
    reader
        .take(kind.reply_limit() as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    if bytes.len() > kind.reply_limit() {
        return None;
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|reply| kind.accepts_reply(reply))
}

pub async fn invoke(worker_kind: Worker, input: String) -> Option<String> {
    if input.len() > LIMIT || std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
        return None;
    }
    use std::process::Stdio;
    #[cfg(target_os = "macos")]
    let executable = macos::helper().ok()?;
    #[cfg(not(target_os = "macos"))]
    let executable = std::env::current_exe().ok()?;
    let mut worker = tokio::process::Command::new(executable)
        .arg(SUPERVISED)
        .arg(worker_kind.flag())
        .env_clear()
        .current_dir("/")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    supervise(worker_kind, &mut worker, input, Duration::from_secs(2)).await
}

// Bound the entire exchange, including backpressure on stdin and a child
// that closes stdout but never exits. Dropping the caller still kills it.
async fn supervise(
    kind: Worker,
    worker: &mut tokio::process::Child,
    input: String,
    budget: Duration,
) -> Option<String> {
    match tokio::time::timeout(budget, exchange(kind, worker, input)).await {
        Ok(None) => {
            // A write failure or rejected reply can precede child exit.
            // Finish cleanup here even when the caller retains the handle.
            if matches!(worker.try_wait(), Ok(None)) {
                let _ = worker.kill().await;
            }
            None
        }
        Ok(reply) => reply,
        Err(_) => {
            let _ = worker.kill().await;
            eprintln!("Plugin worker timed out");
            None
        }
    }
}

async fn exchange(
    kind: Worker,
    worker: &mut tokio::process::Child,
    input: String,
) -> Option<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut reply = worker.stdout.take()?;
    if reply.read_u8().await.ok()? != READY {
        return None;
    }
    let mut pipe = worker.stdin.take()?;
    pipe.write_all(input.as_bytes()).await.ok()?;
    drop(pipe);
    let output = read_reply(kind, reply).await?;
    if !worker.wait().await.ok()?.success() {
        return None;
    }
    Some(output)
}

// Apply irreversible limits only inside the disposable worker. Pipes remain
// usable with a zero file-size limit. This is not a filesystem sandbox.
fn restrict_worker() -> io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    for resource in [Resource::Core, Resource::Fsize] {
        setrlimit(
            resource,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )?;
    }
    // Bound CPU use independently of the parent timer and JS interrupts.
    // Keep any tighter inherited limit in place.
    let cpu = rustix::process::getrlimit(Resource::Cpu);
    let cap = Some(cpu.current.unwrap_or(1).min(1));
    setrlimit(
        Resource::Cpu,
        Rlimit {
            current: cap,
            maximum: cap,
        },
    )?;
    #[cfg(target_os = "linux")]
    {
        // Bound the entire worker, including Rust, native allocations and the
        // loaded service image. Preserve a tighter inherited soft limit.
        cap_address_space()?;
        // The reviewed synchronous callbacks need no additional tasks.
        // Linux exempts privileged processes from this per-user limit.
        setrlimit(
            Resource::Nproc,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )?;
        // Existing pipes stay usable. No new file or socket descriptors
        // are needed by the compiled-in callbacks.
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )?;
        rustix::thread::set_no_new_privs(true)?;
        // A zero core size alone does not cover piped Linux core handlers.
        rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn cap_address_space() -> io::Result<()> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    const MAX: u64 = 256 * 1024 * 1024;
    let limit = Some(getrlimit(Resource::As).current.unwrap_or(MAX).min(MAX));
    setrlimit(
        Resource::As,
        Rlimit {
            current: limit,
            maximum: limit,
        },
    )?;
    Ok(())
}

pub fn child(kind: Worker, supervised: bool) -> io::Result<()> {
    use std::io::{Read, Write};
    if std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
        return Err(io::Error::other("Plugins disabled in safe mode"));
    }
    #[cfg(target_os = "macos")]
    if !macos::is_helper()? {
        return macos::launch();
    }
    restrict_worker()?;
    #[cfg(target_os = "linux")]
    linux::confine()?;
    #[cfg(target_os = "macos")]
    macos::confine()?;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return Err(io::Error::other("No plugin confinement available"));
    if supervised {
        let mut pipe = io::stdout().lock();
        pipe.write_all(&[READY])?;
        pipe.flush()?;
    }
    let mut input = String::new();
    io::stdin()
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut input)?;
    let output = kind
        .run(input)
        .ok_or_else(|| io::Error::other("Plugin callback failed"))?;
    io::stdout().write_all(output.as_bytes())
}

fn evaluate(worker: Worker, source: &str, input: String) -> Option<String> {
    if input.len() > LIMIT {
        return None;
    }
    let runtime = Runtime::new().ok()?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_millis(250);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    // Keep the synchronous scripts on their required built-ins only.
    use rquickjs::context::intrinsic::{Date, Eval, Json, RegExp, RegExpCompiler};
    let context = match worker {
        Worker::Subject | Worker::Placeholders => Context::custom::<(Eval, Json)>(&runtime),
        Worker::FollowUps | Worker::DraftTools => {
            Context::custom::<(Eval, Json, Date, RegExpCompiler, RegExp)>(&runtime)
        }
    }
    .ok()?;
    let output = context
        .with(|ctx| {
            let run: Function = ctx.eval(source)?;
            run.call::<_, String>((input,))
        })
        .ok()?;
    (output.len() <= OUTPUT_LIMIT).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workers_only_expose_required_builtins() {
        let probe = "() => [typeof Date,typeof RegExp,typeof Promise,typeof Proxy,typeof Uint8Array,typeof WeakRef,typeof performance].join(',')";
        for (worker, expected) in [
            (Worker::Subject, "undefined,undefined"),
            (Worker::FollowUps, "function,function"),
        ] {
            assert_eq!(
                evaluate(worker, probe, String::new()).unwrap(),
                format!("{expected},undefined,undefined,undefined,undefined,undefined")
            );
        }
        assert_eq!(
            Worker::Subject.run(r#""Résumé""#.into()).as_deref(),
            Some("allow")
        );
    }

    #[test]
    fn before_send_receives_only_an_immutable_subject_and_cannot_patch_mail() {
        let probe = |body: &str| {
            let source = crate::subject_check::SOURCE.replacen(
                "beforeSend(mail) {",
                &format!("beforeSend(mail) {{ {body}"),
                1,
            );
            assert_ne!(source, crate::subject_check::SOURCE);
            evaluate(Worker::Subject, &source, r#""Reviewed""#.into())
        };
        assert_eq!(probe("if (!Object.isFrozen(mail) || Object.keys(mail).join() !== 'subject' || mail.subject !== 'Reviewed') throw Error()").as_deref(),Some("allow"));
        for body in [
            "return { cancel: 'blocked', to: [] };",
            "return { cancel: ' ' };",
            "return Object.create({ cancel: 'blocked' });",
            "return { subject: 'changed' };",
            "throw Error('failed')",
        ] {
            assert!(probe(body).is_none());
        }
    }

    #[test]
    fn subject_requires_reviewed_manifest() {
        let source = crate::subject_check::SOURCE;
        for (old, new) in [
            (
                "['mail.headers', 'send.cancel']",
                "['mail.headers,send.cancel']",
            ),
            ("['beforeSend']", "[['beforeSend']]"),
            ("version: '1.0.0'", "version: '1.0.1'"),
        ] {
            let changed = source.replacen(old, new, 1);
            assert_ne!(source, changed);
            assert!(evaluate(Worker::Subject, &changed, r#""subject""#.into()).is_none());
        }
    }

    #[test]
    fn follow_ups_requires_reviewed_manifest() {
        let source = crate::follow_ups::SOURCE;
        let input = crate::follow_ups::manifest_test_input();
        assert!(Worker::FollowUps.run(input.clone()).is_some());
        for (old, new) in [
            ("['mail.headers', 'storage']", "['mail.headers,storage']"),
            (
                "['afterSend', 'afterReceive']",
                "['afterSend', 'afterReceive','beforeSend']",
            ),
            ("version: '1.0.0'", "version: '2.0.0'"),
        ] {
            let changed = source.replacen(old, new, 1);
            assert_ne!(source, changed);
            assert!(evaluate(Worker::FollowUps, &changed, input.clone()).is_none());
        }
    }

    #[test]
    fn worker_flags_select_only_one_bundled_script() {
        for worker in [
            Worker::Subject,
            Worker::Placeholders,
            Worker::FollowUps,
            Worker::DraftTools,
        ] {
            assert_eq!(Worker::parse(&[worker.flag().into()]), Some(worker));
            assert_eq!(Worker::parse(&[worker.flag().into(), "extra".into()]), None);
        }
        for name in ["--extract-pdf", "--unknown-worker", "provider"] {
            assert_eq!(Worker::parse(&[name.into()]), None);
        }
    }

    #[test]
    fn child_limits_are_local() {
        use rustix::process::{Resource, getrlimit};
        const FLAG: &str = "PLUNDER_WORKER_LIMIT_TEST";
        let resources = [Resource::Core, Resource::Fsize];
        if std::env::var_os(FLAG).is_some() {
            let inherited = getrlimit(Resource::Cpu);
            restrict_worker().unwrap();
            let cpu = getrlimit(Resource::Cpu);
            assert_eq!(cpu.current, Some(inherited.current.unwrap_or(1).min(1)));
            assert_eq!(cpu.maximum, cpu.current);
            for limit in resources.map(getrlimit) {
                assert_eq!((limit.current, limit.maximum), (Some(0), Some(0)));
            }
            #[cfg(target_os = "linux")]
            {
                assert!(rustix::thread::no_new_privs().unwrap());
                let memory = getrlimit(Resource::As);
                assert!(memory.current.unwrap() <= 256 * 1024 * 1024);
                assert_eq!(memory.current, memory.maximum);
                let tasks = getrlimit(Resource::Nproc);
                assert_eq!((tasks.current, tasks.maximum), (Some(0), Some(0)));
                let fds = getrlimit(Resource::Nofile);
                assert_eq!((fds.current, fds.maximum), (Some(0), Some(0)));
                for err in [
                    std::fs::File::open("/dev/null").unwrap_err(),
                    std::os::unix::net::UnixStream::pair().unwrap_err(),
                ] {
                    assert_eq!(
                        err.raw_os_error(),
                        Some(rustix::io::Errno::MFILE.raw_os_error())
                    );
                }
                assert_eq!(
                    rustix::process::dumpable_behavior().unwrap(),
                    rustix::process::DumpableBehavior::NotDumpable
                );
            }
            return;
        }
        let before = resources.map(getrlimit);
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "plugin_worker::tests::child_limits_are_local"])
            .env(FLAG, "1")
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        assert_eq!(before, resources.map(getrlimit));
    }

    #[tokio::test]
    async fn invalid_startup_cannot_receive_mail() {
        use std::process::Stdio;
        for script in ["exit 1", "printf X; exec /bin/sleep 30"] {
            let mut child = tokio::process::Command::new("/bin/sh")
                .args(["-c", script])
                .kill_on_drop(true)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            // Tokio closes stdin during wait, so inspect it before cleanup.
            assert!(
                tokio::time::timeout(
                    Duration::from_secs(2),
                    exchange(Worker::Subject, &mut child, "private".into())
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                child.stdin.is_some(),
                "request pipe was taken before readiness"
            );
            if child.try_wait().unwrap().is_none() {
                child.kill().await.unwrap();
            }
            assert!(child.try_wait().unwrap().is_some());
        }
    }

    #[tokio::test]
    async fn oversized_reply_reaps_worker_before_returning() {
        use std::process::Stdio;
        let mut child = tokio::process::Command::new("/bin/sh")
            .args(["-c", "printf 'R%065537d' 0; exec /bin/sleep 30"])
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let result = supervise(
            Worker::FollowUps,
            &mut child,
            String::new(),
            Duration::from_secs(2),
        )
        .await;
        assert!(result.is_none());
        assert!(child.try_wait().unwrap().is_some());
    }

    #[tokio::test]
    async fn stalled_child_is_terminated_and_reaped() {
        use std::process::Stdio;
        let mut child = tokio::process::Command::new("/bin/sleep")
            .arg("30")
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reply = supervise(
            Worker::FollowUps,
            &mut child,
            "x".repeat(LIMIT),
            Duration::from_millis(50),
        )
        .await;
        assert!(reply.is_none());
        assert!(!child.try_wait().unwrap().unwrap().success());
    }

    #[test]
    fn interrupted_script_does_not_poison_the_next_runtime() {
        assert!(evaluate(Worker::Subject, "() => { while (true) {} }", String::new()).is_none());
        assert_eq!(
            evaluate(Worker::Subject, "x => x", "ready".into()).as_deref(),
            Some("ready")
        );
    }

    #[tokio::test]
    async fn subject_decisions_have_a_smaller_pipe_budget() {
        use tokio::io::AsyncWriteExt;
        assert_eq!(
            Worker::Subject.run(r#""""#.into()).as_deref(),
            Some("cancel")
        );
        for decision in ["allow", "cancel", "", "Allow", "allow\n", "allow\0", "deny"] {
            let expected = matches!(decision, "allow" | "cancel").then_some(decision);
            assert_eq!(
                read_reply(Worker::Subject, decision.as_bytes())
                    .await
                    .as_deref(),
                expected
            );
        }
        let (mut writer, reader) = tokio::io::duplex(7);
        writer.write_all(b"cancel!").await.unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), read_reply(Worker::Subject, reader))
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn reply_limit_is_in_bytes_and_does_not_wait_for_eof_on_overflow() {
        use tokio::io::AsyncWriteExt;
        let valid = "é".repeat(OUTPUT_LIMIT / 2);
        assert_eq!(
            read_reply(Worker::FollowUps, valid.as_bytes())
                .await
                .as_deref(),
            Some(valid.as_str())
        );
        assert_eq!(read_reply(Worker::FollowUps, &[0xff][..]).await, None);
        let (mut writer, reader) = tokio::io::duplex(OUTPUT_LIMIT + 1);
        writer
            .write_all(&vec![b'x'; OUTPUT_LIMIT + 1])
            .await
            .unwrap();
        assert_eq!(
            tokio::time::timeout(
                Duration::from_secs(1),
                read_reply(Worker::FollowUps, reader)
            )
            .await
            .unwrap(),
            None
        );
    }
}
