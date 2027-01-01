use plunder_domain::{AccountId, MessageKey, Outbox, Simulation};
use plunder_ipc::{self as ipc, Command, FollowUps, Operation};
use plunder_mail::Message;
use serde_json::Value;
use std::{env, io, process::ExitCode};

const USAGE: &str = "Usage: plunder [--json] COMMAND
  update check|status    Check releases or show cached update status
  status                 Check the local service
  list                   List inbox conversations
  search [--private] QUERY    Search local mail, up to 200 matching keys
  history [limit N|forget ID]
  smart [save NAME QUERY|run NAME [KEY=VALUE ...]|remove NAME]
  index [pause|resume|retry ACCOUNT:ID]
  offline ACCOUNT [forever|days N|bytes N]
  offline ACCOUNT pin|unpin account|message:ID|folder:NAME|label:NAME
  outbox                 List pending simulations (never sends real mail)
  sending work|personal   Replace sample sending preferences from JSON on stdin
  outbox queue ACCOUNT:ID accept|offline|guard-hold|reject|lost-reply|unknown [--at UNIX_MS] [--allow-missing]
                         Simulate submission in 10 seconds
  outbox cancel|now|check OPERATION
                         Cancel, simulate now or check for a receipt
  outbox requeue OPERATION --accept-duplicate-risk
                         Simulate again after checking. Two copies are possible.
  follow-ups             Show Work reminder and delivery counts
  follow-ups status ACCOUNT  Show settings and reminder times for work or personal
  follow-ups enable ACCOUNT  Grant headers and storage to bundled Follow-ups
  follow-ups remind ACCOUNT:ID  Schedule a reminder for tomorrow
  follow-ups set ACCOUNT time HH:MM  Set the default time in half-hour steps
  follow-ups set ACCOUNT automatic|cancel true|false  Change reminder defaults
  follow-ups disable ACCOUNT   Revoke access and erase this account’s reminders
  receive-sample         Deliver the fictional reply once per profile
  attachment status|fetch|evict work:1  Manage the sample attachment cache
  compose auto|work|personal [FILE ...]    Save a sample draft from JSON on stdin
  favorites | snooze ID MINUTES | wake ID | thread ID NAME | category ID NAME
  draft-review ACCOUNT:ID [--file NAME] [--check|--apply TOKEN|--queue TOKEN]    Preview or apply Draft Tools substitutions on a saved sample draft
  draft-export ACCOUNT:ID | draft-import    Exchange a draft as JSON via stdout and stdin
  show ID                Read one sample message
  archive ID | trash ID | restore ID
  star ID | read ID      Toggle starred or read status
  bulk-preview ACTION ACCOUNT:ID ...    Preview affected messages without changes
  bulk [--revision N] undo|archive|trash|star|unstar|read|unread|unlabel ACCOUNT:ID ...
  bulk label Studio|Travel|Receipts ACCOUNT:ID ...
  undo                   Undo the last move or group of moves
  shutdown               Stop the service and keep saved mail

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

