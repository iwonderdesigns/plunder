//! Opt-in release measurements on a disposable encrypted profile.
use super::*;
use std::time::{Duration, Instant};

fn report(name: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_micros();
    println!(
        "{name} ({} samples) median={}us p95={}us",
        samples.len(),
        percentile(50),
        percentile(95)
    );
}

#[test]
#[ignore = "release timing probe, see docs/reader-review.md"]
fn encrypted_reader() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("readonly.sqlite");
    let open = || Profile::open_keyed(&path, String::new(), &[5; 32]).unwrap();
    let writer = open();
    writer
        .db
        .execute_batch(
            r#"
        INSERT INTO accounts VALUES('a','"Gmail"','a','connected');
        INSERT INTO progress(a,state) VALUES('a','{"since":10}');
        INSERT INTO headers VALUES('a','body',11,'','','0','[]');
        INSERT INTO parts VALUES('a','body',0,zeroblob(8192));
    "#,
        )
        .unwrap();
    let input = json!({"generation":writer.generation("a").unwrap(),"id":"body"});
    let measure = |label: &str| {
        let mut session = reader::Reader::default();
        let frame = json!({"method":"desktop-read","account":"a","input":input});
        session.request(dir, &frame, |_| Ok(open())).unwrap();
        let mut reused = Vec::new();
        let mut startup = Vec::new();
        let mut first = Vec::new();
        let mut warm = Vec::new();
        for _ in 0..30 {
            let start = Instant::now();
            let result = session
                .request(dir, &frame, |_| panic!("reopened"))
                .unwrap();
            let encoded = serde_json::to_vec(&result).unwrap();
            reused.push(start.elapsed());
            assert!(encoded.len() >= 8192);
            let start = Instant::now();
            let _lock = lock_profile(dir, &["desktop-read", "a"]).unwrap();
            let reader = open();
            startup.push(start.elapsed());
            for samples in [&mut first, &mut warm] {
                let start = Instant::now();
                reader.check_generation("a", &input).unwrap();
                let body = reader.cached("a", "body", 0).unwrap().unwrap();
                samples.push(start.elapsed());
                assert_eq!(body.len(), 8192);
            }
        }
        report(&format!("{label} reused desktop response"), reused);
        report(&format!("{label} lock and open"), startup);
        report(&format!("{label} first cached read"), first);
        report(&format!("{label} repeat cached read"), warm);
    };
    measure("idle");
    let _lock = lock_profile(dir, &["sync", "a"]).unwrap();
    during_sync(writer, || measure("sync"));
}

