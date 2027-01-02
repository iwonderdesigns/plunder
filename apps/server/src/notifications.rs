//! Only the preview crosses the OS boundary. Navigation stays in this profile's
//! service until a desktop claims a click, even with previews switched off.
use chrono::Timelike;
use serde_json::{Value, json};
use std::{
    path::Path,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    preview: Option<(String, String)>,
    target: Value,
}

impl Notice {
    pub fn reminder() -> Self {
        Self {
            target: json!({"followUps":true}),
            ..Default::default()
        }
    }

    pub fn sample(sender: String, subject: String, key: plunder_ipc::MessageKey) -> Self {
        Self {
            preview: Some((sender, subject)),
            target: json!({"sample":key}),
        }
    }

    pub(super) fn permitted(mut self, dir: &Path) -> Option<Self> {
        if !super::background::alert_policy(dir, chrono::Local::now().hour())? {
            self.preview = None;
        }
        Some(self)
    }

    pub fn from_progress(info: &Value) -> Self {
        let targets = info["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                Some(json!({
                    "account":m["account"].as_str()?,
                    "generation":m["generation"].as_str()?,
                    "id":m["id"].as_str()?
                }))
            })
            .collect::<Vec<_>>();
        Self {
            preview: Some((
                info["sender"].as_str().unwrap_or_default().to_owned(),
                info["subject"].as_str().unwrap_or_default().to_owned(),
            )),
            target: json!({"messages":targets}),
        }
    }

    pub(super) fn lines(&self) -> (&str, &str) {
        if self.target["followUps"] == true {
            return ("Plunder", "Follow-ups due. Open Follow-ups to review them.");
        }
        let Some((sender, subject)) = &self.preview else {
            return ("Plunder", "New mail");
        };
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

// The desktop helper runs in spawn_blocking. Do not turn an unavailable
// service into a failed provider commit or retry the arrival.
pub fn forward(event: plunder_live::Notification) {
    use plunder_ipc::Operation;
    let op = match event {
        plunder_live::Notification::Mail(info) => Operation::NotifyMail(info),
        plunder_live::Notification::Connections(active) => {
            Operation::NotificationConnections(active)
        }
    };
    let _ = tokio::runtime::Handle::current().block_on(plunder_ipc::call(op));
}

pub struct Activations {
    pending: watch::Sender<Option<(Instant, Value)>>,
}

impl Default for Activations {
    fn default() -> Self {
        Self {
            pending: watch::channel(None).0,
        }
    }
}

impl Activations {
    pub fn subscribe(&self) -> watch::Receiver<Option<(Instant, Value)>> {
        self.pending.subscribe()
    }

    // A click is a navigation request. Only one window may consume it.
    pub fn take(&self) -> Option<Value> {
        let mut next = None;
        self.pending.send_if_modified(|slot| {
            next = slot.take();
            false
        });
        next.filter(|(at, _)| at.elapsed() < Duration::from_secs(60))
            .map(|(_, target)| target)
    }

    pub(super) fn open(&self, target: Value, token: Option<String>) {
        self.pending.send_replace(Some((Instant::now(), target)));
        if self.pending.receiver_count() == 0 {
            let Ok(exe) = std::env::current_exe() else {
                return;
            };
            let mut command = std::process::Command::new(exe.with_file_name("plunder-desktop"));
            if let Some(token) = token {
                command.env("XDG_ACTIVATION_TOKEN", token);
            }
            if let Ok(mut child) = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
        }
    }
}

pub type Notifier = Box<dyn Fn(Notice) + Send + Sync>;

type Mailbox = Arc<std::sync::Mutex<plunder_store::Store>>;

pub fn for_profile(
    dir: &Path,
    isolated: bool,
    activations: Arc<Activations>,
    mailbox: Mailbox,
) -> Notifier {
    if isolated {
        return Box::new(|_| {});
    }
    let profile = dir.to_owned();
    #[cfg(target_os = "linux")]
    {
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        std::thread::spawn(move || linux::run(rx, profile, activations, mailbox));
        Box::new(move |notice| {
            if tx.try_send(notice).is_err() {
                eprintln!("Plunder could not queue the desktop notification");
            }
        })
    }
    #[cfg(target_os = "macos")]
    {
        let _ = activations;
        Box::new(move |notice| {
            let Some(notice) = notice.permitted(&profile) else {
                return;
            };
            let mailbox = mailbox.clone();
            let profile = profile.clone();
            tokio::spawn(async move {
                if !deliver(notice, mailbox, &profile).await {
                    eprintln!("Plunder could not submit the desktop notification");
                }
            });
        })
    }
}

#[cfg(target_os = "linux")]
mod linux;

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

#[cfg(target_os = "macos")]
async fn deliver(notice: Notice, mailbox: Mailbox, profile: &Path) -> bool {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        process::Command,
    };
    // Keep message identity in the service. Only the opaque request identifier
    // returns from Notification Center when the bundle is opened.
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(mut child) = Command::new(exe.with_file_name("plunder-desktop"))
        .arg("--submit-notification")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return false;
    };
    // Privacy or lock state may have changed during the permission prompt.
    let mut ready = child.stdout.take().unwrap();
    if !matches!(
        tokio::time::timeout(Duration::from_secs(60), ready.read_u8()).await,
        Ok(Ok(b'1'))
    ) {
        return false;
    }
    let Some(notice) = notice.permitted(profile) else {
        return true;
    };
    let Some(token) = mailbox.lock().ok().and_then(|mut store| {
        store
            .save_notification(&notice.target, None, super::millis())
            .ok()
    }) else {
        return false;
    };
    let (title, body) = notice.lines();
    let data = serde_json::to_vec(&(title, body, &token)).unwrap();
    let submitted = matches!(tokio::time::timeout(Duration::from_secs(5),async {
        child.stdin.take().unwrap().write_all(&data).await?;
        child.wait().await
    }).await, Ok(Ok(status)) if status.success());
    if !submitted && let Ok(store) = mailbox.lock() {
        let _ = store.take_notification(&token, super::millis());
    }
    submitted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_alert_can_only_lose_detail() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let notice = Notice::from_progress(&json!({"sender":"Maya","subject":"Field notes",
            "targets":[{"account":"lab","generation":"v1","id":"one"}]}));
        let pending = notice.clone().permitted(profile).unwrap();
        assert_eq!(pending, notice);
        let settings = profile.join("notifications.json");
        std::fs::write(
            &settings,
            r#"{"enabled":true,"quiet":false,"details":false}"#,
        )
        .unwrap();
        let private = pending.permitted(profile).unwrap();
        assert_eq!(private.lines(), ("Plunder", "New mail"));
        assert_eq!(private.target, notice.target);
        std::fs::remove_file(settings).unwrap();
        assert_eq!(private.clone().permitted(profile), Some(private));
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
        assert_eq!(
            Notice::from_progress(&row["notification"]).lines(),
            ("Maya", "Field notes")
        );
        assert_eq!(Notice::default().lines(), ("Plunder", "New mail"));
        assert_eq!(
            Notice::from_progress(&json!({"sender":"Maya"})).lines(),
            ("Maya", "(No subject)")
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            escaped("<b>One & two</b>"),
            "&lt;b&gt;One &amp; two&lt;/b&gt;"
        );
    }
}
