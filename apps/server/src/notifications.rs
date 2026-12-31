//! Header previews stay inside the notification path, never in process arguments.
use chrono::Timelike;
use std::{path::Path, time::Duration};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Notice {
    #[default]
    NewMail,
    Mail {
        sender: String,
        subject: String,
    },
    Reminder,
}

impl Notice {
    pub fn from_progress(row: &serde_json::Value) -> Self {
        let info = &row["notification"];
        Self::Mail {
            sender: info["sender"].as_str().unwrap_or_default().to_owned(),
            subject: info["subject"].as_str().unwrap_or_default().to_owned(),
        }
    }

    pub(super) fn lines(&self) -> (&str, &str) {
        match self {
            Self::Reminder => ("Plunder", "Follow-ups due. Open Follow-ups to review them."),
            Self::NewMail => ("Plunder", "New mail"),
            Self::Mail { sender, subject } => {
                let title = if sender.is_empty() { "Plunder" } else { sender };
                let body = if !subject.is_empty() {
                    subject
                } else if sender.is_empty() {
                    "New mail"
                } else {
                    "(No subject)"
                };
                (title, body)
            }
        }
    }
}

pub type Notifier = Box<dyn Fn(Notice) + Send + Sync>;

pub fn for_profile(dir: &Path, isolated: bool) -> Notifier {
    let profile = dir.to_owned();
    Box::new(move |notice| {
        if isolated {
            return;
        }
        let dir = profile.clone();
        tokio::spawn(async move {
            let Some(details) = super::background::alert_policy(&dir, chrono::Local::now().hour())
            else {
                return;
            };
            let notice = if details || notice == Notice::Reminder {
                notice
            } else {
                Notice::default()
            };
            if !deliver(notice).await {
                eprintln!("Plunder could not submit the desktop notification");
            }
        });
    })
}

#[cfg(target_os = "linux")]
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(target_os = "linux")]
async fn deliver(notice: Notice) -> bool {
    // Keep sender and subject out of ps and /proc. D-Bus interprets body markup.
    tokio::task::spawn_blocking(move || -> Result<(), dbus::Error> {
        let bus = dbus::blocking::Connection::new_session()?;
        let proxy = bus.with_proxy(
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            Duration::from_secs(3),
        );
        let (title, body) = notice.lines();
        let _: (u32,) = proxy.method_call(
            "org.freedesktop.Notifications",
            "Notify",
            (
                "Plunder",
                0u32,
                "mail-unread",
                title,
                escaped(body),
                Vec::<String>::new(),
                dbus::arg::PropMap::new(),
                -1i32,
            ),
        )?;
        Ok(())
    })
    .await
    .is_ok_and(|r| r.is_ok())
}

#[cfg(target_os = "macos")]
async fn deliver(notice: Notice) -> bool {
    use std::process::Stdio;
    use tokio::{io::AsyncWriteExt, process::Command};
    // The script is constant. Notification text is data on stdin.
    const SCRIPT: &str = r#"ObjC.import('Foundation')
const data = $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile
const lines = JSON.parse(ObjC.unwrap($.NSString.alloc.initWithDataEncoding(data, $.NSUTF8StringEncoding)))
const app = Application.currentApplication()
app.includeStandardAdditions = true
app.displayNotification(lines[1], {withTitle:lines[0]})"#;
    let Ok(mut child) = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return false;
    };
    let data = serde_json::to_vec(&notice.lines()).unwrap();
    matches!(tokio::time::timeout(Duration::from_secs(3),async {
        child.stdin.take().unwrap().write_all(&data).await?;
        child.wait().await
    }).await, Ok(Ok(status)) if status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_and_private_fallback() {
        let row = serde_json::json!({"notification":{"sender":"Maya","subject":"Field notes","body":"private"}});
        assert_eq!(Notice::from_progress(&row).lines(), ("Maya", "Field notes"));
        assert_eq!(Notice::default().lines(), ("Plunder", "New mail"));
        assert_eq!(
            Notice::Mail {
                sender: "Maya".into(),
                subject: String::new()
            }
            .lines(),
            ("Maya", "(No subject)")
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            escaped("<b>One & two</b>"),
            "&lt;b&gt;One &amp; two&lt;/b&gt;"
        );
    }
}