fn during_sync(writer: Profile, measure: impl FnOnce()) {
    std::thread::scope(|scope| {
        let (ready, started) = std::sync::mpsc::channel();
        let (stop, done) = std::sync::mpsc::channel();
        let worker = scope.spawn(move || {
            for page in 0.. {
                commit_page(&writer, page);
                if page == 0 {
                    ready.send(()).unwrap();
                }
                if !matches!(
                    done.recv_timeout(Duration::from_millis(25)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    return page + 1;
                }
            }
            unreachable!()
        });
        started.recv().unwrap();
        measure();
        stop.send(()).unwrap();
        println!("Committed {} batches of 50 headers", worker.join().unwrap());
    });
}

fn commit_page(writer: &Profile, page: usize) {
    let mut source = sync::fixtures::complete("Synthetic update");
    let batch = source.0.front_mut().unwrap().as_mut().unwrap();
    batch.rows = (0..50)
        .map(|i| sync::Header {
            id: format!("row-{page}-{i}"),
            ..sync::fixtures::row("Synthetic update")
        })
        .collect();
    writer.pull("a", &mut source).unwrap();
}

// Spawned only by the opt-in Qt probe. Keep the fixture key and synthetic
// writer entirely out of the service executable.
#[test]
#[ignore = "requires the disposable Qt reader fixture"]
fn desktop_pipe() {
    let dir = std::env::current_dir().unwrap();
    assert!(dir.join("synthetic-reader").is_file());
    let path = dir.join("readonly.sqlite");
    let misses = dir.join("uncached").is_file();
    let open = |_: &Path| {
        let mut profile = Profile::open_keyed(&path, String::new(), &[5; 32])?;
        if misses {
            profile.test_imap = Some(loopback_imap);
        }
        Ok(profile)
    };
    if path.metadata().unwrap().len() == 0 {
        let profile = open(&dir).unwrap();
        seed_inbox(&profile);
        if misses {
            profile
                .db
                .execute_batch(
                    "BEGIN;
                DELETE FROM parts;
                UPDATE headers SET id='42-'||received WHERE a='a' AND received>=99950;
                COMMIT;",
                )
                .unwrap();
        }
    }
    reader::serve_pipe(&dir, io::stdin().lock(), io::stdout().lock(), open).unwrap();
}

#[test]
#[ignore = "requires the disposable Qt reader fixture"]
fn desktop_writer() {
    let dir = std::env::current_dir().unwrap();
    assert!(dir.join("synthetic-reader").is_file());
    let _lock = lock_profile(&dir, &["sync", "a"]).unwrap();
    let writer =
        Profile::open_keyed(&dir.join("readonly.sqlite"), String::new(), &[5; 32]).unwrap();
    for page in 0..400 {
        if !dir.join("sync").exists() {
            return;
        }
        commit_page(&writer, page);
        std::fs::write(dir.join("pages"), (page + 1).to_string()).unwrap();
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("desktop did not stop the synthetic sync");
}

fn seed_inbox(profile: &Profile) {
    profile.db.execute_batch(r#"
            BEGIN;
            INSERT INTO accounts VALUES('a','"Gmail"','a','connected'),('b','"Gmail"','b','connected');
            UPDATE connections SET generation='v1';
            INSERT INTO progress(a,state) VALUES('a','{"since":10}');
            INSERT INTO headers VALUES('b','small',1,'Lab','Small',0,'["INBOX"]');
            WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<100000)
            INSERT INTO headers SELECT 'a','m'||n,n,'Lab','Synthetic '||n,0,'["INBOX"]' FROM seq;
            INSERT INTO parts SELECT a,id,0,CAST(printf('%s %08180d',id,1) AS BLOB)
                FROM headers WHERE received >= 99950;
            COMMIT;
        "#).unwrap();
}

#[test]
#[ignore = "release timing probe, see docs/reader-review.md"]
fn unified_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("readonly.sqlite");
    let open = || Profile::open_keyed(&path, String::new(), &[5; 32]).unwrap();
    let old = open();
    let old_writer = open();
    old.db.execute_batch("DROP INDEX unified_newest").unwrap();
    seed_inbox(&old);
    let request = json!({"folder":"inbox","offset":0,"query":"","unread":false,
        "anchor":{"account":"a","id":"m99920","generation":"v1"}});
    let measure = |profile: &Profile, phase: &str| {
        let mut samples = Vec::new();
        for _ in 0..10 {
            let start = Instant::now();
            let page = profile.desktop_browse("*", &request).unwrap();
            samples.push(start.elapsed());
            assert_eq!(page["offset"], 50);
            assert_eq!(page["headers"][30]["id"], "m99920");
            // Allow the writer to commit between simulated refreshes.
            std::thread::sleep(Duration::from_millis(25));
        }
        report(phase, samples);
    };
    measure(&old, "original idle");
    during_sync(old_writer, || measure(&old, "original sync"));
    // Both runs should insert new messages, including after the upgrade.
    old.db
        .execute("DELETE FROM headers WHERE a='a' AND id LIKE 'row-%'", [])
        .unwrap();
    drop(old);
    let before = path.metadata().unwrap().len();
    let reader = open();
    println!(
        "Index growth: {} bytes",
        path.metadata().unwrap().len() - before
    );
    measure(&reader, "indexed idle");
    let writer = open();
    during_sync(writer, || measure(&reader, "indexed sync"));
}

// A fresh connection for each cache miss. No credentials, external host,
// platform keyring or provider endpoint is involved.
fn loopback_imap() -> Session<std::net::TcpStream> {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut socket, peer) = listener.accept().unwrap();
    assert_eq!(peer, stream.local_addr().unwrap());
    let timeout = Some(Duration::from_secs(3));
    stream.set_read_timeout(timeout).unwrap();
    socket.set_read_timeout(timeout).unwrap();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();
        let mut command = || lines.next().unwrap().unwrap();
        socket.write_all(b"* OK ready\r\n").unwrap();
        assert!(command().starts_with("a1 LOGIN "));
        socket.write_all(b"a1 OK login\r\n").unwrap();
        assert_eq!(command(), "a2 EXAMINE \"INBOX\"");
        socket
            .write_all(b"* OK [UIDVALIDITY 42] valid\r\na2 OK examined\r\n")
            .unwrap();
        let fetch = command();
        let uid = fetch
            .strip_prefix("a3 UID FETCH ")
            .unwrap()
            .strip_suffix(" (UID BODYSTRUCTURE)")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        write!(socket, "* 1 FETCH (UID {uid} BODYSTRUCTURE (\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 8192 1))\r\na3 OK structure\r\n").unwrap();
        assert_eq!(
            command(),
            format!("a4 UID FETCH {uid} (UID BODY.PEEK[1]<0.8192>)")
        );
        std::thread::sleep(Duration::from_millis(250));
        let body = format!("{:x<8192}", format!("42-{uid} "));
        write!(
            socket,
            "* 1 FETCH (UID {uid} BODY[1]<0> {{8192}}\r\n{body})\r\na4 OK fetched\r\n"
        )
        .unwrap();
    });
    let mut client = imap::Client::new(stream);
    client.read_greeting().unwrap();
    let mut inbox = client.login("fixture", "test").map_err(|_| ()).unwrap();
    let epoch = inbox.examine("INBOX").unwrap().uid_validity.unwrap();
    Session::Imap(Box::new(inbox), epoch, "INBOX".into(), Default::default())
}

