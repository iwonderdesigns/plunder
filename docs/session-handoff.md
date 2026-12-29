# Plunder session handoff · 29 December 2026

The last implementation commit is `05284a7` on `main`. The [milestone tracker](../MILESTONES.md) separates implemented work from release gates. Start with the [Actions run for the code push](https://github.com/iwonderdesigns/plunder/actions/runs/52572254769) and check the newest run on `main` as well. The [previous successful run](https://github.com/iwonderdesigns/plunder/actions/runs/52559362080) covered `30e814f`, before the reader and image changes.

## Resume here

1. **M4.5** is the suggested next step. Extend `liveMailbox` in [tests/ui.cpp](../tests/ui.cpp) with two synthetic HTML messages sharing a provider ID across accounts. Delay the first image response, switch accounts, then lock and reopen. Assert the second message never shows the first image, the old URL stops working and no automatic request starts while blocking is on. Repeat with a reused account alias and a new connection generation.
2. **M3.2** still needs a latency investigation. The user reported slow uncached reads and that HTML appeared after syncing. Compare initial opening, **Check for HTML…**, a post-sync read and a cached offline read. Record time to feedback and first visible body separately. Current tests cover cancellation and simulated delays. The cause of the sync dependency remains unconfirmed.
3. **M0 / M4.5** need clean-install checks for Qt WebEngine Quick, its helper and sandbox on Apple Silicon and both Arch Linux architectures. A successful fallback build can pass without exercising WebEngine. Confirm the rendered HTML, scroll and image tests actually run.

Continue with **synthetic mail only**. Do not inspect the user's mailbox or use real accounts. Leave live acceptance, sending and provider draft uploads pending. Keep important state, including drafts, recoverable from encrypted storage. Commit each completed step separately.

## What changed

- Connected mail now supports grouped Undo for confirmed reversible edits and explicit, debug-only Gmail and JMAP draft copies. See [connected account scope](read-only-alpha.md#editing-a-connected-mailbox). Two-way draft sync is still open.
- The [reader](reader-review.md#connected-mail) keeps a plain version for search and replies. **Check for HTML…** requests the formatted part independently. An older cached HTML message may need **Show once** to retrieve image references. The reader shows one transient notice at a time without moving the message list.
- In connected HTML, **Show once** applies to the current viewing. The shield opens **Privacy and security**. Remote images and tracking pixels are blocked by default. The two settings persist per profile. Image requests can reveal the reader's IP and open time. See [image restrictions](reader-review.md#remote-images-in-connected-mail). Link opening, read receipts and automatic screen-sharing detection remain unavailable.

## Verification and local setup

On the development Mac, Homebrew Qt 6.12.1 uses the separately installed `qtwebengine` module. Run `bin/run` to rebuild and launch. Use isolated fixtures for testing. The full local `bin/check` passed. After a final aggregate image limit and stale-response guard, focused Rust, Clippy, QML and native Mac checks passed. No live provider or external image host was used for acceptance.

From the repository root, with the locked tooling installed, run

```sh
cargo test --locked -p plunder-mail -p plunder-live
bin/test -R '^(desktop|qml)$'
bin/check
```

For focused Cocoa verification after building, run

```sh
QT_QPA_PLATFORM=cocoa QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests liveMailbox liveBulk autoLockPreferences
```

The Mac dark comparisons used [Html-Dark](../design/wireframes/Html-Dark.html) and [Prefs-Privacy](../design/wireframes/Prefs-Privacy.html) at 1100 × 800. Local comparisons under `build/parity-review/` are generated and untracked. The synthetic image fixture is a solid color, and the connected reader keeps its list pane. Native Linux visual checks remain open.
