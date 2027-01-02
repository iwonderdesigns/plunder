//! The fake provider's receipt commits independently of local acceptance.
//! This makes a lost response and a crash after submission distinguishable
//! from a known rejection, without ever opening a network connection.
use super::{Message, Store};
use plunder_domain::{Folder, Outbox, Simulation};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::{Value, json};
use std::io;

type Result<T> = std::result::Result<T, &'static str>;
const FAILED: &str = "cannot access encrypted outbox";
const STALE: &str = "outbox operation unavailable in this state";

pub(super) fn guard_write(
    tx: &Transaction<'_>,
    row: &Message,
    accepted: Option<&str>,
) -> io::Result<()> {
    let key = (row.key.account_id.as_str(), row.key.id);
    if let Some(id) = accepted {
        let changed = tx
            .execute(
                "UPDATE outbox SET state='accepted',snapshot=NULL
             WHERE id=?1 AND account=?2 AND draft=?3 AND revision=?4
               AND state IN ('dispatching','uncertain')",
                (id, key.0, key.1, row.content_revision),
            )
            .map_err(super::database::unavailable)?;
        let event = tx
            .execute(
                "INSERT INTO sample_after_send SELECT id,remote FROM fake_receipts WHERE id=?1",
                [id],
            )
            .map_err(super::database::unavailable)?;
        if changed != 1 || event != 1 || row.folder != Folder::Sent {
            return Err(io::Error::other(STALE));
        }
    } else {
        let locked: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM outbox WHERE account=?1 AND draft=?2
             AND state NOT IN ('accepted','canceled','superseded') AND (revision<>?3 OR ?4))",
                (
                    key.0,
                    key.1,
                    row.content_revision,
                    row.folder != Folder::Drafts,
                ),
                |r| r.get(0),
            )
            .map_err(super::database::unavailable)?;
        if locked {
            return Err(io::Error::other("draft is pending"));
        }
    }
    Ok(())
}

fn valid_address(address: &str) -> bool {
    address.len() <= 320
        && address.split_once('@').is_some_and(|(local, host)| {
            !local.is_empty() && !host.is_empty() && !host.contains('@')
        })
        && !address
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || ",;<>".contains(c))
}

fn validate(draft: &Message) -> Result<()> {
    if draft.folder != Folder::Drafts
        || !valid_address(&draft.address)
        || draft.subject.contains(['\r', '\n', '\0'])
        || draft
            .envelope
            .as_ref()
            .is_some_and(|e| e.cc.iter().any(|a| !valid_address(a)))
        || (!draft.attachment.is_empty()
            && draft.envelope.as_ref().is_none_or(|e| e.files.is_empty()))
    {
        return Err("expected a saved draft with valid recipients and attachments");
    }
    Ok(())
}

