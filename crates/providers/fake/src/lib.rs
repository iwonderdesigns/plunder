//! The preview's only source of mail. The fixture is compiled into the service.
use plunder_mail::{Message, MessageKey, SampleTime};
use std::time::Duration;

pub const NOW: SampleTime = SampleTime {
    date: "Mon, Dec 28, 2026",
    time: "10:45 AM",
};

/// Slow one of the two rows with ID 3 for repeatable selection races.
pub fn detail_delay(key: MessageKey) -> Duration {
    if key.id == 3 && key.account_id.as_str() == "work" {
        let ms = std::env::var("PLUNDER_FAKE_DELAY_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        Duration::from_millis(ms.min(3000))
    } else {
        Duration::ZERO
    }
}

pub fn messages() -> Vec<Message> {
    let mut messages: Vec<Message> =
        serde_json::from_str(include_str!("../../../../fixtures/inbox.json"))
            .expect("the checked-in sample mailbox must be valid");
    // Simulate a provider-supplied snippet from the local fixture.
    for m in &mut messages {
        if m.preview.is_empty() {
            m.preview = m.body.chars().take(160).collect();
        }
    }
    messages
}
