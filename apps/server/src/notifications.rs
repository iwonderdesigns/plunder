//! Only the arrival signal crosses this boundary. Neither platform can receive
//! message text, identifiers or an action that opens the mailbox.
use std::{process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

pub type Notifier = Box<dyn Fn() + Send + Sync>;

pub fn for_profile(isolated: bool) -> Notifier {
    if isolated {
        return Box::new(|| {});
    }
    Box::new(|| {
        // A slow or unavailable desktop must never delay a mailbox operation.
        tokio::spawn(async {
            if !deliver(new_mail(cfg!(target_os = "macos"))).await {
                eprintln!("Plunder could not submit the new mail notification");
            }
        });
    })
}

fn new_mail(macos: bool) -> Command {
    if macos {
        let mut command = Command::new("/usr/bin/osascript");
        command.args([
            "-e",
            r#"display notification "New mail" with title "Plunder""#,
        ]);
        command
    } else {
        let mut command = Command::new("/usr/bin/notify-send");
        command.args(["--app-name=Plunder", "New mail"]);
        command
    }
}

async fn deliver(mut command: Command) -> bool {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    matches!(timeout(Duration::from_secs(3), status).await, Ok(Ok(exit)) if exit.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_without_actions() {
        let mac = new_mail(true);
        assert_eq!(
            mac.as_std().get_args().collect::<Vec<_>>(),
            [
                "-e",
                r#"display notification "New mail" with title "Plunder""#
            ]
        );
        let linux = new_mail(false);
        assert_eq!(
            linux.as_std().get_args().collect::<Vec<_>>(),
            ["--app-name=Plunder", "New mail"]
        );
    }

    #[tokio::test]
    async fn unavailable_helper() {
        assert!(!deliver(Command::new("/dev/null/missing")).await);
    }
}
