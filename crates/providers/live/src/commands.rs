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

#[test]
fn review_and_apply_tracking_command() {
    let mut p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Trip")).unwrap();
    let mut config = json!({"action":"follow-up-commands","enabled":true,"scope":Plugin::connected_reminder_scope(),"generation":p.generation("a").unwrap()});
    p.manage("a", &config).unwrap();
    assert!(p.commands("b").unwrap().is_empty());
    let command = p.commands("a").unwrap()[1];
    let mut request = json!({"action":"follow-up","scope":config["scope"],"generation":config["generation"],"id":"same",
        "due":chrono::Utc::now().timestamp()+3600,"previous":0,"previousLabel":"","waiting":true,"command":command});
    let row = |p: &Profile| p.browse("a", 0, "all", "", false).unwrap()["headers"][0].clone();
    assert_eq!(p.manage("a", &request), Err(Error::Invalid));
    request["approved"] = json!(true);
    config["enabled"] = json!(false);
    p.manage("a", &config).unwrap();
    assert_eq!(p.manage("a", &request), Err(Error::Stale));
    config["enabled"] = json!(true);
    p.manage("a", &config).unwrap();
    assert_eq!(p.manage("a", &request), Err(Error::Invalid)); // worker unavailable
    assert_eq!(row(&p)["label"], "");
    assert_eq!(row(&p)["reminder"], 0);
    p.reminder = Some(|input| {
        let v: Value = serde_json::from_str(input).unwrap();
        Some(json!([{"account":"connected","thread":"selected","time":v["reminder"]["time"],"done":false}]).to_string())
    });
    p.manage("a", &request).unwrap();
    assert_eq!(row(&p)["label"], "Travel");
    assert_eq!(row(&p)["reminder"], request["due"]);
    assert_eq!(row(&p)["waiting"], true);
    assert_eq!(p.manage("a", &request), Err(Error::Stale));
}
