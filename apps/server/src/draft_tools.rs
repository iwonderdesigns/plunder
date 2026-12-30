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
    pub(super) async fn draft_review(&self, target: ipc::MessageKey) -> ipc::Reply {
        if std::env::var_os("PLUNDER_SAFE_MODE").is_some() {
            return Err("Plugins disabled in safe mode".into());
        }
        // Explicit invocation authorizes this read only, within this profile.
        let owner = Principal {
            plugin: "plunder.draft-tools".into(),
            artifact: format!("{:x}", Sha256::digest(BUNDLE)),
            account: target.account_id.as_str().into(),
            generation: format!("sample-{}", target.id),
        };
        let mut broker = Broker::default();
        let rules = [Permission::DraftRead];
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
        Ok(
            json!({"body":body,"issues":proposal["issues"],"changed":draft["body"]!=body,
            "revision":draft["contentRevision"],"target":target}),
        )
    }
}
