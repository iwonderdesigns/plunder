---
name: plunder-test
description: Reproduce Plunder regressions with fictional mail, add Rust or Qt Test coverage, run targeted checks and capture offscreen native screenshots at desktop and tiled sizes.
---

# Verify Plunder

Run from the repository root. Reproduce a reported failure with a fixed fixture and narrow the check to the observable outcome. Keep test data isolated from the user's real accounts and desktop settings.

## Select the check

| Change | Check |
| --- | --- |
| Mailbox state | Add Rust tests in `crates/core/src/lib.rs`. Run `cargo test --locked -p plunder-core`. Check IDs, folder membership and flags across changes. |
| Service, CLI or developer CLI | Extend `tests/apps.test.mjs` and run `bin/test -R apps`. Use a private temporary `PLUNDER_RUNTIME_DIR` for each service. |
| Install paths, app bundles or service discovery | Run `bin/test -R installed` to stage all four programs outside the checkout. Include `bin/test -R desktop` for the `quitStopsService` check before fixture cleanup. |
| QML or bridge | Extend `tests/ui.cpp`. Run `bin/test -R '^(desktop|qml)$'`. The desktop executable uses C++ Qt Test. The optional qml check is qmllint. |
| Plugin or SDK | Run `node --test sdk/plugin.test.mjs` and relevant trusted plugin tests separately. Check lifecycle, effective permissions, transport and observer failures. |
| Design sources | Run `node design/build.mjs --check` to check generated files. |
| Integrated change | Run `bin/check` with locked npm tools installed. For the CTest suite alone use `bin/test -V` and inspect `build/Testing/Temporary/LastTest.log` on failure. |

For native tests use real input events and stable object names. Wait for the window and async snapshot with Qt's retrying assertions. Use temporary directories for filesystem watches. Check Qt warnings, typing with shortcuts enabled elsewhere, undo after selection changes and closing the engine with queued work when relevant. Repeat timing-sensitive tests with `ctest --test-dir build -R desktop --repeat until-fail:3 --output-on-failure` after building.

## Test responsiveness

For interactions that depend on background work, verify what the user can do before completion. Use a synthetic provider or service with an explicit signal to release a delayed response. Avoid fixed sleeps as evidence of speed.

1. Hold the first response. Use real input and assert the immediate visible state, focus and availability of the next safe action while the request is still pending.
2. Repeat the action on different targets or change views. Verify the intended IDs and order, including identical IDs in different accounts. Release the responses, reject a middle change and check that later actions survive. Check a stale refresh and a full queue where applicable.
3. Compare idle and active sync. Report what was exercised and any remaining waits. For latency claims, follow the [measurement plan](../../../PLAN.md#initial-engineering-budgets) and separate feedback, next usable action and completion. A passing functional test establishes ordering only.

In `tests/ui.cpp`, use `liveImapArchive` for an unopened row, a slow body load and an automatic read update. Use `queuedArchives` for three distinct E presses and a rejected middle write. Use `progressiveSync` for navigation during backfill.

## Exercise the failing sequence

Choose the relevant examples below. For native tests, reuse the `Desktop` helper in `tests/ui.cpp` to open the real window, inspect message IDs and check `app.errors` for QML warnings.

- **Moves** — In `crates/core/src/lib.rs`, check repeated moves and Undo revisions as well as restoring Inbox, Sent and Drafts messages. Pair with `archiveAndRestoreKeepTheMailRole` for the desktop shortcut.
- **Drafts** — Follow `closingAsksAboutUnsavedDraft` for native window close and both confirmation choices. Follow `draftSurvivesServiceRestart` for a missing ID and one reused by a second window. Assert both drafts survive the latter case. Stop any replacement service started by the test.
- **Search and navigation** — See `filtersKeepTheSelection` and `readerScrollsFromTheKeyboard`. Assert the selected ID, displayed results, active focus and scroll position through the transition. For mirrored layouts, follow `rightToLeftMirrorsPopups` and restore the previous locale afterward.
- **Service recovery** — In `tests/apps.test.mjs`, limit file descriptors only in the disposable server process. Confirm the accept failure occurred, release the connections and verify the same process serves a change made before the failure.

## Inspect native rendering

For UI work, use the checklist in `.agents/skills/plunder-design/SKILL.md`. The design build check verifies design files. The Qt tests cover specific behaviors. Both can pass with visual discrepancies.

Run `bash .agents/skills/plunder-test/scripts/capture.sh` to build once and save native PNGs and a local `compare.html` under `build/`. Open the printed report path in a browser. Match each pair to the request and inspect both the overview and **View at actual size**. The reference side loads the current wireframes from the checkout. Regenerate after edits.

For a targeted check, pass the wireframe ID from `design/wireframes.json`, a theme ID and optionally a quoted series of shortcut sequences. For example,

```sh
bash .agents/skills/plunder-test/scripts/capture.sh Omarchy-List catppuccin-latte Escape
```

The helper uses the wireframe dimensions, an isolated home and Qt's software renderer. It checks PNG dimensions. The wireframe ID selects the reference only. Confirm the actual window reached the same state. For states unreachable by shortcuts, drive the UI with Qt Test or inspect the live window. Compare with the platform in mind, especially Mac window controls and Linux keycaps.

Use the theme, size and accessibility matrix in section 14 of `DESIGN.md` as applicable, including narrow and intermediate widths beyond the default captures. For repeatable regressions, add focused assertions in `tests/ui.cpp` for measured geometry, ordering, selection identity or focus restoration.

For another state use the app's `PLUNDER_THEME`, `OMARCHY_LOOK_SIZE`, `OMARCHY_LOOK_KEYS` and absolute `OMARCHY_LOOK_SCREENSHOT` settings in `apps/desktop/platform/main.cpp`. The capture hook activates matching shortcuts directly. Use Qt Test to verify input delivery and focus, and a real desktop session for native menus, Wayland behavior and live theme changes.
