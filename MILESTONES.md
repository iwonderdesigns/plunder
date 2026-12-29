# Plunder implementation milestones

## Current checkpoint · 29 December 2026

**Resume at M3.2 and M0 / M4.5.** See the [session handoff](docs/session-handoff.md) for the next checks. Synthetic Linux runs covered progressive sync, image isolation and [reader latency](docs/reader-review.md#synthetic-reader-latency-on-linux). The [Mac frame probe](docs/reader-review.md#encrypted-reader-frames-on-macos) covers cached reads through Qt. Live download latency and clean-install WebEngine checks remain open. Continue with synthetic mail only.

| Milestone | Current evidence | Still needed |
| --- | --- | --- |
| M0–M1 | Desktop builds, sample mailbox and bundled Follow-ups pilot | Clean-machine packaging and remaining native platform checks |
| M2 | Encrypted preview storage, draft recovery, outbox, backups and local search | Remaining recovery and scale acceptance in [the preview checklist](#m2-through-m4--first-usable-mail-preview) |
| M3 | Synthetic coverage across M3.1–M3.6 | [Controlled account acceptance](docs/read-only-alpha.md#controlled-acceptance-run) on macOS and Linux, plus latency measurements |
| M4 | Connected work across all eleven sections, including the reader and privacy controls below | Provider acceptance, remaining feature gaps and release-artifact demonstrations |
| M5 | [Simulator coverage and a bounded service pilot](#m5--plugin-beta-verification) | Production integrations, containment and independent plugin verification |
| M6 | Release criteria documented | Release candidate and stable v1 remain ahead |

The checkmarks below record individual outcomes. The milestone exit criteria in [PLAN.md](PLAN.md#11-delivery-sequence) remain separate.

## M3 · Private read-only provider alpha

The [read-only alpha](docs/read-only-alpha.md) offers individual accounts and a combined cached desktop view. Manual and scheduled sync, paged headers and on-demand plain text stay isolated from the editable sample inbox. The following work has synthetic coverage. The live exit criteria in [PLAN.md](PLAN.md#m3--private-read-only-provider-alpha) remain open.

- M3.1 adds Gmail desktop OAuth, implicit TLS IMAP and same-origin JMAP bearer setup, scoped disconnect, reauthorization and removal.
- M3.2 adds resumable sync, stale cursor recovery and explicit body and attachment fetches.
- M3.3 adds unified counts, scoped caches, offline reads and new arrival events.
- M3.4 defaults provider access to reads and checks redaction and token destinations. M4 adds separate opt-in write grants.
- M3.5 covers the default 90-day range, all history, label overlap and five-minute automatic sync. Accounts without a saved schedule get the default. The unlocked desktop checks for due mail at startup and in the tray. Manual and custom schedules are preserved.
- M3.6 streams local results before provider IDs and reports partial coverage. Offline searches never open provider sessions.

On macOS arm64, the [Qt tests](tests/ui.cpp) cover account management (fa1aded), scheduled checks (382332e), duplicate IDs and notification coalescing (5b8e25f), scoped reads (4840f0e) and history selection (71d5e07, 3fbd498). The [search tests](crates/providers/live/src/search.rs) exercise delayed synthetic results (93a7027).

- [x] **M3.2 · Show mail during sync (P09).** In `0505294`, the [Qt test](tests/ui.cpp) on Omarchy x86-64 holds the next page during first sync, verifies visible headers and selection after insertion, then stops a scheduled sync with an open message. The [provider test](crates/providers/live/src/sync.rs) checks filtered and unified pages across an interrupted import. In `8e99f7e`, the desktop test opens mail during first sync, switches to Starred and back, and cancels downloads and scheduled sync independently. The [encrypted profile test](crates/providers/live/src/lib.rs) verifies concurrent reads and excludes duplicate syncs and account removal. Controlled provider verification remains open.
- [x] **M3.2 · Encrypted cache timing (P10).** The [release probe](docs/reader-review.md#encrypted-reader-timing-on-linux) in `13cb370` measured a median 249 ms to open the profile idle and 258 ms during sync. Looking up an 8 KiB cached body took under 1 ms. In `1b64d84` sync and PDF extraction request lower CPU priority.
- [x] **M3.2 · Reuse the encrypted reader (P10).** In `34230b6` and `f91ab2a`, the desktop reuses one encrypted connection for header pages, filters and message reads. The [synthetic release probe](docs/reader-review.md#encrypted-reader-timing-on-linux) measured a median 0.29 ms for a cached response while idle and 0.55 ms during sync. The desktop test covers reuse, lock, cancellation and failed replies.
- [x] **M3.2 · Unified inbox refresh (P10).** In `d3f2c15` and `14f80c9`, an index supports unified ordering and only IMAP loads all saved flags. [Mac release measurements](docs/reader-review.md#unified-inbox-refresh-timing) on 100,000 headers showed a median 48 ms to return the open message’s page during synthetic sync.
- [ ] **M3.2 follow-up · Slow content downloads.** A user reported that the read-only mailbox appears frozen during long downloads and gives no visible feedback. The delayed synthetic Qt test now covers feedback, cancellation and selection changes. Measure time to first feedback and display for cached and uncached messages on controlled accounts. In `cf0dc0f`, the [100,000-header Mac probe](docs/reader-review.md#encrypted-reader-frames-on-macos) measured 18.6 ms median to a warm cached frame idle and 21.4 ms during sync. The [Fedora ARM64 offscreen probe](docs/reader-review.md#encrypted-reader-frames-on-fedora-arm64) measured 16.2 ms idle and 16.9 ms during sync. In `77eb07e`, [loopback IMAP misses on Mac](docs/reader-review.md#uncached-imap-body-frames-on-apple-silicon) with a 250 ms delay showed progress before every body frame. Median feedback took 8.4 ms idle and 4.6 ms during sync. Repeat with real network stalls and keyring startup on controlled accounts when authorized.

## M4 · Connected mail progress

The [connected account guide](docs/read-only-alpha.md#editing-a-connected-mailbox)
covers opt-in edits, permission downgrade, individual and bulk commands,
encrypted local drafts and recovery. All verification so far uses synthetic
mail. M3 controlled acceptance and the M4 release demonstration remain open.

- M4.1 offers edit access at setup and a direct permission control for existing connections. It adds explicit grants and generation checks, read status, stars, provider-dependent archive and trash, Gmail label IDs, and readback after ambiguous failures. Cross-page selection uses an account-scoped snapshot of up to 5,000 matches and lets users stop after a group. Test against controlled accounts before relying on provider behavior. Desktop bulk edits group selections by account and report partial confirmation. Grouped Undo records confirmed read, star and reversible archive changes in encrypted storage and verifies provider state before reversing. Trash, local labels and IMAP moves remain outside grouped Undo.
- M4.2 adds a separate encrypted draft store for connected accounts, a shared Drafts view with account-scoped opens, editor checkpoints, revision conflicts, Cc and Bcc, and plain-text quotes for reply, reply all and forward. Attachments are copied into encrypted storage and survive loss of the source file. Wide readers open replies inline with expandable quoted text and independent Cc and Bcc controls. Provider draft sync remains open.
- M4.3 and M4.10 add debug-only sending for Gmail, JMAP and TLS SMTP. Synthetic tests cover recipient handling, Undo, Pending, restart without automatic dispatch and a lost response. Accepted SMTP copies appear in local Sent with attachments and stay independent of IMAP cursor resets. Real delivery and server-side Sent reconciliation still need controlled verification.
- M4.4 adds per-account format, Undo delay, missing attachment reminders and one new-message signature. Connected notifications can be muted or limited to starred arrivals per account. Advanced signature rules remain open.
- M4.5 adds address disclosure, reply actions, [isolated HTML rendering](docs/reader-review.md#connected-mail) for connected mail, plain-text fallback and attachment export. The reader supports one-time image approval and independent remote image and tracking pixel switches. Trusted senders, link opening and clean-system WebEngine checks remain open.
- M4.4 adds a retry screen for an unavailable account store. The startup test checks that a failed account lookup keeps sample commands disabled.
- M4.6 lets users choose the connected account before composing. The desktop test saves a checkpoint and reopens the draft under the chosen account. The debug sender supports verified JMAP identity selection persisted with the draft. Preferences can create and switch private profiles without closing the previous window. Gmail and SMTP aliases remain open.
- M4.7 uses connected accounts in the main sidebar, with cached Unified inbox, Starred, Sent, Archive and Trash, unread counts, local labels, local text search and unread filtering. Account smart folders store search text and unread filters in encrypted storage. Local snoozes survive sync and hide mail until the saved wake time without moving provider mail. The sample workspace is a separate session choice. Provider coverage depends on folder sync and role discovery.
- M4.8 adds list toggling for selected lines, keyboard-friendly formatting and posting above or below the quoted message. Check spelling uses AppKit on macOS and optional Enchant 2 on Linux, on demand.
- M4.9 adds an opt-in external body editor over standard streams. Reopening the draft after an adapter failure retains the previous successful edit. The controlled Gmail and JMAP draft-copy action checks the previous provider ID and Message-ID, preserves both versions and reconciles interrupted uploads. Automatic two-way draft sync remains open.
- M4.10 adds one encrypted message template per account with explicit insertion at the cursor and recipient, subject and account substitutions. In the controlled sender, local schedules persist in Pending and run on an eligible provider tick. Provider-side scheduling and conditional templates remain open.
- M4.11 restores connected built-in tabs and right, bottom or hidden reader positions separately from sample layouts. Account-specific tabs reopen in Unified inbox.
- M4.11 shows progress for scheduled and manual sync, with cancellation and a cache reload after stopping. A delayed synthetic poll in `liveMailbox` verifies that the current message remains readable.
- M3.2 follow-up now has cancellation, status and a delayed Qt regression in `liveMailbox`. Measure real fetch latency and background sync contention separately.

### Latest M4 checks · synthetic mail on macOS arm64 unless noted

- [x] **M4.1** · `76d9654` verifies grouped Undo against confirmed provider state. [Bulk workflow tests](tests/ui.cpp) include partial completion and cancellation.
- [x] **M4.5** · `8d9391c` through `65d17d8` add an encrypted HTML alternative, isolated rendering, plain-text fallback and independent HTML refresh. The [reader review](docs/reader-review.md#connected-mail) covers legacy MIME headers and cached mail.
- [x] **M4.5** · `0eaa9df`, `3a7f3b2` and `05284a7` cover scrolling over long HTML, one-time approval, the privacy shortcut and two independent persistent image settings. [Image worker tests](crates/providers/live/src/images.rs) cover destination filtering, decoding limits and likely tracking pixels.
- [x] **M4.9** · `7faec4f` and `11bf873` cover explicit [provider draft copies](crates/providers/live/src/draft_copy.rs) and interrupted uploads in the controlled workflow.
- [x] **M4.11** · `8d11867` adds [bounded feedback](apps/desktop/qml/controls/FeedbackToast.qml) with duplicate counts, error priority and a stable reader layout.
- [x] **M4.5** · On Omarchy x86-64, `78ccfb8` checks [image isolation](docs/reader-review.md#image-isolation-on-linux) across accounts, canceled responses, lock, reopen and a replaced connection. `8caa46c` waits for refreshed headers before reopening smart folders in the connected reader test.
- [ ] **M4.5 · Show once images disappear.** The user sometimes sees approved images briefly before they vanish. In `a77287d`, the approved image and document survived reordering and refresh during scheduled sync. In `57cf0f0`, [reactivating the same row](docs/reader-review.md#reader-interaction-checks-on-apple-silicon) no longer tears down the approved document. In `ea88930`, [50 arrivals displaced the message](docs/reader-review.md#keeping-the-open-message-across-pages) without input. The reader now preserves the approved document through the page change and revokes its URLs on removal. Verify any remaining loss without displacement.
- [ ] **M4.5 · Trackpad momentum in HTML mail.** The user reports needing repeated swipes. In `a65131a`, [Newsletter.qml](apps/desktop/qml/Newsletter.qml) coasts on Linux after phased swipes without native momentum for pages that fit within the WebEngine surface. In `0a421ed`, a [synthetic Mac gesture](docs/reader-review.md#reader-interaction-checks-on-apple-silicon) continues into taller documents. Fedora ARM64 offscreen passed the synthetic momentum handoff and the short swipe without momentum. Check long Linux swipes without momentum. Test short and long HTML on physical Mac and Wayland trackpads. A flick should coast smoothly across the transition between the reader and WebEngine, stop on touch and leave mouse-wheel scrolling usable.
- [ ] **M4.5** · The [staged Linux check](docs/reader-review.md#reader-refresh-and-scrolling-on-linux) launched the system WebEngine helper. The [Apple Silicon test bundle](docs/reader-review.md#staged-webengine-on-apple-silicon) in `d114365` passed both connected reader tests with the bundled helper. Check the packaged app on clean installations of all three targets. Trusted sender rules, link confirmation, receipts and warning attribution remain open.
- [x] **M4.9 · Explicit copy conflicts.** In `c53e9f4`, a missing or changed provider copy stays unconfirmed after restart. [Regression tests](crates/providers/live/src/draft_copy.rs) cover late replies after edits or deletion and lookup without duplicate uploads. The desktop offers **Check copy** for an unresolved older revision. On macOS arm64 with Qt 6.12.1 offscreen, `connectedDrafts` verified Close focus, Escape and retained text. Compared with [Drafts](design/wireframes/Drafts.html) at 1440 × 1024 in Light. The connected editor shows a copy review sheet. The wireframe shows a two-version list and comparison banner, which remain open. No matching copy sheet reference exists. Cocoa stopped at window startup.
- [x] **M4.9 · Late updates and local-only drafts.** In `3d55ecf`, an initial save replayed after explicit deletion and restart returns stale. A new draft with the same ID in a different account still works. Clearing a recovery checkpoint leaves an empty editor usable. In `3877ee7`, a simulated acceptance during provider lookup leaves the receipt intact and the draft gone. A local-only account can save without granting copy access.
- [x] **M4.11 · Connected edit history.** In `7c4cbb1`, [provider activity](docs/read-only-alpha.md#connected-edit-history) searches encrypted edit attempts and reversals. Tests cover lost replies, mismatches, partial Undo, automatic read attribution, pagination during inserts, account removal and the 10,000-entry profile limit. On Apple Silicon, the release probe `cargo test --locked --release -p plunder-live latency::activity_search -- --ignored --show-output` searched for the oldest entry 30 times per phase. Rust median / p95 times were 1.37 / 1.43 ms idle and 1.35 / 1.67 ms during two synthetic commits of 50 headers each. This excludes process and keyring startup.
- [ ] **M4.9 / M4.11** · Reconcile inbound provider revisions while preserving both versions. Add desktop history, reversal from the history view and coverage beyond connected edits. Keep automatic provider writes gated.

## M4 · Synthetic daily workflow

The sample service never submits to a network provider. These commits exercise parts of each [M4 section](PLAN.md#m4--complete-daily-mail-workflow) on macOS arm64. Controlled provider acceptance, Linux verification and the two release-artifact demonstrations remain open.

| Section | Working sample path and evidence | Remaining work |
| --- | --- | --- |
| M4.1 | 17a4b76 and f9512d4 add atomic account-scoped bulk actions, stale selection rejection and grouped Undo. [Store tests](crates/store/src/database/tests/edits.rs) | Controlled grant and provider conflict verification |
| M4.2 | 3abeeda adds CLI composition with Cc, quoted replies, forwards, signatures and bounded file copies in encrypted drafts. | Remaining attachment actions, compact inline replies and full recipient controls |
| M4.3 | 53a69c6 tests preflight holds, invalid Cc, lost replies and receipt reconciliation in the [simulated outbox](crates/store/src/database/tests/outbox.rs). | Controlled Gmail, SMTP and JMAP delivery verification and production plugin guards |
| M4.4 | 4ef904c and 93e20a1 add profile notification controls and keyboard navigation. | Remaining account rules and Preferences pages, screen reader and recovery review |
| M4.5 | 05fd582 covers visual masking over drafts and [inert image and URL policy tests](crates/mail/src/privacy.rs). | OS sharing detection, trusted senders, original-link review, receipt prompts and warning attribution |
| M4.6 | e4f401f checks automatic and explicit account selection and independent encrypted profiles with a checkpoint and pending send. | Automatic switching, multiple identities per account and live reconnect |
| M4.7 | f47daf2 adds local groups, category search, snooze, wake and Favorites across archive and unstar. | Mixed-provider reconciliation, provider snooze, native grouping and category controls |
| M4.8 | 80bdb06 adds three source formats, emphasis, split preview and recovery format persistence. | Full rich and inline Markdown editing, cross-platform spelling review and detachable editors |
| M4.9 | c691ffc tests offline JSON draft exchange, late edits and conflicts after discard or acceptance. | Automatic exchange and two-way provider draft reconciliation |
| M4.10 | e2d5514 and 3815310 cover per-account delays, local schedules, simple templates, attachment checks and [desktop simulation](tests/ui.cpp). | Provider scheduling, advanced rules, multiple templates and send checks after recipient changes |
| M4.11 | e5aca8a adds three palette modes, built-in view tabs, reader position restoration, mouse navigation, previews and partial Undo. | Pinned and detachable tabs, independent split views, configurable gestures, remaining background cancellation and activity history |

The [README](README.md#simulate-an-outgoing-message) explains how to try the simulations with fictional mail.

The order below is proposed. The IDs refer to the [engineering checklists](PLAN.md#11-delivery-sequence). The [product decisions](DECISIONS.md) define scope and the [release review](REVIEW.md#preview-checklist) defines the first usable preview. Record the commit, platform and test or artifact for completed work. Leave partial items open.

## Early M2 work · encrypted preview storage

Commit `c45b8a9` adds a [preview store](crates/store/src/database.rs) that commits the fictional mailbox and draft recovery copies to SQLCipher. Tests on macOS arm64 cover a temporary Keychain credential, abrupt exit, missing or incorrect keys, failed writes, editor loss and a second window. The initial preview used a single snapshot. Linux Secret Service verification, live attachment downloads, provider submission and scheduled backup remain open.

- [x] **M2.1 · Versioned preview migrations and recovery.** Commit `b2c3c00` introduced [schema 2](crates/store/src/database/migrations.rs) to upgrade the three version 1 layouts and recover startup drafts in one transaction. [Encrypted profile tests](crates/store/src/database/tests/upgrades.rs) on macOS arm64 cover interruption, disk exhaustion, rejected profiles, retained Follow-ups state and retry. The isolated Keychain test also passed.
- [x] **M2.1 · Account-scoped message storage.** Commit `4eebba4` introduced [schema 3](crates/store/src/database/records.rs) to split Work and Personal into separate SQLCipher files. Verified overlapping local and provider IDs, unified order, recovery of drafts from both accounts, isolated edits, stale files and interrupted migration on macOS arm64.
- [x] **M2.1 · Attachment lifecycle.** Commit `2c7a853` introduced schema 4 to cache the sample JPEG on explicit CLI fetch. [Encrypted store tests](crates/store/src/database/tests/attachments.rs) on macOS arm64 cover restart, account isolation, failed writes, upgrade rollback and eviction with a pending draft.
- [x] **M2.1 · Backup recovery.** Commit `ad0b090` added [offline backup and restore](README.md#back-up-and-restore-the-sample-mailbox) for the registry and both encrypted accounts. [Recovery tests](crates/store/src/database/tests/backups.rs) on macOS arm64 cover drafts, attachments, paused grants, incomplete archives, incorrect keys and an isolated Keychain round trip.
- [x] **M2.2 · Large mailbox paging.** Commit `5659d3c` added account-scoped header pages in schema 5. [Release measurements](docs/paging-review.md) cover 100,000 Work and 32 Personal messages on macOS arm64. Store and Qt tests cover overlapping IDs and selection across updates.
- [x] **M2.2 · Full-text search.** Commit `f5c346f` introduced encrypted account indexes and merged pages of 50 matching keys in schema 6. [Tests](crates/store/src/database/tests/search.rs) cover duplicate IDs, revision changes, draft edits, literal search terms, missing indexes and [release latency](docs/paging-review.md#encrypted-search) on macOS arm64.
- [x] **M2.2 · Windowed navigation.** Commit `657bce8` added [bounded desktop windows](docs/paging-review.md#desktop-navigation) that keep the selected account and message across scrolling, updates and search. Tested on macOS arm64 with 267 inbox conversations in Qt and 100,032 messages in the store.
- [x] **M2.3 · Optimistic mutations.** Commit `691b2ed` reconciles read, star, label and move actions with service revisions. [Store tests](crates/store/src/database/tests/edits.rs) cover failed writes and restart. [Desktop tests](tests/ui.cpp) exercise concurrent CLI edits and Undo before confirmation.
- [x] **M2.3 · Durable outbox.** Commit `2ff2e03` introduced schema 7 and [encrypted pending simulations](README.md#simulate-an-outgoing-message). [Store tests](crates/store/src/database/tests/outbox.rs) and [CLI checks](tests/apps.test.mjs) on macOS arm64 cover restarts, delayed submission, cancellation, rejection, lost replies, failed local acceptance and backup holds. Live submission and desktop sending remain open.
- [x] **M2.4 · Plugin recovery.** Commit `3222cef` introduced schema 8 to record the bundled Work plugin’s last acknowledgment and retry state. [Encrypted recovery tests](crates/store/src/database/tests/plugin_recovery.rs) on macOS arm64 interrupt writes before and after commit, reopen a hot journal and check for duplicate effects. [Service tests](tests/apps.test.mjs) exercise the simulated send and receive hooks.
- [x] **M2.5 · Retention and offline access.** Commit `5bd1f01`. [Store tests](crates/store/src/database/tests/offline.rs) cover overlap, label changes, eviction, refetch, rollback and search. The password startup and Qt lock tests exercise service availability before and after unlock on macOS arm64.
- [x] **M2.6 · Backups and settings.** Commit `90b4bfe`. [Recovery tests](crates/store/src/database/tests/backups.rs) and [portable TOML tests](crates/store/src/portable.rs) on macOS arm64 cover selection, restart, scheduled slots, conflicting edits and the portable allowlist. Native Linux transfer remains unverified.
- [x] **M2.7 · Local search.** Schema 10 adds [CLI queries and smart folders](README.md#local-queries-and-smart-folders). [Recovery tests](crates/store/src/database/tests/local_search.rs) and [process tests](tests/apps.test.mjs) on macOS arm64 cover private history, prompt binding, background PDF and text extraction, pause, retry, restart and eviction. [Release measurement](docs/paging-review.md#local-expressions) covers 100,032 messages.

## Starting point

Commit `e239531` runs a fictional mailbox shared by the desktop and CLI. The service keeps it in memory until shutdown. The developer CLI scaffolds plugins and runs trusted Node tests. Live accounts, durable mail and isolated plugin execution remain open.

| Evidence at the checkpoint | Coverage |
| --- | --- |
| [CI configuration](.github/workflows/preview.yml) and [local checks](bin/check) | `bin/check` passed on Omarchy x86-64 with Rust 1.100.1, Qt 6.12.1, CMake 4.5.1 and Node 26.13.1. |
| [Application tests](tests/apps.test.mjs) and [window tests](tests/ui.cpp) | Local install and launch, shared mailbox, service recovery, draft protection, selection, keyboard navigation and right-to-left layout. |
| [Design comparisons](.agents/skills/plunder-test/SKILL.md#inspect-native-rendering) | Five Linux captures covered the desktop inbox in three palettes and the tiled list and reader. Native macOS behavior and the remaining reference states are open. |

## M0 · Reproducible builds — in progress

- [x] **M0.2 / M0.4 · Automate the installation check.** The [installed application suite](tests/installed.mjs) landed in `acfb94d`. The local Omarchy x86-64 run verified all four installed programs from an empty directory, an offscreen capture and early exit on Quit. The [native shortcut test](tests/ui.cpp) checks service shutdown before fixture cleanup.
- [x] **M0.2 / M0.4 · Record the native build and test matrix.** All three jobs passed at `79fda21`. The platform evidence below includes a separate Omarchy Wayland launch.
- [x] **M0.1 · Finish contributor setup.** The [contributor guide](CONTRIBUTING.md) links the issue, proposal and review templates and [private reporting instructions](SECURITY.md). In a fresh Omarchy x86-64 clone of `79fda21`, `npm ci --ignore-scripts`, `bin/check` and all seven suites in `ctest --preset desktop` passed. With the desktop running offscreen in an isolated profile, the CLI archived and restored message 1. The service survived desktop exit and stopped on request. The checkout stayed clean.
- [x] **M0.5 · Document provider and distribution requirements.** The [readiness checklist](docs/provider-and-release-readiness.md) covers controlled accounts, Gmail consent, IMAP with SMTP, JMAP submission capabilities, package identifiers and signing prerequisites. Fixture jobs use no provider or signing credentials.
- [ ] **M0.4 · Verify development packages on clean systems.** Test unsigned artifacts on all three targets without developer tools or Node. Check Qt plugins, QML, fonts, icons and any required WebEngine helpers.
- [ ] **M0.5 · Start provider registration.** Confirm the owner, domains and consent materials before submitting. Track each approval independently.

**Exit** — A contributor can reproduce the fixture build, launch and tests on both desktops. Record outstanding package limitations by architecture before claiming support.

### Platform evidence · 28 December 2026

[Preview run #1](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588) built `79fda21` on native CPUs. Each job checks its architecture before building. The [installed suite](tests/installed.mjs) stages all four programs, starts the desktop outside the checkout and checks offscreen rendering and Quit. It uses the runner's Qt installation and Node test harness. Use the [installation guide](README.md#verify-an-installation) to reproduce these checks.

| Target | Observed result | Still needed |
| --- | --- | --- |
| Omarchy 4.6.3 x86-64, Hyprland 0.57.2, Qt 6.12.1 | The native launcher opened a tiled 939 × 970 inbox. Setting the desktop ID before Qt startup resolved the duplicate portal registration. The [Wayland check](tests/wayland.sh) verifies registration and capture. The 1440 × 1024 headless Sway capture still matched the earlier Tokyo Night reference. | Verify the eventual native package, upgrades and removal. |
| Arch Linux x86-64 | [Native x86-64 job](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588/job/161872809654) passed `bin/check`, including all five CTest suites, with Qt 6.12.1, Rust 1.101.0, CMake 4.5.2 and Node 26.15.1. Separately, a fresh Arch base container with Qt and fonts ran the staged binaries without Node, Rust, CMake or a C++ compiler. Service startup, CLI listing, shutdown and offscreen rendering worked. | Clean graphical machine with the native package. |
| Arch Linux ARM64 | [Native aarch64 job](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588/job/161872809514) passed `bin/check` in the pinned Omarchy builder, including all five CTest suites, with Qt 6.12.1, Rust 1.101.0, CMake 4.5.2 and Node 26.15.1. | Verify a clean native installation and a Wayland session on ARM64. |
| macOS 26.7.3, Apple Silicon | [Native arm64 job](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588/job/161872809191) passed all seven CTest suites, including the installed app bundle, with Homebrew Qt 6.12.1, Rust 1.100.1, CMake 4.5.1 and Node 24.24.0. | Verify the bundled frameworks on a clean Mac and review a native interactive session. |

## M1 · Internal mailbox demonstration — in progress

Use the existing shell and [local service](docs/decisions/0001-local-service.md). The first two changes below establish the model used by M2.

- [x] **M1.1 · Scope message identity to the account.** Commit `f2d1d4b` uses inbox ID 3 and draft ID 12 in both Work and Personal. On macOS 27.2.1 arm64 with Qt 6.12.1, the [core](crates/core/src/lib.rs), [CLI](tests/apps.test.mjs) and [desktop](tests/ui.cpp) tests verified isolated Archive, Undo and draft edits, ambiguous ID rejection and selection across CLI moves.
- [x] **M1.1 · Page the inbox.** Commit `a5c7e31` adds [eight-row pages and revisioned updates](docs/decisions/0001-local-service.md#requests-and-subscriptions), a fixed sample clock and on-demand details. On macOS 27.2.1 arm64 with Qt 6.12.1, [IPC tests](crates/ipc/src/lib.rs) covered a revision change between pages. The [native tests](tests/ui.cpp) verified that a late Work response cannot replace Personal’s reader, body search leaves headers free of details and a narrow list waits for the reader to open. The preview still collects all fixture headers locally.
- [x] **M1.1 / M1.2 · Share commands across the preview.** Commit `3c15307` connects the [window command registry](apps/desktop/qml/CommandRegistry.qml) to the existing menus, buttons, shortcuts and help sheet. On macOS 27.2.1 arm64 with Qt 6.12.1, [native tests](tests/ui.cpp) checked command IDs, bindings, Undo from the menu and toast, modal focus, empty folders, disconnected state and draft editing.
- [x] **M1.2 / M1.5 · Sample Accounts pane.** Commit `6597e6d` shares names, colors, unified inbox membership and default sender through protocol v4. [Native tests](tests/ui.cpp) exercise a second window with an open draft, CLI listing, narrow layout and right-to-left placement. Compared Prefs-Accounts (Tokyo Night) and Prefs-Accounts-Mac (light) at 1100 × 800 on macOS arm64 with Qt 6.12.1. Preferences still opens as an in-window sheet with a mail icon. Live controls are disabled and Linux rendering remains open.
- [x] **M1.2 / M1.5 · Sample Appearance pane.** Commit `6280fb4` adds [per-window appearance controls](apps/desktop/qml/AppearancePane.qml). Compared Prefs-Appearance at 1100 × 800 in Tokyo Night on macOS arm64 with Qt 6.12.1. The fixed palette selector remains available. Follow Omarchy requires a detected theme. [Native tests](tests/ui.cpp) cover layout switching, selection, reader placement, keyboard focus, narrow windows and system versus live colors. Traditional uses fixed columns and Custom can swap sender and subject. Theme editing, persistence and native Linux review remain open.
- [x] **M1.2 / M1.5 · Sample Shortcuts pane.** Commit `6280fb4` connects [Shortcuts](apps/desktop/qml/ShortcutsPane.qml) to the window command registry. Compared the Prefs-Shortcuts conflict at 1100 × 800 in Tokyo Night on macOS arm64 with Qt 6.12.1. [Native tests](tests/ui.cpp) cover keyboard reassignment, cancellation, sequence prefixes, presets, resets and a 640 × 480 window. Saved bindings and native Linux review remain open.
- [x] **M1.2 · Platform menus.** Commit `c45b8a9` shares window commands with the [Mac menu bar](apps/desktop/qml/MacMenuBar.qml) and [F10 menu](apps/desktop/qml/ApplicationMenu.qml). On macOS arm64 with Qt 6.12.1, [AppKit tests](tests/macmenus.mm) exercised Settings, New message, Close window with unsaved text and Quit. [Offscreen tests](tests/ui.cpp) checked tiled navigation, disconnected state, close versus service shutdown and right-to-left placement. Native Wayland review remains open.
- [x] **M1.2 / M1.5 · Desktop and tiled navigation on Mac.** Commit `43d8d73` includes the [navigation review](docs/navigation-review.md) covering eight window sizes, five design comparisons and a Shift+Tab fix. The [capture script](tests/navigation.mjs) records the scrolled list, reader and return to the same row.
- [ ] **M1.2 / M1.5 · Finish the shell review.** Check native Wayland navigation, assistive technology, text scaling and translations. Capture the remaining reference states as their screens land.
- [x] **M1.3 · Offline fixture reader.** The [reader review](docs/reader-review.md) for `43d8d73` records plain text, a restricted newsletter sheet, the sample attachment preview, frame timings and zero loopback connections on macOS. Native Linux checks and general HTML isolation remain open.
- [x] **M1.6 · Close, receive, reopen and quit on Mac.** Commit `a81c520` added the [background delivery check](docs/decisions/0001-local-service.md#background-delivery-check) that verified the same service PID, zero subscriptions after client exit, one reply after replay, one subscription on reopen and shutdown on Quit. Tested with native AppKit menus and offscreen Qt.
- [x] **M1.6 · Menu bar counts and quick actions.** Commit `52dd504` and the [status item review](docs/decisions/0001-local-service.md#native-status-item) cover native Mac registration, hidden-window updates, duplicate launches, disconnected state and offscreen operation without a tray.
- [x] **M1.6 · Login startup and opt-out.** Commit `d615199` added [General preferences](README.md#start-at-login) to control per-user startup. Tests cover both registration formats in temporary directories, a hidden desktop and service-only startup.
- [x] **M1.6 · Generic new mail alerts.** Commit `57b4a31` added [service tests](apps/server/src/main.rs) that verify one alert on macOS after a headless delivery and silence on failure and replay. Both platform commands use generic text.
- [x] **M1.6 · Manual Mac desktop lock.** Commit `420d525` and the [lock check](docs/decisions/0001-local-service.md#manual-desktop-lock) cover native menus and the Qt lock screen with simulated authentication results, hidden delivery, draft continuity and locked relaunch.
- [x] **M1.6 · Linux password unlock.** Commit `86c2090` and the [Linux PAM check](docs/decisions/0001-local-service.md#linux-password-unlock) exercised the lock window with a disposable non-root account on Fedora 45 under headless Weston. The Qt regression test uses a fake verifier.
- [x] **M1.6 · Configurable automatic locking.** Commit `15e35f0` and [Privacy preferences and lock triggers](docs/decisions/0001-local-service.md#automatic-locking) cover idle input, simulated Mac workspace notifications and a private Linux session bus.
- [x] **M1.4 / M1.6 · Bundled Follow-ups worker.** Commit `4b13dd0` adds [Work-only delivery](docs/decisions/0001-local-service.md#follow-ups-delivery), verified on macOS with no desktop and with a locked draft. Replay produced one completion.
- [x] **M1.4 · Follow-ups message action.** Commit `ec4214c` adds the [reader popover](apps/desktop/qml/ReminderPopover.qml) for Winter field notes. Compared Plugin-Action at 1440 × 1024 in Tokyo Night on macOS. Verified keyboard scheduling, custom time, optional reply cancellation and live revocation.
- [x] **M1.4 · Follow-ups sidebar and agenda.** Commit `c47cd7c` adds the [workspace](apps/desktop/qml/FollowUpAgenda.qml) with the saved Work reminder, host preview and actions. Compared Plugin-Workspace at 1440 × 1024 in Tokyo Night on macOS. Checked drawer navigation, filtering, completion, rescheduling and revocation.
- [x] **M1.4 · Follow-ups preferences.** Commit `f3b53e4` adds the [Follow-ups pane](apps/desktop/qml/FollowUpPane.qml) for the Work grant, five persistent settings and separate reminder removal. Compared Plugin-Pane at 1100 × 800 in Tokyo Night on macOS. Automatic reminders await a send path.
- [ ] **M1.6 · Finish background integration.** Check physical lock and sleep events, full Omarchy unlock, live Mac unlock, native alert presentation under lock, real login sessions and native Wayland lifecycle checks.

**Internal proof** — Launch an installed fixture build, open a message, switch to tiled mode, close the window and reconnect to the same mailbox. Verify that reading the fixture made no unexpected network requests. Complete the M1.4 Follow-ups demonstration with the M5 worker below. It can proceed alongside mail development.

## M2 through M4 · First usable mail preview

Each row describes the subset needed for the preview. Keep the remaining [engineering tasks](PLAN.md#11-delivery-sequence) open even after the preview ships.

| Milestone and prerequisite | Changes in order | Evidence to advance |
| --- | --- | --- |
| **M2 · Durable offline mail** after M0 and the M1 models | Prototype encrypted SQLite and OS credential access. Add per-account migrations, protected files, draft autosave, a durable outbox, backup and restore. Add local search and on-demand content caching. | Interrupt saves, migrations and submission. Recover confirmed drafts and attachments after restart. Check database side files, indexes and backups for plaintext. Measure paging and search with 100,000 headers. |
| **M3 · Read-only provider alpha** after M2 recovery and M1 reader checks | Run one provider contract suite against the fake adapter, Gmail API, IMAP and JMAP. Add sign-in, newest-page-first sync, a configurable 90-day default header import, on-demand bodies and attachments, and revocation. Leave write grants disabled for this read-only acceptance run. | Test each adapter and a mixed two-account profile. Read cached mail offline, recover an invalid cursor and remove one account without disturbing the other. A local-only search issues no provider request. |
| **M4 · Read, organize and send** after M3 | Enable scoped writes, archive and Undo, rich-text compose and reply, attachments, offline drafts and a 10-second Undo Send default. Connect Gmail submission, SMTP and supported JMAP submission. | Send to a controlled mailbox once. Cancel before submission and observe no delivery. Interrupt after submission and verify that an uncertain result requires reconciliation before retry. |
| **Preview release · applicable M6 checks** after the M4 subset | Prepare a signed, notarized Apple Silicon DMG and native Arch-family packages for x86-64 and ARM64. Test clean install, upgrade, rollback and removal. | Complete the [preview checklist](REVIEW.md#preview-checklist) across the target matrix. Mail works without AI, third-party plugins or a Plunder account. Document limitations by provider and platform. |

## M5 · Plugin beta verification

Only the reviewed Follow-ups bundle runs in the sample service. The [developer CLI](sdk/README.md#local-source-review)
can inspect source archives. The [trusted simulator](sdk/simulator.mts) runs separately.
Scenario modules under sdk exercise proposed policies with synthetic inputs and caller-owned
checkpoints. They do not persist user data or grant capabilities to installed plugins.

| Section | Verified path | Still needed before release |
| --- | --- | --- |
| M5.1 | [Static v1 schema](sdk/manifest.schema.json), adapter, migration guide and shared event cases | Production event envelopes, journal integration and compatibility review |
| M5.2 | [Work-only service](apps/server/src/follow_ups.rs), fresh bounded QuickJS child, safe mode, encrypted retries and revocation | General grant broker, OS containment and independent verification on macOS and both Linux architectures |
| M5.3 | Scaffold, static check, contribution list, deterministic source archive and checksum inspection | Executable packaging, install and removal, native preview, hot reload and independent author exercise |
| M5.4 | [Concurrent sessions](sdk/broker.test.mjs), conflicting shortcuts, scope reduction and incompatible upgrades | Multiple production workers and desktop command registration |
| M5.5 | [Follow-ups](plugins/follow-ups/index.mts) uses SDK views and hooks. [Blank subject](plugins/blank-subject/index.mts) runs in the simulator | Replace pilot-specific service wiring and integrate required guards with the outbox |
| M5.6 | Header filtering, ordered send checks, revocation, failure, loop, redirect, argument and recipient tests | Independently verify every external capability at dispatch before enabling it |
| M5.7 | [Alias and privacy fixtures](sdk/privacy.mts) cover scope, optional reporting and disabled reports | Identity service and bundled dashboard |
| M5.8 | [Schedule fixtures](sdk/automation.test.mjs) cover replay, profile preferences and notification rules | Persistent scheduler, real profile switching and automation plugin |
| M5.9 | Manual reminders survive automatic tracking. Focus, private quotes and disabled conditions have fixture tests | Encrypted notes, native Focus and full Waiting for view |
| M5.10 | [Composition fixtures](sdk/composition.mts) cover snippets, local attachment selection, upload consent and recurring approvals | Durable recurring actions and transport reconciliation through the service |
| M5.11 | [Search fixtures](sdk/search.mts) cover OCR access, unavailable conditions, previews and replay | Integrate extraction, eviction and smart folder triggers with the encrypted index |
| M5.12 | [Command fixtures](sdk/commands.mts) cover stale editor results, macro approval, routing and removal | Host command registration, external editor integration and provider execution |

## M5 and M6 · Plugins and stable v1

- [ ] **M5 · Plugin beta.** Begin the broker and worker alongside M2–M4 once service events are defined. Specify grants, event ordering and timeouts. Use Follow-ups for M1.4 to exercise a message action, sidebar view, preferences and a matching reply through the public SDK. Verify denied access, revocation, worker crashes and shutdown on every target before enabling third-party loading.
- [ ] **M4 completion and v1 requirements.** Finish multi-account workflows, all three editor formats and core preferences. Verify system contacts with fallback, autocomplete, invitations and SDK support (K12). Verify summaries, assisted composition and custom prompts (F13), including operation with no AI configured.
- [ ] **M6 · Release candidate.** Run the seven-day soak and the [release checks](PLAN.md#11-delivery-sequence) on the advertised packages. Require evidence for account isolation, recovery, plugin containment, accessibility, privacy and rollback. Publish compatibility and known limitations with the release.

## Decisions that affect scheduling

| Needed by | Decision |
| --- | --- |
| Before publishing source | Choose the exact permissive license and review bundled dependencies and assets. |
| Before real-data beta | Decide what encrypted backup and master-password recovery can restore. |
| After core mail stabilizes | Schedule OpenPGP and S/MIME implementation and decide how decrypted content may be cached. |

Keep advanced agents and full calendar implementation for later releases. Semantic search, mail merge and the TUI remain design-only under the current decisions.
