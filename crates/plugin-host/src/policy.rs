//! Host-side policy checks. An approval does not install code or perform I/O.
use std::collections::BTreeSet;

/// These values come from the host's selected profile and reviewed artifact.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Principal {
    pub plugin: String,
    pub artifact: String,
    pub account: String,
    pub generation: String,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Permission {
    #[serde(rename = "identity.use")]
    IdentityUse { address: String },
    #[serde(rename = "mail.send")]
    MailSend { recipient: String },
    #[serde(rename = "command.run")]
    Command {
        executable: String,
        args: Vec<String>,
    },
    #[serde(rename = "network")]
    Network { domain: String },
    #[serde(rename = "attachments.upload")]
    Upload { destination: String },
    #[serde(rename = "draft.read")]
    DraftRead,
    #[serde(rename = "draft.write")]
    DraftWrite { action: String },
    #[serde(rename = "attachments.read")]
    AttachmentRead,
    #[serde(rename = "decrypted")]
    DecryptedContent,
}

fn valid(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && !value.contains(char::is_control)
}

impl Permission {
    fn valid(&self) -> bool {
        match self {
            Self::MailSend { recipient } | Self::IdentityUse { address: recipient } => {
                valid(recipient)
                    && recipient
                        .parse::<email_address::EmailAddress>()
                        .is_ok_and(|addr| {
                            addr.email() == *recipient && addr.display_part().is_empty()
                        })
            }
            Self::Command { executable, args } => {
                valid(executable)
                    && executable.starts_with('/')
                    && executable[1..]
                        .split('/')
                        .all(|part| !matches!(part, "" | "." | ".."))
                    && args.iter().all(|a| !a.contains('\0'))
            }
            Self::Network { domain } => dns_name(domain),
            Self::Upload { destination } => {
                valid(destination)
                    && url::Url::parse(destination).is_ok_and(|u| {
                        u.scheme() == "https"
                            && u.domain().is_some_and(dns_name)
                            && u.username().is_empty()
                            && u.password().is_none()
                            && u.port().is_none()
                            && u.query().is_none()
                            && u.fragment().is_none()
                    })
            }
            Self::DraftWrite { action } => valid(action),
            Self::DraftRead | Self::AttachmentRead | Self::DecryptedContent => true,
        }
    }
}

#[derive(Default)]
pub struct Broker {
    epoch: std::sync::Arc<()>,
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
        self.epoch = std::sync::Arc::new(());
        self.active = None;
    }

    fn permits(&self, caller: &Principal, rule: &Permission) -> bool {
        self.active
            .as_ref()
            .is_some_and(|(owner, rules)| owner == caller && rules.contains(rule))
    }

    /// The host supplies the enabled addresses for this account at use time.
    pub fn select_identity(&self, caller: &Principal, address: &str, enabled: &[String]) -> bool {
        self.permits(
            caller,
            &Permission::IdentityUse {
                address: address.into(),
            },
        ) && enabled.iter().any(|item| item == address)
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

fn dns_name(name: &str) -> bool {
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && matches!(url::Host::parse(name), Ok(url::Host::Domain(host)) if host==name)
}

impl Broker {
    /// An upload needs file access, the exact reviewed target and its host grant.
    pub fn upload_target(
        &self,
        caller: &Principal,
        target: &str,
        decrypted: bool,
    ) -> Option<url::Url> {
        if !self.read_attachment(caller, decrypted)
            || !self.permits(
                caller,
                &Permission::Upload {
                    destination: target.into(),
                },
            )
        {
            return None;
        }
        self.destination(caller, &[target])
    }

    /// Call before the initial request and again before following each redirect.
    /// Only the returned parsed URL is approved. Automatic redirects must be off.
    pub fn destination(&self, caller: &Principal, hops: &[&str]) -> Option<url::Url> {
        if hops.len() > 11 {
            return None;
        }
        let mut base = None;
        for hop in hops {
            if !valid(hop) || hop.contains('\\') {
                return None;
            }
            let target = url::Url::options()
                .base_url(base.as_ref())
                .parse(hop)
                .ok()?;
            let url::Host::Domain(domain) = target.host()? else {
                return None;
            };
            if target.scheme() != "https"
                || !target.username().is_empty()
                || target.password().is_some()
                || target.port().is_some()
                || !self.permits(
                    caller,
                    &Permission::Network {
                        domain: domain.into(),
                    },
                )
            {
                return None;
            }
            base = Some(target);
        }
        base
    }
}

#[test]
fn redirects_never_inherit_the_first_hosts_grant() {
    let mut broker = Broker::default();
    let grant = |domain: &str| {
        [Permission::Network {
            domain: domain.into(),
        }]
    };
    for bad in [
        "*",
        "*.example.invalid",
        "example.invalid.",
        "127.0.0.1",
        "127.1",
        "example.invalid:443",
    ] {
        assert!(!broker.approve(work(), &grant(bad), &grant(bad)));
    }
    let allowed = grant("files.example.invalid");
    assert!(broker.approve(work(), &allowed, &allowed));
    let start = "https://files.example.invalid/a";
    assert_eq!(
        broker.destination(&work(), &[start, "/b"]).unwrap().path(),
        "/b"
    );
    for bad in [
        "//other.invalid",
        "http://files.example.invalid",
        "//files.example.invalid:444",
        "//user@files.example.invalid",
        "//files.example.invalid.other.invalid",
        "//127.0.0.1",
    ] {
        assert!(broker.destination(&work(), &[start, bad, start]).is_none());
    }
    broker.revoke();
    assert!(broker.destination(&work(), &[start]).is_none());
}

impl Broker {
    /// The host resolves a reviewed tool to an absolute path. Compare literal
    /// arguments, preserving boundaries and order. This does not spawn a process.
    pub fn command(&self, caller: &Principal, executable: &str, args: &[String]) -> bool {
        self.permits(
            caller,
            &Permission::Command {
                executable: executable.into(),
                args: args.into(),
            },
        )
    }
}

#[test]
fn commands_match_one_exact_argument_vector() {
    let mut broker = Broker::default();
    let tool = "/opt/test/editor";
    let args = vec!["--label".to_owned(), "two words".to_owned()];
    let rule = |path: &str| {
        [Permission::Command {
            executable: path.into(),
            args: args.clone(),
        }]
    };
    for bad in ["editor", "/opt/../editor", "/opt//editor", "/opt/editor/"] {
        assert!(!broker.approve(work(), &rule(bad), &rule(bad)));
    }
    assert!(broker.approve(work(), &rule(tool), &rule(tool)));
    assert!(broker.command(&work(), tool, &args));
    assert!(!broker.command(&work(), "/other/editor", &args));
    assert!(!broker.command(&work(), tool, &["--label two words".into()]));
    assert!(!broker.command(&work(), tool, &args[..1]));
    assert!(!broker.command(&work(), tool, &[args[1].clone(), args[0].clone()]));
}

/// Keep blind recipients and automation history out of debug output.
#[derive(Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Envelope {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub generated_by: Vec<String>,
}

