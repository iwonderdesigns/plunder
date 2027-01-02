//! Keep list data separate from body and conversation blobs. Rank lives
//! only in messages, whose unique rank index also covers the integer rowid.
use super::{Database, records::ACCOUNTS, storage_error, unavailable};
use crate::header;
use plunder_mail::Message;
use rusqlite::Transaction;
use serde_json::Value;
use std::io;

pub(super) fn create(tx: &Transaction<'_>) -> io::Result<()> {
    for account in ACCOUNTS {
        let name = account.as_str();
        tx.execute_batch(&format!(
            "CREATE TABLE {name}_headers (
                id INTEGER PRIMARY KEY REFERENCES {name}_messages(id) ON DELETE CASCADE,
                data BLOB NOT NULL);"
        ))
        .map_err(storage_error)?;
        let mut stmt = tx
            .prepare(&format!("SELECT id,data FROM {name}_messages"))
            .map_err(storage_error)?;
        let mut rows = stmt.query([]).map_err(storage_error)?;
        while let Some(row) = rows.next().map_err(storage_error)? {
            let bytes: Vec<u8> = row.get(1).map_err(storage_error)?;
            let message: Message = serde_json::from_slice(&bytes).map_err(unavailable)?;
            if message.key.account_id != account
                || message.key.id != row.get::<_, u32>(0).map_err(storage_error)?
            {
                return Err(io::Error::other("inconsistent header identity"));
            }
            write(tx, &message)?;
        }
    }
    Ok(())
}

pub(super) fn write(tx: &Transaction<'_>, row: &Message) -> io::Result<()> {
    let name = row.key.account_id.as_str();
    tx.prepare_cached(&format!(
        "INSERT INTO {name}_headers(id,data) VALUES(?1,?2)
         ON CONFLICT(id) DO UPDATE SET data=excluded.data"
    ))
    .map_err(storage_error)?
    .execute((
        row.key.id,
        serde_json::to_vec(&header(row)).map_err(unavailable)?,
    ))
    .map_err(storage_error)?;
    Ok(())
}

// Translate the v5 offset to a key in the current revision, then seek
// directly into both rank indexes. Never walk all earlier rows for a deep page.
const PAGE: &str = "
    SELECT rank, (SELECT data FROM work_headers WHERE id=w.id) FROM work_messages w WHERE rank<=?1
    UNION ALL
    SELECT rank, (SELECT data FROM personal_headers WHERE id=p.id) FROM personal_messages p WHERE rank<=?1
    ORDER BY rank DESC LIMIT ?2";

fn decode(bytes: &[u8], current: &Message) -> io::Result<Value> {
    let mut item: Message = serde_json::from_slice(bytes).map_err(unavailable)?;
    if item.key != current.key {
        return Err(io::Error::other("unexpected header identity"));
    }
    // Account renames do not rewrite each message.
    item.account.clone_from(&current.account);
    Ok(header(&item))
}

impl Database {
    // Filtered positions can be non-contiguous in both accounts.
    pub(crate) fn header_at(&self, current: &Message) -> io::Result<Value> {
        let name = current.key.account_id.as_str();
        let bytes: Vec<u8> = self
            .connection
            .prepare_cached(&format!("SELECT data FROM {name}_headers WHERE id=?1"))
            .map_err(storage_error)?
            .query_row([current.key.id], |r| r.get(0))
            .map_err(storage_error)?;
        decode(&bytes, current)
    }

    pub(crate) fn headers(&self, expected: &[Message]) -> io::Result<Value> {
        let mut page = Vec::with_capacity(expected.len());
        let Some(first) = expected.first() else {
            return Ok(Value::Array(page));
        };
        let name = first.key.account_id.as_str();
        let rank: i64 = self
            .connection
            .prepare_cached(&format!("SELECT rank FROM {name}_messages WHERE id=?1"))
            .map_err(storage_error)?
            .query_row([first.key.id], |row| row.get(0))
            .map_err(storage_error)?;
        let mut stmt = self
            .connection
            .prepare_cached(PAGE)
            .map_err(storage_error)?;
        let mut rows = stmt.query((rank, expected.len())).map_err(storage_error)?;
        for current in expected {
            let row = rows
                .next()
                .map_err(storage_error)?
                .ok_or_else(|| io::Error::other("missing header"))?;
            let bytes: Vec<u8> = row.get(1).map_err(storage_error)?;
            page.push(decode(&bytes, current)?);
        }
        Ok(Value::Array(page))
    }
}

#[test]
fn page_seeks_both_rank_indexes_without_sorting_or_fetching_message_data() {
    let store = crate::Store::disposable(vec![], Default::default(), 65536).unwrap();
    let mut stmt = store
        .database
        .connection
        .prepare(&format!("EXPLAIN QUERY PLAN {PAGE}"))
        .unwrap();
    let plan = stmt
        .query_map((0, 8), |row| row.get::<_, String>(3))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        plan.iter()
            .filter(|s| s.contains("COVERING INDEX") && s.contains("rank<"))
            .count(),
        2,
        "{plan:?}"
    );
    assert!(!plan.iter().any(|s| s.contains("TEMP B-TREE")), "{plan:?}");
}
