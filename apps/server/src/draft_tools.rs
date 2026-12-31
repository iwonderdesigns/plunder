//! One requested action on a saved sample draft. No background activation.
use super::{
    Service, ipc,
    plugin_worker::{self, Worker},
};
use plunder_plugin_host::policy::{Broker, Envelope, Permission, Principal};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(super) fn connected(input: &str) -> Option<String> {
    tokio::runtime::Handle::current()
        .block_on(plugin_worker::invoke(Worker::DraftTools, input.to_owned()))
}

impl Service {
    pub(super) async fn draft_review(
        &self,
        target: ipc::MessageKey,
        action: ipc::DraftAction,
        file: Option<String>,
    ) -> ipc::Reply {
        if std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
            return Err("Plugins disabled in safe mode".into());
        }
        // Approval lasts for this action on one sample draft.
        let owner = Principal {
            plugin: "plunder.draft-tools".into(),
            artifact: plunder_plugin_host::policy::draft_artifact().into(),
            account: target.account_id.as_str().into(),
            generation: format!("sample-{}", target.id),
        };
        let mut broker = Broker::default();
        let mut rules = vec![Permission::DraftRead];
        if file.is_some() {
            rules.push(Permission::AttachmentRead);
        }
        if matches!(action, ipc::DraftAction::Apply(_)) {
            rules.push(Permission::DraftWrite {
                action: "expand-template".into(),
            });
        }
        if !broker.approve(owner.clone(), &rules, &rules) || !broker.read_draft(&owner) {
            return Err("Draft read not approved".into());
        }
        let draft = self.mailbox().map_err(|e| e.to_string())?.detail(target)?;
        if draft["folder"] != "drafts" {
            return Err("Expected a saved sample draft".into());
        }
        // Only read the explicitly selected saved attachment. Never resolve a local path.
        let text = if let Some(name) = &file {
            if !broker.read_attachment(&owner, false) {
                return Err("Attachment read not approved".into());
            }
            let mut files = draft["envelope"]["files"]
                .as_array()
                .ok_or("No attachments")?
                .iter()
                .filter(|item| item["name"] == name.as_str());
            let selected = files.next().ok_or("No attachment with that name")?;
            if files.next().is_some() {
                return Err("Attachment name is ambiguous".into());
            }
            let bytes: Vec<u8> = serde_json::from_value(selected["bytes"].clone())
                .map_err(|_| "Cannot read attachment")?;
            if bytes.len() > 32768 || bytes.contains(&0) {
                return Err("Choose a UTF-8 text attachment up to 32 KiB".into());
            }
            Some(String::from_utf8(bytes).map_err(|_| "Expected UTF-8 text")?)
        } else {
            None
        };
        let input = json!({"subject":draft["subject"],"recipient":draft["address"],"body":draft["body"],"file":text});
        let tools = plugin_worker::invoke(Worker::DraftTools, input.to_string());
        // A check requests both reviews for this one account and revision.
        // Only the subject crosses the second worker boundary.
        let (result, decision) = if matches!(action, ipc::DraftAction::Check) {
            let subject = draft["subject"].as_str().ok_or("Missing subject")?;
            let (proposal, allowed) = tokio::join!(tools, super::subject_check::decision(subject));
            (proposal, Some(allowed.ok_or("Subject check unavailable")?))
        } else {
            (tools.await, None)
        };
        let result = result.ok_or("Draft Tools unavailable or draft too large")?;
        let proposal: Value =
            serde_json::from_str(&result).map_err(|_| "Invalid draft proposal")?;
        let body = proposal["body"].as_str().ok_or("Missing proposed text")?;
        let changed = draft["body"] != body;
        // Bind confirmation to the artifact, complete saved snapshot and proposal.
        let bytes = serde_json::to_vec(&(&owner.artifact, &draft, &file, &proposal))
            .map_err(|_| "Cannot review draft")?;
        let token = format!("{:x}", Sha256::digest(bytes));
        let recipients = envelope(&draft)?;
        let files: Vec<_> = draft["envelope"]["files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| &f["name"])
            .collect();
        let mut report = json!({"to":draft["address"],"subject":draft["subject"],"cc":recipients.cc,"files":files,"body":body,"issues":proposal["issues"],"changed":changed,
            "revision":draft["contentRevision"],"target":target,"token":token,"applied":false});
        if let Some(allowed) = decision {
            report["subjectCheck"] = json!(if allowed { "allow" } else { "cancel" });
        }
        if let ipc::DraftAction::Queue(expected) = action {
            // A one-shot user approval covers the exact previewed envelope.
            if expected != token || changed || proposal["issues"] != json!([]) {
                return Err(
                    "Resolve the review and preview the saved draft before queueing".into(),
                );
            }
            let send: Vec<_> = recipients
                .to
                .iter()
                .chain(&recipients.cc)
                .map(|recipient| Permission::MailSend {
                    recipient: recipient.clone(),
                })
                .collect();
            if !broker.approve(owner.clone(), &send, &send) {
                return Err("Review the recipient list".into());
            }
            let pending = broker
                .reserve(&owner, &recipients)
                .ok_or("Recipients not approved")?;
            let mut store = self.mailbox().map_err(|e| e.to_string())?;
            let current = store.detail(target)?;
            if current != draft
                || broker
                    .confirm(&owner, pending, &envelope(&current)?)
                    .is_none()
            {
                return Err("Draft changed. Review again before queueing".into());
            }
            report["outbox"] = store.outbox(
                ipc::Outbox::Queue {
                    target,
                    revision: serde_json::from_value(current["contentRevision"].clone())
                        .map_err(|_| "Missing revision")?,
                    scheduled: None,
                    allow_missing: false,
                    simulation: ipc::Simulation::Accept,
                },
                super::millis(),
            )?;
            self.changes.send_replace(());
        } else if let ipc::DraftAction::Apply(expected) = action {
            if expected != token || !broker.propose_edit(&owner, "expand-template") {
                return Err("Draft changed. Review again before applying".into());
            }
            self.mailbox()
                .map_err(|e| e.to_string())?
                .import_draft(draft, body.to_owned())?;
            if changed {
                self.changes.send_replace(());
            }
            report["applied"] = json!(true);
        }
        Ok(report)
    }
}

fn envelope(draft: &Value) -> Result<Envelope, String> {
    let cc = match draft["envelope"].get("cc") {
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| "Invalid Cc list")?,
        None => Vec::new(),
    };
    Ok(Envelope {
        to: vec![draft["address"].as_str().ok_or("Missing recipient")?.into()],
        cc,
        ..Default::default()
    })
}
