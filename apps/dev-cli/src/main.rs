//! The development CLI runs only the explicitly selected local plugin.
use std::{
    env, io,
    path::Path,
    process::{Command, ExitCode},
};

const USAGE: &str = "Usage: plunder-dev plugin create example.my-tool
       plunder-dev plugin test plugins/my-tool
       plunder-dev plugin check|preview|package plugins/my-tool
       plunder-dev plugin inspect FILE.plunder-source [--sha256 DIGEST | --compare-to BASELINE [--baseline-sha256 DIGEST]]
Run create from the Plunder repository root. Only test trusted local code.";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("plunder-dev: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let mut node = Command::new("node");
    match args.as_slice() {
        ["plugin", "create", id] => {
            let (_, slug) = id.rsplit_once('.').ok_or_else(|| io::Error::other(USAGE))?;
            node.args([
                "--input-type=module",
                "-e",
                include_str!("new-plugin.mjs"),
                "--",
                "new-plugin.mjs",
                slug,
                id,
            ]);
        }
        [
            "plugin",
            command @ ("check" | "preview" | "package" | "inspect"),
            path,
            rest @ ..,
        ] => {
            if !rest.is_empty()
                && !matches!(
                    (*command, rest),
                    ("inspect", ["--sha256" | "--compare-to", _])
                        | ("inspect", ["--compare-to", _, "--baseline-sha256", _])
                )
            {
                return Err(io::Error::other(USAGE));
            }
            node.args([
                "--input-type=module",
                "-e",
                include_str!("inspect.mjs"),
                "--",
                include_str!("../../../sdk/manifest.mts"),
                env!("CARGO_PKG_VERSION"),
                command,
                path,
            ])
            .args(rest);
        }
        ["plugin", "test", directory] => {
            let path = Path::new(directory);
            if !path.join("test.mjs").is_file() {
                return Err(io::Error::other(
                    "expected a plugin directory containing test.mjs",
                ));
            }
            node.current_dir(path).args(["--test", "./test.mjs"]);
        }
        [] | ["--help" | "-h"] => {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        ["--version" | "-V"] => {
            println!("plunder-dev {}", env!("CARGO_PKG_VERSION"));
            return Ok(ExitCode::SUCCESS);
        }
        _ => return Err(io::Error::other(USAGE)),
    }
    let status = node.status()?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
