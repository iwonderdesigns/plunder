//! The host chooses the operation. No plugin-provided name confers authority.
pub mod commands;
pub mod policy;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Plugin {
    Subject,
    Placeholders,
    FollowUps,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    BeforeSend,
    AfterSend,
    AfterReceive,
    Remind,
    EditReminder,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    Subject,
    Headers,
    CancelSend,
    Storage,
}

impl Plugin {
    pub const SEND_GUARDS: [Self; 2] = [Self::Subject, Self::Placeholders];

    pub fn id(self) -> &'static str {
        match self {
            Self::Subject => "plunder.blank-subject",
            Self::Placeholders => "plunder.subject-placeholders",
            Self::FollowUps => "plunder.follow-ups",
        }
    }

    pub fn permissions(self) -> &'static [&'static str] {
        match self {
            Self::Subject | Self::Placeholders => &["mail.headers", "send.cancel"],
            Self::FollowUps => &["mail.headers", "storage"],
        }
    }

    // mail.headers is narrowed to the reviewed projection for each callback.
    pub fn capabilities(self, operation: Operation) -> Option<&'static [Capability]> {
        use Capability::*;
        use Operation::*;
        match (self, operation) {
            (Self::Subject | Self::Placeholders, BeforeSend) => Some(&[Subject, CancelSend]),
            (Self::FollowUps, AfterSend | AfterReceive | Remind) => Some(&[Headers, Storage]),
            (Self::FollowUps, EditReminder) => Some(&[Storage]),
            _ => None,
        }
    }
}

#[test]
fn callback_scope_is_narrower_than_installation() {
    use Operation::*;
    assert_eq!(Plugin::FollowUps.capabilities(BeforeSend), None);
    for op in [AfterSend, AfterReceive, Remind, EditReminder] {
        assert_eq!(Plugin::Subject.capabilities(op), None);
        assert!(
            !Plugin::FollowUps
                .capabilities(op)
                .unwrap()
                .contains(&Capability::CancelSend)
        );
    }
    assert_eq!(
        Plugin::FollowUps.capabilities(EditReminder),
        Some([Capability::Storage].as_slice())
    );
    assert!(
        !Plugin::Subject
            .capabilities(BeforeSend)
            .unwrap()
            .contains(&Capability::Headers)
    );
}

impl Plugin {
    /// Durable approval keys include the reviewed projection and bundle.
    pub fn follow_up_scope(account: &str) -> Option<&'static str> {
        static PERSONAL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        match account {
            "work" => Some(Self::FollowUps.scope()),
            "personal" => Some(
                PERSONAL
                    .get_or_init(|| Self::FollowUps.scope().replacen(":work:", ":personal:", 1)),
            ),
            _ => None,
        }
    }

    pub fn connected_automation_scope() -> &'static str {
        static SCOPE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        SCOPE.get_or_init(|| {
            let hash = Self::FollowUps.scope().rsplit(':').next().unwrap();
            format!(
                "plunder.follow-ups:connected:afterSend:afterReceive:mail.headers:storage:{hash}"
            )
        })
    }

    pub fn connected_reminder_scope() -> &'static str {
        static SCOPE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        SCOPE.get_or_init(|| {
            let hash = Self::FollowUps.scope().rsplit(':').next().unwrap();
            format!("plunder.follow-ups:connected:remind:mail.headers:storage:{hash}")
        })
    }

    /// Preserve the existing connected Subject approval format.
    pub fn scope(self) -> &'static str {
        use sha2::{Digest, Sha256};
        use std::sync::OnceLock;
        static SUBJECT: OnceLock<String> = OnceLock::new();
        static PLACEHOLDERS: OnceLock<String> = OnceLock::new();
        static FOLLOW_UPS: OnceLock<String> = OnceLock::new();
        match self {
            Self::Subject => SUBJECT.get_or_init(|| {
                let hash=Sha256::digest(include_bytes!("../../../plugins/blank-subject/bundle.js"));
                format!("plunder.blank-subject:beforeSend:mail.headers.subject:send.cancel:{hash:x}")
            }),
            Self::Placeholders => PLACEHOLDERS.get_or_init(|| {
                let hash = Sha256::digest(include_bytes!("../../../plugins/subject-placeholders/bundle.js"));
                format!("{}:beforeSend:mail.headers.subject:send.cancel:{hash:x}",self.id())
            }),
            Self::FollowUps => FOLLOW_UPS.get_or_init(|| {
                let hash=Sha256::digest(include_bytes!("../../../plugins/follow-ups/bundle.js"));
                format!("plunder.follow-ups:work:afterSend:afterReceive:remind:edit:mail.headers:storage:{hash:x}")
            }),
        }
    }
}

