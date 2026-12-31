//! One explicitly requested review of a connected, saved plain text draft.
use super::*;
use plunder_plugin_host::policy::{Permission, draft_action, draft_artifact};
use sha2::{Digest, Sha256};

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
        if generation != field(v, "generation")? {
            return Err(Error::Stale);
        }
        let apply = v["action"] == "apply-review";
        let file_token = match v.get("fileToken") {
            None | Some(Value::Null) => None,
            Some(token) => Some(token.as_str().ok_or(Error::Invalid)?),
        };
        let approved: Vec<Permission> =
            serde_json::from_value(v["permissions"].clone()).map_err(invalid)?;
        let (caller, broker) = draft_action(
            a,
            &generation,
            field(v, "artifact")?,
            file_token.is_some(),
            apply,
            &approved,
        )
        .ok_or(Error::Invalid)?;
        if !broker.read_draft(&caller) {
            return Err(Error::Invalid);
        }
        let file = if let Some(token) = file_token {
            if !broker.read_attachment(&caller, false)
                || !content["files"]
                    .as_array()
                    .is_some_and(|files| files.iter().any(|f| f["token"] == token))
            {
                return Err(Error::Invalid);
            }
            let data:Vec<u8>=self.db.query_row("SELECT data FROM draft_files WHERE a=? AND id=? AND token=? AND length(data)<=32768",params![a,id,token],|r|r.get(0)).optional()?.ok_or(Error::Invalid)?;
            if data.contains(&0) {
                return Err(Error::Invalid);
            }
            Some(String::from_utf8(data).map_err(invalid)?)
        } else {
            None
        };
        let input = json!({"subject":content["subject"],"recipient":content["recipient"],"body":content["body"],"file":file});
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
        let reviewed = serde_json::to_vec(&(
            draft_artifact(),
            a,
            &generation,
            id,
            revision,
            content,
            file_token,
            &proposal,
        ))
        .map_err(storage)?;
        let token = format!("{:x}", Sha256::digest(reviewed));
        if apply {
            if field(v, "review")? != token {
                return Err(Error::Stale);
            }
            if !broker.propose_edit(&caller, "expand-template")
                || body == content["body"]
                || !issues.is_empty()
            {
                return Err(Error::Invalid);
            }
            let mut updated = content.clone();
            updated["body"] = json!(body);
            return self.draft(a,&json!({"action":"save","generation":generation,"id":id,"revision":revision,"content":updated}));
        }
        Ok(
            json!({"id":id,"revision":revision,"body":body,"issues":issues,"changed":body!=content["body"],"review":token}),
        )
    }
}
