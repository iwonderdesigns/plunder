//! A cached text part without a current result is a durable job. Failed
//! results are recorded as NULL until an explicit retry or version change.
use crate::Store;
use plunder_domain::{AccountId, MessageKey};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

pub struct Document {
    pub key: MessageKey,
    pub pdf: bool,
    pub data: Vec<u8>,
    revision: u32,
    part: u32,
}
const VERSION: i32 = 1;
const ERROR: &str = "cannot access document index";

fn candidates(name: &str) -> String {
    format!(
        " FROM {name}_attachment_cache c JOIN {name}_headers h ON h.id=c.message
      LEFT JOIN {name}_document_text d ON d.message=c.message AND d.part=c.part
        AND d.revision=c.revision AND d.extractor=?1
      WHERE lower(substr(json_extract(CAST(h.data AS TEXT),'$.attachment'),-4)) IN ('.txt','.pdf')"
    )
}

impl Store {
    pub fn next_document(&self) -> Result<Option<Document>, &'static str> {
        let db = &self.database.connection;
        if db
            .query_row("SELECT paused FROM search_options", [], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(|_| ERROR)?
        {
            return Ok(None);
        }
        for account_id in [AccountId::Work, AccountId::Personal] {
            let sql=format!("SELECT c.message,c.revision,c.part,c.data,json_extract(CAST(h.data AS TEXT),'$.attachment')
                 {} AND d.message IS NULL LIMIT 1",candidates(account_id.as_str()));
            if let Some(job) = db
                .query_row(&sql, [VERSION], |r| {
                    Ok(Document {
                        key: MessageKey {
                            account_id,
                            id: r.get(0)?,
                        },
                        revision: r.get(1)?,
                        part: r.get(2)?,
                        data: r.get(3)?,
                        pdf: r.get::<_, String>(4)?.to_lowercase().ends_with(".pdf"),
                    })
                })
                .optional()
                .map_err(|_| ERROR)?
            {
                return Ok(Some(job));
            }
        }
        Ok(None)
    }

    // Match the source bytes as well as the part identity. A late result
    // cannot resurrect an evicted part or overwrite a replacement.
    pub fn finish_document(
        &self,
        job: &Document,
        text: Option<&str>,
    ) -> Result<bool, &'static str> {
        let name = job.key.account_id.as_str();
        let sql = format!(
            "INSERT OR REPLACE INTO {name}_document_text
            SELECT message,part,revision,?1,?2 FROM {name}_attachment_cache
            WHERE message=?3 AND part=?4 AND revision=?5 AND data=?6
            AND (SELECT paused FROM search_options)=0"
        );
        self.database
            .connection
            .execute(
                &sql,
                (
                    VERSION,
                    text.filter(|s| s.len() <= 262144),
                    job.key.id,
                    job.part,
                    job.revision,
                    &job.data,
                ),
            )
            .map(|count| count == 1)
            .map_err(|_| ERROR)
    }

    pub(super) fn index_status(&self) -> Result<Value, &'static str> {
        let db = &self.database.connection;
        let paused: bool = db
            .query_row("SELECT paused FROM search_options", [], |r| r.get(0))
            .map_err(|_| ERROR)?;
        let mut counts = [0usize; 3];
        for name in ["work", "personal"] {
            let sql = format!(
                "SELECT count(*)-count(d.message),count(d.content),count(d.message)-count(d.content) {}",
                candidates(name)
            );
            let row = db
                .query_row(&sql, [VERSION], |r| {
                    Ok([r.get::<_, usize>(0)?, r.get(1)?, r.get(2)?])
                })
                .map_err(|_| ERROR)?;
            for (total, n) in counts.iter_mut().zip(row) {
                *total += n;
            }
        }
        Ok(json!({"paused":paused,"pending":counts[0],"indexed":counts[1],"failed":counts[2]}))
    }
}