impl Broker {
    fn permits_mail(&self, caller: &Principal, mail: &Envelope) -> bool {
        let mut seen = BTreeSet::new();
        let recipients = mail.to.iter().chain(&mail.cc).chain(&mail.bcc);
        for recipient in recipients {
            if seen.len() >= 100
                || !seen.insert(recipient.to_lowercase())
                || !self.permits(
                    caller,
                    &Permission::MailSend {
                        recipient: recipient.clone(),
                    },
                )
            {
                return false;
            }
        }
        if seen.is_empty() || mail.generated_by.len() >= 4 {
            return false;
        }
        let mut history = BTreeSet::new();
        mail.generated_by
            .iter()
            .all(|id| valid(id) && id != &caller.plugin && history.insert(id))
    }
}

#[test]
fn mail_consent_covers_the_entire_envelope_and_origin_chain() {
    let mut broker = Broker::default();
    let recipient = "person@example.invalid".to_owned();
    let rules = [Permission::MailSend {
        recipient: recipient.clone(),
    }];
    assert!(broker.approve(work(), &rules, &rules));
    let mut mail = Envelope::default();
    assert!(!broker.permits_mail(&work(), &mail));
    mail.bcc.push(recipient.clone());
    assert!(broker.permits_mail(&work(), &mail));
    mail.to.push(recipient);
    assert!(!broker.permits_mail(&work(), &mail));
    mail.to.clear();
    mail.cc.push("other@example.invalid".into());
    assert!(!broker.permits_mail(&work(), &mail));
    mail.cc.clear();
    for history in [
        vec![work().plugin],
        vec!["a".into(), "a".into()],
        vec![" ".into()],
        vec!["a".into(), "b".into(), "c".into(), "d".into()],
    ] {
        mail.generated_by = history;
        assert!(!broker.permits_mail(&work(), &mail));
    }
}

/// A one-use, process-local reservation. Restart or reapproval requires
/// another review even if the new rules have identical contents.
pub struct Reservation {
    epoch: std::sync::Arc<()>,
    mail: Envelope,
}

impl Broker {
    pub fn reserve(&self, caller: &Principal, mail: &Envelope) -> Option<Reservation> {
        self.permits_mail(caller, mail).then(|| Reservation {
            epoch: self.epoch.clone(),
            mail: mail.clone(),
        })
    }

    /// Called on the host's final outbox envelope. Return provenance only.
    pub fn confirm(
        &self,
        caller: &Principal,
        reservation: Reservation,
        current: &Envelope,
    ) -> Option<Vec<String>> {
        if !std::sync::Arc::ptr_eq(&self.epoch, &reservation.epoch)
            || current != &reservation.mail
            || !self.permits_mail(caller, current)
        {
            return None;
        }
        let mut history = reservation.mail.generated_by;
        history.push(caller.plugin.clone());
        Some(history)
    }
}

