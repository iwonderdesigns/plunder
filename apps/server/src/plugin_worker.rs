//! Only compiled-in, reviewed scripts run here. No third-party entry point.
use rquickjs::{Context, Function, Runtime};
use std::{
    io,
    time::{Duration, Instant},
};

const LIMIT: usize = 131072;

pub async fn invoke(mode: &'static str, input: String) -> Option<String> {
    if input.len() > LIMIT || std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
        return None;
    }
    tokio::time::timeout(Duration::from_secs(2), dispatch(mode, input))
        .await
        .ok()
        .flatten()
}

async fn dispatch(mode: &str, input: String) -> Option<String> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let mut worker = tokio::process::Command::new(std::env::current_exe().ok()?)
        .arg(mode)
        .env_clear()
        .current_dir("/")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = worker.stdin.take()?;
    pipe.write_all(input.as_bytes()).await.ok()?;
    drop(pipe);
    let output = worker.wait_with_output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

pub fn child(source: &str) -> io::Result<()> {
    use std::io::{Read, Write};
    if std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
        return Err(io::Error::other("Plugins disabled in safe mode"));
    }
    let mut input = String::new();
    io::stdin()
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut input)?;
    let output =
        evaluate(source, input).ok_or_else(|| io::Error::other("Plugin callback failed"))?;
    io::stdout().write_all(output.as_bytes())
}

pub fn evaluate(source: &str, input: String) -> Option<String> {
    if input.len() > LIMIT {
        return None;
    }
    let runtime = Runtime::new().ok()?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_millis(250);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).ok()?;
    let output = context
        .with(|ctx| {
            let run: Function = ctx.eval(source)?;
            run.call::<_, String>((input,))
        })
        .ok()?;
    (output.len() <= 65536).then_some(output)
}
