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

#[cfg(test)]
mod tests {
    use super::*;
    fn exercise(worker: fn(&str) -> Option<String>) {
        let mut p = sync::fixtures::profile();
        p.draft_worker = Some(worker);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("agenda.txt");
        std::fs::write(&path, b"meeting").unwrap();
        let mut request = json!({"action":"attach","id":"test","generation":p.generation("a").unwrap(),"revision":0,"path":path,
            "content":{"recipient":"alex@example.invalid","subject":"Tuesday","body":"{{subject}} {{file}}","format":"plain","bcc":"private@example.invalid"}});
        let file = p.draft("a", &request).unwrap()["added"].clone();
        request["action"] = json!("save");
        request["revision"] = json!(1);
        request["content"]["files"] = json!([file]);
        p.draft("a", &request).unwrap();
        let mut review = json!({"action":"review-draft","id":"test","generation":request["generation"],"revision":2,"artifact":draft_artifact(),
            "fileToken":file["token"],"permissions":[{"kind":"draft.read"}]});
        assert_eq!(p.draft("a", &review), Err(Error::Invalid));
        review["permissions"] = json!([{"kind":"draft.read"},{"kind":"attachments.read"}]);
        assert_eq!(p.draft("b", &review), Err(Error::Stale));
        let proposal = p.draft("a", &review).unwrap();
        assert_eq!(proposal["body"], "Tuesday meeting");
        review["action"] = json!("apply-review");
        review["review"] = json!("wrong");
        assert_eq!(p.draft("a", &review), Err(Error::Invalid));
        review["permissions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":"draft.write","action":"expand-template"}));
        assert_eq!(p.draft("a", &review), Err(Error::Stale));
        review["review"] = proposal["review"].clone();
        assert_eq!(p.draft("a", &review).unwrap()["revision"], 3);
        assert_eq!(p.draft("a", &review), Err(Error::Stale));
        request["action"] = json!("open");
        request["revision"] = json!(3);
        let saved = p.draft("a", &request).unwrap();
        request["content"]["body"] = proposal["body"].clone();
        assert_eq!(saved["content"]["body"], "Tuesday meeting");
        assert_eq!(saved["content"]["bcc"], "private@example.invalid");
        assert_eq!(saved["content"]["files"][0], file);
        assert_eq!(p.pending_count("a").unwrap(), 0);
    }

    #[test]
    fn saved_attachment_and_edit_are_distinct_grants() {
        exercise(|input| {
            let value: Value = serde_json::from_str(input).unwrap();
            assert_eq!(
                value,
                json!({"subject":"Tuesday","recipient":"alex@example.invalid","body":"{{subject}} {{file}}","file":"meeting"})
            );
            Some(json!({"body":"Tuesday meeting","issues":[]}).to_string())
        });
    }

    #[test]
    #[ignore = "requires a built plunderd"]
    fn connected_draft_tools_built_worker() {
        exercise(|input| {
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            let mut child = Command::new(std::env::var_os("PLUNDER_TEST_GUARD_BIN")?)
                .env_clear()
                .arg("--draft-tools-worker")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .ok()?;
            child.stdin.take()?.write_all(input.as_bytes()).ok()?;
            String::from_utf8(child.wait_with_output().ok()?.stdout).ok()
        });
    }
}
