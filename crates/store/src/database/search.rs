//! Each account's FTS rowid is the message's globally ordered rank. This
//! permits bounded descending seeks even when every message matches.
use super::{Database, records::ACCOUNTS, storage_error, unavailable};
use plunder_domain::{Account, MessageKey};
use plunder_mail::Message;
use rusqlite::Transaction;
use std::io;

const PAGE: usize = 50;

pub(super) fn create(tx: &Transaction<'_>, repair: bool) -> io::Result<()> {
    for account in ACCOUNTS {
        let name = account.as_str();
        if repair {
            let exists: bool = tx
                .query_row(
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='{name}_search')"
                    ),
                    [],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if exists {
                tx.prepare(&format!(
                    "SELECT sender,address,subject,body,attachment,label FROM {name}_search LIMIT 0"
                ))
                .map_err(storage_error)?;
                continue;
            }
        }
        tx.execute_batch(&format!(
            "CREATE VIRTUAL TABLE {name}_search USING fts5(
                sender,address,subject,body,attachment,label,
                tokenize='trigram case_sensitive 1');"
        ))
        .map_err(storage_error)?;
        let mut stmt = tx
            .prepare(&format!(
                "SELECT rank,data FROM {name}_messages ORDER BY rank"
            ))
            .map_err(storage_error)?;
        let mut rows = stmt.query([]).map_err(storage_error)?;
        while let Some(row) = rows.next().map_err(storage_error)? {
            let bytes: Vec<u8> = row.get(1).map_err(storage_error)?;
            let message: Message = serde_json::from_slice(&bytes).map_err(unavailable)?;
            if message.key.account_id != account {
                return Err(io::Error::other("inconsistent search account"));
            }
            index(tx, &message, row.get(0).map_err(storage_error)?)?;
        }
    }
    Ok(())
}

pub(super) fn index(tx: &Transaction<'_>, m: &Message, rank: i64) -> io::Result<()> {
    let name = m.key.account_id.as_str();
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO {name}_search(rowid,sender,address,subject,body,attachment,label)
         VALUES(?1,?2,?3,?4,?5,?6,?7)"
    ))
    .map_err(storage_error)?
    .execute((
        rank,
        m.sender.to_lowercase(),
        m.address.to_lowercase(),
        m.subject.to_lowercase(),
        m.body.to_lowercase(),
        m.attachment.to_lowercase(),
        m.label.to_lowercase(),
    ))
    .map_err(storage_error)?;
    Ok(())
}

impl Database {
    pub(crate) fn search(
        &self,
        accounts: &[Account],
        revision: u32,
        cursor: usize,
        query: &str,
    ) -> io::Result<(Vec<MessageKey>, Option<usize>)> {
        // v5 clients follow increasing numeric continuations and restart on
        // revision changes. Measure distance from just above the newest rank.
        let top = i64::from(revision) + 1;
        let upper = top - i64::try_from(cursor).unwrap_or(i64::MAX);
        let wanted = query.to_lowercase();
        // Never expose FTS operators. Fall back to literal comparisons for
        // short text and inputs unsuitable for a bounded FTS phrase.
        let phrase =
            (wanted.chars().nth(2).is_some() && wanted.len() <= 1024 && !wanted.contains('\0'))
                .then(|| format!("\"{}\"", wanted.replace('"', "\"\"")));
        let mut hits = Vec::new();
        for account in accounts {
            let name = account.account_id.as_str();
            let (sql, term) = if account.name.to_lowercase().contains(&wanted) {
                // Renaming an account shouldn't reindex all its messages.
                (
                    format!(
                        "SELECT rank,id FROM {name}_messages WHERE rank<?1 ORDER BY rank DESC LIMIT ?2"
                    ),
                    None,
                )
            } else {
                let phrase_match = format!("{name}_search MATCH ?3");
                let (predicate, term) = match &phrase {
                    Some(text) => (phrase_match.as_str(), text),
                    None => (
                        "instr(sender,?3) OR instr(address,?3) OR instr(subject,?3)
                        OR instr(body,?3) OR instr(attachment,?3) OR instr(label,?3)",
                        &wanted,
                    ),
                };
                (
                    format!(
                        "SELECT f.rowid,(SELECT id FROM {name}_messages WHERE rank=f.rowid)
                    FROM {name}_search f WHERE f.rowid<?1 AND ({predicate})
                    ORDER BY f.rowid DESC LIMIT ?2"
                    ),
                    Some(term),
                )
            };
            let mut stmt = self
                .connection
                .prepare_cached(&sql)
                .map_err(storage_error)?;
            let mut rows = match term {
                Some(term) => stmt.query((upper, PAGE + 1, term)),
                None => stmt.query((upper, PAGE + 1)),
            }
            .map_err(storage_error)?;
            while let Some(row) = rows.next().map_err(storage_error)? {
                let rank: i64 = row.get(0).map_err(storage_error)?;
                hits.push((
                    rank,
                    MessageKey {
                        account_id: account.account_id,
                        id: row.get(1).map_err(storage_error)?,
                    },
                ));
            }
        }
        hits.sort_unstable_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        let next = (hits.len() > PAGE).then(|| (top - hits[PAGE - 1].0) as usize);
        Ok((
            hits.into_iter().take(PAGE).map(|(_, key)| key).collect(),
            next,
        ))
    }
}
