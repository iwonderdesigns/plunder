//! Host-side policy checks. An approval does not install code or perform I/O.
use std::collections::BTreeSet;

/// These values come from the host's selected profile and reviewed artifact.
#[derive(Clone, PartialEq, Eq)]
pub struct Principal {
    pub plugin: String,
    pub artifact: String,
    pub account: String,
    pub generation: String,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    DraftRead,
    DraftWrite { action: String },
    AttachmentRead,
    DecryptedContent,
}

fn valid(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && !value.contains(char::is_control)
}

impl Permission {
    fn valid(&self) -> bool {
        match self {
            Self::DraftWrite { action } => valid(action),
            Self::DraftRead | Self::AttachmentRead | Self::DecryptedContent => true,
        }
    }
}

#[derive(Default)]
pub struct Broker {
    active: Option<(Principal, BTreeSet<Permission>)>,
}

impl Broker {
    /// Replacing a grant invalidates the previous approval even on failure.
    /// Lists are compared independent of order. Duplicates are invalid.
    pub fn approve(
        &mut self,
        owner: Principal,
        declared: &[Permission],
        approved: &[Permission],
    ) -> bool {
        self.revoke();
        let rules: BTreeSet<_> = declared.iter().cloned().collect();
        if ![
            &owner.plugin,
            &owner.artifact,
            &owner.account,
            &owner.generation,
        ]
        .into_iter()
        .all(|v| valid(v))
            || matches!(
                owner.plugin.as_str(),
                "plunder.blank-subject" | "plunder.follow-ups"
            )
            || rules.is_empty()
            || rules.len() != declared.len()
            || rules.len() != approved.len()
            || !rules.iter().all(Permission::valid)
            || rules != approved.iter().cloned().collect()
        {
            return false;
        }
        self.active = Some((owner, rules));
        true
    }

    pub fn revoke(&mut self) {
        self.active = None;
    }

    fn permits(&self, caller: &Principal, rule: &Permission) -> bool {
        self.active
            .as_ref()
            .is_some_and(|(owner, rules)| owner == caller && rules.contains(rule))
    }

    pub fn read_draft(&self, caller: &Principal) -> bool {
        self.permits(caller, &Permission::DraftRead)
    }

    pub fn propose_edit(&self, caller: &Principal, action: &str) -> bool {
        self.permits(
            caller,
            &Permission::DraftWrite {
                action: action.into(),
            },
        )
    }

    pub fn read_attachment(&self, caller: &Principal, decrypted: bool) -> bool {
        self.permits(caller, &Permission::AttachmentRead)
            && (!decrypted || self.permits(caller, &Permission::DecryptedContent))
    }
}

#[cfg(test)]
fn work() -> Principal {
    Principal {
        plugin: "example.rules".into(),
        artifact: "reviewed".into(),
        account: "work".into(),
        generation: "one".into(),
    }
}

#[test]
fn approvals_are_exact_and_sensitive_content_needs_separate_consent() {
    use Permission::*;
    let mut broker = Broker::default();
    let caller = work();
    let edit = DraftWrite {
        action: "label".into(),
    };
    let rules = [edit.clone(), AttachmentRead];
    assert!(broker.approve(work(), &rules, &[AttachmentRead, edit]));
    assert!(broker.propose_edit(&caller, "label"));
    assert!(!broker.propose_edit(&caller, "rewrite"));
    assert!(!broker.read_draft(&caller));
    assert!(broker.read_attachment(&caller, false));
    assert!(!broker.read_attachment(&caller, true));
    for other in [
        Principal {
            account: "home".into(),
            ..work()
        },
        Principal {
            generation: "two".into(),
            ..work()
        },
        Principal {
            plugin: "other".into(),
            ..work()
        },
        Principal {
            artifact: "updated".into(),
            ..work()
        },
    ] {
        assert!(!broker.read_attachment(&other, false));
    }
    assert!(!broker.approve(work(), &rules, &[AttachmentRead, AttachmentRead]));
    assert!(!broker.read_attachment(&caller, false));
    let all = [DraftRead, AttachmentRead, DecryptedContent];
    assert!(broker.approve(work(), &all, &all));
    assert!(broker.read_attachment(&caller, true));
    broker.revoke();
    assert!(!broker.read_draft(&caller));
}