impl Store {
    pub fn outbox(&mut self, action: Outbox, now: i64) -> Result<Value> {
        let db = &self.database.connection;
        let id = match action {
            Outbox::List => {
                let mut stmt = db.prepare(
                    "SELECT id FROM outbox WHERE state NOT IN ('accepted','canceled','superseded')
                     ORDER BY rowid"
                ).map_err(|_| FAILED)?;
                let ids = stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|_| FAILED)?;
                return ids
                    .map(|id| self.status(&id.map_err(|_| FAILED)?))
                    .collect();
            }
            Outbox::Queue {
                scheduled,
                allow_missing,
                target,
                revision,
                simulation,
            } => {
                let draft = self
                    .mailbox
                    .messages()
                    .iter()
                    .find(|m| m.key == target && m.content_revision == revision)
                    .ok_or("draft changed")?;
                validate(draft)?;
                let needs_file = draft
                    .body
                    .lines()
                    .filter(|line| !line.starts_with('>'))
                    .any(|line| {
                        line.split(|c: char| !c.is_alphabetic()).any(|word| {
                            matches!(
                                word.to_ascii_lowercase().as_str(),
                                "attached" | "attachment" | "enclosed"
                            )
                        })
                    });
                if needs_file && draft.attachment.is_empty() && !allow_missing {
                    return Err(
                        "attachment mentioned but missing, review the draft or pass --allow-missing",
                    );
                }
                let delay = i64::from(self.mailbox.sending(target.account_id).undo_seconds) * 1000;
                if scheduled.is_some_and(|due| due <= now) {
                    return Err("schedule must be in the future");
                }
                let due = scheduled.unwrap_or(now.saturating_add(delay));
                db.query_row(
                    "INSERT INTO outbox(account,draft,revision,snapshot,simulation,due,state,recipient)
                     VALUES(?1,?2,?3,?4,?5,?6,'queued',?7) ON CONFLICT DO NOTHING RETURNING id",
                    (
                        target.account_id.as_str(),
                        target.id,
                        revision,
                        serde_json::to_vec(draft).map_err(|_| FAILED)?,
                        serde_json::to_string(&simulation).map_err(|_| FAILED)?,
                        due,
                        &draft.address,
                    ),
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|_| FAILED)?
                .ok_or("draft already pending")?
            }
            Outbox::Cancel(id) => {
                let changed = db
                    .execute(
                        "UPDATE outbox SET state='canceled',snapshot=NULL
                     WHERE id=?1 AND state IN ('queued','held','rejected')",
                        [&id],
                    )
                    .map_err(|_| FAILED)?;
                if changed != 1 {
                    return Err(STALE);
                }
                id
            }
            Outbox::Now(id) => {
                self.dispatch(&id)?;
                id
            }
            Outbox::Check(id) => {
                if db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM fake_receipts JOIN outbox USING(id)
                    WHERE id=?1 AND state IN ('uncertain','dispatching'))",
                        [&id],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(|_| FAILED)?
                {
                    self.accept(&id)?;
                } else {
                    db.execute(
                        "UPDATE outbox SET checked=1 WHERE id=?1 AND state='uncertain'",
                        [&id],
                    )
                    .map_err(|_| FAILED)?;
                }
                id
            }
            Outbox::RequeueWithDuplicateRisk(id) => {
                let account = self.snapshot(&id)?.key.account_id;
                let delay = i64::from(self.mailbox.sending(account).undo_seconds) * 1000;
                // A new operation has a fresh Undo window and message ID.
                // Retain the first attempt's history without claiming it failed.
                let tx = self.database.connection.transaction().map_err(|_| FAILED)?;
                let changed = tx
                    .execute(
                        "UPDATE outbox SET state='superseded'
                     WHERE id=?1 AND state='uncertain' AND checked=1
                     AND NOT EXISTS(SELECT 1 FROM fake_receipts WHERE id=?1)",
                        [&id],
                    )
                    .map_err(|_| FAILED)?;
                if changed != 1 {
                    return Err("check unresolved operation before requeueing");
                }
                let replacement = tx.query_row(
                    "INSERT INTO outbox(account,draft,revision,snapshot,simulation,due,state,recipient)
                     SELECT account,draft,revision,snapshot,?2,?3,'queued',recipient
                     FROM outbox WHERE id=?1 RETURNING id",
                    (&id, serde_json::to_string(&Simulation::Accept).map_err(|_| FAILED)?,
                     now.saturating_add(delay)),
                    |r| r.get::<_,String>(0),
                ).map_err(|_| FAILED)?;
                tx.execute("UPDATE outbox SET snapshot=NULL WHERE id=?1", [&id])
                    .map_err(|_| FAILED)?;
                tx.commit().map_err(|_| FAILED)?;
                replacement
            }
        };
        self.status(&id)
    }

    fn status(&self, id: &str) -> Result<Value> {
        self.database.connection.query_row(
            "SELECT account,draft,revision,state,due,attempts,recipient,simulation FROM outbox WHERE id=?1",
            [id],
            |r| {
                Ok(json!({
                    "operation": id, "messageId": format!("<{id}@sample.invalid>"),
                    "accountId": r.get::<_,String>(0)?, "draft": r.get::<_,u32>(1)?,
                    "revision": r.get::<_,u32>(2)?, "state": r.get::<_,String>(3)?,
                    "dueMs": r.get::<_,i64>(4)?, "attempts": r.get::<_,u32>(5)?,
                    "guardHeld": r.get::<_,String>(3)? == "held" && matches!(serde_json::from_str::<Simulation>(&r.get::<_,String>(7)?),Ok(Simulation::GuardHold)),
                    "recipient": r.get::<_,String>(6)?
                }))
            },
        ).optional().map_err(|_| FAILED)?.ok_or(STALE)
    }

    pub fn dispatch_due(&mut self, now: i64) -> Result<()> {
        let id = self
            .database
            .connection
            .query_row(
                "SELECT id FROM outbox WHERE state='queued' AND due<=?1 ORDER BY due LIMIT 1",
                [now],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|_| FAILED)?;
        if let Some(id) = id {
            self.dispatch(&id)?;
        }
        Ok(())
    }

    fn snapshot(&self, id: &str) -> Result<Message> {
        let bytes: Vec<u8> = self
            .database
            .connection
            .query_row("SELECT snapshot FROM outbox WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| FAILED)?
            .ok_or(STALE)?;
        serde_json::from_slice(&bytes).map_err(|_| FAILED)
    }

    fn dispatch(&mut self, id: &str) -> Result<()> {
        let db = &self.database.connection;
        let scenario: String = db
            .query_row(
                "SELECT simulation FROM outbox WHERE id=?1 AND state='queued'",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| FAILED)?
            .ok_or(STALE)?;
        let draft = self.snapshot(id)?;
        let simulation: Simulation = serde_json::from_str(&scenario).map_err(|_| FAILED)?;
        if matches!(simulation, Simulation::Offline | Simulation::GuardHold)
            || validate(&draft).is_err()
            || !self.mailbox.messages().iter().any(|m| {
                m.key == draft.key
                    && m.folder == Folder::Drafts
                    && m.content_revision == draft.content_revision
                    && m.address == draft.address
                    && m.body == draft.body
                    && m.subject == draft.subject
                    && m.envelope == draft.envelope
            })
        {
            db.execute("UPDATE outbox SET state='held' WHERE id=?1", [id])
                .map_err(|_| FAILED)?;
            return Ok(());
        }
        // Autocommit before crossing the simulated provider boundary.
        if db.execute("UPDATE outbox SET state='dispatching', attempts=attempts+1 WHERE id=?1 AND state='queued'",[id]).map_err(|_|FAILED)? != 1 { return Err(STALE); }
        let result = self.simulate(id, simulation);
        // Also cover a failed local commit after the provider acknowledged.
        if result.is_err() || matches!(simulation, Simulation::LostReply | Simulation::Unknown) {
            db_uncertain(&self.database.connection, id)?;
        }
        result
    }

    fn simulate(&mut self, id: &str, simulation: Simulation) -> Result<()> {
        let db = &self.database.connection;
        match simulation {
            Simulation::Accept | Simulation::LostReply => {
                db.execute("INSERT INTO fake_receipts VALUES(?1,'fake-' || ?1)", [id])
                    .map_err(|_| FAILED)?;
                if matches!(simulation, Simulation::Accept) {
                    self.accept(id)?;
                }
            }
            Simulation::Reject => {
                db.execute("UPDATE outbox SET state='rejected' WHERE id=?1", [id])
                    .map_err(|_| FAILED)?;
            }
            Simulation::Unknown => {}
            Simulation::Offline | Simulation::GuardHold => unreachable!(),
        }
        Ok(())
    }

    fn accept(&mut self, id: &str) -> Result<()> {
        let draft = self.snapshot(id)?;
        let mut next = self.mailbox.clone();
        next.accept_draft(draft.key, draft.content_revision)?;
        self.publish(next, Some(draft.key), None, false, Some(id))
    }
}

fn db_uncertain(db: &rusqlite::Connection, id: &str) -> Result<()> {
    db.execute(
        "UPDATE outbox SET state='uncertain' WHERE id=?1 AND state='dispatching'",
        [id],
    )
    .map_err(|_| FAILED)?;
    Ok(())
}
