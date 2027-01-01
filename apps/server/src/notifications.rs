//! Header previews stay inside the notification path, never in process arguments.
use chrono::Timelike;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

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
    fn permitted(self, dir: &Path) -> Option<Self> {
        let details = super::background::alert_policy(dir, chrono::Local::now().hour())?;
        Some(if details || self == Self::Reminder {
            self
        } else {
            Self::NewMail
        })
    }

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
            let Some(notice) = notice.permitted(&dir) else {
                return;
            };
            if !deliver(notice, dir).await {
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
fn omarchy_dark(colors: &str) -> Option<bool> {
    colors.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != "mode" {
            return None;
        }
        match value.split('#').next()?.trim() {
            "\"dark\"" | "'dark'" => Some(true),
            "\"light\"" | "'light'" => Some(false),
            _ => None,
        }
    })
}

#[cfg(target_os = "linux")]
fn desktop_dark(bus: &dbus::blocking::Connection) -> Option<bool> {
    // The service outlives the window. Check the desktop again for each alert.
    if let Some(dark) = std::env::home_dir()
        .and_then(|home| {
            std::fs::read_to_string(home.join(".local/state/omarchy/current/theme/colors.toml"))
                .ok()
        })
        .and_then(|colors| omarchy_dark(&colors))
    {
        return Some(dark);
    }
    let portal = bus.with_proxy(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        Duration::from_millis(200),
    );
    let (dbus::arg::Variant(scheme),): (dbus::arg::Variant<u32>,) = portal
        .method_call(
            "org.freedesktop.portal.Settings",
            "ReadOne",
            ("org.freedesktop.appearance", "color-scheme"),
        )
        .ok()?;
    match scheme {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn notification_hints(dark: Option<bool>) -> dbus::arg::PropMap {
    use dbus::arg::{PropMap, Variant};
    let mut hints = PropMap::new();
    hints.insert(
        "desktop-entry".into(),
        Variant(Box::new("plunder".to_owned())),
    );
    // Include the pixels even when the hicolor icon isn't installed (bin/run).
    let png: &[u8] = match dark {
        Some(true) => include_bytes!("../../../packaging/brand/linux/ship-reverse.png"),
        Some(false) => include_bytes!("../../../packaging/brand/linux/ship.png"),
        None => include_bytes!("../../../packaging/brand/linux/hicolor/128x128/apps/plunder.png"),
    };
    if let Ok(icon) = image::load_from_memory_with_format(png, image::ImageFormat::Png) {
        let rgba = icon.into_rgba8();
        let (w, h) = (rgba.width() as i32, rgba.height() as i32);
        let data = (w, h, w * 4, true, 8i32, 4i32, rgba.into_raw());
        hints.insert("image-data".into(), Variant(Box::new(data)));
    }
    hints
}

#[cfg(target_os = "linux")]
async fn deliver(notice: Notice, dir: PathBuf) -> bool {
    // Keep sender and subject out of ps and /proc. D-Bus interprets body markup.
    tokio::task::spawn_blocking(move || -> Result<(), dbus::Error> {
        let bus = dbus::blocking::Connection::new_session()?;
        let hints = notification_hints(desktop_dark(&bus));
        // A lock or privacy change while waiting for the portal takes effect
        // before any mail is handed to the notification server.
        let Some(notice) = notice.permitted(&dir) else {
            return Ok(());
        };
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
                "plunder",
                title,
                escaped(body),
                Vec::<String>::new(),
                hints,
                -1i32,
            ),
        )?;
        Ok(())
    })
    .await
    .is_ok_and(|r| r.is_ok())
}

#[cfg(target_os = "macos")]
async fn deliver(notice: Notice, _dir: PathBuf) -> bool {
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
    fn pending_alert_can_only_lose_detail() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let notice = Notice::Mail {
            sender: "Maya".into(),
            subject: "Field notes".into(),
        };
        let pending = notice.clone().permitted(profile).unwrap();
        assert_eq!(pending, notice);
        let settings = profile.join("notifications.json");
        std::fs::write(
            &settings,
            r#"{"enabled":true,"quiet":false,"details":false}"#,
        )
        .unwrap();
        let private = pending.permitted(profile).unwrap();
        assert_eq!(private, Notice::NewMail);
        std::fs::remove_file(settings).unwrap();
        assert_eq!(private.permitted(profile), Some(Notice::NewMail));
        std::fs::write(profile.join("desktop.locked"), "").unwrap();
        assert_eq!(notice.permitted(profile), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_notification_uses_the_ship_for_the_current_theme() {
        use dbus::arg::prop_cast;
        type ImageData = (i32, i32, i32, bool, i32, i32, Vec<u8>);
        let pixels = |dark| {
            let hints = notification_hints(dark);
            assert_eq!(
                prop_cast::<String>(&hints, "desktop-entry").unwrap(),
                "plunder"
            );
            let (w, h, stride, alpha, bits, channels, pixels) =
                prop_cast::<ImageData>(&hints, "image-data").unwrap();
            assert_eq!(
                (*w, *h, *stride, *alpha, *bits, *channels),
                (128, 128, 512, true, 8, 4)
            );
            assert_eq!(pixels.len(), 128 * 512);
            pixels.clone()
        };
        let dark = pixels(omarchy_dark("mode = \"dark\""));
        let light = pixels(omarchy_dark("mode='light' # changed"));
        let sail = 55 * 512 + 48 * 4;
        assert_eq!(&dark[sail..sail + 4], &[255, 245, 227, 255]);
        assert_eq!(&light[sail..sail + 4], &[9, 28, 48, 255]);
        assert_eq!(omarchy_dark("mode = "), None);
        let fallback = pixels(None);
        assert!(fallback != dark && fallback != light);
    }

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
