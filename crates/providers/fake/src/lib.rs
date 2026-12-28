//! The preview's only source of mail. The fixture is compiled into the service.
use plunder_mail::Message;

pub fn messages() -> Vec<Message> {
    serde_json::from_str(include_str!("../../../../fixtures/inbox.json"))
        .expect("the checked-in sample mailbox must be valid")
}
