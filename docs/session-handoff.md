# Plunder session handoff · 30 December 2026

The [milestone tracker](../MILESTONES.md) separates implemented work from release gates. [CI for the push through `c10ba99`](https://github.com/iwonderdesigns/plunder/actions/runs/52716727641) started before the connected acceptance journal changes. Check its result separately.

## Resume here

**Standing priority for all work** · [P10](../DECISIONS.md#confirmed-by-the-owner--29-december-2026) makes responsiveness a requirement. Follow the [performance guidance](../PLAN.md#responsiveness-during-background-work) when implementing and reviewing changes. Compare interactions with and without background load.

**Sending (M4.3)** is the current priority. [Local SMTP verification](read-only-alpha.md#loopback-smtp-verification) in `6b73cab` and `52d7aca` covers implicit TLS and simulated IMAP receipt matching. In `88f3887`, Pending lets users edit after a known SMTP failure. Keep a lost acknowledgement uncertain and never retry it automatically. In `78e0ff2`, [Gmail and JMAP loopback checks](read-only-alpha.md#gmail-and-jmap-submission-verification) cover acceptance, rejection and lost replies across restart. Check Sent now rejects ambiguous JMAP counts and draft-marked results. In `9e7b8ea`, queued and scheduled dispatch atomically checks the current grant, status, sender, generation and saved revision. In `3256ffc`, the separate SDK broker checks delayed revisions against original and current required guards. In `ccd4f68` and `77e321f`, the [bundled Subject check](read-only-alpha.md#required-subject-check) runs before dispatch with separate approval per account. A failed check holds the message across restart. **Edit draft** preserves the text for an explicit new submission. In `8bb41e6` and `9f638aa`, the [connected acceptance journal](read-only-alpha.md#connected-acceptance-journal) records one event per new acceptance. Synthetic tests cover immediate and recovered acceptance, replay, abrupt exits and upgrades. A [synthetic consumer](../crates/providers/live/src/submission/after_send_tests.rs) now checks ordered replay, deduplication and per-account, per-plugin acknowledgments across encrypted profile restarts. The fixture checks account approval, header access and event permission at delivery and acknowledgment. Reapproval starts with future events. In `6af8a3e`, the SDK broker tests revocation during activation and queued callbacks. In `683c553`, the simulator shares committed event IDs across observers. The Work sample service now derives SDK event IDs from the original operation. Encrypted store tests cover restart and process tests replay a receipt against fresh QuickJS workers. The SDK broker supports ordered, session-scoped retry handles. The [process suite](../tests/apps.test.mjs) exercises a password-backed sample profile across normal startup, reconciliation in safe mode and resumed delivery after restart. Revoking the Work grant in safe mode discards the pending receipt across restart and reapproval. The [worker checks](../MILESTONES.md#worker-deadline-checks) cover timeouts, cancellation, retry and revocation. Required subject checks now reserve the draft before invocation. Timeout or interruption leaves it held for explicit review. SMTP credential lookup follows approval. Real provider acceptance remains open. Keep connected plugin delivery disabled until approval and event permissions are enforced. Production send guards and authorized delivery tests remain open. The default release build still disables sending.

**Pending recovery (M4.3).** Linux offscreen tests in `2b52493`, `49c649f` and `c0c64d6` use a provider fixture that exits after saving its state. Reopen a held message with Edit draft. For uncertain delivery only Check Sent can resolve the receipt. Undo clears a missing-attachment confirmation. In `8ff64b0` and `2d0b46e`, Check Sent recognizes a receipt confirmed by another window, even after an empty loopback response. The desktop tests in `aeb4a2c` and `a56f3e3` cover retired rows and the existing-acceptance notice. Gmail and JMAP tests now change authorization during a Sent lookup. Late results cannot confirm the receipt, revoke the replacement grant or delay its retry. Next, exercise reauthorization through two desktop windows and check that the new window can reconcile without sending again.

**IMAP Sent copies (M4.3).** In `6f57392`, `0c74a78`, `89f6aba` and `bbbd274`, [server filing](read-only-alpha.md#optional-imap-sent-copies) is opt-in and applies only to new direct SMTP acceptances. Never use it to resolve uncertain SMTP delivery. Process at most one job after Inbox sync, check twice for absence in the same Sent folder and commit a verification-only state before APPEND. Confirmed messages disappear from the work queue. Ambiguous results, refusal and lost replies leave read-only checks. The loopback TCP test verifies the MIME literal and encrypted restart. Provider filing after the second lookup can still duplicate a copy. Import from other clients remains open.

**Verification on 30 December.** WebEngine-required `bin/check` passed on Apple Silicon. The Accounts and tray sync tests passed offscreen and with Cocoa. Compared Prefs-Accounts in Tokyo Night at 1100 × 800 and inspected the 640 × 480 confirmation. The account sheet follows the existing More action. The reference uses inline account details and has no Sent-copy confirmation. After the refusal fix, 97 live-provider tests, the separate TLS SMTP test, formatting and Clippy passed. No external mail was used. Wayland and real IMAP behavior remain unverified.

**Mac verification.** On Apple Silicon, WebEngine-required `bin/check`, the loopback TLS SMTP fixture and Qt 6.12.1 Cocoa and offscreen account and connected draft tests passed. An inactive Cocoa window used Space on the focused Undo send button. The offscreen test exercised the shortcut. Compared Accounts in Tokyo Night at 1100 × 800, Pending in Light at 1440 × 1024 and Compose in Light at 800 × 680. Account approval uses the existing management sheet. Pending still uses a list with recovery inside the editor, including 640 × 480. Native Wayland remains unverified. In `88d08bd`, the last reversible batch moved to the Undo menu command so opening another message leaves the inbox in place.

**Mac development builds.** In `e737971`, [optional service signing](../README.md#mac-keychain-prompts-during-development) gives both copies of `plunderd` the same identity. Default ad hoc signatures depend on the binary hash. Run `bash tests/mac-development-signing.sh` after building to exercise staging and cache invalidation with disposable ad hoc signatures. Actual certificate use and Keychain prompts remain unverified. The WebEngine-required `bin/check` and loopback SMTP test passed on Apple Silicon.

**Automatic sync (A04)** defaults to five minutes for new accounts and existing accounts without saved schedules. Rust stores the next check and respects manual mode and retry deadlines. The unlocked desktop checks for due mail on startup and in the tray. The mail-only `provider poll` command leaves scheduled sending to `provider tick`. On Omarchy x86-64 with Qt 6.12.1, `automaticTraySync` and `progressiveSync` passed for hidden and visible startup. A disposable TLS IMAP fixture confirmed first import, persisted deadlines, manual mode and the new deadline after an explicit refresh. The Tokyo Night comparisons with Omarchy-Inbox (1440 × 1024) and Omarchy-List (800 × 1000) retained the connected toolbar and separate search row. Both desktop tests also passed on Apple Silicon with Cocoa. Real accounts remain unverified.

**Progressive sync (P09)** landed in `0505294`. The desktop requests the active page over stdin and receives filtered header snapshots after commits during manual and scheduled sync. The [M3.2 checks](../MILESTONES.md#m3--private-read-only-provider-alpha) use synthetic mail. In `8e99f7e`, one foreground reader can browse and download messages during sync. The starting view receives committed pages. Switching folders loads saved headers and the current view refreshes after sync. Canceling a download and stopping sync are independent. Edits and draft operations still need exclusive access.

The [Mac reader checks](reader-review.md#reader-interaction-checks-on-apple-silicon) and subsequent sync tests reproduced specific reader failures. Keep both original reports open until the remaining cases below are checked.

1. **M4.5** · In `57cf0f0`, activating the same message again preserves **Show once** images. In `ea88930`, [page displacement during sync](reader-review.md#keeping-the-open-message-across-pages) also preserves approved images without input. Check remaining loss when the message stays on its page. Repeat on Cocoa after window activation is available. In `0a421ed`, momentum now crosses into long HTML in a synthetic Mac swipe. Verify physical gestures, including reversals, on Mac and Wayland. Check Linux long documents on devices without native momentum. Run `liveMailboxImageIsolation` and `liveMailbox` together with sandboxed WebEngine.
2. **M3.2** · The [100,000-header frame probe](reader-review.md#encrypted-reader-frames-on-macos) now covers two platforms. On Cocoa in `cf0dc0f`, warm cached bodies reached a frame in a median 18.6 ms idle and 21.4 ms during synthetic sync. Both one-minute timeouts retired the worker. The subsequent opens took 156 ms and 127 ms. On [Fedora ARM64 offscreen](reader-review.md#encrypted-reader-frames-on-fedora-arm64), medians were 16.2 ms idle and 16.9 ms during sync. The [unified page probe](reader-review.md#unified-inbox-refresh-timing) separately measures Rust refreshes after `d3f2c15` and `14f80c9`. In `77eb07e`, [uncached IMAP reads](reader-review.md#uncached-imap-body-frames-on-apple-silicon) on Mac offscreen showed feedback before every body frame with a 250 ms loopback delay. Measure credential access, TLS, provider startup and real network variability separately when authorized.
3. **M0 / M4.5** · Check clean installations on Apple Silicon and both Arch architectures. Mac CI now requires WebEngine in `0afe39c`. [The Mac test bundle](reader-review.md#staged-webengine-on-apple-silicon) passed in `d114365` after relocating the helper’s Homebrew dependencies. The Arch jobs still run in root containers without explicit WebEngine coverage. The staged Fedora ARM64 tests passed with sandboxed WebEngine offscreen in a development container. Use a non-root graphical session with the sandbox enabled to complement the [staged Linux check](reader-review.md#reader-refresh-and-scrolling-on-linux).
4. **M4.9 / M4.11** · In `c53e9f4`, the encrypted profile retains explicit draft-copy conflicts. A late provider reply cannot confirm a newer local revision. In `3d55ecf` and `3877ee7`, replay after explicit deletion, acceptance during lookup and local-only drafts have regression coverage. Next, reconcile inbound revisions with a synthetic provider and preserve both versions. In `7c4cbb1`, [connected edit history](read-only-alpha.md#connected-edit-history) records confirmed, conflicting and uncertain changes, including Undo. The desktop history view and reversal from that view remain open. Keep automatic writes disabled. The Mac WebEngine-required checks passed outside the workspace sandbox. Qt offscreen covered the draft review sheet. The separate Cocoa test stopped at window startup.

Continue with **synthetic mail only**. Do not inspect the user's mailbox or use real accounts. Leave live acceptance, sending and provider draft uploads pending. Keep important state, including drafts, recoverable from encrypted storage. Commit each completed step separately.

## What changed

- The connected reader marks displayed mail read in the background. Read-only accounts keep local state. Accounts with edit access use the existing provider edit path. Hover over the activity icon after the title for progress.
- A writable IMAP account reported a mark-as-read error. A synthetic IMAP exchange reproduced false failures when the server returned `\SEEN`. Edit verification now uses the latest response for the requested UID, and sync recognizes the same flag spellings. A later report showed the generic sync advice. The built service reproduced that failure when no FETCH response identified the requested UID. Plunder now checks that UID through SEARCH in this case. In a disposable encrypted profile with a local TLS IMAP fixture, the Qt adapter and rebuilt service sent one read update and retained the read flag across sync with normal replies, missing UID on confirmation, and missing UID before and after the update. The original server response is unknown. Live confirmation remains open.
- Connected mail now supports grouped Undo for confirmed reversible edits and explicit, debug-only Gmail and JMAP draft copies. See [connected account scope](read-only-alpha.md#editing-a-connected-mailbox). Two-way draft sync is still open.
- The [reader](reader-review.md#connected-mail) keeps a plain version for search and replies. **Check for HTML…** requests the formatted part independently. An older cached HTML message may need **Show once** to retrieve image references. The reader shows one transient notice at a time without moving the message list.
- In connected HTML, **Show once** stores approved images for that message in a 64 MiB encrypted cache. The shield opens **Privacy and security**. Remote images and tracking pixels are blocked by default. The two settings persist per profile. Image requests can reveal the reader's IP and open time. See [image restrictions](reader-review.md#remote-images-in-connected-mail). Link opening, read receipts and automatic screen-sharing detection remain unavailable.

## Verification and local setup

On macOS 27.2.1 arm64, `PLUNDER_REQUIRE_WEBENGINE=1 bin/check` passed with
76 desktop cases and one offscreen skip. The skipped `macMenuBar` passed
on Cocoa. Both connected WebEngine tests passed with the sandbox enabled.
`liveMailbox` passed three times in one Cocoa invocation. The Qt 6.12.1
profile constructor still emits a deprecation warning.

On Omarchy x86-64, the [encrypted reader timing](reader-review.md#encrypted-reader-timing-on-linux),
[staged reader checks](reader-review.md#reader-refresh-and-scrolling-on-linux) and
[paged navigation regression](paging-review.md#scrolling-after-a-page-refresh)
cover the latest P10 work. The background processes request a nice increment
of 5. A local PDF extraction child ran at nice 5 with the parent at 0.

On Omarchy x86-64, `bin/check` passed at `f91ab2a` with the standard
release build. All 74 desktop tests ran without skips. The focused
`persistentReader` test passed three additional release runs. The sync test
waits for the final header response before pressing Return.

On Omarchy x86-64, `bin/check` passed at `8e99f7e` with all 73 desktop tests. `progressiveSync` passed three focused release runs. Offscreen Tokyo Night comparisons during sync used Omarchy-Inbox at 1440 × 1024 with the first message open and Omarchy-List at 800 × 1000 after Escape returned focus to the list. The connected account keeps its own search row and sync controls. Header-only rows omit body previews and the reader stays empty until a message opens. Native Wayland, Mac and live provider checks remain open.

On Omarchy 4.6.3 x86-64 with Qt 6.12.1, `bin/check` passed at `8caa46c`. The focused release tests ran three times with no skips. Reproduce with the following command after building.

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software PLUNDER_THEME=light build/plunder_tests persistentReader progressiveSync liveMailboxImageIsolation liveMailbox
```

On the development Mac, Homebrew Qt 6.12.1 uses the separately installed `qtwebengine` module. Run `bin/run` to rebuild and launch. Use isolated fixtures for testing. The full local `bin/check` passed. After a final aggregate image limit and stale-response guard, focused Rust, Clippy, QML and native Mac checks passed. No live provider or external image host was used for acceptance.

From the repository root, with the locked tooling installed, run

```sh
cargo test --locked -p plunder-mail -p plunder-live
bin/test -R '^(desktop|qml)$'
bin/check
```

For focused Cocoa verification after building, run

```sh
QT_QPA_PLATFORM=cocoa QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests persistentReader progressiveSync liveMailboxImageIsolation liveMailbox liveBulk autoLockPreferences
```

The Mac dark comparisons used [Html-Dark](../design/wireframes/Html-Dark.html) and [Prefs-Privacy](../design/wireframes/Prefs-Privacy.html) at 1100 × 800. Local comparisons under `build/parity-review/` are generated and untracked. The synthetic image fixture is a solid color, and the connected reader keeps its list pane. The [offscreen Linux comparison](reader-review.md#image-isolation-on-linux) used the same palette and dimensions. Native Wayland checks remain open.
