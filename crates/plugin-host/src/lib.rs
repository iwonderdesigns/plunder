//! The host chooses the operation. No plugin-provided name confers authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Plugin {
    Subject,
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
    pub fn permissions(self) -> &'static [&'static str] {
        match self {
            Self::Subject => &["mail.headers", "send.cancel"],
            Self::FollowUps => &["mail.headers", "storage"],
        }
    }

    // mail.headers is narrowed to the reviewed projection for each callback.
    pub fn capabilities(self, operation: Operation) -> Option<&'static [Capability]> {
        use Capability::*;
        use Operation::*;
        match (self, operation) {
            (Self::Subject, BeforeSend) => Some(&[Subject, CancelSend]),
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
