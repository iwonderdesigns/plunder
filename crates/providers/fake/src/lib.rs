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

/// The original and reply share one provider thread. The fixture clock uses
/// 28 December 2026, 10:42 and 10:45 UTC respectively, in SDK milliseconds.
pub fn follow_up_headers(row: &serde_json::Value) -> Option<serde_json::Value> {
    const ORIGINAL_MS: i64 = 1_798_454_520_000;
    let id = row["id"].as_str().filter(|id| !id.is_empty())?;
    let account = row["account"].as_str()?;
    if !matches!(account, "work" | "personal") {
        return None;
    }
    if let Some(operation) = row["sent"].as_str() {
        return Some(serde_json::json!({
            "account": account, "thread": format!("sent:{id}"), "id": operation,
            "from": format!("{account}@example.invalid"), "to": [row["to"].as_str()?],
            "subject": row["subject"].as_str()?, "timestamp": 1_798_454_700_000_i64
        }));
    }
    let (thread, timestamp) = match (account, row["providerId"].as_str()) {
        ("work", Some("sample-winter-proofs-reply")) => ("1", ORIGINAL_MS + 180_000),
        (_, None) => (id, ORIGINAL_MS),
        _ => return None,
    };
    Some(serde_json::json!({
        "account": account, "thread": thread, "id": id,
        "from": row["from"].as_str()?, "to": [], "subject": row["subject"].as_str()?,
        "timestamp": timestamp
    }))
}

/// Replay the same provider delivery to exercise reconnect and deduplication.
pub fn reply() -> Message {
    serde_json::from_str(include_str!("../../../../fixtures/reply.json"))
        .expect("the checked-in reply must be valid")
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

/// These optional local resources belong only to the matching fixture keys.
/// Keep them off the header and search paths, including for existing profiles.
pub fn enrich_detail(key: MessageKey, detail: &mut serde_json::Value) {
    match (key.account_id.as_str(), key.id) {
        ("personal", 5) => {
            let source = include_str!("../../../../fixtures/winter-issue.html");
            let test_source;
            let html = if let Some(port) = std::env::var("PLUNDER_FAKE_HTTP_PORT")
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
            {
                test_source = source.replace(
                    "https://images.example.invalid",
                    &format!("http://127.0.0.1:{port}"),
                );
                &test_source
            } else {
                source
            };
            if let Some(sheet) = plunder_mail::sheet::newsletter(html) {
                detail["sheet"] = serde_json::json!(sheet);
            }
        }
        ("work", 1) if detail["attachment"] == "Cover.jpg" => {
            detail["previewCover"] = true.into();
            // Fictional JPEG size. The preview is a separate bundled illustration.
            detail["coverSizeMB"] = 2.4.into();
        }
        _ => {}
    }
}

// JPEG export of the same 800 × 280 illustration as the desktop preview.
// Its actual byte count is independent of the fictional display size.
const COVER: &[u8] = include_bytes!("../../../../fixtures/cover.jpg");

pub fn attachment(key: MessageKey) -> Option<plunder_mail::Attachment> {
    Some(plunder_mail::Attachment {
        message: key,
        revision: 0,
        part: 1,
        size: fetch_attachment(key)?.len(),
    })
}

pub fn fetch_attachment(key: MessageKey) -> Option<&'static [u8]> {
    match (key.account_id.as_str(), key.id) {
        ("work", 1) => Some(COVER),
        ("work", 7) => Some(include_bytes!("../../../../fixtures/proofs.pdf")),
        ("personal", 9) => Some(b"Winter postcard from the observatory."),
        _ => None,
    }
}

/// Scroll and selection fixture, enabled only for disposable test services.
pub fn extend_sample(messages: &mut Vec<Message>) {
    let mut accounts = Vec::new();
    for m in messages.iter() {
        if !accounts.iter().any(|(id, _)| *id == m.key.account_id) {
            accounts.push((m.key.account_id, m.account.clone()));
        }
    }
    for id in 100..228 {
        for (account_id, account) in &accounts {
            messages.push(Message {
                key: MessageKey {
                    account_id: *account_id,
                    id,
                },
                account: account.clone(),
                sender: "Sample sender".into(),
                subject: format!("Window sample {id}"),
                preview: "Synthetic paging example".into(),
                body: format!("Window body {id}"),
                unread: id % 2 == 0,
                ..Message::default()
            });
        }
    }
}
