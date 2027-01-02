//! Group only operations with the same semantics. Journal the entire
//! dispatch before sending it. After a transport error only readback is safe.
use super::*;
use std::collections::{HashMap, HashSet};

impl<T: io::Read + io::Write> Session<T> {
    pub(super) fn group_flags(&mut self, ids: &[&str]) -> Result<HashMap<String, Flags>> {
        let mut out = HashMap::new();
        match self {
            Self::Gmail(w) => {
                for (&id, row) in ids.iter().zip(w.messages(ids, false)?) {
                    if let Some(row) = row {
                        out.insert(id.to_owned(), Flags::gmail(&row)?);
                    }
                }
            }
            Self::Jmap(w, url, a) => {
                let v = w.call(
                    url,
                    a,
                    "Email/get",
                    json!({"ids":ids,"properties":["id","keywords","mailboxIds"]}),
                )?;
                let state = field(&v, "state")?;
                for m in v["list"].as_array().ok_or(Error::Invalid)? {
                    let id = field(m, "id")?;
                    if !ids.contains(&id) || out.contains_key(id) || !m["keywords"].is_object() {
                        return Err(Error::Invalid);
                    }
                    out.insert(
                        id.into(),
                        Flags {
                            unread: m["keywords"]["$seen"] != true,
                            starred: m["keywords"]["$flagged"] == true,
                            state: state.into(),
                            labels: m["mailboxIds"]
                                .as_object()
                                .ok_or(Error::Invalid)?
                                .keys()
                                .cloned()
                                .collect(),
                        },
                    );
                }
            }
            Self::Imap(c, epoch, folder, ..) => {
                let set = uid_set(ids, folder, *epoch)?;
                connections::count("flags", 1);
                let rows = c.uid_fetch(set, "(UID FLAGS)").map_err(offline)?;
                for r in rows.iter() {
                    let Some(uid) = r.uid else { continue };
                    let id = format!("{}-{uid}", pages::imap_prefix(folder, *epoch));
                    if ids.contains(&id.as_str()) {
                        let (unread, starred) = pages::imap_flags(r.flags());
                        out.insert(
                            id,
                            Flags {
                                unread,
                                starred,
                                labels: vec![folder.clone()],
                                ..Default::default()
                            },
                        );
                    }
                }
            }
        }
        Ok(out)
    }

    pub(super) fn batch_edits(
        &mut self,
        p: &Profile,
        a: &str,
        jobs: &[Job],
        source: Source,
    ) -> Result<bool> {
        if jobs.len() < 2 || jobs.iter().any(|j| j.1 != jobs[0].1) {
            return Ok(false);
        }
        let action = &jobs[0].1;
        let size = match self {
            Self::Gmail(_) if action.gmail().0 == "modify" => 50,
            Self::Jmap(w, ..) => w.limits.get.min(w.limits.set),
            Self::Imap(..) if action.flag().is_ok() => 100,
            _ => return Ok(false),
        };
        let mut count = 0;
        let mut confirmed = |index: usize| {
            count += 1;
            if matches!(source, Source::User) {
                eprintln!("{}", json!({"updated":count,"index":index}));
            }
        };
        let mut offset = 0;
        while offset < jobs.len() {
            let start = offset;
            let prefix = jobs[start].0.split_once('-').map(|p| p.0);
            while offset < jobs.len()
                && offset - start < size
                && (!matches!(self, Self::Imap(..))
                    || jobs[offset].0.split_once('-').map(|p| p.0) == prefix)
            {
                offset += 1
            }
            let group = &jobs[start..offset];
            self.select_message(&group[0].0, true)?;
            let ids = group
                .iter()
                .map(|job| safe_id(&job.0))
                .collect::<Result<Vec<_>>>()?;
            let before = self.group_flags(&ids)?;
            let slot = p.view_slot(a, source, &ids)?;
            let mut changed = Vec::new();
            for (index, (id, act, request)) in group.iter().enumerate() {
                let flags = before.get(id).ok_or(Error::Stale)?;
                if p.validate_edit(a, id, act, request, flags)? {
                    changed.push(start + index)
                } else {
                    confirmed(start + index)
                }
            }
            if changed.is_empty() {
                continue;
            }
            if matches!(self, Self::Gmail(_)) && changed.len() <= 10 {
                drop(slot);
                for i in changed {
                    let (id, act, request) = &jobs[i];
                    let slot = p.view_slot(a, source, &[id])?;
                    let tx = rusqlite::Transaction::new_unchecked(
                        &p.db,
                        rusqlite::TransactionBehavior::Immediate,
                    )?;
                    let seq = p.journal_edit(a, id, request, source)?;
                    tx.commit()?;
                    drop(slot);
                    let (_, result) = self.verified_change(id, act, &before[id])?;
                    let after = match result {
                        Some(v) => v,
                        None => self.flags(id)?,
                    };
                    p.confirm_edit(a, (id, act, request), &before[id], seq, after)?;
                    confirmed(i);
                }
                continue;
            }
            let ids = changed
                .iter()
                .map(|&i| jobs[i].0.as_str())
                .collect::<Vec<_>>();
            let tx = rusqlite::Transaction::new_unchecked(
                &p.db,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let seqs = changed
                .iter()
                .map(|&i| p.journal_edit(a, &jobs[i].0, &jobs[i].2, source))
                .collect::<Result<Vec<_>>>()?;
            tx.commit()?;
            drop(slot);
            let mut rejected = HashSet::new();
            match self {
                Self::Gmail(w) => w.batch_modify(&ids, action.gmail().1)?,
                Self::Jmap(w, url, account) => {
                    let state = &before[ids[0]].state;
                    let mut args = json!({"ifInState":state,"update":{}});
                    for &id in &ids {
                        args["update"][id] = action.jmap(id, state)?["update"][id].take();
                    }
                    let response = w.set_email(url, account, args)?;
                    for &id in &ids {
                        if response["updated"].get(id).is_none()
                            || response["notUpdated"].get(id).is_some()
                        {
                            rejected.insert(id);
                        }
                    }
                }
                Self::Imap(c, epoch, folder, ..) => {
                    let (_, flag, add) = action.flag()?;
                    let op = if add { "+" } else { "-" };
                    connections::count("store", 1);
                    c.uid_store(
                        uid_set(&ids, folder, *epoch)?,
                        format!("{op}FLAGS.SILENT ({flag})"),
                    )
                    .map_err(offline)?;
                }
            }
            let mut after = self.group_flags(&ids)?;
            let mut failed = false;
            for (i, seq) in changed.into_iter().zip(seqs) {
                let (id, act, request) = &jobs[i];
                let Some(result) = after.remove(id) else {
                    failed = true;
                    continue;
                };
                if rejected.contains(id.as_str()) {
                    p.save_flags(a, id, &result, None, Some((seq, false)), None)?;
                    failed = true;
                    continue;
                }
                match p.confirm_edit(a, (id, act, request), &before[id], seq, result) {
                    Ok(()) => confirmed(i),
                    Err(Error::Stale) => failed = true,
                    Err(e) => return Err(e),
                }
            }
            if failed {
                return Err(Error::Stale);
            }
        }
        Ok(true)
    }
}
fn uid_set(ids: &[&str], folder: &str, epoch: u32) -> Result<String> {
    Ok(ids
        .iter()
        .map(|id| pages::imap_uid(id, folder, epoch).map(|uid| uid.to_string()))
        .collect::<Result<Vec<_>>>()?
        .join(","))
}
