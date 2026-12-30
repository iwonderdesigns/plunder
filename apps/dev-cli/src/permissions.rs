//! Local permission scenarios exercise the native broker without running plugin code.
use plunder_plugin_host::policy::{Broker, Envelope, Permission, Principal};
use serde::Deserialize;
use serde_json::json;
use std::{io, process::ExitCode};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    owner: Principal,
    declared: Vec<Permission>,
    approved: Vec<Permission>,
    checks: Vec<Check>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    name: String,
    caller: Option<Principal>,
    request: Request,
    expect: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Request {
    #[serde(rename = "network")]
    Network { hops: Vec<String> },
    #[serde(rename = "command.run")]
    Command {
        executable: String,
        args: Vec<String>,
    },
    #[serde(rename = "mail.send")]
    Send {
        envelope: Envelope,
        final_envelope: Option<Envelope>,
    },
    #[serde(rename = "draft.read")]
    Read,
    #[serde(rename = "draft.write")]
    Edit { action: String },
    #[serde(rename = "attachments.read")]
    Attachment { decrypted: bool },
}

impl Request {
    fn allowed(&self, broker: &Broker, caller: &Principal) -> bool {
        match self {
            Self::Network { hops } => broker
                .destination(caller, &hops.iter().map(String::as_str).collect::<Vec<_>>())
                .is_some(),
            Self::Command { executable, args } => broker.command(caller, executable, args),
            Self::Send {
                envelope,
                final_envelope,
            } => broker
                .reserve(caller, envelope)
                .and_then(|pending| {
                    broker.confirm(caller, pending, final_envelope.as_ref().unwrap_or(envelope))
                })
                .is_some(),
            Self::Read => broker.read_draft(caller),
            Self::Edit { action } => broker.propose_edit(caller, action),
            Self::Attachment { decrypted } => broker.read_attachment(caller, *decrypted),
        }
    }
}

pub fn run(path: &str) -> io::Result<ExitCode> {
    if path == "--example" {
        print!("{}", include_str!("../../../sdk/permission-checks.json"));
        return Ok(ExitCode::SUCCESS);
    }
    let scenario: Scenario =
        serde_json::from_reader(std::fs::File::open(path)?).map_err(|err| {
            io::Error::other(format!(
                "Invalid permission scenario at line {}, column {}",
                err.line(),
                err.column()
            ))
        })?;
    if scenario.checks.is_empty() {
        return Err(io::Error::other("Expected at least one permission check"));
    }
    let mut broker = Broker::default();
    let approved = broker.approve(
        scenario.owner.clone(),
        &scenario.declared,
        &scenario.approved,
    );
    let mut passed = approved;
    let mut results = Vec::new();
    for check in scenario.checks {
        let allowed = check
            .request
            .allowed(&broker, check.caller.as_ref().unwrap_or(&scenario.owner));
        passed &= allowed == check.expect;
        results.push(json!({"name":check.name,"allowed":allowed,"expected":check.expect}));
    }
    println!(
        "{}",
        json!({"approved":approved,"passed":passed,"checks":results})
    );
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
