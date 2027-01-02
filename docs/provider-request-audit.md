# Mail provider request audit

2 January 2027 · Plunder 0.5.1 development checkout · macOS arm64

## Results

The baseline used disposable encrypted mailboxes, loopback HTTP and a scripted IMAP connection. The [HTTP regression tests](../crates/providers/live/src/submission/web_tests/requests.rs) exercise both the normal import and the case where another client tries a stale edit while the last header response is pending. The rejected edit no longer makes either provider repeat the page. Each test checks that all 40 headers are available locally.

| Operation | Gmail HTTP before → after | JMAP HTTP before → after |
| --- | ---: | ---: |
| Import 40 headers | 43 → 6 | 6 → 3 |
| Import with a rejected edit in another account | 85 → 6 | 9 → 3 |
| Immediately check again with no changes | 1 → 1 | 2 → 1 |
| Star 40 unstarred messages | 120 → 9 | 120 → 3 |

Counts exclude token exchange and login discovery. Gmail still verifies the login identity. JMAP's first request includes role discovery and its second uses a server-supplied total. The idle check uses the cached roles. The import excludes bodies and unrelated edits on the server.

In one selected IMAP folder the fallback still uses three searches, plus a grouped header fetch when new mail is present. A flag-only change now uses just the searches. A [scripted 40-star edit](../crates/providers/live/src/edits.rs) measured two UID FETCH commands and one UID STORE. The old estimate of 120 commands came from the previous per-message code. These totals exclude authentication, selection, other folders and any checks for older mail outside the date window.

## What changed

### Gmail

A 40-header import now sends one list request, four [multipart requests](../crates/providers/live/src/auth/batch.rs) and a history request. Google's [batching guide](https://developers.google.com/workspace/gmail/api/guides/batch) counts every inner call. At the [published method costs](https://developers.google.com/workspace/gmail/api/guides/quotas), the import still costs 807 units after login. Avoiding a repeated page matters more to quota than reducing HTTP overhead. For 40 stars, 80 minimal reads and one [batchModify](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/batchModify) cost 1,650 units, down from 1,800. Smaller groups use individual modifications and can use a complete matching response as confirmation.

The [budget](../crates/providers/live/src/quota.rs) is shared across processes using the same local profile, verified Google identity and OAuth project. The conservative rolling limits are 5,700 total units and 4,500 for background work. Background requests can use an initial 900 units and refill at 73 units per second, just below the sustained rate of 4,500 units per 61-second window. The rolling cap still applies during the initial burst. These are Plunder defaults. Other profiles, devices and applications have separate accounting. The private coordination file contains timing and aggregate usage. Its random name maps to the identity only in encrypted storage.

A quota response, including one inside a batch, preserves the local grant and applies a shared retry deadline. Repeated limits add exponential delay and jitter. The next session refreshes an expired access token. A rejected fresh credential can still require sign-in. Older logs did not distinguish quota failures from denied permission, so they cannot establish what caused a particular sign-in prompt.

On an established cursor, unambiguous [typed history](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.history/list) can remove a known deleted message or update its labels locally. Unknown IDs, incomplete pages, conflicting events and pending edits still require current state.

### Synchronization and edits

The [sync transaction](../crates/providers/live/src/sync.rs) protects only identities touched by validated edits in that account. It saves unrelated rows and the page checkpoint together. An IMAP move protects both the old and confirmed destination UID. Conflicting rows that still exist get a targeted readback. Reconciliation claims pending rows locally and releases the writer slot before network access.

[Grouped writes](../crates/providers/live/src/edits/bulk.rs) preserve per-message journals, confirmed indexes and undo snapshots. JMAP checks ifInState, per-ID results and readback. Ordinary IMAP flag writes use sets scoped to one folder and UIDVALIDITY. IMAP moves and Gmail-over-IMAP label moves retain their separate identity checks. A lost acknowledgement leaves pending rows for verification. The client never resubmits an uncertain edit during recovery.

The desktop records displayed messages locally, waits 500 ms to group views, then drains up to 16 at a time through the reusable writer. The writer checks the current connection generation, grant, queued IDs and outstanding edits. A manual unread clears the queued read. A dispatch already in progress can still occupy the writer. Navigation uses a separate reader.

### IMAP and JMAP

[IMAP change tracking](../crates/providers/live/src/imap_delta.rs) negotiates [CONDSTORE and QRESYNC](https://www.rfc-editor.org/rfc/rfc7162.html) before selection. It commits the folder's modification sequence only after a successful pass. The fallback separates new UIDs from flag updates and rotates through at most 250 older candidates per folder per pass. Age alone never proves deletion. The filtered Gmail All Mail view retains its explicit membership predicate. The encrypted cache remembers up to 5,000 excluded UIDs per account and invalidates exclusions on policy changes.

[JMAP result references](https://www.rfc-editor.org/rfc/rfc8620.html#section-3.7) combine Email/query and Email/get within advertised limits. A separate pre-scan state survives paging. The final Email/changes replay catches arrivals during the scan. Refreshing roles can share a request with the starting state. Both adapters cache roles for up to 15 minutes, recheck destinations before moves and invalidate on connection changes or failed destination checks. IMAP also checks Inbox UIDVALIDITY and relevant capabilities.

### Bodies and attachments

[Content fetching](../crates/providers/live/src/content.rs) stores provider references separately from the visible attachment manifest in the encrypted database. The connection generation and message identity scope each lookup. IMAP additionally verifies folder and UIDVALIDITY. A missing or inconsistent reference triggers rediscovery with a manifest check. Background work skips busy downloads. Foreground reads wait only on a matching message part and recheck the cache. JMAP groups up to four speculative bodies within the existing response limit. Automatic inbox caching, on-demand attachments and image privacy settings remain in effect.

## Verification and diagnostics

Run the following from the repository root with the development environment loaded.

```sh
cargo test --locked -p plunder-live
cargo test --locked -p plunder-live forty_headers_idle_and_bulk_edit -- --nocapture
cargo test --locked --release -p plunder-live latency::encrypted_reader -- --ignored --nocapture
bin/test
```

The release probe measured 30 warm reader responses per condition. Median and p95 were 227 and 495 microseconds idle, and 332 and 376 microseconds while a second client committed synthetic sync pages. They measure the local reader path. The network fixtures check counts and ordering. They do not estimate production latency or reproduce a live Google account.

The rotating connections log includes fixed operation names, elapsed time, outcome and aggregate counters for instrumented requests, Gmail units, pacing waits and conflicts. Set `PLUNDER_REQUEST_COUNTS=1` to include local cache hits. Counters omit message and account identifiers, URLs, provider response text, mail and credentials. They are diagnostic estimates. Use provider-side reporting to verify actual quota usage across devices and projects.