/// Reconstruct from the selected profile's trusted records, never callback input.
pub struct Grant<'a> {
    pub account: &'a str,
    pub generation: Option<&'a str>,
    pub scope: &'a str,
}

impl Grant<'_> {
    pub fn authorize(
        &self,
        plugin: Plugin,
        account: &str,
        generation: Option<&str>,
        operation: Operation,
    ) -> Option<Permit> {
        let automatic = plugin == Plugin::FollowUps
            && generation.is_some()
            && matches!(operation, Operation::AfterSend | Operation::AfterReceive);
        let manual = plugin == Plugin::FollowUps
            && generation.is_some()
            && matches!(operation, Operation::Remind);
        if account.is_empty()
            || generation.is_some_and(str::is_empty)
            || (manual || automatic || Plugin::SEND_GUARDS.contains(&plugin))
                != generation.is_some()
            || self.account != account
            || self.generation != generation
            || Some(self.scope)
                != match plugin {
                    Plugin::FollowUps if automatic => Some(Plugin::connected_automation_scope()),
                    Plugin::FollowUps if manual => Some(Plugin::connected_reminder_scope()),
                    Plugin::FollowUps => Plugin::follow_up_scope(account),
                    _ => Some(plugin.scope()),
                }
        {
            return None;
        }
        Some(Permit(plugin.capabilities(operation)?))
    }
}

#[derive(Debug)]
pub struct Permit(&'static [Capability]);

impl Permit {
    pub fn allows(&self, capability: Capability) -> bool {
        self.0.contains(&capability)
    }
}

#[test]
fn approvals_cannot_transfer_between_connections_or_bundles() {
    let grant = Grant {
        account: "work",
        generation: Some("one"),
        scope: Plugin::Subject.scope(),
    };
    let check = |p, a, g| grant.authorize(p, a, Some(g), Operation::BeforeSend);
    assert!(
        check(Plugin::Subject, "work", "one")
            .unwrap()
            .allows(Capability::CancelSend)
    );
    assert!(check(Plugin::Subject, "work", "two").is_none());
    assert!(check(Plugin::Subject, "personal", "one").is_none());
    assert!(check(Plugin::FollowUps, "work", "one").is_none());
    let other = Grant {
        account: "personal",
        generation: None,
        scope: Plugin::FollowUps.scope(),
    };
    assert!(
        other
            .authorize(Plugin::FollowUps, "personal", None, Operation::AfterReceive)
            .is_none()
    );
    let stale = Grant {
        scope: "old",
        ..grant
    };
    assert!(
        stale
            .authorize(Plugin::Subject, "work", Some("one"), Operation::BeforeSend)
            .is_none()
    );
}

#[test]
fn matching_permissions_do_not_share_guard_approval() {
    for approved in Plugin::SEND_GUARDS {
        let grant = Grant {
            account: "work",
            generation: Some("connection"),
            scope: approved.scope(),
        };
        for candidate in Plugin::SEND_GUARDS {
            assert_eq!(
                grant
                    .authorize(candidate, "work", Some("connection"), Operation::BeforeSend)
                    .is_some(),
                candidate == approved
            );
        }
    }
}

#[test]
fn reminders_require_the_selected_account_scope() {
    for account in ["work", "personal"] {
        let grant = Grant {
            account,
            generation: None,
            scope: Plugin::follow_up_scope(account).unwrap(),
        };
        for target in ["work", "personal"] {
            assert_eq!(
                grant
                    .authorize(Plugin::FollowUps, target, None, Operation::Remind)
                    .is_some(),
                account == target
            );
        }
    }
    assert_ne!(
        Plugin::follow_up_scope("personal"),
        Plugin::follow_up_scope("work")
    );
    assert!(Plugin::follow_up_scope("unknown").is_none());
}

#[test]
fn connected_hooks_require_their_own_account_approval() {
    let grant = Grant {
        account: "lab",
        generation: Some("one"),
        scope: Plugin::connected_automation_scope(),
    };
    for op in [Operation::AfterSend, Operation::AfterReceive] {
        assert!(
            grant
                .authorize(Plugin::FollowUps, "lab", Some("one"), op)
                .is_some()
        );
        assert!(
            grant
                .authorize(Plugin::FollowUps, "lab", Some("two"), op)
                .is_none()
        );
        assert!(
            grant
                .authorize(Plugin::FollowUps, "other", Some("one"), op)
                .is_none()
        );
    }
    assert!(
        grant
            .authorize(Plugin::FollowUps, "lab", Some("one"), Operation::Remind)
            .is_none()
    );
}
