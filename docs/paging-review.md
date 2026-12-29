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

The timings exclude Keychain, process launch, IPC and Qt rendering. Cold desktop launch and scrolling remain unmeasured. The service still holds the small preview's full mailbox for edits, search and offset lookup. At the time of this baseline, desktop and CLI collected every page before presenting the list. The test does not establish interactive performance with 100,032 messages.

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

Store reopen increased from 489 ms to 1,154 ms at p95. Startup still checks the encrypted databases and loads the complete sample mailbox. That startup cost remains open. The search figures cover store queries only. At this baseline the desktop collected all matching keys over IPC before showing them. Queries shorter than three characters use a literal scan and are outside this benchmark.

The regression suite checks that edits remove old terms, failed saves roll back index changes, a missing index can be rebuilt, and duplicate local IDs in separate accounts stay distinct across result pages. IPC restarts collection if a delivery or edit changes the revision.

## Desktop navigation

For larger profiles the desktop requests a range around the viewport, plus the selected header so the reader stays on the same conversation while the list scrolls. The service still reconstructs the mailbox at startup and computes matching positions across the active view. Broad search terms can require walking all matching keys inside the service. The CLI and small sample profiles still collect all headers.

```sh
cargo test --locked --release -p plunder-store encrypted_window_baseline -- --ignored --nocapture
```

On the same Apple M6 with macOS 27.2.1, the optimized test opened the encrypted 100,032-message fixture once. Each of 30 iterations cleared the navigation cache, loaded the first unified inbox window with no search term, then moved to a different deep offset while keeping Personal 1 selected. Both windows held 96 headers.

| Store operation | Median | p95 |
| --- | ---: | ---: |
| Build matching positions, counts and initial window | 1.297 ms | 1.564 ms |
| Read a distant window with cached positions | 0.396 ms | 0.413 ms |

The timings exclude startup, IPC and Qt. The separate Qt test `windowedNavigation` runs a disposable 267-conversation inbox. It scrolls away from the selection, archives and restores Work 227 through the CLI while Personal 227 remains selected, moves 115 rows by keyboard, clears a search and opens Drafts. The store test checks scoped unread counts, search previews, empty results and omission of bodies.

Cocoa comparisons used Main in light and Omarchy-Inbox in Tokyo Night at 1440 × 1024 logical pixels, then Omarchy-Reader and Omarchy-List in Tokyo Night at 800 × 1000. The capture scale was 0.875. The initial selection, list geometry and tiled return matched the intended layout. The preview has extra sample rows and badges, macOS omits Linux keycaps, and Follow-ups is disabled by default. The tiled reader retains a taller image preview and a Preview action. Wayland rendering and desktop frame timings remain unverified.

### Scrolling after a page refresh

On Omarchy x86-64, four of five focused runs stayed at offset 171 after
Undo and an immediate scroll to the beginning. A queued selection reveal
could move the list back after the scroll. In `1bf06d0`, a paged list
restores its selection during the model reset. The extended
`windowedNavigation` test verifies that the viewport reaches the beginning,
the first page is loaded and no replacement request remains pending. Five
focused runs passed with the extended assertions.

The offscreen Tokyo Night comparison used Omarchy-Inbox at 1440 × 1024
and Omarchy-List at 800 × 1000. The first row retained its focus outline
and unread gutter. The large fixture adds rows and changes the counts.
The desktop also shows the attachment icon, Sample indicator and Preview
action in the wide layout.

## Local expressions

On macOS 27.2.1 arm64, the optimized schema 10 test evaluated `account:work is:unread subject:synthetic` over 100,032 synthetic messages in an open encrypted store. Across 30 runs, median latency was 2.19 ms and p95 was 2.58 ms. Each run counted 33,333 matches and returned the first 200 keys. This measures private query evaluation over loaded mail without extracted documents. It excludes startup, IPC, desktop rendering and history writes. Broad regular expressions and document-heavy profiles need separate measurements.

```sh
cargo test --locked --release -p plunder-store local_query_baseline -- --ignored --nocapture
```
