//! Trusted local author preview. No service profile, module loader or host APIs.
use rquickjs::{Context, Function, Promise, Runtime};
use std::{
    io,
    process::{ExitCode, Stdio},
    time::{Duration, Instant},
};

pub fn run(mode: &str, target: &str, options: &[&str]) -> io::Result<ExitCode> {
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
    let report: serde_json::Value = serde_json::from_str(&output)?;
    println!("{report}");
    Ok(ExitCode::SUCCESS)
}