async fn target(number: &str) -> io::Result<MessageKey> {
    let (account, id) = parse_target(number)?;
    if let Some(account_id) = account {
        return Ok(MessageKey { account_id, id });
    }
    let mut page = ipc::headers(None).await?;
    let messages: Vec<MessageKey> = serde_json::from_value(page["messages"].take())?;
    let mut matches = messages.iter().filter(|m| m.id == id);
    let message = matches
        .next()
        .ok_or_else(|| io::Error::other("unknown message ID"))?;
    if matches.next().is_some() {
        return Err(io::Error::other("ambiguous message ID, use account:id"));
    }
    Ok(*message)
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
        ["--version" | "-V"] => {
            println!("plunder {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        ["update", command @ ("check" | "status")] => {
            use plunder_updates::Mode;
            let status = plunder_updates::status(if *command == "check" {
                Mode::Check
            } else {
                Mode::Status
            })?;
            if json {
                println!("{status}");
            } else {
                println!(
                    "Plunder {} ({} · {})",
                    env!("CARGO_PKG_VERSION"),
                    status["channel"].as_str().unwrap(),
                    status["source"].as_str().unwrap()
                );
                match status["available"].as_bool() {
                    None => println!("No cached check. Run plunder update check."),
                    Some(false) => println!("No newer release at the last check."),
                    Some(true) => {
                        println!(
                            "New release {} — {}",
                            status["latest"].as_str().unwrap(),
                            status["releaseUrl"].as_str().unwrap()
                        );
                        if status["source"] == "pacman" {
                            println!(
                                "If the Plunder repository is configured, run sudo pacman -Syu."
                            );
                        }
                    }
                }
            }
            return Ok(());
        }
        ["status"] => Operation::Status,
        [verb @ ("search" | "smart" | "history" | "index"), rest @ ..] => {
            use plunder_domain::LocalSearch::*;
            let action = match (*verb, rest) {
                ("search", [query]) => Query {
                    expression: query.to_string(),
                    private: false,
                },
                ("search", ["--private", query]) => Query {
                    expression: query.to_string(),
                    private: true,
                },
                ("history", []) => History,
                ("history", ["limit", n]) => Limit(n.parse().map_err(|_| io::Error::other(USAGE))?),
                ("history", ["forget", n]) => {
                    Forget(n.parse().map_err(|_| io::Error::other(USAGE))?)
                }
                ("smart", []) => Folders,
                ("smart", ["save", name, query]) => Save {
                    name: name.to_string(),
                    expression: query.to_string(),
                },
                ("smart", ["remove", name]) => Remove(name.to_string()),
                ("smart", ["run", name, bindings @ ..]) => {
                    let mut params = std::collections::BTreeMap::new();
                    for binding in bindings {
                        let (key, value) = binding
                            .split_once('=')
                            .ok_or_else(|| io::Error::other(USAGE))?;
                        if params.insert(key.to_string(), value.to_string()).is_some() {
                            return Err(io::Error::other("duplicate prompt"));
                        }
                    }
                    Run {
                        name: name.to_string(),
                        params,
                    }
                }
                ("index", []) => Index,
                ("index", ["pause"]) => Pause(true),
                ("index", ["resume"]) => Pause(false),
                ("index", ["retry", key]) => Retry(target(key).await?),
                _ => return Err(io::Error::other(USAGE)),
            };
            if call(Operation::Status).await?["supportsLocalSearch"] != true {
                return Err(io::Error::other(
                    "restart the service to enable local queries",
                ));
            }
            Operation::Search(action)
        }
        ["offline", account, rest @ ..] => {
            use plunder_domain::{Folder, Offline, Pin, Retention};
            let account = match *account {
                "work" => AccountId::Work,
                "personal" => AccountId::Personal,
                _ => return Err(io::Error::other(USAGE)),
            };
            let action = match rest {
                [] => Offline::Status,
                ["forever"] => Offline::Retain(Retention::Forever),
                ["days", n] => Offline::Retain(Retention::Days(id(n)?)),
                ["bytes", n] => Offline::Retain(Retention::Bytes(
                    n.parse().map_err(|_| io::Error::other(USAGE))?,
                )),
                [verb @ ("pin" | "unpin"), scope] => {
                    let pin = match scope.split_once(':') {
                        None if *scope == "account" => Pin::Account,
                        Some(("message", n)) => Pin::Message(id(n)?),
                        Some(("label", name)) => Pin::Label(name.into()),
                        Some(("folder", name)) => Pin::Folder(serde_json::from_value::<Folder>(
                            Value::String(name.into()),
                        )?),
                        _ => return Err(io::Error::other(USAGE)),
                    };
                    Offline::Pin(pin, *verb == "pin")
                }
                _ => return Err(io::Error::other(USAGE)),
            };
            if call(Operation::Status).await?["supportsOffline"] != true {
                return Err(io::Error::other("restart the service to enable retention"));
            }
            Operation::Offline(account, action)
        }
        ["outbox", rest @ ..] => {
            if call(Operation::Status).await?["supportsOutbox"] != true {
                return Err(io::Error::other(
                    "restart the service with an outbox-capable build",
                ));
            }
            let action = match rest {
                [] => Outbox::List,
                ["queue", key, scenario, flags @ ..] => {
                    let allow_missing = flags.last() == Some(&"--allow-missing");
                    let scheduled = match flags.strip_suffix(&["--allow-missing"]).unwrap_or(flags)
                    {
                        [] => None,
                        ["--at", when] => {
                            Some(when.parse::<i64>().map_err(|_| io::Error::other(USAGE))?)
                        }
                        _ => return Err(io::Error::other(USAGE)),
                    };
                    let (account, id) = parse_target(key)?;
                    let target = MessageKey {
                        account_id: account.ok_or_else(|| io::Error::other("use account:id"))?,
                        id,
                    };
                    let simulation = match *scenario {
                        "accept" => Simulation::Accept,
                        "offline" => Simulation::Offline,
                        "guard-hold" => Simulation::GuardHold,
                        "reject" => Simulation::Reject,
                        "lost-reply" => Simulation::LostReply,
                        "unknown" => Simulation::Unknown,
                        _ => return Err(io::Error::other(USAGE)),
                    };
                    let detail = call(Operation::Detail { target }).await?;
                    let revision = serde_json::from_value(detail["contentRevision"].clone())?;
                    Outbox::Queue {
                        scheduled,
                        allow_missing,
                        target,
                        revision,
                        simulation,
                    }
                }
                ["cancel", id] => Outbox::Cancel(id.to_string()),
                ["now", id] => Outbox::Now(id.to_string()),
                ["check", id] => Outbox::Check(id.to_string()),
                ["requeue", id, "--accept-duplicate-risk"] => {
                    Outbox::RequeueWithDuplicateRisk(id.to_string())
                }
                ["requeue", ..] => {
                    return Err(io::Error::other(
                        "The recipient could receive two copies. Check first, then use --accept-duplicate-risk to simulate again.",
                    ));
                }
                _ => return Err(io::Error::other(USAGE)),
            };
            Operation::Outbox(action)
        }
        ["attachment", verb, number] => {
            let action = match *verb {
                "status" => ipc::AttachmentAction::Status,
                "fetch" => ipc::AttachmentAction::Fetch,
                "evict" => ipc::AttachmentAction::Evict,
                _ => return Err(io::Error::other(USAGE)),
            };
            if call(Operation::Status).await?["supportsAttachments"] != true {
                return Err(io::Error::other(
                    "restart the service with an attachment-capable build",
                ));
            }
            Operation::Attachment {
                target: target(number).await?,
                action,
            }
        }
        ["follow-ups", rest @ ..] => {
            let account = |name: &str| match name {
                "work" => Ok(AccountId::Work),
                "personal" => Ok(AccountId::Personal),
                _ => Err(io::Error::other("choose work or personal")),
            };
            let action = match rest {
                [] => FollowUps::Status,
                ["status", name] => FollowUps::AccountStatus(account(name)?),
                ["enable", name] => FollowUps::Enable(account(name)?),
                ["disable", name] => FollowUps::Disable(account(name)?),
                ["set", name, key, value] => FollowUps::Set {
                    account: account(name)?,
                    key: key.to_string(),
                    value: match *key {
                        "time" => serde_json::json!(value),
                        "automatic" | "cancel" => serde_json::json!(
                            value.parse::<bool>().map_err(|_| io::Error::other(USAGE))?
                        ),
                        _ => return Err(io::Error::other(USAGE)),
                    },
                },
                ["remind", target] => {
                    let (account, id) = parse_target(target)?;
                    FollowUps::Remind(MessageKey {
                        account_id: account.ok_or_else(|| io::Error::other("use ACCOUNT:ID"))?,
                        id,
                    })
                }
                _ => return Err(io::Error::other(USAGE)),
            };
            if call(Operation::Status).await?["supportsFollowUps"] != true {
                return Err(io::Error::other(
                    "restart the service with a Follow-ups capable build",
                ));
            }
            Operation::FollowUps(action)
        }
        ["receive-sample"] => Operation::ReceiveSample,
        ["shutdown"] => Operation::Shutdown,
        ["favorites"] => Operation::Search(plunder_domain::LocalSearch::Query {
            expression: "is:starred NOT in:trash".into(),
            private: true,
        }),
        ["wake", key] => {
            Operation::Organize(target(key).await?, plunder_domain::Organize::Snooze(None))
        }
        [verb @ ("thread" | "category" | "snooze"), key, value] => {
            use plunder_domain::Organize::*;
            let action = match *verb {
                "thread" => Thread((*value).into()),
                "category" => Category((*value).into()),
                _ => {
                    let minutes = id(value)?;
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_err(io::Error::other)?
                        .as_millis() as i64;
                    Snooze(Some(now + i64::from(minutes) * 60_000))
                }
            };
            Operation::Organize(target(key).await?, action)
        }
        ["list"] => return list(ipc::headers(None).await?, json),
        ["sending", account] => {
            use std::io::Read;
            let account = match *account {
                "work" => AccountId::Work,
                "personal" => AccountId::Personal,
                _ => return Err(io::Error::other(USAGE)),
            };
            let mut data = Vec::new();
            io::stdin().take(65537).read_to_end(&mut data)?;
            if data.len() > 65536 {
                return Err(io::Error::other("sending settings too large"));
            }
            let settings = serde_json::from_slice(&data)
                .map_err(|_| io::Error::other("invalid sending settings"))?;
            Operation::Apply {
                command: Command::Account {
                    account,
                    change: plunder_domain::AccountChange::Sending(settings),
                },
            }
        }
        ["compose", name, files @ ..] => {
            use std::io::Read;
            let account = match *name {
                "auto" => None,
                "work" => Some(AccountId::Work),
                "personal" => Some(AccountId::Personal),
                _ => return Err(io::Error::other(USAGE)),
            };
            let mut data = Vec::new();
            io::stdin().take(1_048_577).read_to_end(&mut data)?;
            if data.len() > 1_048_576 {
                return Err(io::Error::other("draft too large"));
            }
            let mut draft: plunder_domain::Composition = serde_json::from_slice(&data)
                .map_err(|_| io::Error::other("invalid draft JSON"))?;
            let input: Value = serde_json::from_slice(&data)?;
            draft.use_defaults = input["envelope"]["format"].is_null();
            let mut remaining = 1_048_576;
            for file in files {
                let path = std::path::Path::new(file);
                if !path.is_file() {
                    return Err(io::Error::other("expected a regular attachment file"));
                }
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| io::Error::other("invalid filename"))?
                    .to_owned();
                let mut bytes = Vec::new();
                std::fs::File::open(path)?
                    .take(remaining + 1)
                    .read_to_end(&mut bytes)?;
                remaining = remaining
                    .checked_sub(bytes.len() as u64)
                    .ok_or_else(|| io::Error::other("attachments exceed 1 MiB"))?;
                draft
                    .envelope
                    .files
                    .push(plunder_domain::DraftFile { name, bytes });
            }
            Operation::Compose(account, Box::new(draft))
        }
        ["draft-review", key, rest @ ..] => {
            let (file, rest) = match rest {
                ["--file", name, more @ ..] => (Some(name.to_string()), more),
                _ => (None, rest),
            };
            Operation::DraftReview {
                file,
                action: match rest {
                    [] => ipc::DraftAction::Preview,
                    ["--check"] => ipc::DraftAction::Check,
                    ["--queue", token] => ipc::DraftAction::Queue(token.to_string()),
                    ["--apply", token] => ipc::DraftAction::Apply(token.to_string()),
                    _ => return Err(io::Error::other(USAGE)),
                },
                target: target(key).await?,
            }
        }
        ["draft-export", key] => {
            let target = target(key).await?;
            let original = call(Operation::Detail { target }).await?;
            if original["folder"] != "drafts" {
                return Err(io::Error::other("expected a draft"));
            }
            let body = original["body"].as_str().unwrap_or_default();
            println!("{}", serde_json::json!({"body":body,"original":original}));
            return Ok(());
        }
        ["draft-import"] => {
            use std::io::Read;
            let mut data = Vec::new();
            io::stdin()
                .take(ipc::MAX_PAYLOAD as u64 + 1)
                .read_to_end(&mut data)?;
            if data.len() > ipc::MAX_PAYLOAD {
                return Err(io::Error::other("draft exchange too large"));
            }
            let mut input: Value = serde_json::from_slice(&data)
                .map_err(|_| io::Error::other("invalid draft exchange"))?;
            let body = serde_json::from_value(input["body"].take())
                .map_err(|_| io::Error::other("missing draft body"))?;
            Operation::ImportDraft {
                original: input["original"].take(),
                body,
            }
        }
        ["show", number] => Operation::Detail {
            target: target(number).await?,
        },
        [verb @ ("bulk" | "bulk-preview"), args @ ..] => {
            let (expected, name, rest) = match args {
                ["--revision", n, name, rest @ ..] => (
                    Some(
                        n.parse::<u32>()
                            .map_err(|_| io::Error::other("invalid revision"))?,
                    ),
                    name,
                    rest,
                ),
                [name, rest @ ..] => (None, name, rest),
                _ => return Err(io::Error::other(USAGE)),
            };
            use plunder_domain::BulkAction::*;
            let (action, ids) = match (*name, rest) {
                ("undo", ids) => (Undo, ids),
                ("archive", ids) => (Archive, ids),
                ("trash", ids) => (Trash, ids),
                ("star" | "unstar", ids) => (Starred(*name == "star"), ids),
                ("read" | "unread", ids) => (Unread(*name == "unread"), ids),
                ("label", [label, ids @ ..]) => (Label((*label).into()), ids),
                ("unlabel", ids) => (Label(String::new()), ids),
                _ => return Err(io::Error::other(USAGE)),
            };
            let mut targets = Vec::new();
            for number in ids {
                let (account, id) = parse_target(number)?;
                let account_id =
                    account.ok_or_else(|| io::Error::other("bulk requires ACCOUNT:ID"))?;
                targets.push(MessageKey { account_id, id });
            }
            let status = call(Operation::Status).await?;
            if status["supportsBulk"] != true || status["mode"] != "sample" {
                return Err(io::Error::other("bulk requires an updated sample service"));
            }
            if *verb == "bulk-preview" {
                Operation::PreviewBulk { targets, action }
            } else {
                if matches!(action, Undo) && expected.is_none() {
                    return Err(io::Error::other("preview undo first and supply --revision"));
                }
                Operation::Bulk {
                    base: expected.unwrap_or(serde_json::from_value(status["revision"].clone())?),
                    targets,
                    action,
                }
            }
        }
        ["undo"] => Operation::Apply {
            command: Command::Undo { revision: None },
        },
        [
            name @ ("archive" | "trash" | "restore" | "star" | "read"),
            number,
        ] => {
            let target = target(number).await?;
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
        ["compose" | "draft-import" | "bulk-preview", ..] => println!("{reply}"),
        ["show", _] if !json => {
            let m: Message = serde_json::from_value(reply)?;
            println!("{} <{}>\n{}\n\n{}", m.sender, m.address, m.subject, m.body);
        }
        [
            "favorites" | "search" | "index" | "history" | "smart" | "offline",
            ..,
        ] => println!("{reply}"),
        _ if json => println!("{reply}"),
        ["draft-review", ..] => {
            if let Some(decision) = reply["subjectCheck"].as_str() {
                println!("Subject check: {decision}");
            }
            println!(
                "To: {}  Cc: {}\nSubject: {}\nAttachments: {}\n",
                reply["to"].as_str().unwrap_or_default(),
                reply["cc"],
                reply["subject"].as_str().unwrap_or_default(),
                reply["files"]
            );
            println!("{}", reply["body"].as_str().unwrap_or_default());
            if let Some(issues) = reply["issues"].as_array() {
                for issue in issues {
                    println!("• {}", issue.as_str().unwrap_or_default());
                }
            }
            if let Some(id) = reply["outbox"]["operation"].as_str() {
                println!("Queued sample simulation {id}. Cancel with plunder outbox cancel {id}");
            } else if reply["applied"] == true {
                println!("Draft saved. Review again to queue a simulation.");
            } else if reply["changed"] == true {
                println!(
                    "Apply with --apply {}",
                    reply["token"].as_str().unwrap_or_default()
                );
            } else if reply["issues"].as_array().is_some_and(Vec::is_empty) {
                println!(
                    "Queue a sample simulation with --queue {}",
                    reply["token"].as_str().unwrap_or_default()
                );
            }
        }
        ["outbox", ..] => {
            let entries = reply
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&reply));
            if entries.is_empty() {
                println!("No pending simulations");
            }
            for item in entries {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(io::Error::other)?
                    .as_millis() as i64;
                let remaining = item["dueMs"]
                    .as_i64()
                    .unwrap_or(now)
                    .saturating_sub(now)
                    .max(0);
                let queued = format!(
                    "Queued · simulating in {} seconds · cancel or simulate now",
                    remaining.saturating_add(999) / 1000
                );
                let state = match item["state"].as_str() {
                    Some("queued") => queued.as_str(),
                    Some("held") if item["guardHeld"] == true => {
                        "Not sent · sample plugin guard blocked submission"
                    }
                    Some("held") => "Not sent · held for review, cancel to edit",
                    Some("rejected") => "Not sent · rejected, cancel to edit",
                    Some("accepted") => "Accepted by fake provider",
                    Some("canceled") => "Canceled",
                    Some("superseded") => "May have been sent · queued again separately",
                    _ => "May have been sent · check again before taking action",
                };
                println!(
                    "Simulation {} · {}:{} · {} · {state}",
                    item["operation"].as_str().unwrap_or_default(),
                    item["accountId"].as_str().unwrap_or_default(),
                    item["draft"],
                    item["recipient"]
                );
            }
        }
        ["attachment", ..] if reply["cached"] == true => {
            println!("Cached ({} bytes)", reply["bytes"])
        }
        ["attachment", ..] => println!("Not cached"),
        ["follow-ups", ..] if reply["enabled"] == false => println!("Follow-ups disabled"),
        ["follow-ups", ..] => {
            let account = reply["account"].as_str().unwrap_or("work");
            println!(
                "{} · {} active · {} completed · {} queued · {} deliveries",
                account, reply["active"], reply["completed"], reply["pending"], reply["delivered"]
            );
            if reply["paused"] == true {
                println!("Paused, run follow-ups enable {account} to retry");
            }
            if let Some(rows) = reply["reminders"].as_array() {
                let options = &reply["options"];
                println!(
                    "Tomorrow at {} · automatic {} · cancel on reply {}",
                    options["time"].as_str().unwrap_or_default(),
                    options["automatic"],
                    options["cancel"]
                );
                for row in rows {
                    println!(
                        "{account}:{} · {} ms UTC · {}",
                        row["thread"].as_str().unwrap_or_default(),
                        row["time"],
                        if row["done"] == true {
                            "completed"
                        } else {
                            "active"
                        }
                    );
                }
            }
        }
        ["status"] => println!(
            "Plunder sample service {} running (protocol {})",
            // An older service can outlive an upgrade.
            reply["appVersion"].as_str().unwrap_or("of unknown version"),
            reply["version"]
        ),
        ["receive-sample"] if reply["received"] == true => println!("Sample reply received"),
        ["receive-sample"] => println!("Sample reply already received"),
        ["bulk", ..] => println!("Messages changed: {}", reply["changed"]),
        ["shutdown"] => println!("Service stopped"),
        _ => println!("Mailbox updated"),
    }
    Ok(())
}

fn list(mut page: Value, json: bool) -> io::Result<()> {
    let mut messages: Vec<Value> = serde_json::from_value(page["messages"].take())?;
    let accounts = page["accounts"]
        .as_array()
        .ok_or_else(|| io::Error::other("missing accounts"))?;
    messages.retain(|m| {
        m["folder"] == "inbox"
            && m["snoozeUntil"].is_null()
            && accounts
                .iter()
                .any(|a| a["unified"] == true && a["accountId"] == m["accountId"])
    });
    if json {
        println!("{}", serde_json::to_string(&messages)?);
    } else {
        for header in messages {
            let m: Message = serde_json::from_value(header)?;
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
    Ok(())
}
