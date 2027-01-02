//! Separate private pipes for foreground reads and mailbox writes. Retain
//! database handles and authenticated sessions, releasing locks per frame.
use super::*;
use std::io::{BufRead, Write};
use std::os::unix::fs::MetadataExt;

impl Profile {
    pub(super) fn desktop_browse(&self, a: &str, v: &Value) -> Result<Value> {
        let folder = field(v, "folder")?;
        let targets;
        let query = if folder == "notification" {
            targets = v["targets"]
                .as_array()
                .filter(|rows| !rows.is_empty())
                .ok_or(Error::Invalid)?;
            serde_json::to_string(targets).map_err(invalid)?
        } else {
            v["query"].as_str().ok_or(Error::Invalid)?.to_owned()
        };
        self.browse_rows(
            a,
            v["offset"].as_i64().ok_or(Error::Invalid)?,
            folder,
            &query,
            v["unread"].as_bool().ok_or(Error::Invalid)?,
            match (v["selection"] == true, v.get("anchor")) {
                (true, Some(_)) => return Err(Error::Invalid),
                (true, None) => mailbox::BrowsePage::Selection,
                (false, Some(row)) => mailbox::BrowsePage::Around {
                    owner: field(row, "account")?,
                    generation: field(row, "generation")?,
                    id: field(row, "id")?,
                },
                (false, None) if v["preview"] == true => mailbox::BrowsePage::Headers,
                (false, None) => mailbox::BrowsePage::Desktop,
            },
        )
    }
}

fn identity(dir: &Path) -> Result<(u64, u64)> {
    let file = dir
        .join("readonly.sqlite")
        .symlink_metadata()
        .map_err(storage)?;
    if !file.is_file() || dir.join("password.salt").try_exists().map_err(storage)? {
        return Err(Error::Storage);
    }
    Ok((file.dev(), file.ino()))
}

#[derive(Default)]
pub(super) struct Reader(Option<((u64, u64), Profile)>);

impl Reader {
    fn profile(
        &mut self,
        dir: &Path,
        open: impl FnOnce(&Path) -> Result<Profile>,
    ) -> Result<((u64, u64), &Profile)> {
        let id = identity(dir)?;
        if self.0.is_none() {
            let mut profile = open(dir)?;
            profile.pool.enabled = true;
            self.0 = Some((id, profile));
        }
        let (original, profile) = self.0.as_ref().unwrap();
        if *original != id {
            return Err(Error::Stale);
        }
        Ok((id, profile))
    }

    fn write_request(
        &mut self,
        dir: &Path,
        frame: &Value,
        open: impl FnOnce(&Path) -> Result<Profile>,
    ) -> io::Result<Value> {
        // The writer owns a separate lock only until the receipt is ready.
        let _locks = lock_profile(dir, &["edit", "desktop"])?;
        let execute = || -> Result<Value> {
            let a = field(frame, "account")?;
            if !valid(a) {
                return Err(Error::Invalid);
            }
            let input = &frame["input"];
            let (id, profile) = self.profile(dir, open)?;
            let response = match field(frame, "method")? {
                "edit" => profile.edit(a, input),
                "viewed" => profile.record_view(a, input, false),
                "flush-views" => profile.drain_views(a, input),
                "local-label" => profile.local_label(a, input),
                _ => Err(Error::Invalid),
            }?;
            if identity(dir)? != id {
                return Err(Error::Stale);
            }
            Ok(response)
        };
        execute().map_err(|e| io::Error::other(format!("provider edit: {e:?}")))
    }

    pub(super) fn request(
        &mut self,
        dir: &Path,
        frame: &Value,
        open: impl FnOnce(&Path) -> Result<Profile>,
    ) -> io::Result<Value> {
        let _locks = lock_profile(dir, &["desktop-reader"])?;
        self.execute(dir, frame, open)
            .map_err(|e| io::Error::other(format!("read-only provider: {e:?}")))
    }

    fn execute(
        &mut self,
        dir: &Path,
        frame: &Value,
        open: impl FnOnce(&Path) -> Result<Profile>,
    ) -> Result<Value> {
        let account = field(frame, "account")?;
        let method = field(frame, "method")?;
        let input = &frame["input"];
        let (id, profile) = self.profile(dir, open)?;
        Profile::expire_bodies(&profile.db)?;
        let result = match method {
            "desktop-read" if valid(account) => profile.desktop_read(account, input),
            "browse" if valid(account) || account == "*" => profile.desktop_browse(account, input),
            "headers" if valid(account) || account == "*" => profile.browse_rows(
                account,
                input.as_i64().ok_or(Error::Invalid)?,
                "all",
                "",
                false,
                mailbox::BrowsePage::Desktop,
            ),
            _ => Err(Error::Invalid),
        }?;
        if identity(dir)? != id {
            return Err(Error::Stale);
        }
        Ok(result)
    }
}

pub(super) fn serve(dir: &Path, writer: bool) -> io::Result<()> {
    let input = io::stdin().lock();
    if input.is_terminal() {
        return Err(io::Error::other("expected desktop pipe"));
    }
    frames(dir, input, io::stdout().lock(), Profile::open, writer)
}

fn frames(
    dir: &Path,
    mut input: impl BufRead,
    mut output: impl Write,
    open: impl Fn(&Path) -> Result<Profile>,
    writer: bool,
) -> io::Result<()> {
    let mut reader = Reader::default();
    loop {
        let mut bytes = Zeroizing::new(Vec::new());
        // Allow the usual 16 KiB input plus the method and account envelope.
        let n = input.by_ref().take(16_641).read_until(b'\n', &mut bytes)?;
        if n == 0 {
            return Ok(());
        }
        if n > 16_640 || !bytes.ends_with(b"\n") {
            return Err(io::Error::other("invalid reader frame"));
        }
        let frame =
            serde_json::from_slice(&bytes).map_err(|_| io::Error::other("invalid reader frame"))?;
        let response = if writer {
            reader.write_request(dir, &frame, &open)?
        } else {
            reader.request(dir, &frame, &open)?
        };
        writeln!(output, "{response}")?;
        output.flush()?;
    }
}

