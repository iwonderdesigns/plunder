//! The account opts into displaying commands. Executing one still needs
//! explicit approval of the current message, label and reminder time.
use super::*;
use plunder_plugin_host::{Plugin, commands::Command};

impl Profile {
    pub(super) fn configure_commands(&self, a: &str, v: &Value) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.check_generation(a, v)?;
        if v["scope"] != Plugin::connected_reminder_scope() {
            return Err(Error::Stale);
        }
        if v["enabled"].as_bool().ok_or(Error::Invalid)? {
            tx.execute(
                "INSERT OR REPLACE INTO command_settings VALUES(?,?,?)",
                params![a, self.generation(a)?, Plugin::connected_reminder_scope()],
            )?;
        } else {
            tx.execute("DELETE FROM command_settings WHERE a=?", [a])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub(super) fn commands(&self, a: &str) -> Result<&'static [Command]> {
        let active: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM command_settings JOIN connections USING(a,generation)
            JOIN accounts ON alias=a WHERE a=? AND scope=? AND status='connected')",
            params![a, Plugin::connected_reminder_scope()],
            |r| r.get(0),
        )?;
        Ok(if active {
            Plugin::FollowUps.commands()
        } else {
            &[]
        })
    }
}