#[test]
#[ignore = "requires loopback sockets"]
fn imap_miss_then_cached_read() {
    let mut p = sync::fixtures::profile();
    p.db.execute("INSERT INTO headers VALUES('a','42-7',7,'','',0,'[]')", [])
        .unwrap();
    p.test_imap = Some(loopback_imap);
    let input = json!({"generation": p.generation("a").unwrap(),"id":"42-7"});
    let result = p.desktop_read("a", &input).unwrap();
    let text = result["text"].as_str().unwrap();
    assert!(text.starts_with("42-7 "));
    assert_eq!(text.len(), 8192);
    p.test_imap = Some(|| panic!("repeated the download"));
    assert_eq!(result, p.desktop_read("a", &input).unwrap());
}

#[test]
#[ignore = "release timing probe for bounded activity searches"]
fn activity_search() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("readonly.sqlite");
    let open = || Profile::open_keyed(&path, String::new(), &[5; 32]).unwrap();
    let writer = open();
    seed_inbox(&writer);
    writer
        .db
        .execute_batch(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<10000)
         INSERT INTO activity(a,source,action,outcome,reversal)
         SELECT 'a','user','star','confirmed',n=1 FROM seq;",
        )
        .unwrap();
    let reader = open();
    let measure = |phase: &str| {
        let mut samples = Vec::new();
        for _ in 0..30 {
            let start = Instant::now();
            let page = reader.activity("a", json!({"query":"undo"})).unwrap();
            samples.push(start.elapsed());
            assert_eq!(page["entries"][0]["seq"], 1);
        }
        report(phase, samples);
    };
    measure("idle");
    during_sync(writer, || measure("sync"));
}

#[test]
fn new_inbox_body_is_ready_offline_without_being_marked_read() {
    let mut p = sync::fixtures::profile();
    let mut page = sync::fixtures::complete("new");
    let header = &mut page.0[0].as_mut().unwrap().rows[0];
    header.id = "42-7".into();
    header.received = chrono::Utc::now().timestamp();
    header.labels = vec!["INBOX".into()];
    p.pull("a", &mut page).unwrap();
    assert!(p.cached("a", "42-7", 0).unwrap().is_none());
    let mut session = loopback_imap();
    p.prefetch_bodies("a", &mut session).unwrap();
    // The fixture closes after one BODY.PEEK. A second download would fail.
    p.prefetch_bodies("a", &mut session).unwrap();
    p.test_imap = Some(|| panic!("opened a connection for a prefetched message"));
    let input = json!({"generation": p.generation("a").unwrap(),"id":"42-7"});
    let result = p.desktop_read("a", &input).unwrap();
    assert!(result["text"].as_str().unwrap().starts_with("42-7 "));
    assert!(
        p.headers("a", 0).unwrap()["headers"][0]["unread"]
            .as_bool()
            .unwrap()
    );
}
