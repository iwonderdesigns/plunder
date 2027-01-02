use super::*;
use std::{collections::HashSet, io::Write, sync::mpsc};
use url::Url;

struct Matches {
    ids: Vec<String>,
    partial: bool,
}
impl Session {
    fn find(&mut self, q: &str) -> Result<Matches> {
        if q.is_empty() || q.len() > 512 || q.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        let (mut ids, more) = match self {
            Self::Gmail(w) => {
                if q.contains(['"', '\\']) {
                    return Err(Error::Invalid);
                }
                let mut url = Url::parse(&format!("{}/messages", w.gmail_base())).unwrap();
                url.query_pairs_mut()
                    .append_pair("q", &format!("\"{q}\""))
                    .append_pair("maxResults", "200");
                let v = w.get(url.as_str())?;
                let ids = v["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|m| Ok(pages::safe_id(field(m, "id")?)?.to_owned()))
                    .collect::<Result<Vec<_>>>()?;
                (ids, v["nextPageToken"].is_string())
            }
            Self::Jmap(w, url, id) => {
                let v = w.call(
                    url,
                    id,
                    "Email/query",
                    json!({"filter":{"text":q},"limit":200,"calculateTotal":true}),
                )?;
                let ids = v["ids"]
                    .as_array()
                    .ok_or(Error::Invalid)?
                    .iter()
                    .map(|id| Ok(id.as_str().ok_or(Error::Invalid)?.to_owned()))
                    .collect::<Result<Vec<_>>>()?;
                let more = v["total"].as_u64().is_none_or(|n| n > ids.len() as u64);
                (ids, more)
            }
            Self::Imap(c, epoch, ..) => {
                if !q.is_ascii() {
                    return Err(Error::Invalid);
                }
                let quoted = q.replace('\\', "\\\\").replace('"', "\\\"");
                let mut keys: Vec<_> = c
                    .uid_search(format!("TEXT \"{quoted}\""))
                    .map_err(offline)?
                    .into_iter()
                    .collect();
                keys.sort_unstable_by(|a, b| b.cmp(a));
                (
                    keys.into_iter().map(|k| format!("{epoch}-{k}")).collect(),
                    false,
                )
            }
        };
        let partial = more || ids.len() > 200;
        ids.truncate(200);
        Ok(Matches { ids, partial })
    }
}

#[derive(Default)]
struct Merge {
    seen: HashSet<(String, String)>,
}
impl Merge {
    fn accept(&mut self, a: &str, id: &str) -> bool {
        self.seen.insert((a.into(), id.into()))
    }
}
impl Profile {
    pub fn search(&self, q: &str, local_only: bool) -> Result<()> {
        self.stream(
            q,
            local_only,
            |v| writeln!(io::stdout().lock(), "{v}").map_err(offline),
            |a| self.ticket(a),
            |t, q| t.login().and_then(|mut s| s.find(q)),
        )
    }
    fn stream<T: Send>(
        &self,
        q: &str,
        local_only: bool,
        mut emit: impl FnMut(Value) -> Result<()>,
        ticket: impl Fn(&str) -> Result<T>,
        find: fn(T, &str) -> Result<Matches>,
    ) -> Result<()> {
        let mut merge = Merge::default();
        for mut row in self.hits(q)? {
            merge.accept(field(&row, "account")?, field(&row, "id")?);
            row["source"] = json!("local");
            emit(row)?;
        }
        let missing=self.db.query_row("SELECT count(*) FROM headers h WHERE NOT EXISTS(SELECT 1 FROM parts p WHERE p.a=h.a AND p.id=h.id AND p.part=0)",[],|r|r.get::<_,i64>(0))?;
        emit(json!({"localComplete":true,"uncachedBodies":missing}))?;
        if local_only {
            return Ok(());
        }
        let accounts = self
            .db
            .prepare("SELECT alias FROM accounts ORDER BY alias")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        // Each invocation owns its result channel. Late workers cannot publish to
        // a newer search. Keep database access on the owning thread.
        for aliases in accounts.chunks(4) {
            std::thread::scope(|scope| -> Result<()> {
                let (tx, rx) = mpsc::channel();
                for a in aliases {
                    match ticket(a) {
                        Err(e) => {
                            emit(json!({"account":a,"partial":true,"error":format!("{e:?}")}))?
                        }
                        Ok(t) => {
                            let tx = tx.clone();
                            scope.spawn(move || {
                                let result = find(t, q);
                                let _ = tx.send((a, result));
                            });
                        }
                    }
                }
                drop(tx);
                for (a, result) in rx {
                    self.record(a, &result)?;
                    match result {
                        Err(e) => {
                            emit(json!({"account":a,"partial":true,"error":format!("{e:?}")}))?
                        }
                        Ok(m) => {
                            for id in m.ids {
                                if merge.accept(a, &id) {
                                    emit(json!({"account":a,"id":id,"source":"provider"}))?
                                }
                            }
                            emit(json!({"account":a,"partial":m.partial}))?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::{sync::fixtures::*, *};
    #[test]
    fn local_search_never_requests_credentials_and_partial_results_follow_hits() {
        let p = profile();
        p.pull("b", &mut complete("match")).unwrap();
        for local in [true, false] {
            let mut events = vec![];
            p.stream(
                "match",
                local,
                |v| {
                    events.push(v);
                    Ok(())
                },
                |_| {
                    assert!(!local);
                    Err::<(), _>(Error::Offline)
                },
                |_, _| panic!("unexpected provider request"),
            )
            .unwrap();
            assert_eq!(events[0]["account"], "b");
            assert_eq!(events[1]["uncachedBodies"], 1);
            assert_eq!(events.len(), if local { 2 } else { 4 });
            if !local {
                assert_eq!(events[2]["partial"], true)
            }
        }
    }
    #[test]
    fn delayed_worker_merges_after_fast_results_and_does_not_leak_across_searches() {
        use std::time::Duration;
        let p = profile();
        p.pull("b", &mut complete("match")).unwrap();
        for query in ["match", "another"] {
            // Make A wait until B's completion is visible to the caller.
            // A timeout converts a buffering regression into a test failure.
            let (release, wait) = mpsc::channel();
            let wait = std::cell::RefCell::new(Some(wait));
            let mut events = vec![];
            p.stream(
                query,
                false,
                |event| {
                    if event["account"] == "b" && event["partial"] == false {
                        release.send(()).unwrap();
                    }
                    events.push(event);
                    Ok(())
                },
                |a| {
                    Ok(if a == "a" {
                        wait.borrow_mut().take()
                    } else {
                        None
                    })
                },
                |gate, query| {
                    let partial = gate.is_some();
                    if let Some(rx) = gate {
                        rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    }
                    Ok(Matches {
                        ids: vec!["same".into(), "same".into(), query.into()],
                        partial,
                    })
                },
            )
            .unwrap();
            assert_eq!(events[0]["source"] == "local", query == "match");
            assert_eq!(events[usize::from(query == "match")]["uncachedBodies"], 1);
            for alias in ["a", "b"] {
                let ids: Vec<_> = events
                    .iter()
                    .filter(|e| e["account"] == alias)
                    .filter_map(|e| e["id"].as_str())
                    .collect();
                assert_eq!(ids, ["same", query]);
            }
            assert_eq!(
                events.last().unwrap(),
                &json!({"account":"a","partial":true})
            );
        }
    }

    #[test]
    fn out_of_order_and_duplicate_results_are_scoped() {
        let mut m = Merge::default();
        assert!(m.accept("b", "same"));
        assert!(m.accept("a", "same"));
        assert!(!m.accept("b", "same"));
        assert!(!m.accept("a", "same"));
        assert!(Merge::default().accept("a", "same"));
    }
}
