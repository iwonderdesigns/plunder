//! Optional host-installed extractors. Mail never chooses an executable,
//! command-line argument, working directory or filename.
use super::*;
use plunder_plugin_host::policy::{Broker, Permission, Principal};
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn tool(kind: i64) -> Option<(&'static str, Vec<String>)> {
    let (paths, args) = match kind {
        2 => (
            [
                "/usr/bin/pdftotext",
                "/opt/homebrew/bin/pdftotext",
                "/usr/local/bin/pdftotext",
            ],
            vec!["-f", "1", "-l", "25", "-enc", "UTF-8", "-", "-"],
        ),
        3 => (
            [
                "/usr/bin/tesseract",
                "/opt/homebrew/bin/tesseract",
                "/usr/local/bin/tesseract",
            ],
            vec!["stdin", "stdout", "-l", "eng"],
        ),
        _ => return None,
    };
    Some((
        paths.into_iter().find(|p| Path::new(p).is_file())?,
        args.into_iter().map(String::from).collect(),
    ))
}

pub(super) fn available(kind: i64) -> bool {
    tool(kind).is_some()
}

pub(super) fn extract(
    a: &str,
    generation: &str,
    kind: i64,
    data: &[u8],
    limit: usize,
) -> Option<String> {
    let (path, args) = tool(kind)?;
    let owner = Principal {
        plugin: "plunder.attachment-index".into(),
        artifact: "local-extractor-v1".into(),
        account: a.into(),
        generation: generation.into(),
    };
    let rules = [
        Permission::AttachmentRead,
        Permission::Command {
            executable: path.into(),
            args: args.clone(),
        },
    ];
    let mut broker = Broker::default();
    if !broker.approve(owner.clone(), &rules, &rules)
        || !broker.read_attachment(&owner, false)
        || !broker.command(&owner, path, &args)
    {
        return None;
    }
    let input = match kind {
        2 if data.starts_with(b"%PDF-") => data.to_vec(),
        3 => images::ocr_source(data)?,
        _ => return None,
    };
    let mut child = Command::new(path)
        .args(args)
        .current_dir("/")
        .env_clear()
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdin.take()?;
    let output = child.stdout.take()?;
    let writer = thread::spawn(move || pipe.write_all(&input));
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        output.take(limit as u64 + 1).read_to_end(&mut buf).ok()?;
        Some(buf)
    });
    let start = Instant::now();
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let _ = writer.join();
    let content = reader.join().ok()??;
    if !success || content.len() > limit {
        return None;
    }
    String::from_utf8(content).ok()
}

#[test]
#[ignore = "requires Poppler, English Tesseract and synthetic PDF/PNG fixtures"]
fn synthetic_extractors() {
    let dir = std::env::var("PLUNDER_TEST_EXTRACT").unwrap();
    for (kind, file) in [(2, "fixture.pdf"), (3, "fixture.png")] {
        let bytes = std::fs::read(Path::new(&dir).join(file)).unwrap();
        let text = extract("test", "one", kind, &bytes, 128 * 1024).unwrap();
        assert!(text.contains("Winter garden"));
    }
}
