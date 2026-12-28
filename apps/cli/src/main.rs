use plunder_domain::{AccountId, Folder, MessageKey};
use plunder_ipc::{self as ipc, Command, Operation};
use plunder_mail::Message;
use serde_json::Value;
use std::{env, io, process::ExitCode};

const USAGE: &str = "Usage: plunder [--json] COMMAND
  status                 Check the local service
  list                   List inbox conversations
  show ID                Read one sample message
  archive ID | trash ID | restore ID
  star ID | read ID      Toggle starred or read status
  undo                   Undo the last move
  shutdown               Stop the service and discard sample changes

Use work:3 or personal:3. A number alone must be unique across accounts.";

fn id(value: &str) -> io::Result<u32> {
    value
        .parse()
        .ok()
        .filter(|n| *n != 0)
        .ok_or_else(|| io::Error::other("expected a positive message ID"))
}

fn parse_target(value: &str) -> io::Result<(Option<AccountId>, u32)> {
    match value.split_once(':') {
        Some(("work", n)) => Ok((Some(AccountId::Work), id(n)?)),
        Some(("personal", n)) => Ok((Some(AccountId::Personal), id(n)?)),
        Some(_) => Err(io::Error::other("unknown account ID")),
        None => Ok((None, id(value)?)),
    }
}

fn select(messages: &[Message], (account, id): (Option<AccountId>, u32)) -> io::Result<&Message> {
    let mut matches = messages
        .iter()
        .filter(|m| m.key.id == id && account.is_none_or(|a| a == m.key.account_id));
    let message = matches
        .next()
        .ok_or_else(|| io::Error::other("unknown message ID"))?;
    if matches.next().is_some() {
        return Err(io::Error::other("ambiguous message ID, use account:id"));
    }
    Ok(message)
}

async fn call(operation: Operation) -> io::Result<Value> {
    ipc::call(operation).await.map_err(|e| match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
            io::Error::other("service unavailable. Start plunderd or launch Plunder desktop.")
        }
        _ => e,
    })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("plunder: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> io::Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let operation = match args.as_slice() {
        [] | ["--help" | "-h"] => {
            println!("{USAGE}");
            return Ok(());
        }
        ["status"] => Operation::Status,
        ["shutdown"] => Operation::Shutdown,
        ["list"] | ["show", _] => Operation::Snapshot,
        ["undo"] => Operation::Apply {
            command: Command::Undo { revision: None },
        },
        [
            name @ ("archive" | "trash" | "restore" | "star" | "read"),
            number,
        ] => {
            let target = match parse_target(number)? {
                (Some(account_id), id) => MessageKey { account_id, id },
                // Legacy numeric arguments must be unique across all folders.
                bare => {
                    let mut snapshot = call(Operation::Snapshot).await?;
                    let messages: Vec<Message> =
                        serde_json::from_value(snapshot["messages"].take())?;
                    select(&messages, bare)?.key
                }
            };
            Operation::Apply {
                command: match *name {
                    "archive" => Command::Archive { target },
                    "trash" => Command::Trash { target },
                    "restore" => Command::Restore { target },
                    "star" => Command::Star { target },
                    "read" => Command::Read { target },
                    _ => unreachable!(),
                },
            }
        }
        _ => return Err(io::Error::other(USAGE)),
    };
    let reply = call(operation).await?;
    match args.as_slice() {
        ["list"] | ["show", _] => display(reply, args.get(1).copied(), json)?,
        _ if json => println!("{reply}"),
        ["status"] => println!(
            "Plunder sample service running (protocol {})",
            reply["version"]
        ),
        ["shutdown"] => println!("Service stopped"),
        _ => println!("Mailbox updated"),
    }
    Ok(())
}

fn display(mut snapshot: Value, selected: Option<&str>, json: bool) -> io::Result<()> {
    let mut messages: Vec<Message> = serde_json::from_value(snapshot["messages"].take())?;
    if let Some(selected) = selected {
        let m = select(&messages, parse_target(selected)?)?;
        if json {
            println!("{}", serde_json::to_string(m)?);
        } else {
            println!("{} <{}>\n{}\n\n{}", m.sender, m.address, m.subject, m.body);
        }
    } else {
        messages.retain(|m| m.folder == Folder::Inbox);
        if json {
            println!("{}", serde_json::to_string(&messages)?);
        } else {
            for m in messages {
                println!(
                    "{}:{}\t{}\t{}\t{}",
                    m.key.account_id.as_str(),
                    m.key.id,
                    m.account,
                    m.sender,
                    m.subject
                );
            }
        }
    }
    Ok(())
}
