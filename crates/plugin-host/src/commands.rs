//! Host-reviewed commands for connected mail. The plugin receives only the
//! existing reminder projection. The host owns label and Waiting for writes.
use super::Plugin;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    pub route: &'static str,
    pub waiting: bool,
}

impl Plugin {
    pub fn commands(self) -> &'static [Command] {
        const fn track(id: &'static str, label: &'static str) -> Command {
            Command {
                id,
                label,
                route: "local",
                waiting: true,
            }
        }
        const COMMANDS: &[Command] = &[
            track("track-studio", "Studio"),
            track("track-travel", "Travel"),
            track("track-receipts", "Receipts"),
        ];
        match self {
            Self::FollowUps => COMMANDS,
            Self::Subject | Self::Placeholders => &[],
        }
    }
}

#[test]
fn only_follow_ups_registers_local_commands() {
    for guard in Plugin::SEND_GUARDS {
        assert!(guard.commands().is_empty());
    }
    let mut ids = std::collections::HashSet::new();
    for command in Plugin::FollowUps.commands() {
        assert!(ids.insert(command.id));
        assert_eq!(command.route, "local");
    }
    assert_eq!(ids.len(), 3);
}
