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
