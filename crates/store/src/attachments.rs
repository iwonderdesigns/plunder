//! Only replaceable inbound parts enter this cache. A single SQLCipher
//! statement publishes both the bytes and their identity, even on retry.
use crate::Store;
use plunder_domain::Folder;
use plunder_mail::Attachment;
use rusqlite::OptionalExtension;

const ERROR: &str = "cannot access attachment cache";

impl Store {
    fn cache_table(&self, part: Attachment) -> Result<String, &'static str> {
        let row = self
            .mailbox
            .messages()
            .iter()
            .find(|m| m.key == part.message)
            .ok_or("unknown message ID")?;
        let home = row.origin.unwrap_or(row.folder);
        if home != Folder::Inbox
            || row.attachment.is_empty()
            || row.content_revision != part.revision
        {
            return Err("attachment unavailable");
        }
        Ok(format!(
            "{}_attachment_cache",
            part.message.account_id.as_str()
        ))
    }

    pub fn attachment_cached(&self, part: Attachment) -> Result<bool, &'static str> {
        let table = self.cache_table(part)?;
        self.database
            .connection
            .query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM {table}
                      WHERE message=?1 AND part=?2 AND revision=?3 AND length(data)=?4)"
                ),
                (part.message.id, part.part, part.revision, part.size),
                |r| r.get(0),
            )
            .map_err(|_| ERROR)
    }

    pub fn cached_attachment(&self, part: Attachment) -> Result<Option<Vec<u8>>, &'static str> {
        let table = self.cache_table(part)?;
        self.database
            .connection
            .query_row(
                &format!(
                    "SELECT data FROM {table}
                      WHERE message=?1 AND part=?2 AND revision=?3 AND length(data)=?4"
                ),
                (part.message.id, part.part, part.revision, part.size),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| ERROR)
    }

    pub fn cache_attachment(&self, part: Attachment, data: &[u8]) -> Result<(), &'static str> {
        let table = self.cache_table(part)?;
        if data.is_empty() || data.len() != part.size || data.len() > 1024 * 1024 {
            return Err("invalid sample attachment size");
        }
        self.database
            .connection
            .execute(
                &format!(
                    "INSERT INTO {table}(message,part,revision,data) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(message,part) DO UPDATE SET revision=excluded.revision,data=excluded.data"
                ),
                (part.message.id, part.part, part.revision, data),
            )
            .map_err(|_| ERROR)?;
        Ok(())
    }

    pub fn evict_attachment(&self, part: Attachment) -> Result<(), &'static str> {
        let table = self.cache_table(part)?;
        self.database
            .connection
            .execute(
                &format!("DELETE FROM {table} WHERE message=?1 AND part=?2 AND revision=?3"),
                (part.message.id, part.part, part.revision),
            )
            .map_err(|_| ERROR)?;
        Ok(())
    }
}