#[cfg(test)]
pub(super) fn serve_pipe(
    dir: &Path,
    input: impl BufRead,
    output: impl Write,
    open: impl Fn(&Path) -> Result<Profile>,
) -> io::Result<()> {
    frames(dir, input, output, open, false)
}

#[test]
fn reuse_releases_locks_and_rechecks_connection_and_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("readonly.sqlite");
    let open =
        |dir: &Path| Profile::open_keyed(&dir.join("readonly.sqlite"), String::new(), &[7; 32]);
    let writer = open(dir).unwrap();
    writer
        .db
        .execute_batch(
            r#"
        INSERT INTO accounts VALUES('lab','"Gmail"','lab','connected');
        INSERT INTO headers VALUES('lab','m',11,'','First',1,'["INBOX"]');
        INSERT INTO parts VALUES('lab','m',0,CAST('Synthetic' AS BLOB));
    "#,
        )
        .unwrap();
    let mut reader = Reader::default();
    let headers = json!({"method":"headers","account":"lab","input":0});
    let read = json!({"method":"desktop-read","account":"lab","input":{"id":"m","generation":writer.generation("lab").unwrap()}});
    let browse = json!({"method":"browse","account":"lab","input":{"offset":0,"folder":"all","query":"","unread":false}});
    let mut responses = Vec::new();
    let frames = format!("{headers}\n{read}\n");
    serve_pipe(dir, frames.as_bytes(), &mut responses, open).unwrap();
    let replies: Vec<Value> = responses
        .as_slice()
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["total"], 1);
    assert_eq!(replies[1]["text"], "Synthetic");
    let reuse = |_: &Path| panic!("reopened database");
    assert_eq!(reader.request(dir, &headers, open).unwrap()["total"], 1);
    {
        let _edit = lock_profile(dir, &["manage", "lab"]).unwrap();
        assert!(reader.request(dir, &read, reuse).is_err());
        writer
            .db
            .execute("UPDATE headers SET subject='Second'", [])
            .unwrap();
    }
    let sync = lock_profile(dir, &["tick"]).unwrap();
    assert_eq!(
        reader.request(dir, &browse, reuse).unwrap()["headers"][0]["subject"],
        "Second"
    );
    assert_eq!(
        reader.request(dir, &read, reuse).unwrap()["text"],
        "Synthetic"
    );
    assert!(lock_profile(dir, &["viewed", "lab"]).is_err());
    drop(sync);
    {
        let _view = lock_profile(dir, &["viewed", "lab"]).unwrap();
        let result = open(dir).unwrap().viewed("lab", &read["input"]).unwrap();
        assert_eq!(result["badges"]["inbox"], 0);
        assert_eq!(result["unread"], 0);
    }
    assert_eq!(
        reader.request(dir, &headers, reuse).unwrap()["headers"][0]["unread"],
        false
    );
    writer
        .db
        .execute("UPDATE connections SET generation='replacement'", [])
        .unwrap();
    assert!(
        reader
            .request(dir, &read, reuse)
            .unwrap_err()
            .to_string()
            .contains("Stale")
    );
    std::fs::rename(&path, dir.join("old")).unwrap();
    std::fs::File::create(&path).unwrap();
    assert!(
        reader
            .request(dir, &headers, reuse)
            .unwrap_err()
            .to_string()
            .contains("Stale")
    );
}

#[test]
fn incomplete_and_oversized_reader_frames_never_open_a_profile() {
    let tmp = tempfile::tempdir().unwrap();
    for bytes in [b"{}".to_vec(), vec![b' '; 16_641], b"invalid\n".to_vec()] {
        let mut output = Vec::new();
        assert!(
            serve_pipe(tmp.path(), bytes.as_slice(), &mut output, |_| panic!(
                "unexpected open"
            ))
            .is_err()
        );
        assert!(output.is_empty());
    }
}

#[test]
fn writer_releases_each_lock_and_rejects_replaced_grants() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let open =
        |dir: &Path| Profile::open_keyed(&dir.join("readonly.sqlite"), String::new(), &[9; 32]);
    let setup = open(dir).unwrap();
    setup
        .db
        .execute_batch(
            r#"INSERT INTO accounts VALUES('lab','"Gmail"','lab','connected');
    INSERT INTO headers VALUES('lab','m',11,'','First',1,'["INBOX"]');"#,
        )
        .unwrap();
    let mut writer = Reader::default();
    let mut frame = json!({"account":"lab","method":"local-label","input":{"generation":setup.generation("lab").unwrap(),"id":"m","label":"Studio"}});
    assert_eq!(
        writer.write_request(dir, &frame, open).unwrap()["updated"],
        1
    );
    let reuse = |_: &Path| panic!("reopened the writer");
    frame["input"]["label"] = json!("");
    assert_eq!(
        writer.write_request(dir, &frame, reuse).unwrap()["updated"],
        1
    );
    {
        let _exclusive = lock_profile(dir, &["manage", "lab"]).unwrap();
        assert!(writer.write_request(dir, &frame, reuse).is_err());
        setup.access("lab", true).unwrap();
    }
    assert!(
        writer
            .write_request(dir, &frame, reuse)
            .unwrap_err()
            .to_string()
            .contains("Stale")
    );
    frame["method"] = json!("desktop-read");
    assert!(writer.write_request(dir, &frame, reuse).is_err());
}
