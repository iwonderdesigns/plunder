# Plunder session handoff · 29 December 2026

The [milestone tracker](../MILESTONES.md) separates implemented work from release gates. The [code push](https://github.com/iwonderdesigns/plunder/actions/runs/52572254769) and [documentation push](https://github.com/iwonderdesigns/plunder/actions/runs/52572518361) predate the Linux tests below. Check the latest run for the commit under review.

## Resume here

**Standing priority for all work** · [P10](../DECISIONS.md#confirmed-by-the-owner--29-december-2026) makes responsiveness a requirement. Follow the [performance guidance](../PLAN.md#responsiveness-during-background-work) when implementing and reviewing changes. Compare interactions with and without background load.

**Progressive sync (P09)** landed in `0505294`. The desktop requests the active page over stdin and receives filtered header snapshots after commits during manual and scheduled sync. The [M3.2 checks](../MILESTONES.md#m3--private-read-only-provider-alpha) use synthetic mail. In `8e99f7e`, one foreground reader can browse and download messages during sync. The starting view receives committed pages. Switching folders loads saved headers and the current view refreshes after sync. Canceling a download and stopping sync are independent. Edits and draft operations still need exclusive access.

Two [M4.5 reader reports](../MILESTONES.md#latest-m4-checks--synthetic-mail-on-macos-arm64-unless-noted) remain open. **Show once** images sometimes disappear shortly after appearing, and HTML scrolling lacks trackpad momentum. Neither cause has been confirmed.

1. **M4.5** now has [image isolation coverage](reader-review.md#image-isolation-on-linux) in `liveMailboxImageIsolation` at `78ccfb8`. Run it alongside `liveMailbox`. The latter waits for the header reload after saving a smart folder (`8caa46c`) and exercises image settings while account status is pending (`47743a0`). Verify that both run on the other platforms with sandboxed WebEngine.
2. **M3.2** has [synthetic desktop timings](reader-review.md#synthetic-reader-latency-on-linux). HTML appeared before sync in all five runs. Next, measure encrypted cache access and provider startup separately using synthetic mail, then compare with a concurrent sync. Check whether the user's reported delay persists with concurrent browsing enabled.
3. **M0 / M4.5** need clean-install checks for Qt WebEngine Quick, its helper and sandbox on Apple Silicon and both Arch Linux architectures. A successful fallback build can pass without exercising WebEngine. Confirm the rendered HTML, scroll and image tests actually run.

Continue with **synthetic mail only**. Do not inspect the user's mailbox or use real accounts. Leave live acceptance, sending and provider draft uploads pending. Keep important state, including drafts, recoverable from encrypted storage. Commit each completed step separately.

## What changed

- Connected mail now supports grouped Undo for confirmed reversible edits and explicit, debug-only Gmail and JMAP draft copies. See [connected account scope](read-only-alpha.md#editing-a-connected-mailbox). Two-way draft sync is still open.
- The [reader](reader-review.md#connected-mail) keeps a plain version for search and replies. **Check for HTML…** requests the formatted part independently. An older cached HTML message may need **Show once** to retrieve image references. The reader shows one transient notice at a time without moving the message list.
- In connected HTML, **Show once** applies to the current viewing. The shield opens **Privacy and security**. Remote images and tracking pixels are blocked by default. The two settings persist per profile. Image requests can reveal the reader's IP and open time. See [image restrictions](reader-review.md#remote-images-in-connected-mail). Link opening, read receipts and automatic screen-sharing detection remain unavailable.

## Verification and local setup

On Omarchy x86-64, `bin/check` passed at `8e99f7e` with all 73 desktop tests. `progressiveSync` passed three focused release runs. Offscreen Tokyo Night comparisons during sync used Omarchy-Inbox at 1440 × 1024 with the first message open and Omarchy-List at 800 × 1000 after Escape returned focus to the list. The connected account keeps its own search row and sync controls. Header-only rows omit body previews and the reader stays empty until a message opens. Native Wayland, Mac and live provider checks remain open.

On Omarchy 4.6.3 x86-64 with Qt 6.12.1, `bin/check` passed at `8caa46c`. The focused release tests ran three times with no skips. Reproduce with the following command after building.

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software PLUNDER_THEME=light build/plunder_tests progressiveSync liveMailboxImageIsolation liveMailbox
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
QT_QPA_PLATFORM=cocoa QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests progressiveSync liveMailboxImageIsolation liveMailbox liveBulk autoLockPreferences
```

The Mac dark comparisons used [Html-Dark](../design/wireframes/Html-Dark.html) and [Prefs-Privacy](../design/wireframes/Prefs-Privacy.html) at 1100 × 800. Local comparisons under `build/parity-review/` are generated and untracked. The synthetic image fixture is a solid color, and the connected reader keeps its list pane. The [offscreen Linux comparison](reader-review.md#image-isolation-on-linux) used the same palette and dimensions. Native Wayland checks remain open.
