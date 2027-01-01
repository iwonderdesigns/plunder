//! Short-lived navigation data in the encrypted profile registry. These writes
//! do not change the mailbox revision or publish anything to subscribers.
use crate::{Store, database::unavailable};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;
use std::io;

const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;

impl Store {
    /// Only pass the destination built by the notification adapter. Never
    /// include a preview, message content or a desktop activation token.
    pub fn save_notification(
        &mut self,
        target: &Value,
        linux_key: Option<&str>,
        now: i64,
    ) -> io::Result<String> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(unavailable)?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let id = u128::from_be_bytes(bytes);
        let token = format!(
            "plunder-{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            id >> 96,
            (id >> 80) as u16,
            (id >> 64) as u16,
            (id >> 48) as u16,
            id & 0xffffffffffff
        );
        let connected = target["messages"].is_array();
        let target = target.to_string();
        if target.len() > 65536 {
            return Err(io::Error::other("notification destination too large"));
        }
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        tx.execute(
            "INSERT INTO notifications(token,linux_key,target,created,expires)
                    VALUES(?1,?2,?3,?4,?5)
                    ON CONFLICT(linux_key) DO UPDATE SET token=excluded.token,
                    target=excluded.target,created=excluded.created,expires=excluded.expires",
            params![token, linux_key, target, now, now + WEEK],
        )
        .map_err(unavailable)?;
        // Also bound growth if a desktop never reports dismissals.
        tx.execute(
            "DELETE FROM notifications WHERE rowid IN (
            SELECT rowid FROM notifications ORDER BY expires DESC, rowid DESC LIMIT -1 OFFSET 1024
        )",
            [],
        )
        .map_err(unavailable)?;
        tx.commit().map_err(unavailable)?;
        if connected {
            self.notification_connections = None;
        }
        Ok(token)
    }

    pub fn expire_notifications(&self, now: i64) -> io::Result<()> {
        self.database
            .connection
            .execute("DELETE FROM notifications WHERE expires<=?", [now])
            .map_err(unavailable)?;
        Ok(())
    }

    pub fn linux_notifications(&self, now: i64) -> io::Result<Vec<(String, String)>> {
        let mut stmt = self.database.connection.prepare(
            "SELECT linux_key,token FROM notifications WHERE linux_key IS NOT NULL AND expires>?"
        ).map_err(unavailable)?;
        stmt.query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(unavailable)?
            .collect::<Result<_, _>>()
            .map_err(unavailable)
    }

    pub fn take_notification(&self, token: &str, now: i64) -> io::Result<Option<Value>> {
        let row: Option<String> = self
            .database
            .connection
            .query_row(
                "DELETE FROM notifications WHERE token=?1 AND expires>?2 RETURNING target",
                params![token, now],
                |r| r.get(0),
            )
            .optional()
            .map_err(unavailable)?;
        row.map(|s| serde_json::from_str(&s).map_err(unavailable))
            .transpose()
    }

    /// The connected mailbox is in a separate encrypted database. Retain
    /// surviving members of mixed-account alerts when a connection disappears.
    pub fn reconcile_notifications(&mut self, connections: &[(String, String)]) -> io::Result<()> {
        // Idle background checks usually have no changes. Avoid parsing
        // stored batches while the set of grants and destinations is stable.
        if self.notification_connections.as_deref() == Some(connections) {
            return Ok(());
        }
        let tx = self
            .database
            .connection
            .transaction()
            .map_err(unavailable)?;
        let mut stmt = tx
            .prepare(
                "SELECT token,target FROM notifications
            WHERE json_type(target,'$.messages')='array'",
            )
            .map_err(unavailable)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(unavailable)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(unavailable)?;
        drop(stmt);
        for (token, data) in rows {
            let mut target: Value = serde_json::from_str(&data).map_err(unavailable)?;
            let Some(messages) = target["messages"].as_array_mut() else {
                continue;
            };
            let before = messages.len();
            messages.retain(|m| {
                connections
                    .iter()
                    .any(|(a, g)| m["account"] == *a && m["generation"] == *g)
            });
            if messages.is_empty() {
                tx.execute("DELETE FROM notifications WHERE token=?", [token])
                    .map_err(unavailable)?;
            } else if messages.len() != before {
                // A batch reduced to one member must still open the list.
                target["batch"] = Value::Bool(true);
                tx.execute(
                    "UPDATE notifications SET target=? WHERE token=?",
                    params![target.to_string(), token],
                )
                .map_err(unavailable)?;
            }
        }
        tx.commit().map_err(unavailable)?;
        self.notification_connections = Some(connections.to_vec());
        Ok(())
    }
}
