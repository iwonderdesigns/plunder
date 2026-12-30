//! One requested action on a saved sample draft. No background activation.
use super::{
    Service, ipc,
    plugin_worker::{self, Worker},
};
use plunder_plugin_host::policy::{Broker, Permission, Principal};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const BUNDLE: &[u8] = include_bytes!("../../../plugins/draft-tools/bundle.js");

impl Service {
    pub(super) async fn draft_review(
        &self,
        target: ipc::MessageKey,
        action: ipc::DraftAction,
    ) -> ipc::Reply {
        if std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
            return Err("Plugins disabled in safe mode".into());
        }
        // Approval lasts for this action on one sample draft.
        let owner = Principal {
            plugin: "plunder.draft-tools".into(),
            artifact: format!("{:x}", Sha256::digest(BUNDLE)),
            account: target.account_id.as_str().into(),
            generation: format!("sample-{}", target.id),
        };
        let mut broker = Broker::default();
        let mut rules = vec![Permission::DraftRead];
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
        let input =
            json!({"subject":draft["subject"],"recipient":draft["address"],"body":draft["body"]});
        let result = plugin_worker::invoke(Worker::DraftTools, input.to_string())
            .await
            .ok_or("Draft Tools unavailable or draft too large")?;
        let proposal: Value =
            serde_json::from_str(&result).map_err(|_| "Invalid draft proposal")?;
        let body = proposal["body"].as_str().ok_or("Missing proposed text")?;
        let changed = draft["body"] != body;
        // Bind confirmation to the artifact, complete saved snapshot and proposal.
        let bytes = serde_json::to_vec(&(&owner.artifact, &draft, &proposal))
            .map_err(|_| "Cannot review draft")?;
        let token = format!("{:x}", Sha256::digest(bytes));
        let mut report = json!({"body":body,"issues":proposal["issues"],"changed":changed,
            "revision":draft["contentRevision"],"target":target,"token":token,"applied":false});
        if let ipc::DraftAction::Apply(expected) = action {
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
