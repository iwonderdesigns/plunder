//! The development CLI runs only the explicitly selected local plugin.
mod native;
mod permissions;
mod preview;
use std::{
    env, io,
    path::Path,
    process::{Command, ExitCode},
};

const USAGE: &str = "Usage: plunder-dev plugin create example.my-tool
       plunder-dev plugin test plugins/my-tool
       plunder-dev plugin permissions SCENARIO.json|--example
       plunder-dev plugin preview draft-tools (--fixture FILE.json | --example)
       plunder-dev plugin preview (DIRECTORY | draft-tools --fixture FILE.json) --watch
       plunder-dev plugin check|preview plugins/my-tool [--sha256 DIGEST] [--compare-to BASELINE [--baseline-sha256 DIGEST]]
       plunder-dev plugin package plugins/my-tool [--executable] [--sha256 DIGEST]
       plunder-dev plugin preview --installed ID [--fixture FILE.json] [--capture DIR] [--watch]
       plunder-dev plugin preview --native DIRECTORY [--fixture FILE.json] [--capture DIR] [--watch]
       plunder-dev plugin list
       plunder-dev plugin remove ID
       plunder-dev plugin upgrade FILE.plunder-plugin [--sha256 NEW --from INSTALLED [--approve-access]]
       plunder-dev plugin install FILE.plunder-plugin --sha256 DIGEST
       plunder-dev plugin inspect FILE.plunder-plugin [--sha256 DIGEST]
       plunder-dev plugin inspect FILE.plunder-source [--preview] [--sha256 DIGEST] [--compare-to BASELINE [--baseline-sha256 DIGEST]]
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
        ["plugin", "preview", .., "--watch"] => return preview::watch(&args[..args.len() - 1]),
        ["plugin", "preview", "--native", dir, rest @ ..] => {
            return native::run("native", dir, rest);
        }
        ["plugin", "preview", "--installed", id, rest @ ..] => {
            return native::run("installed", id, rest);
        }
        ["plugin", "permissions", file] => return permissions::run(file),
        ["plugin", "preview", "draft-tools", "--example"] => return preview::draft("--example"),
        ["plugin", "preview", "draft-tools", "--fixture", file] => return preview::draft(file),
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
            command @ ("list" | "remove" | "upgrade" | "install" | "check" | "preview" | "package"
            | "inspect"),
            tail @ ..,
        ] => {
            let (path, rest) = match (*command, tail) {
                ("list", []) => ("", &[][..]),
                ("remove", [id]) => (*id, &[][..]),
                ("list" | "remove", _) => return Err(io::Error::other(USAGE)),
                (_, [path, rest @ ..]) => (*path, rest),
                _ => return Err(io::Error::other(USAGE)),
            };
            if *command == "package"
                && !matches!(
                    rest,
                    [] | ["--sha256", _] | ["--executable"] | ["--executable", "--sha256", _]
                )
            {
                return Err(io::Error::other(USAGE));
            }
            node = inspector(command, path);
            node.args(rest);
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

fn inspector(command: &str, path: &str) -> Command {
    let mut node = Command::new("node");
    node.args([
        "--input-type=module",
        "-e",
        include_str!("inspect.mjs"),
        "--",
        include_str!("../../../sdk/manifest.mts"),
        env!("CARGO_PKG_VERSION"),
        command,
        path,
    ]);
    node
}
