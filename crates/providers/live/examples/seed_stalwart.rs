//! Developer-only IMAP APPEND helper for scripts/seed-stalwart.py.
//! Keep credentials inside Rust and keep writes out of the provider CLI.
use imap::types::Flag;
use plunder_secrets::{Secret, Service};
use serde::Deserialize;
use std::{io, net::TcpStream, path::Path, time::Duration};

#[derive(Deserialize)]
struct Fixture {
    id: String,
    raw: String,
    seen: bool,
    starred: bool,
}

fn seed() -> Result<(), &'static str> {
    let profile = std::env::var_os("PLUNDER_RUNTIME_DIR").ok_or("missing profile")?;
    let dir = Path::new(&profile)
        .canonicalize()
        .map_err(|_| "missing profile")?;
    let home = std::env::var_os("HOME").ok_or("missing home")?;
    let root = Path::new(&home)
        .join(".plunder/live")
        .canonicalize()
        .map_err(|_| "missing live directory")?;
    if dir.parent() != Some(root.as_path())
        || !dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("stalwart-imap-"))
        || !dir.join("readonly.sqlite").is_file()
    {
        return Err("expected an existing local Stalwart IMAP profile");
    }
    let (user, fixtures): (String, Vec<Fixture>) =
        serde_json::from_reader(io::stdin()).map_err(|_| "invalid fixtures")?;
    if fixtures.len() > 20
        || fixtures.iter().any(|f| {
            !f.id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-@.".contains(&b))
                || !f.id.ends_with("@seed.plunder.invalid")
                || f.raw.len() > 65536
                || !f.raw.contains(&format!("\r\nMessage-ID: <{}>\r\n", f.id))
        })
    {
        return Err("expected bounded synthetic fixtures");
    }

    // A Keychain prompt can outlast the server’s login timeout.
    let name = format!("{}/stalwart-imap", dir.to_str().ok_or("invalid path")?);
    let password = Secret::new(Service::Account, &name)
        .and_then(|entry| entry.get_text())
        .map_err(|_| "unlock the keyring and connect stalwart-imap first")?;
    let timeout = Duration::from_secs(10);
    let tcp = TcpStream::connect_timeout(&([127, 0, 0, 1], 993).into(), timeout)
        .map_err(|_| "local IMAP unavailable")?;
    tcp.set_read_timeout(Some(timeout))
        .map_err(|_| "timeout setup")?;
    tcp.set_write_timeout(Some(timeout))
        .map_err(|_| "timeout setup")?;
    let tls = native_tls::TlsConnector::new()
        .map_err(|_| "TLS setup")?
        .connect("localhost", tcp)
        .map_err(|_| "localhost certificate verification")?;
    let mut client = imap::Client::new(tls);
    client.read_greeting().map_err(|_| "IMAP greeting")?;
    let mut session = client
        .login(user, password.as_str())
        .map_err(|_| "IMAP login")?;
    drop(password);
    session.examine("INBOX").map_err(|_| "INBOX unavailable")?;
    let mut added = 0;
    for f in &fixtures {
        let matches = session
            .uid_search(format!("HEADER Message-ID \"<{}>\"", f.id))
            .map_err(|_| "Message-ID lookup")?;
        if !matches.is_empty() {
            continue;
        }
        let mut append = session.append("INBOX", f.raw.as_bytes());
        if f.seen {
            append.flag(Flag::Seen);
        }
        if f.starred {
            append.flag(Flag::Flagged);
        }
        append
            .finish()
            .map_err(|_| "APPEND failed or unconfirmed. Check INBOX before retrying")?;
        added += 1;
    }
    session.logout().map_err(|_| "IMAP logout")?;
    println!(
        "Local INBOX: {added} appended, {} already present.",
        fixtures.len() - added
    );
    Ok(())
}

fn main() -> Result<(), &'static str> {
    seed()
}
