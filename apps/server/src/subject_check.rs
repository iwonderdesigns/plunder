//! A fixed, reviewed beforeSend hook. Only the subject crosses the pipe.
use crate::plugin_worker;
use std::io;

const SOURCE: &str = concat!(
    include_str!("../../../plugins/blank-subject/bundle.js"),
    r#"
;(input => {
  if (plugin.id !== 'plunder.blank-subject' || plugin.apiVersion !== 1 ||
      plugin.permissions.join(',') !== 'mail.headers,send.cancel' ||
      plugin.events.join(',') !== 'beforeSend') throw Error('Unexpected manifest')
  const subject = JSON.parse(input)
  if (typeof subject !== 'string') throw Error('Invalid subject')
  const ui = plugin.activate({ settings: { enabled: true } })
  const result = ui.hooks.beforeSend({subject})
  if (result === undefined) return 'allow'
  if (typeof result?.cancel === 'string' && result.cancel.trim()) return 'cancel'
  throw Error('Invalid decision')
})
"#
);

pub fn child() -> io::Result<()> {
    plugin_worker::child(SOURCE)
}

// Provider commands run on a blocking thread. The runtime owns the timer and
// child process so timeout also terminates a stuck worker.
pub fn check(subject: &str) -> Option<bool> {
    let input = serde_json::to_string(subject).ok()?;
    let output = tokio::runtime::Handle::current()
        .block_on(plugin_worker::invoke("--subject-worker", input))?;
    match output.as_str() {
        "allow" => Some(true),
        "cancel" => Some(false),
        _ => None,
    }
}
