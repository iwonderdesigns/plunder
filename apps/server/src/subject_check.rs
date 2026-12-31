//! Reviewed beforeSend hooks receive only the subject.
use crate::plugin_worker;

macro_rules! guard_source {
    ($directory:literal) => {
        concat!(
            include_str!(concat!("../../../plugins/", $directory, "/bundle.js")),
            "\nconst reviewed = ",
            include_str!(concat!("../../../plugins/", $directory, "/manifest.json")),
            ";\n",
            include_str!("sdk_adapter.js"),
            include_str!("send_guard.js")
        )
    };
}

pub(super) const SOURCE: &str = guard_source!("blank-subject");

// Provider commands run on a blocking thread. The runtime owns the timer and
// child process so timeout also terminates a stuck worker.
pub fn check(subject: &str) -> Option<bool> {
    tokio::runtime::Handle::current().block_on(decision(subject))
}

// The same supervised worker can participate in async sample draft checks.
pub async fn decision(subject: &str) -> Option<bool> {
    let input = serde_json::to_string(subject).ok()?;
    let output = plugin_worker::invoke(plugin_worker::Worker::Subject, input).await?;
    match output.as_str() {
        "allow" => Some(true),
        "cancel" => Some(false),
        _ => None,
    }
}
