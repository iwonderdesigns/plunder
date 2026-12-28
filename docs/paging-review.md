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
