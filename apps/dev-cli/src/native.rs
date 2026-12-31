//! Trusted local author preview. No service profile, module loader or host APIs.
use rquickjs::{Context, Function, Promise, Runtime};
use std::{
    io,
    process::{ExitCode, Stdio},
    time::{Duration, Instant},
};

pub fn run(mode: &str, target: &str, options: &[&str]) -> io::Result<ExitCode> {
    let (options, capture) = match options {
        [rest @ .., "--capture", path] => (rest, Some(*path)),
        _ => (options, None),
    };
    let fixture = match options {
        [] => "{}".to_owned(),
        ["--fixture", file] => std::fs::read_to_string(file)?,
        _ => return Err(io::Error::other(super::USAGE)),
    };
    serde_json::from_str::<serde_json::Value>(&fixture)?;
    let package = super::inspector(mode, target)
        .stderr(Stdio::inherit())
        .output()?;
    if !package.status.success() {
        return Ok(ExitCode::FAILURE);
    }
    let archive: serde_json::Value = serde_json::from_slice(&package.stdout)?;
    let bundle = archive["bundle"]
        .as_str()
        .ok_or_else(|| io::Error::other("Missing bundle"))?;
    let runtime = Runtime::new().map_err(io::Error::other)?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_secs(2);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(io::Error::other)?;
    let output = context
        .with(|ctx| {
            let preview: Function = ctx.eval(include_str!("native.js"))?;
            let plugin: rquickjs::Object = ctx.eval(bundle)?;
            let promise: Promise =
                preview.call((plugin, archive["manifest"].to_string(), fixture))?;
            promise.finish::<String>()
        })
        .map_err(|_| {
            io::Error::other("Native preview failed. Check plugin declarations and callbacks")
        })?;
    let mut report: serde_json::Value = serde_json::from_str(&output)?;
    if let Some(path) = capture {
        report["captures"] = render(path, &output)?;
    }
    println!("{report}");
    Ok(ExitCode::SUCCESS)
}

fn render(path: &str, report: &str) -> io::Result<serde_json::Value> {
    use std::io::Write;
    let exe = std::env::current_exe()?;
    let desktop = exe.with_file_name("plunder-desktop");
    #[cfg(target_os = "macos")]
    let desktop = if desktop.is_file() {
        desktop
    } else {
        let app = "plunder-desktop.app/Contents/MacOS/plunder-desktop";
        let sibling = exe
            .with_file_name("plunder-desktop.app")
            .join("Contents/MacOS/plunder-desktop");
        if sibling.is_file() {
            sibling
        } else {
            exe.parent().unwrap().join("..").join(app)
        }
    };
    let mut child = std::process::Command::new(desktop)
        .arg("--plugin-capture")
        .arg(path)
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("QT_QUICK_BACKEND", "software")
        .env("QT_SCALE_FACTOR", "1")
        .env("TZ", "UTC")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let written = child.stdin.take().unwrap().write_all(report.as_bytes());
    let output = child.wait_with_output()?;
    written?;
    if !output.status.success() {
        return Err(io::Error::other("Qt plugin capture failed"));
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}
