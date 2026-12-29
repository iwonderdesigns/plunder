use super::*;
use plunder_domain::LocalSearch::*;
use plunder_mail::Attachment;
use serde_json::json;

fn query(text: &str) -> plunder_domain::LocalSearch {
    Query {
        expression: text.into(),
        private: true,
    }
}

#[test]
fn expressions_prompts_and_private_history_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut rows = paging::fixture(3, 3);
    rows[1].subject = "A quoted phrase".into();
    rows[1].date = "Mon, Dec 28, 2026".into();
    rows[1].body = "x:unsupported".into();
    let mut store = paging::seeded(dir.path(), rows);
    for term in [
        "account:personal AND (is:unread OR subject:\"quoted phrase\") -is:unread",
        "x:unsupported",
        "regex:\"quoted ph[a-z]+\"",
        "after:today before:2026/12/29",
    ] {
        assert_eq!(
            store.local_search(query(term)).unwrap()["messages"],
            json!([TARGET]),
            "{term}"
        );
    }
    for term in [
        "(",
        ")",
        "a OR",
        "is:",
        "NOT",
        "before:bad",
        "regex:\"(\"",
        "\"open",
        "$missing",
    ] {
        assert!(store.local_search(query(term)).is_err(), "{term}");
    }
    assert_eq!(store.local_search(History).unwrap(), json!([]));
    store
        .local_search(Save {
            name: "filter".into(),
            expression: "subject:$phrase account:$box".into(),
        })
        .unwrap();
    store.local_search(Limit(1)).unwrap();
    for expression in ["discard", "remember"] {
        store
            .local_search(Query {
                expression: expression.into(),
                private: false,
            })
            .unwrap();
    }
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    let run = |value: &str| Run {
        name: "filter".into(),
        params: [
            ("phrase".into(), value.into()),
            ("box".into(), "personal".into()),
        ]
        .into(),
    };
    assert_eq!(
        store.local_search(run("quoted phrase")).unwrap()["total"],
        1
    );
    assert_eq!(
        store.local_search(run("quoted OR account:work")).unwrap()["total"],
        0
    );
    assert!(
        store
            .local_search(Run {
                name: "filter".into(),
                params: Default::default()
            })
            .is_err()
    );
    let history = store.local_search(History).unwrap();
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["query"], "remember");
    store
        .local_search(Forget(history[0]["id"].as_i64().unwrap()))
        .unwrap();
    assert_eq!(store.local_search(History).unwrap(), json!([]));
    store.local_search(Limit(0)).unwrap();
    store
        .local_search(Query {
            expression: "nohistory".into(),
            private: false,
        })
        .unwrap();
    assert_eq!(store.local_search(History).unwrap(), json!([]));
}

#[test]
fn cached_documents_resume_and_late_results_cannot_revive_an_eviction() {
    let dir = tempfile::tempdir().unwrap();
    let mut rows = paging::fixture(1, 1);
    rows[1].attachment = "report.txt".into();
    let part = Attachment {
        message: TARGET,
        part: 1,
        revision: 0,
        size: BODY.len(),
    };
    let mut store = paging::seeded(dir.path(), rows);
    assert_eq!(
        store.local_search(query("filename:report")).unwrap()["total"],
        1
    );
    assert_eq!(
        store.local_search(query("-canary")).unwrap()["incomplete"],
        1
    );
    assert!(store.next_document().unwrap().is_none());
    store.cache_attachment(part, BODY.as_bytes()).unwrap();
    store.local_search(Pause(true)).unwrap();
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert!(store.next_document().unwrap().is_none());
    store.local_search(Pause(false)).unwrap();
    let job = store.next_document().unwrap().unwrap();
    store.finish_document(&job, None).unwrap();
    assert_eq!(store.local_search(Index).unwrap()["failed"], 1);
    store.local_search(Retry(TARGET)).unwrap();
    assert!(store.next_document().unwrap().is_some());
    assert!(store.finish_document(&job, Some(BODY)).unwrap());
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert!(store.next_document().unwrap().is_none());
    assert_eq!(
        store.local_search(query("canary")).unwrap()["messages"],
        json!([TARGET])
    );
    store.evict_attachment(part).unwrap();
    assert!(!store.finish_document(&job, Some(BODY)).unwrap());
    drop(store);
    let mut store = open(dir.path(), 7).unwrap();
    assert_eq!(store.local_search(query("canary")).unwrap()["total"], 0);
    assert_eq!(store.local_search(Index).unwrap()["indexed"], 0);
}

#[test]
#[ignore = "release local query benchmark with 100,032 synthetic messages"]
fn local_query_baseline() {
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let mut store = paging::seeded(dir.path(), paging::fixture(100000, 32));
    let mut samples = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        let result = store
            .local_search(query("account:work is:unread subject:synthetic"))
            .unwrap();
        samples.push(start.elapsed());
        assert_eq!(result["total"], 33333);
        assert_eq!(result["messages"].as_array().unwrap().len(), 200);
    }
    paging::report("local expression", samples);
}
