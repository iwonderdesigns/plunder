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
    let open = |_: &Path| Profile::open_keyed(&path, String::new(), &[5; 32]);
    if path.metadata().unwrap().len() == 0 {
        seed_inbox(&open(&dir).unwrap());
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
