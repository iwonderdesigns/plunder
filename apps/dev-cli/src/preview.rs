//! Exercise the installed Draft Tools callback without opening a profile.
use std::{
    env, fs,
    io::{self, Write},
    process::{Command, ExitCode, Stdio},
};

pub fn draft(file: &str) -> io::Result<ExitCode> {
    let input = if file == "--example" {
        include_str!("../../../plugins/draft-tools/fixture.json").to_owned()
    } else {
        fs::read_to_string(file)?
    };
    let fixture: serde_json::Value = serde_json::from_str(&input)?;
    for field in ["body", "subject", "recipient"] {
        if !fixture[field].is_string() {
            return Err(io::Error::other(format!("Expected text in {field}")));
        }
    }
    let mut child = Command::new(env::current_exe()?.with_file_name("plunderd"))
        .arg("--draft-tools-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let written = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output()?;
    written?;
    if !output.status.success() {
        return Err(io::Error::other("Draft Tools preview failed"));
    }
    println!("{}", String::from_utf8_lossy(&output.stdout));
    Ok(ExitCode::SUCCESS)
}

// Reuse one-shot preview, including its diagnostics. Keep watching through
// invalid intermediate saves and editor replacements of the original file.
pub fn watch(args: &[&str]) -> io::Result<ExitCode> {
    let inputs = match args {
        [inputs @ .., "--capture", _] => inputs,
        _ => args,
    };
    let (args_to_watch, fixture) = match inputs {
        [
            "plugin",
            "preview",
            "--native" | "--installed",
            _,
            "--fixture",
            file,
        ] => (&args[..4], Some(file)),
        _ => (inputs, None),
    };
    let mut paths = match args_to_watch {
        ["plugin", "preview", "draft-tools", "--fixture", file] => {
            vec![std::path::PathBuf::from(file)]
        }
        ["plugin", "preview", "--installed", id] => vec![
            std::path::PathBuf::from(
                std::env::var_os("HOME").ok_or_else(|| io::Error::other("Missing HOME"))?,
            )
            .join(".plunder-dev/plugins")
            .join(format!("{id}.plunder-plugin")),
        ],
        ["plugin", "preview", dir] | ["plugin", "preview", "--native", dir] => {
            ["manifest.json", "index.mts", "test.mjs"]
                .map(|name| std::path::Path::new(dir).join(name))
                .to_vec()
        }
        _ => return Err(io::Error::other(super::USAGE)),
    };
    if let Some(file) = fixture {
        paths.push(file.into());
    }
    let mut previous = None;
    let program = env::current_exe()?;
    loop {
        let state: Vec<_> = paths
            .iter()
            .map(|path| {
                let metadata = fs::symlink_metadata(path).ok()?;
                Some((metadata.len(), metadata.modified().ok()?))
            })
            .collect();
        if previous.as_ref() != Some(&state) {
            previous = Some(state);
            Command::new(&program).args(args).status()?;
        }
        std::thread::sleep(std::time::Duration::from_millis(350));
    }
}
