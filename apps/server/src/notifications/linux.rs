use super::*;
use dbus::{Message, blocking::Connection};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
};

const INTERFACE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

// Notification numbers are scoped to the process owning the name, and
// unique process names can be reused on a new session bus.
fn key(session: &str, sender: &str, id: u32) -> String {
    format!("{session}/{sender}/{id}")
}

fn connect() -> Result<(Connection, String), dbus::Error> {
    let bus = Connection::new_session()?;
    let rule = format!("type='signal',sender='{INTERFACE}',interface='{INTERFACE}',path='{PATH}'");
    bus.add_match_no_cb(&rule)?;
    let (session,): (String,) = bus
        .with_proxy(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            Duration::from_secs(2),
        )
        .method_call("org.freedesktop.DBus", "GetId", ())?;
    Ok((bus, session))
}

fn post(
    bus: &Connection,
    session: &str,
    notice: Notice,
    dir: &Path,
) -> Result<Option<(String, Value)>, dbus::Error> {
    let hints = notification_hints(desktop_dark(bus));
    let Some(notice) = notice.permitted(dir) else {
        return Ok(None);
    };
    let (title, body) = notice.lines();
    let mut message = Message::new_method_call(INTERFACE, PATH, INTERFACE, "Notify").unwrap();
    message.append_all((
        "Plunder",
        0u32,
        "plunder",
        title,
        escaped(body),
        vec!["default", "Open"],
        hints,
        -1i32,
    ));
    let reply = bus
        .channel()
        .send_with_reply_and_block(message, Duration::from_secs(3))?;
    let id = reply.read1()?;
    let Some(sender) = reply.sender() else {
        return Ok(None);
    };
    Ok(Some((key(session, &sender, id), notice.target)))
}

#[derive(Default)]
struct Pending {
    routes: HashMap<String, String>,
    activation: Option<(String, String)>,
}

impl Pending {
    fn reload(&mut self, mailbox: &Mailbox) {
        if let Ok(store) = mailbox.lock()
            && let Ok(routes) = store.linux_notifications(crate::millis())
        {
            self.routes = routes.into_iter().collect();
        }
    }

    fn signal(
        &mut self,
        session: &str,
        message: Message,
        mailbox: &Mailbox,
        activations: &Activations,
    ) {
        if message.msg_type() != dbus::MessageType::Signal
            || message.interface().as_deref() != Some(INTERFACE)
            || message.path().as_deref() != Some(PATH)
        {
            return;
        }
        let (Some(sender), Some(id)) = (message.sender(), message.get1::<u32>()) else {
            return;
        };
        let binding = key(session, &sender, id);
        let Some(token) = self.routes.get(&binding) else {
            return;
        };
        let open = match message.member().as_deref() {
            Some("ActivationToken") => {
                self.activation = message
                    .get2::<u32, String>()
                    .1
                    .map(|value| (token.clone(), value));
                return;
            }
            Some("ActionInvoked") if message.get2::<u32, &str>().1 == Some("default") => true,
            Some("NotificationClosed") => false,
            _ => return,
        };
        let target = mailbox.lock().ok().and_then(|store| {
            store
                .take_notification(token, crate::millis())
                .ok()
                .flatten()
        });
        let activation = self
            .activation
            .take_if(|(id, _)| id == token)
            .map(|(_, value)| value);
        self.routes.remove(&binding);
        if open && let Some(target) = target {
            activations.open(target, activation);
        }
    }
}

// Subscribe on startup even before the first new arrival if the desktop
// might still hold earlier alerts. Never resubmit an alert on reconnect.
pub(super) fn run(
    rx: Receiver<Notice>,
    dir: PathBuf,
    activations: Arc<Activations>,
    mailbox: Mailbox,
) {
    let mut pending = Pending::default();
    pending.reload(&mailbox);
    let mut refreshed = Instant::now();
    let mut connection = None;
    loop {
        if refreshed.elapsed() >= Duration::from_secs(60) {
            pending.reload(&mailbox);
            refreshed = Instant::now();
        }
        let notice = if pending.routes.is_empty() {
            let Ok(notice) = rx.recv() else { break };
            Some(notice)
        } else {
            match rx.try_recv() {
                Ok(notice) => Some(notice),
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => None,
            }
        };
        if connection.is_none() {
            match connect() {
                Ok(pair) => connection = Some(pair),
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }
        let (bus, session) = connection.as_ref().unwrap();
        if let Some(notice) = notice.and_then(|n| n.permitted(&dir)) {
            match post(bus, session, notice, &dir) {
                Ok(Some((binding, target))) => {
                    pending.routes.remove(&binding);
                    let token = mailbox.lock().ok().and_then(|mut store| {
                        store
                            .save_notification(&target, Some(&binding), crate::millis())
                            .ok()
                    });
                    if let Some(token) = token {
                        pending.routes.insert(binding, token);
                    } else {
                        eprintln!("Plunder could not save the desktop notification destination");
                    }
                }
                Ok(None) => {}
                Err(_) => eprintln!("Plunder could not submit the desktop notification"),
            }
        }
        match bus
            .channel()
            .blocking_pop_message(Duration::from_millis(100))
        {
            Ok(Some(message)) => pending.signal(session, message, &mailbox, &activations),
            Ok(None) => {}
            Err(_) => {
                pending.activation = None;
                connection = None;
            }
        }
    }
}

#[test]
fn restored_alert_checks_session_and_owner_and_can_only_be_claimed_once() {
    let routes = Activations::default();
    let first = routes.subscribe();
    let second = routes.subscribe();
    let mut store = plunder_store::Store::disposable(vec![], plunder_fake::NOW, 65536).unwrap();
    for id in [17, 18] {
        store
            .save_notification(
                &json!({"followUps":true}),
                Some(&key("session", ":1.5", id)),
                crate::millis(),
            )
            .unwrap();
    }
    let mailbox = Arc::new(std::sync::Mutex::new(store));
    let mut posted = Pending::default();
    posted.reload(&mailbox);
    let click = |sender: &'static str, id: u32| {
        let mut message = Message::new_signal(PATH, INTERFACE, "ActionInvoked")
            .unwrap()
            .append2(id, "default");
        message.set_sender(Some(sender.into()));
        message
    };
    posted.signal("old", click(":1.5", 17), &mailbox, &routes);
    posted.signal("session", click(":1.6", 17), &mailbox, &routes);
    posted.signal("session", click(":1.5", 19), &mailbox, &routes);
    let mut closed = Message::new_signal(PATH, INTERFACE, "NotificationClosed")
        .unwrap()
        .append2(18u32, 2u32);
    closed.set_sender(Some(":1.5".into()));
    posted.signal("session", closed, &mailbox, &routes);
    posted.reload(&mailbox);
    posted.signal("session", click(":1.5", 18), &mailbox, &routes);
    assert!(!first.has_changed().unwrap());
    posted.signal("session", click(":1.5", 17), &mailbox, &routes);
    assert!(first.has_changed().unwrap() && second.has_changed().unwrap());
    assert_eq!(routes.take(), Some(json!({"followUps":true})));
    posted.reload(&mailbox);
    posted.signal("session", click(":1.5", 17), &mailbox, &routes);
    assert_eq!(routes.take(), None);
    assert!(posted.routes.is_empty());
}