#[test]
fn reservation_is_bound_to_one_approval_and_unchanged_envelope() {
    let mut broker = Broker::default();
    let rules = [Permission::MailSend {
        recipient: "reader@example.invalid".into(),
    }];
    let mail = Envelope {
        to: vec!["reader@example.invalid".into()],
        ..Default::default()
    };
    assert!(broker.approve(work(), &rules, &rules));
    let reserve = |broker: &Broker| broker.reserve(&work(), &mail).unwrap();
    let changed = Envelope {
        bcc: mail.to.clone(),
        ..Default::default()
    };
    assert!(
        broker
            .confirm(&work(), reserve(&broker), &changed)
            .is_none()
    );
    let old = reserve(&broker);
    broker.revoke();
    assert!(broker.approve(work(), &rules, &rules));
    assert!(broker.confirm(&work(), old, &mail).is_none());
    assert_eq!(
        broker.confirm(&work(), reserve(&broker), &mail),
        Some(vec![work().plugin])
    );
}

/// Trusted identity of the bundled Draft Tools worker. The caller supplies
/// the reviewed artifact and grant, never the identity of the loaded code.
pub fn draft_artifact() -> &'static str {
    use sha2::{Digest, Sha256};
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| {
        format!(
            "{:x}",
            Sha256::digest(include_bytes!("../../../plugins/draft-tools/bundle.js"))
        )
    })
}

pub fn draft_action(
    account: &str,
    generation: &str,
    artifact: &str,
    attachment: bool,
    apply: bool,
    approved: &[Permission],
) -> Option<(Principal, Broker)> {
    if artifact != draft_artifact() {
        return None;
    }
    let owner = Principal {
        plugin: "plunder.draft-tools".into(),
        artifact: artifact.into(),
        account: account.into(),
        generation: generation.into(),
    };
    let mut declared = vec![Permission::DraftRead];
    if attachment {
        declared.push(Permission::AttachmentRead)
    }
    if apply {
        declared.push(Permission::DraftWrite {
            action: "expand-template".into(),
        })
    }
    let mut broker = Broker::default();
    broker
        .approve(owner.clone(), &declared, approved)
        .then_some((owner, broker))
}

#[test]
fn connected_draft_grants_do_not_imply_other_actions() {
    let read = [Permission::DraftRead];
    let grant = |file, apply| draft_action("lab", "v1", draft_artifact(), file, apply, &read);
    assert!(grant(true, false).is_none());
    assert!(grant(false, true).is_none());
    assert!(draft_action("lab", "v1", "stale", false, false, &read).is_none());
    let (mut caller, broker) = grant(false, false).unwrap();
    assert!(broker.read_draft(&caller));
    assert!(!broker.propose_edit(&caller, "expand-template"));
    assert!(!broker.read_attachment(&caller, false));
    assert!(!broker.command(&caller, "/bin/echo", &[]));
    assert!(
        broker
            .destination(&caller, &["https://example.invalid"])
            .is_none()
    );
    caller.account = "other".into();
    assert!(!broker.read_draft(&caller));
}

#[test]
fn connected_identity_needs_both_approval_and_an_enabled_alias() {
    let caller = work();
    let alias = "studio@example.invalid";
    let allowed = [Permission::IdentityUse {
        address: alias.into(),
    }];
    let addresses = [alias.into(), "office@example.invalid".into()];
    let mut broker = Broker::default();
    assert!(broker.approve(caller.clone(), &allowed, &allowed));
    assert!(broker.select_identity(&caller, alias, &addresses));
    assert!(!broker.select_identity(&caller, alias, &[]));
    assert!(!broker.select_identity(&caller, &addresses[1], &addresses));
    assert!(!broker.select_identity(
        &Principal {
            account: "b".into(),
            ..caller
        },
        alias,
        &addresses
    ));
}

#[test]
fn upload_approval_is_bound_to_one_destination_and_account() {
    let mut broker = Broker::default();
    let target = "https://cloud.example.invalid/files/plan.pdf";
    let permissions = [
        Permission::AttachmentRead,
        Permission::Network {
            domain: "cloud.example.invalid".into(),
        },
        Permission::Upload {
            destination: target.into(),
        },
    ];
    assert!(broker.approve(work(), &permissions[..2], &permissions[..2]));
    assert!(broker.upload_target(&work(), target, false).is_none());
    assert!(broker.approve(work(), &permissions, &permissions));
    assert!(broker.upload_target(&work(), target, false).is_some());
    assert!(broker.upload_target(&work(), target, true).is_none());
    assert!(
        broker
            .upload_target(
                &work(),
                "https://cloud.example.invalid/files/other.pdf",
                false
            )
            .is_none()
    );
    let mut other = work();
    other.account = "other".into();
    assert!(broker.upload_target(&other, target, false).is_none());
    broker.revoke();
    assert!(broker.upload_target(&work(), target, false).is_none());
}
