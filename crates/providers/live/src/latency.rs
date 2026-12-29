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
    std::thread::scope(|scope| {
        let (ready, started) = std::sync::mpsc::channel();
        let (stop, done) = std::sync::mpsc::channel();
        let worker = scope.spawn(move || {
            let _lock = lock_profile(dir, &["sync", "a"]).unwrap();
            for page in 0.. {
                let mut source = sync::fixtures::complete("Synthetic update");
                let batch = source.0.front_mut().unwrap().as_mut().unwrap();
                batch.rows = (0..50)
                    .map(|i| sync::Header {
                        id: format!("row-{page}-{i}"),
                        ..sync::fixtures::row("Synthetic update")
                    })
                    .collect();
                writer.pull("a", &mut source).unwrap();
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
        measure("sync");
        stop.send(()).unwrap();
        println!("Committed {} batches of 50 headers", worker.join().unwrap());
    });
}
