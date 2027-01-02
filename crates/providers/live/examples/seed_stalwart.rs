//! Developer-only IMAP APPEND helper for scripts/seed-stalwart.py.
//! Keep credentials inside Rust and keep writes out of the provider CLI.
use imap::types::Flag;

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
        || !dir.join("mail.sqlite").is_file()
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
    let key = plunder_secrets::profile_key(&dir, false).map_err(|_| "unlock the keyring first")?;
    let password = {
        use std::fmt::Write;
        use zeroize::Zeroizing;
        let db = rusqlite::Connection::open_with_flags(
            dir.join("mail.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| "open connected mail")?;
        let mut pass = Zeroizing::new(String::from("x'"));
        for byte in key.iter() {
            write!(&mut *pass, "{byte:02x}").unwrap();
        }
        pass.push('\'');
        db.pragma_update(None, "key", pass.as_str())
            .map_err(|_| "unlock connected mail")?;
        Zeroizing::new(
            db.query_row(
                "SELECT secret FROM account_secrets WHERE a='stalwart-imap'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map_err(|_| "open Plunder and connect stalwart-imap first")?,
        )
    };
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
    if std::env::args().nth(1).as_deref() == Some("--archive") {
        use imap_proto::NameAttribute::{Archive, NoSelect};
        let caps = session.capabilities().map_err(|_| "IMAP capabilities")?;
        if !caps.has_str("MOVE") {
            return Err("IMAP MOVE unavailable");
        }
        for attempt in 0..2 {
            let names = session.list(None, Some("*")).map_err(|_| "IMAP LIST")?;
            let mut roles = names.iter().filter(|n| n.attributes().contains(&Archive));
            if let Some(folder) = roles.next() {
                if roles.next().is_some()
                    || folder.attributes().contains(&NoSelect)
                    || folder.name().eq_ignore_ascii_case("INBOX")
                {
                    return Err("Expected one selectable special-use Archive");
                }
                session
                    .examine(folder.name())
                    .map_err(|_| "Archive unavailable")?;
                session.logout().map_err(|_| "IMAP logout")?;
                println!("Verified the special-use Archive. Sync Plunder to refresh folder roles.");
                return Ok(());
            }
            if attempt != 0
                || !caps.has_str("CREATE-SPECIAL-USE")
                || names
                    .iter()
                    .any(|n| n.name().eq_ignore_ascii_case("Archive"))
            {
                return Err("Assign the Archive role in Stalwart and retry");
            }
            session
                .run_command_and_check_ok(r#"CREATE "Archive" (USE (\Archive))"#)
                .map_err(|_| "Cannot create special-use Archive")?;
        }
        return Err("Archive role missing after CREATE");
    }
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
