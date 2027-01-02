//! Local saves and checkpoints never contact a provider. Publishing a copy is explicit.
//! Each checkpoint keeps the last explicit save intact until confirmed discard.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    identity: String,
    recipient: String,
    #[serde(default)]
    cc: String,
    #[serde(default)]
    bcc: String,
    subject: String,
    body: String,
    format: String,
    #[serde(default)]
    files: Vec<FileRef>,
    // Keep an unresolved choice through local saves and crash recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    forward: Option<Forward>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Forward {
    generation: String,
    id: String,
    files: Vec<Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRef {
    token: String,
    name: String,
    size: usize,
}

const FILE_LIMIT: usize = 16 * 1024 * 1024;

fn attach(tx: &rusqlite::Transaction<'_>, a: &str, id: &str, path: &Path) -> Result<FileRef> {
    if !path.is_absolute() || !path.symlink_metadata().map_err(storage)?.is_file() {
        return Err(Error::Invalid);
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or(Error::Invalid)?;
    let mut bytes = vec![];
    std::fs::File::open(path)
        .map_err(storage)?
        .take(FILE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(storage)?;
    store_file(tx, a, id, name, &bytes)
}

fn store_file(
    tx: &rusqlite::Transaction<'_>,
    a: &str,
    id: &str,
    name: &str,
    bytes: &[u8],
) -> Result<FileRef> {
    use sha2::{Digest, Sha256};
    if bytes.len() > FILE_LIMIT || name.is_empty() || name.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    let token = auth::encode(&Sha256::digest(bytes));
    tx.execute(
        "INSERT OR IGNORE INTO draft_files VALUES(?,?,?,?,?)",
        params![a, id, token, name, bytes],
    )?;
    Ok(FileRef {
        token,
        name: name.to_owned(),
        size: bytes.len(),
    })
}

fn validate_files(
    tx: &rusqlite::Transaction<'_>,
    a: &str,
    id: &str,
    files: &[FileRef],
) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    let mut size = 0;
    if files.len() > 32 {
        return Err(Error::Invalid);
    }
    for file in files {
        if !seen.insert(&file.token) || !tx.query_row("SELECT EXISTS(SELECT 1 FROM draft_files WHERE a=? AND id=? AND token=? AND name=? AND length(data)=?)",params![a,id,file.token,file.name,file.size],|r|r.get::<_,bool>(0))? {return Err(Error::Invalid);}
        size += file.size;
        if size > FILE_LIMIT {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

impl Profile {
    pub(super) fn snippets(&self, a: &str) -> Result<Vec<Value>> {
        let mut query = self
            .db
            .prepare("SELECT name,body FROM snippets WHERE a=? ORDER BY name")?;
        Ok(query
            .query_map([a], |r| {
                Ok(json!({
                    "name":r.get::<_,String>(0)?, "body":r.get::<_,String>(1)?
                }))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn change_snippet(&self, a: &str, v: &Value) -> Result<()> {
        let name = field(v, "name")?;
        let body = field(v, "body")?;
        if name.is_empty()
            || name.len() > 32
            || !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || body.len() > 4096
            || body.trim().is_empty()
            || body.contains('\0')
        {
            return Err(Error::Invalid);
        }
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        let sql = if v["remove"].as_bool().ok_or(Error::Invalid)? {
            "DELETE FROM snippets WHERE a=?1 AND name=?2 AND body=?3"
        } else {
            "INSERT OR IGNORE INTO snippets SELECT ?1,?2,?3 WHERE
             (SELECT count(*) FROM snippets WHERE a=?1)<32"
        };
        if tx.execute(sql, params![a, name, body])? != 1 {
            return Err(Error::Stale);
        }
        tx.commit()?;
        Ok(())
    }

    pub(super) fn writing(&self, a: &str) -> Result<Value> {
        let data: Option<String> = self
            .db
            .query_row("SELECT settings FROM writing WHERE a=?", [a], |r| r.get(0))
            .optional()?;
        match data {
            Some(v) => {
                let mut settings: Value = serde_json::from_str(&v).map_err(storage)?;
                if let Some(address) = settings["defaultFrom"].as_str()
                    && (settings["fromGeneration"] != self.generation(a)?
                        || !self.identities(a)?.iter().any(|item| item == address))
                {
                    settings["defaultFrom"] = Value::Null;
                    settings["fromGeneration"] = Value::Null;
                }
                Ok(settings)
            }
            None => Ok(json!({"format":"plain","signature":"","undo":10,"warn":true,"revision":0})),
        }
    }
    pub(super) fn set_writing(&self, a: &str, v: &Value) -> Result<()> {
        let mut current = self.writing(a)?;
        let rev = current["revision"].as_u64().ok_or(Error::Storage)?;
        if v["revision"] != rev {
            return Err(Error::Stale);
        }
        if let Some(sig) = v["signature"].as_str() {
            if sig.len() > 4096
                || sig
                    .chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\t')
            {
                return Err(Error::Invalid);
            }
            current["signature"] = json!(sig);
        } else {
            if !matches!(field(v, "format")?, "plain" | "rich" | "markdown")
                || !matches!(v["undo"].as_u64(), Some(5 | 10 | 20 | 30))
                || !v["warn"].is_boolean()
            {
                return Err(Error::Invalid);
            }
            if let Some(action) = v.get("afterSend") {
                if !action.as_str().is_some_and(send_actions::valid) {
                    return Err(Error::Invalid);
                }
                current["afterSend"] = action.clone();
            }
            if let Some(address) = v.get("defaultFrom") {
                if !address.is_null() && !self.identities(a)?.iter().any(|item| address == item) {
                    return Err(Error::Stale);
                }
                current["defaultFrom"] = address.clone();
                current["fromGeneration"] = v["generation"].clone();
            }
            if let Some(value) = v.get("template") {
                let template = value.as_str().ok_or(Error::Invalid)?;
                if template.len() > 8192
                    || template
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
                {
                    return Err(Error::Invalid);
                }
                current["template"] = value.clone();
            }
            for key in ["format", "undo", "warn"] {
                current[key] = v[key].clone();
            }
        }
        current["revision"] = json!(rev + 1);
        self.db.execute(
            "INSERT OR REPLACE INTO writing VALUES(?,?)",
            params![a, current.to_string()],
        )?;
        Ok(())
    }
    pub fn draft_count(&self, a: &str) -> Result<i64> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM local_drafts WHERE ?1='*' OR a=?1",
            [a],
            |r| r.get(0),
        )?)
    }
    pub(super) fn pending_count(&self, a: &str) -> Result<i64> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM submissions WHERE ?1='*' OR a=?1",
            [a],
            |r| r.get(0),
        )?)
    }
    // The draft command owns the profile lock. Fetch outside the SQLite
    // transaction, then commit the complete set with the draft revision.
    fn forward_files(&self, a: &str, source: &Forward) -> Result<Vec<Vec<u8>>> {
        if self.generation(a)? != source.generation {
            return Err(Error::Stale);
        }
        if !(1..=32).contains(&source.files.len()) {
            return Err(Error::Invalid);
        }
        let id = pages::safe_id(&source.id)?;
        if self.manifest(a, id)?.0.as_array() != Some(&source.files) {
            return Err(Error::Missing);
        }
        let mut remaining = FILE_LIMIT;
        let mut parts = Vec::new();
        for (index, file) in source.files.iter().enumerate() {
            let part = index + 1;
            if file["part"] != part {
                return Err(Error::Invalid);
            }
            let data = self.part_bytes(a, id, part, false)?;
            remaining = remaining.checked_sub(data.len()).ok_or(Error::Invalid)?;
            parts.push(data);
        }
        Ok(parts)
    }

    // This entry point shares the profile with sync. Keep submission,
    // provider copies and downloads on the exclusive command path.
    pub(super) fn local_draft(&self, a: &str, v: &Value) -> Result<Value> {
        match field(v, "action")? {
            "checkpoint" | "save" | "discard" => self.draft(a, v),
            _ => Err(Error::Invalid),
        }
    }

    pub fn draft(&self, a: &str, v: &Value) -> Result<Value> {
        let action = field(v, "action")?;
        if a != "*" {
            self.check_generation(a, v)?;
        } else if action != "list" {
            return Err(Error::Invalid);
        }
        if action == "list" {
            let offset = v["offset"].as_i64().unwrap_or(0).max(0);
            let pending = v["pending"] == true;
            let total = if pending {
                self.pending_count(a)?
            } else {
                self.draft_count(a)?
            };
            let offset = offset.min((total - 1).max(0) / 50 * 50);
            let mut query = self.db.prepare(
                "SELECT id,revision,modified,recovery IS NOT NULL,
                 substr(json_extract(coalesce(recovery,saved),'$.subject'),1,1024),
                 substr(json_extract(coalesce(recovery,saved),'$.recipient'),1,512),
                 d.a,c.generation,(SELECT CASE state WHEN 'checking' THEN 'held' ELSE state END FROM submissions s WHERE s.a=d.a AND s.id=d.id) AS submission,
                 (SELECT due FROM submissions s WHERE s.a=d.a AND s.id=d.id AND state='scheduled'),
                 (SELECT position FROM schedule_series r WHERE r.a=d.a AND r.id=d.id),
                 (SELECT total FROM schedule_series r WHERE r.a=d.a AND r.id=d.id)
                 FROM local_drafts d JOIN connections c ON c.a=d.a
                 WHERE (?1='*' OR d.a=?1) AND (NOT ?3 OR submission IS NOT NULL) ORDER BY modified DESC,d.a,id LIMIT 50 OFFSET ?2",
            )?;
            let list = query
                .query_map(params![a, offset,pending], |r| {
                    Ok(json!({
                        "account":r.get::<_,String>(6)?,"generation":r.get::<_,String>(7)?,
                        "id":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,
                        "scheduleAt":r.get::<_,Option<i64>>(9)?,"position":r.get::<_,Option<i64>>(10)?,
                        "seriesTotal":r.get::<_,Option<i64>>(11)?,
                        "submission":r.get::<_,Option<String>>(8)?,"received":r.get::<_,i64>(2)?,"recovered":r.get::<_,bool>(3)?,
                        "subject":r.get::<_,String>(4)?,"sender":r.get::<_,String>(5)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(json!({"headers":list,"total":total,"offset":offset}));
        }
        let id = pages::safe_id(field(v, "id")?)?;
        if matches!(action, "review-info" | "review-draft" | "apply-review") {
            return self.review_draft(a, id, v);
        }
        if matches!(action, "publish-copy" | "check-copy") {
            return self.provider_copy(a, id, v);
        }
        if matches!(
            action,
            "dispatch" | "undo-send" | "check-send" | "cancel-series"
        ) {
            return self.submission(a, id, v);
        }
        let mut content = if matches!(
            action,
            "save" | "checkpoint" | "attach" | "attach-forward" | "queue"
        ) {
            Some(serde_json::from_value::<Text>(v["content"].clone()).map_err(invalid)?)
        } else {
            None
        };
        let parts = if action == "attach-forward" {
            let source = content
                .as_ref()
                .and_then(|text| text.forward.as_ref())
                .ok_or(Error::Invalid)?;
            self.forward_files(a, source)?
        } else {
            Vec::new()
        };
        // Acquire the write slot before reading the revision so a sync
        // commit cannot invalidate the read snapshot during a local save.
        let tx = if matches!(action, "checkpoint" | "save" | "discard") {
            rusqlite::Transaction::new_unchecked(
                &self.db,
                rusqlite::TransactionBehavior::Immediate,
            )?
        } else {
            self.db.unchecked_transaction()?
        };
        let state = self.submission_state(a, id)?;
        if action != "open" && state.is_some() {
            return Err(Error::Stale);
        }
        let existing = tx
            .query_row(
                "SELECT revision,saved,recovery FROM local_drafts WHERE a=? AND id=?",
                params![a, id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        let (revision, saved, recovery) = existing.unwrap_or_default();
        if revision == 0
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM receipts WHERE a=?1 AND draft_id=?2)
                    OR EXISTS(SELECT 1 FROM deleted_drafts WHERE a=?1 AND id=?2)",
                params![a, id],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(Error::Stale);
        }
        if v["revision"].as_i64() != Some(revision) {
            return Err(Error::Stale);
        }
        let next = revision.checked_add(1).ok_or(Error::Invalid)?;
        let mut added = None;
        match action {
            "open" => {
                let series: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM schedule_series WHERE a=? AND id=?)",
                    params![a, id],
                    |r| r.get(0),
                )?;
                let mut content: Value = serde_json::from_str(
                    recovery.as_ref().or(saved.as_ref()).ok_or(Error::Missing)?,
                )
                .map_err(storage)?;
                // Older clients could queue a message without recording the
                // identity in the draft. Only the frozen envelope is authoritative.
                if state.is_some() {
                    let sender: String = tx.query_row(
                        "SELECT json_extract(recipients,'$[0]') FROM submissions
                         WHERE a=? AND id=? AND revision=?",
                        params![a, id, revision],
                        |r| r.get(0),
                    )?;
                    content["identity"] = json!(sender);
                }
                let copy=tx.query_row("SELECT revision,remote IS NOT NULL AND NOT EXISTS(
                    SELECT 1 FROM draft_copy_conflicts c WHERE c.mid=d.mid)
                    FROM draft_copies d WHERE a=? AND id=?",params![a,id],|r|Ok(json!({"revision":r.get::<_,i64>(0)?,"confirmed":r.get::<_,bool>(1)?}))).optional()?;
                return Ok(
                    json!({"id":id,"revision":revision,"series":series,"copy":copy,"content":content,"submission":state,"scheduleAt":self.scheduled_at(a,id)?,"recovered":recovery.is_some()}),
                );
            }
            "delete" | "discard" if revision > 0 => {
                if action == "delete" || saved.is_none() {
                    // An explicit deletion retires the ID. Clearing a recovery
                    // checkpoint can leave the same empty editor open.
                    if action == "delete" {
                        tx.execute("INSERT INTO deleted_drafts VALUES(?,?)", params![a, id])?;
                    }
                    tx.execute(
                        "DELETE FROM local_drafts WHERE a=? AND id=?",
                        params![a, id],
                    )?;
                    tx.commit()?;
                    return Ok(json!({"id":id,"revision":0}));
                }
                tx.execute(
                    "UPDATE local_drafts SET recovery=NULL,revision=? WHERE a=? AND id=?",
                    params![next, a, id],
                )?;
            }
            "save" | "checkpoint" | "attach" | "attach-forward" | "queue" => {
                let mut text = content.take().ok_or(Error::Invalid)?;
                if action == "queue" && text.forward.is_some() {
                    return Err(Error::Invalid);
                }
                if action == "attach-forward" {
                    let source = text.forward.take().ok_or(Error::Invalid)?;
                    let start = text.files.len();
                    for (file, bytes) in source.files.iter().zip(parts) {
                        text.files
                            .push(store_file(&tx, a, id, field(file, "name")?, &bytes)?);
                    }
                    added = Some(json!(&text.files[start..]));
                }
                if !text.identity.is_empty()
                    && (text.identity.len() > 320
                        || text.identity.parse::<lettre::Address>().is_err())
                {
                    return Err(Error::Invalid);
                }
                if !matches!(text.format.as_str(), "plain" | "rich" | "markdown")
                    || text
                        .subject
                        .chars()
                        .chain(text.recipient.chars())
                        .chain(text.cc.chars())
                        .chain(text.bcc.chars())
                        .any(char::is_control)
                    || text.body.len() > 2 * 1024 * 1024
                {
                    return Err(Error::Invalid);
                }
                if action == "attach" {
                    let item = attach(&tx, a, id, Path::new(field(v, "path")?))?;
                    added = Some(json!(item));
                    text.files.push(item);
                }
                if revision == 0
                    && action == "save"
                    && !text.files.is_empty()
                    && let Some(source) = v["copyFrom"].as_str()
                {
                    for file in &text.files {
                        tx.execute("INSERT INTO draft_files SELECT a,?,token,name,data FROM draft_files WHERE a=? AND id=? AND token=?",params![id,a,source,file.token])?;
                    }
                }
                validate_files(&tx, a, id, &text.files)?;
                let data = serde_json::to_string(&text).map_err(invalid)?;
                let (saved, recovery) = if action == "save" || action == "queue" {
                    (Some(data), None)
                } else {
                    (saved, Some(data))
                };
                tx.execute("INSERT INTO local_drafts VALUES(?,?,?,?,?,unixepoch()) ON CONFLICT(a,id) DO UPDATE SET revision=excluded.revision,saved=excluded.saved,recovery=excluded.recovery,modified=excluded.modified",params![a,id,next,saved,recovery])?;
                if action == "queue" {
                    self.queue_series(a, id, next, v)?;
                }
            }
            _ => return Err(Error::Invalid),
        }
        // Keep both revisions until the user accepts or discards recovery.
        tx.execute("DELETE FROM draft_files WHERE a=?1 AND id=?2 AND token NOT IN (
            SELECT json_extract(value,'$.token') FROM local_drafts,json_each(saved,'$.files') WHERE a=?1 AND local_drafts.id=?2
            UNION SELECT json_extract(value,'$.token') FROM local_drafts,json_each(recovery,'$.files') WHERE a=?1 AND local_drafts.id=?2)",params![a,id])?;
        tx.commit()?;
        Ok(
            json!({"id":id,"revision":next,"added":added,"series":action=="queue" && v["repeatAt"].as_array().is_some_and(|dates| !dates.is_empty()),"undo":self.writing(a)?["undo"],"submission":if action=="queue"{Some(if v["scheduleAt"].is_null(){"queued"}else{"scheduled"})}else{None},"scheduleAt":v["scheduleAt"]}),
        )
    }
}

#[test]
fn encrypted_draft_survives_restart_and_rejects_conflicting_edits() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("mail.sqlite");
    let open = || Profile::open_keyed(&path, "test".into(), &[7; 32]).unwrap();
    let p = open();
    for a in ["a", "b"] {
        p.db.execute(
            "INSERT INTO accounts VALUES(?,'\"Gmail\"',?,'connected')",
            [a, a],
        )
        .unwrap();
    }
    let mut data = json!({"generation":p.generation("a").unwrap(),"action":"save","revision":0,"id":"unique","content":{"recipient":"user@example.invalid","subject":"Synthetic","body":"private draft fixture","format":"markdown"}});
    let mut initial = data.clone();
    p.draft("a", &data).unwrap();
    assert_eq!(p.draft("a", &data), Err(Error::Stale));
    assert_eq!(p.draft("b", &data), Err(Error::Stale));
    data["revision"] = json!(1);
    data["action"] = json!("checkpoint");
    data["content"]["body"] = json!("recovery");
    p.draft("a", &data).unwrap();
    drop(p);
    assert!(
        !String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("private draft fixture")
    );
    let p = open();
    data["revision"] = json!(2);
    data["action"] = json!("open");
    assert_eq!(p.draft("a", &data).unwrap()["content"]["body"], "recovery");
    assert_eq!(p.draft_count("b").unwrap(), 0);
    assert!(
        p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
            .is_err()
    );
    data["action"] = json!("discard");
    p.draft("a", &data).unwrap();
    data["revision"] = json!(3);
    data["action"] = json!("open");
    assert_eq!(
        p.draft("a", &data).unwrap()["content"]["body"],
        "private draft fixture"
    );
    data["action"] = json!("delete");
    p.draft("a", &data).unwrap();
    assert_eq!(p.draft("a", &data), Err(Error::Stale));
    drop(p);
    let p = open();
    assert_eq!(p.draft("a", &initial), Err(Error::Stale));
    initial["generation"] = json!(p.generation("b").unwrap());
    p.draft("b", &initial).unwrap();
    assert_eq!(p.draft_count("b").unwrap(), 1);
    assert_eq!(p.draft_count("a").unwrap(), 0);
}

impl Profile {
    pub(super) fn reply_context(
        &self,
        a: &str,
        id: &str,
    ) -> Result<(String, String, Option<String>)> {
        let (sender,reply,others,identity):(String,String,String,String)=self.db.query_row(
            "SELECT h.sender,coalesce(r.reply_to,''),coalesce(r.recipients,''),identity FROM headers h
             JOIN accounts ON alias=h.a LEFT JOIN reply_headers r ON h.a=r.a AND h.id=r.id WHERE h.a=? AND h.id=?",
             params![a,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        // Reply composition also works when dispatch is disabled. Exclude all
        // configured addresses for this account without requiring a send grant.
        let mut addresses = self.db.prepare(
            "SELECT address FROM senders WHERE a=?1 UNION ALL
             SELECT address FROM sender_aliases WHERE a=?1",
        )?;
        let mut own = std::collections::HashSet::from([identity.to_ascii_lowercase()]);
        let configured = addresses
            .query_map([a], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        own.extend(configured.iter().map(|s| s.to_ascii_lowercase()));
        let (to, cc) = targets(
            if reply.is_empty() { &sender } else { &reply },
            &others,
            own,
        );
        Ok((to, cc, reply_identity(&others, &configured)))
    }
}

// Never infer a sender from Reply-To or a display name. An ambiguous
// recipient list leaves the account default and manual selector in charge.
fn reply_identity(recipients: &str, configured: &[String]) -> Option<String> {
    if configured.len() < 2 || recipients.len() > 16384 || recipients.chars().any(char::is_control)
    {
        return None;
    }
    let parsed = mailparse::addrparse(recipients).ok()?;
    let mut matches = configured.iter().filter(|address| {
        parsed.iter().any(|entry| {
            matches!(entry, mailparse::MailAddr::Single(single)
            if address.eq_ignore_ascii_case(&single.addr))
        })
    });
    let found = matches.next()?;
    matches.next().is_none().then(|| found.clone())
}

#[test]
fn replies_choose_one_known_address_and_preserve_its_spelling() {
    let senders = [
        "lab@example.invalid".to_owned(),
        "Alias@example.invalid".to_owned(),
    ];
    let pick = |s| reply_identity(s, &senders);
    assert_eq!(
        pick("Team <alias@example.invalid>, ALIAS@example.invalid"),
        Some(senders[1].clone())
    );
    assert_eq!(pick("lab@example.invalid, alias@example.invalid"), None);
    assert_eq!(pick("Alias@example.invalid <other@example.invalid>"), None);
    assert_eq!(
        pick("alias@example.invalid\r\nBcc: other@example.invalid"),
        None
    );
    assert_eq!(pick(""), None);
}

fn targets(
    reply: &str,
    others: &str,
    mut seen: std::collections::HashSet<String>,
) -> (String, String) {
    let mut addresses = |s: &str| {
        if s.len() > 16384 || s.chars().any(char::is_control) {
            return String::new();
        }
        let Ok(parsed) = mailparse::addrparse(s) else {
            return String::new();
        };
        parsed
            .iter()
            .filter_map(|entry| match entry {
                mailparse::MailAddr::Single(single)
                    if !single.addr.contains([',', ';'])
                        && seen.insert(single.addr.to_ascii_lowercase()) =>
                {
                    Some(single.addr.as_str())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    (addresses(reply), addresses(others))
}

#[test]
fn reply_all_deduplicates_known_identity_and_rejects_header_injection() {
    let p = sync::fixtures::profile();
    p.db.execute(
        "UPDATE accounts SET identity='me@example.invalid' WHERE alias='a'",
        [],
    )
    .unwrap();
    let mut page = sync::fixtures::complete("fixture");
    p.pull("a", &mut page).unwrap();
    p.db.execute("UPDATE reply_headers SET reply_to='Team <team@example.invalid>', recipients='Me@example.invalid, Team@example.invalid, other@example.invalid'",[]).unwrap();
    assert_eq!(
        p.reply_context("a", "same").unwrap(),
        (
            "team@example.invalid".into(),
            "other@example.invalid".into(),
            None
        )
    );
    assert_eq!(
        targets(
            "x@example.invalid\r\nBcc: y@example.invalid",
            "",
            Default::default()
        ),
        ("".into(), "".into())
    );
}

#[test]
fn reply_all_excludes_only_the_receiving_accounts_senders() {
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("fixture"))
        .unwrap();
    p.db.execute_batch(
        "UPDATE accounts SET identity='login@example.invalid' WHERE alias='a';
         UPDATE accounts SET identity='other@example.invalid' WHERE alias='b';
         INSERT INTO edit_grants VALUES('a'),('b');
         INSERT INTO senders VALUES('a','primary@example.invalid',NULL,NULL),
                                   ('b','other@example.invalid',NULL,NULL);
         INSERT INTO sender_aliases VALUES('a','alias@example.invalid'),
                                          ('b','guest@example.invalid');
         UPDATE reply_headers SET reply_to='Alias@example.invalid, team@example.invalid',
            recipients='login@example.invalid, PRIMARY@example.invalid, guest@example.invalid, other@example.invalid'
            WHERE a='a';"
    ).unwrap();
    assert_eq!(
        p.reply_context("a", "same").unwrap(),
        (
            "team@example.invalid".into(),
            "guest@example.invalid, other@example.invalid".into(),
            Some("primary@example.invalid".into())
        )
    );
}

#[test]
fn combined_drafts_list_preserves_account_and_recovery_ownership() {
    let p = sync::fixtures::profile();
    for (account, action) in [("a", "save"), ("b", "checkpoint")] {
        let data = json!({"action":action,"generation":p.generation(account).unwrap(),
            "id":"shared","revision":0,"content":{"recipient":"","subject":account,
            "body":"never preview","format":"plain"}});
        p.draft(account, &data).unwrap();
        assert_eq!(p.draft("*", &data), Err(Error::Invalid));
    }
    let page = p.draft("*", &json!({"action":"list"})).unwrap();
    assert_eq!(page["total"], 2);
    assert!(!page.to_string().contains("never preview"));
    for row in page["headers"].as_array().unwrap() {
        let account = row["account"].as_str().unwrap();
        assert_eq!(row["generation"], p.generation(account).unwrap());
        assert_eq!(row["subject"], account);
        assert_eq!(row["recovered"], account == "b");
    }
}

#[test]
fn attachment_is_private_and_discard_restores_saved_bytes() {
    let p = sync::fixtures::profile();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("notes.txt");
    std::fs::write(&path, b"draft fixture").unwrap();
    let mut v = json!({"id":"one","revision":0,"action":"attach","generation":p.generation("a").unwrap(),"path":path,
        "content":{"recipient":"","subject":"File","body":"","format":"plain"}});
    let file = p.draft("a", &v).unwrap()["added"].clone();
    v["revision"] = json!(1);
    v["content"]["files"] = json!([file]);
    assert_eq!(p.draft("a", &v), Err(Error::Invalid));
    std::fs::remove_file(path).unwrap();
    v["action"] = json!("save");
    p.draft("a", &v).unwrap();
    v["content"]["files"] = json!([]);
    v["revision"] = json!(2);
    v["action"] = json!("checkpoint");
    p.draft("a", &v).unwrap();
    v["revision"] = json!(3);
    v["action"] = json!("discard");
    p.draft("a", &v).unwrap();
    assert_eq!(
        p.db.query_row("SELECT data FROM draft_files", [], |r| r
            .get::<_, Vec<u8>>(0))
            .unwrap(),
        b"draft fixture"
    );
    v["revision"] = json!(4);
    v["action"] = json!("delete");
    p.draft("a", &v).unwrap();
    assert_eq!(
        p.db.query_row("SELECT count(*) FROM draft_files", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn writing_settings_are_scoped_and_reject_stale_edits() {
    let p = sync::fixtures::profile();
    let mut v = json!({"generation":p.generation("a").unwrap(),"action":"writing","revision":0,"format":"markdown","undo":20,"warn":false,"afterSend":"day","template":"Dear {{recipient}}"});
    p.manage("a", &v).unwrap();
    v["signature"] = json!("Synthetic");
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    v["revision"] = json!(1);
    p.manage("a", &v).unwrap();
    assert_eq!(p.writing("a").unwrap()["template"], "Dear {{recipient}}");
    assert!(p.writing("b").unwrap()["template"].is_null());
    assert_eq!(p.writing("a").unwrap()["afterSend"], "day");
    assert!(p.writing("b").unwrap()["afterSend"].is_null());
    assert_eq!(p.writing("a").unwrap()["undo"], 20);
    assert_eq!(p.writing("a").unwrap()["signature"], "Synthetic");
    assert_eq!(p.writing("b").unwrap()["signature"], "");
}

#[test]
fn clearing_an_unsaved_checkpoint_keeps_the_editor_usable() {
    let p = sync::fixtures::profile();
    let mut v = json!({"action":"checkpoint","generation":p.generation("a").unwrap(),"id":"open","revision":0,
        "content":{"format":"plain","subject":"","recipient":"","body":"First"}});
    p.draft("a", &v).unwrap();
    v["action"] = json!("discard");
    v["revision"] = json!(1);
    assert_eq!(p.draft("a", &v).unwrap()["revision"], 0);
    v["action"] = json!("save");
    v["revision"] = json!(0);
    v["content"]["body"] = json!("Second");
    assert_eq!(p.draft("a", &v).unwrap()["revision"], 1);
}

#[test]
fn named_snippets_are_local_and_require_the_reviewed_text_to_remove() {
    let p = sync::fixtures::profile();
    let mut v = json!({"action":"snippet","generation":p.generation("a").unwrap(),"name":"thanks","body":"Hello {{recipient}}","remove":false});
    p.manage("a", &v).unwrap();
    assert_eq!(p.manage("b", &v), Err(Error::Stale));
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    assert_eq!(p.snippets("a").unwrap()[0]["name"], "thanks");
    assert!(p.snippets("b").unwrap().is_empty());
    v["remove"] = json!(true);
    v["body"] = json!("old");
    assert_eq!(p.manage("a", &v), Err(Error::Stale));
    v["body"] = json!("Hello {{recipient}}");
    p.manage("a", &v).unwrap();
    assert!(p.snippets("a").unwrap().is_empty());
}

#[test]
fn forwarding_requires_a_choice_and_copies_only_the_reviewed_account_files() {
    let p = sync::fixtures::profile();
    let files =
        json!([{"part":1,"name":"Proof.pdf","size":3},{"part":2,"name":"Map.txt","size":3}]);
    for a in ["a", "b"] {
        p.pull(a, &mut sync::fixtures::complete("Proofs")).unwrap();
        p.db.execute(
            "INSERT INTO manifests VALUES(?,'same',?,0)",
            params![a, files.to_string()],
        )
        .unwrap();
        p.db.execute(
            "INSERT INTO parts VALUES(?,'same',1,?)",
            params![a, a.as_bytes()],
        )
        .unwrap();
    }
    let generation = p.generation("a").unwrap();
    let mut v = json!({"id":"forward","revision":0,"generation":generation,"action":"checkpoint",
        "content":{"recipient":"lab@example.invalid","subject":"Fwd: Proofs","body":"Review","format":"plain",
          "forward":{"id":"same","generation":generation,"files":files}}});
    p.draft("a", &v).unwrap();
    v["revision"] = json!(1);
    v["action"] = json!("open");
    assert_eq!(
        p.draft("a", &v).unwrap()["content"]["forward"],
        v["content"]["forward"]
    );
    v["action"] = json!("queue");
    assert_eq!(p.draft("a", &v), Err(Error::Invalid));
    v["action"] = json!("attach-forward");
    v["content"]["forward"]["generation"] = json!("old");
    assert_eq!(p.draft("a", &v), Err(Error::Stale));
    v["content"]["forward"]["generation"] = json!(generation);
    v["content"]["forward"]["files"][0]["name"] = json!("other");
    assert_eq!(p.draft("a", &v), Err(Error::Missing));
    v["content"]["forward"]["files"] = files;
    assert!(p.draft("a", &v).is_err());
    assert_eq!(
        p.db.query_row("SELECT count(*) FROM draft_files", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    p.db.execute(
        "INSERT INTO parts VALUES('a','same',2,?)",
        [b"map".as_slice()],
    )
    .unwrap();
    let result = p.draft("a", &v).unwrap();
    assert_eq!(result["added"][0]["name"], "Proof.pdf");
    assert_eq!(result["added"][1]["name"], "Map.txt");
    assert_eq!(p.draft("a", &v), Err(Error::Stale));
    p.db.execute("DELETE FROM parts", []).unwrap();
    v["revision"] = json!(2);
    v["action"] = json!("open");
    let reopened = p.draft("a", &v).unwrap();
    assert!(reopened["content"].get("forward").is_none());
    assert_eq!(reopened["content"]["files"], result["added"]);
    assert_eq!(
        p.db.query_row(
            "SELECT data FROM draft_files WHERE name='Proof.pdf'",
            [],
            |r| r.get::<_, Vec<u8>>(0)
        )
        .unwrap(),
        b"a"
    );
}
