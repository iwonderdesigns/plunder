//! Optional filing for SMTP providers that do not store sent mail themselves.
//! This path never submits SMTP and never addresses the private envelope.
use super::*;

impl Profile {
    pub(crate) fn configure_filing(&self, a: &str, v: &Value) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        if v["enabled"].as_bool().ok_or(Error::Invalid)? {
            let sender = self.sender(a)?.ok_or(Error::Authorization)?;
            if !matches!(self.account(a)?, Some((Config::Imap { .. }, _, _))) {
                return Err(Error::Authorization);
            }
            if sender != field(v, "sender")? {
                return Err(Error::Stale);
            }
            tx.execute(
                "INSERT OR IGNORE INTO imap_filing VALUES(?,?)",
                params![a, self.generation(a)?],
            )?;
        } else {
            // Cascades to outstanding work only. Local copies remain intact.
            tx.execute("DELETE FROM imap_filing WHERE a=?", [a])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn filing_status(&self, a: &str) -> Result<Value> {
        Ok(self
            .db
            .query_row(
                "SELECT count(j.mid),count(CASE WHEN j.state='verify' THEN 1 END)
             FROM imap_filing f JOIN connections USING(a,generation)
             LEFT JOIN sent_jobs j USING(a) WHERE f.a=? GROUP BY f.a",
                [a],
                |r| Ok(json!({"pending":r.get::<_,i64>(0)?, "unconfirmed":r.get::<_,i64>(1)?})),
            )
            .optional()?
            .unwrap_or(Value::Null))
    }

    // Process at most one due copy per sync. Never hold a transaction while
    // waiting on the server. Save evidence of absence before a later check.
    pub(crate) fn file_sent<T: Read + Write>(
        &self,
        a: &str,
        client: &mut imap::Session<T>,
    ) -> Result<()> {
        if !submission::enabled() {
            return Ok(());
        }
        let next = self
            .db
            .query_row(
                "SELECT mid,state,folder,epoch,generation FROM sent_jobs
             JOIN imap_filing USING(a) JOIN connections USING(a,generation)
             WHERE a=? AND due<=unixepoch() ORDER BY due LIMIT 1",
                [a],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<u32>>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((mid, state, folder, epoch, generation)) = next else {
            return Ok(());
        };
        if !self.writable(a)? {
            return Ok(());
        }
        match lookup(client, &mid)? {
            Lookup::Found(_) => (),
            Lookup::Missing { folder, epoch } if state == "pending" => {
                self.db.execute(
                    "UPDATE sent_jobs SET state='absent',folder=?,epoch=?,due=unixepoch()+60
                    WHERE a=? AND mid=? AND state='pending'",
                    params![folder, epoch, a, mid],
                )?;
                return Ok(());
            }
            Lookup::Missing {
                folder: current,
                epoch: validity,
            } if state == "absent"
                && folder.as_ref() == Some(&current)
                && epoch == Some(validity) =>
            {
                let (raw, accepted): (Vec<u8>, i64) = self.db.query_row(
                    "SELECT raw,accepted FROM smtp_copies JOIN receipts USING(a,mid)
                     WHERE a=? AND mid=?",
                    params![a, mid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let date = chrono::DateTime::from_timestamp(accepted, 0)
                    .ok_or(Error::Storage)?
                    .fixed_offset();
                // Commit before APPEND. After a crash or lost acknowledgement,
                // only a read-only search can complete this job.
                let claimed = self.db.execute(
                    "UPDATE sent_jobs SET state='verify',due=unixepoch()+60
                    WHERE a=? AND mid=? AND state='absent' AND folder=? AND epoch=? AND due<=unixepoch()
                    AND EXISTS(SELECT 1 FROM imap_filing JOIN connections USING(a,generation)
                        JOIN accounts ON alias=a JOIN edit_grants USING(a)
                        WHERE a=? AND generation=? AND status NOT IN ('revoked','disconnected'))",
                    params![a, mid, current, validity, a, generation],
                )?;
                if claimed != 1 {
                    return Err(Error::Stale);
                }
                let result = client
                    .append(&current, &raw)
                    .flag(imap::types::Flag::Seen)
                    .internal_date(date)
                    .finish();
                match result {
                    Ok(_) => (),
                    // A refusal before or after the literal leaves the copy
                    // unconfirmed. Inbox sync has already succeeded.
                    Err(imap::Error::Append | imap::Error::No(_) | imap::Error::Bad(_)) => {
                        return Ok(());
                    }
                    Err(_) => return Err(Error::Offline),
                }
            }
            _ => {
                // Never infer absence from conflicting evidence, a changed
                // folder or an empty search following an attempted upload.
                self.db.execute(
                    "UPDATE sent_jobs SET state='verify',due=unixepoch()+3600 WHERE a=? AND mid=?",
                    params![a, mid],
                )?;
                return Ok(());
            }
        }
        self.db
            .execute("DELETE FROM sent_jobs WHERE a=? AND mid=?", params![a, mid])?;
        Ok(())
    }
}
