//! A fixed, reviewed beforeSend hook. Only the subject crosses the pipe.
use crate::plugin_worker;

pub(super) const SOURCE: &str = concat!(
    include_str!("../../../plugins/blank-subject/bundle.js"),
    r#"
;(input => {
  if (plugin.id !== 'plunder.blank-subject' || plugin.apiVersion !== 1 ||
      plugin.version !== '1.0.0' ||
      !Array.isArray(plugin.permissions) || plugin.permissions.length !== 2 ||
      plugin.permissions[0] !== 'mail.headers' || plugin.permissions[1] !== 'send.cancel' ||
      !Array.isArray(plugin.events) || plugin.events.length !== 1 ||
      plugin.events[0] !== 'beforeSend') throw Error('Unexpected manifest')
  const subject = JSON.parse(input)
  if (typeof subject !== 'string') throw Error('Invalid subject')
  const ui = plugin.activate({ settings: { enabled: true } })
  const result = ui.hooks.beforeSend(Object.freeze({ subject }))
  if (result === undefined) return 'allow'
  if (result && typeof result === 'object' && !Array.isArray(result) &&
      Object.keys(result).length === 1 && Object.hasOwn(result, 'cancel') &&
      typeof result.cancel === 'string' && result.cancel.trim()) return 'cancel'
  throw Error('Invalid decision')
})
"#
);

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
