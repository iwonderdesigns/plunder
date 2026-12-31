//! One explicitly requested review of a connected, saved plain text draft.
use super::*;
use plunder_plugin_host::policy::{Permission, draft_action, draft_artifact};

impl Profile {
    pub(super) fn review_draft(&self, a: &str, id: &str, v: &Value) -> Result<Value> {
        let mut open = v.clone();
        open["action"] = json!("open");
        let draft = self.draft(a, &open)?;
        let content = &draft["content"];
        if !draft["submission"].is_null()
            || draft["recovered"] != false
            || content["format"] != "plain"
        {
            return Err(Error::Invalid);
        }
        let revision = &draft["revision"];
        if v["action"] == "review-info" {
            return Ok(
                json!({"id":id,"revision":revision,"artifact":draft_artifact(),"files":content["files"]}),
            );
        }
        let generation = self.generation(a)?;
        let approved: Vec<Permission> =
            serde_json::from_value(v["permissions"].clone()).map_err(invalid)?;
        let (caller, broker) = draft_action(
            a,
            &generation,
            field(v, "artifact")?,
            false,
            false,
            &approved,
        )
        .ok_or(Error::Invalid)?;
        if !broker.read_draft(&caller) {
            return Err(Error::Invalid);
        }
        let input = json!({"subject":content["subject"],"recipient":content["recipient"],"body":content["body"],"file":null});
        let output =
            self.draft_worker.ok_or(Error::Invalid)?(&input.to_string()).ok_or(Error::Invalid)?;
        let proposal: Value = serde_json::from_str(&output).map_err(invalid)?;
        let body = proposal["body"].as_str().ok_or(Error::Invalid)?;
        let issues: Vec<String> =
            serde_json::from_value(proposal["issues"].clone()).map_err(invalid)?;
        self.check_generation(a, v)?;
        if self.draft(a, &open)? != draft {
            return Err(Error::Stale);
        }
        Ok(
            json!({"id":id,"revision":revision,"body":body,"issues":issues,"changed":body!=content["body"]}),
        )
    }
}
