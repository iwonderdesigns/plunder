//! Synthetic observer only. Connected plugins have no access to the journal.
use super::*;

fn accept(p: &Profile, account: &str, draft: &str) -> i64 {
    let input = json!({
        "generation": p.generation(account).unwrap(),
        "action": "queue", "id": draft, "revision": 0, "sender": "lab@example.invalid",
        "content": {
            "format": "plain", "recipient": "to@example.invalid",
            "subject": "Fixture", "body": "Hello"
        }
    });
    p.draft(account, &input).unwrap();
    p.dispatch_once(account, draft, 1, || Ok(draft.into()))
        .unwrap();
    p.db.query_row(
        "SELECT seq FROM after_send JOIN receipts USING(a,mid) WHERE a=? AND draft_id=?",
        params![account, draft],
        |r| r.get(0),
    )
    .unwrap()
}

// Each row stands for one durable effect (e.g. creating a reminder). The
// journal's profile-wide sequence is stable across delivery attempts.
fn observe(p: &Profile, account: &str, plugin: &str) -> Option<(i64, bool)> {
    let seq: i64 =
        p.db.query_row(
            "SELECT e.seq FROM after_send e JOIN connections USING(a,generation)
         LEFT JOIN fixture_effects f ON f.seq=e.seq AND f.plugin=?
         WHERE e.a=? AND coalesce(f.acked,0)=0 ORDER BY e.seq LIMIT 1",
            params![plugin, account],
            |r| r.get(0),
        )
        .optional()
        .unwrap()?;
    let created =
        p.db.execute(
            "INSERT INTO fixture_effects(plugin,seq) VALUES(?,?) ON CONFLICT DO NOTHING",
            params![plugin, seq],
        )
        .unwrap();
    Some((seq, created == 1))
}

fn acknowledge(p: &Profile, account: &str, plugin: &str, seq: i64) -> bool {
    let updated =
        p.db.execute(
            "UPDATE fixture_effects SET acked=1 WHERE plugin=?1 AND seq=?2 AND acked=0
         AND EXISTS(SELECT 1 FROM after_send JOIN connections USING(a,generation)
                    WHERE a=?3 AND seq=?2)",
            params![plugin, seq, account],
        )
        .unwrap();
    updated == 1
}

#[test]
fn replay_is_ordered_and_scoped_to_account_and_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        Profile::open_keyed(&dir.path().join("readonly.sqlite"), String::new(), &[7; 32]).unwrap()
    };
    let p = open();
    p.db.execute_batch(
        "CREATE TABLE fixture_effects(
            plugin TEXT NOT NULL, seq INTEGER NOT NULL REFERENCES after_send ON DELETE CASCADE,
            acked INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(plugin,seq));",
    )
    .unwrap();
    for account in ["a", "b"] {
        p.db.execute(
            "INSERT INTO accounts VALUES(?,?,'lab@example.invalid','connected')",
            params![account, json!(Config::Gmail).to_string()],
        )
        .unwrap();
        p.access(account, true).unwrap();
        p.configure_sender(account, &json!({"address":"lab@example.invalid"}))
            .unwrap();
    }
    let first = accept(&p, "a", "first");
    let other = accept(&p, "b", "first");
    let second = accept(&p, "a", "second");
    assert_eq!(observe(&p, "a", "one"), Some((first, true)));
    assert_eq!(observe(&p, "a", "two"), Some((first, true)));
    assert_eq!(observe(&p, "b", "one"), Some((other, true)));
    assert!(!acknowledge(&p, "b", "one", first));
    assert!(!acknowledge(&p, "a", "one", second));
    assert!(acknowledge(&p, "a", "two", first));
    // Stop after the effect but before plugin one acknowledges either event.
    drop(p);
    let p = open();
    assert_eq!(observe(&p, "a", "two"), Some((second, true)));
    assert_eq!(observe(&p, "a", "one"), Some((first, false)));
    assert!(acknowledge(&p, "a", "one", first));
    assert!(!acknowledge(&p, "a", "one", first));
    assert_eq!(observe(&p, "a", "one"), Some((second, true)));
    assert!(acknowledge(&p, "a", "one", second));
    drop(p);
    let p = open();
    assert_eq!(observe(&p, "a", "one"), None);
    assert_eq!(observe(&p, "a", "two"), Some((second, false)));
    assert_eq!(observe(&p, "b", "one"), Some((other, false)));

    // A new connection must not inherit pending work from an old grant.
    p.access("a", false).unwrap();
    assert!(!acknowledge(&p, "a", "two", second));
    assert_eq!(observe(&p, "a", "two"), None);
    p.db.execute("DELETE FROM accounts WHERE alias='a'", [])
        .unwrap();
    let remaining: i64 =
        p.db.query_row("SELECT count(*) FROM fixture_effects", [], |r| r.get(0))
            .unwrap();
    assert_eq!(remaining, 1);
    assert!(acknowledge(&p, "b", "one", other));
    assert_eq!(observe(&p, "b", "one"), None);
}
