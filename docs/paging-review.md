# Encrypted header paging

The [release test](../crates/store/src/database/tests/paging.rs) creates a temporary SQLCipher profile with 100,000 Work messages and 32 Personal messages. The first 32 local IDs and provider IDs occur in both accounts. The input alternates accounts until Personal runs out. The test uses a synthetic key and removes its temporary directory on success.

```sh
cargo test --locked --release -p plunder-store encrypted_paging_baseline -- --ignored --nocapture
```

## Store measurements

Apple M6, macOS 27.2.1 arm64, optimized Rust release build. Display scale does not apply to this headless test. Seeding the profile took 1.105 seconds once, excluding fixture construction. Each of 30 runs opened a fresh database connection to the same files, read eight headers at offset zero, read the final eight at offset 100,024 and repeated that last read. Percentiles use nearest rank.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Reopen encrypted store | 478.07 ms | 489.18 ms |
| First page after reopen | 98.75 µs | 111.29 µs |
| Final page | 26.96 µs | 29.08 µs |
| Repeat final page | 16.67 µs | 18.71 µs |

Reopen includes startup validation and reconstruction of the in-memory mailbox. The OS file cache was left warm. The first page pays for preparing SQL statements. Later pages reuse them. The query plan test checks that SQLite seeks both covering rank indexes and avoids a temporary sort.

The timings exclude Keychain, process launch, IPC and Qt rendering. Cold desktop launch and scrolling remain unmeasured. The service still holds the small preview's full mailbox for edits, search and offset lookup. Desktop and CLI still collect every page before presenting the list. The test does not establish interactive performance with 100,032 messages.

## Correctness checks

The store suite covers migration from schema 4, failed header writes, missing headers, a delivery moving Personal 4 across a page boundary, and reopening after saving a draft. The IPC test restarts collection on a revision change. The Qt test `selectionFollowsAccountAcrossCliMoves` keeps Personal 3 selected while the CLI archives and restores Work 3 in the normal sample.

## Encrypted search

The header measurements above were recorded with schema 5 at `5659d3c`. The [schema 6 search test](../crates/store/src/database/tests/search.rs) uses the same fixture and hardware, with FTS5 enabled in both SQLCipher accounts.

```sh
cargo test --locked --release -p plunder-store encrypted_search_baseline -- --ignored --nocapture
```

Seeding with the indexes took 2.167 seconds. Each of 30 runs opened the store, searched for `fixture body` (all 100,032 messages), repeated the query, followed the cursor for the next 50 keys and searched for `body 100000` (one match). The OS file cache remained warm.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Reopen encrypted store | 1.138 s | 1.154 s |
| First 50 matching keys | 1.251 ms | 1.288 ms |
| Repeat first page | 0.194 ms | 0.212 ms |
| Next 50 matching keys | 0.178 ms | 0.193 ms |
| Single match | 0.645 ms | 0.659 ms |

Store reopen increased from 489 ms to 1,154 ms at p95. Startup still checks the encrypted databases and loads the complete sample mailbox. Investigate that cost when moving to a windowed model. The search figures cover store queries only. The desktop currently collects all matching keys over IPC before showing them. Queries shorter than three characters use a literal scan and are outside this benchmark.

The regression suite checks that edits remove old terms, failed saves roll back index changes, a missing index can be rebuilt, and duplicate local IDs in separate accounts stay distinct across result pages. IPC restarts collection if a delivery or edit changes the revision.
