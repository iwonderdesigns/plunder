---
name: plunder-development
description: Implement Plunder desktop mail features, change its CMake and Cargo build, or plan a change across the Rust core and native client. Use for repository architecture and integration decisions.
---

# Develop a Plunder feature

Read the relevant product decision and milestone using the precedence in `AGENTS.md`. Trace a nearby working feature before adding a new subsystem. The layout proposed in section 3 of `PLAN.md` describes future boundaries. Use the actual tree for edits.

| Responsibility | Starting point |
| --- | --- |
| Sample records and message types | `fixtures/inbox.json`, `crates/providers/fake/`, `crates/mail/` |
| Commands, mutation and undo | `crates/domain/`, `crates/core/`, `crates/store/` |
| Service lifecycle, IPC, mail commands | `apps/server/`, `crates/ipc/`, `apps/cli/` |
| Plugin scaffolding and test command | `apps/dev-cli/` |
| Worker channel, QObject, QML module | `apps/desktop/bridge/src/lib.rs`, `apps/desktop/bridge/build.rs` |
| Window startup, localization and live color changes | `apps/desktop/platform/` |
| Routes, selection, shortcuts and dialogs | `apps/desktop/qml/Main.qml` and the screens beside it |
| Shared, token-driven controls | `apps/desktop/qml/controls/` |
| Build targets and generated resources | `CMakePresets.json`, `CMakeLists.txt`, `Cargo.toml`, `apps/desktop/assets.mjs` |
| Node workspaces and strict TypeScript checking | Root `package.json`, `package-lock.json` and `tsconfig.json` |
| Experimental TypeScript API | `sdk/index.mts`, `sdk/simulator.mts`, `plugins/follow-ups/` |

## Keep input responsive

Follow [P10 and the performance guidance](../../../PLAN.md#responsiveness-during-background-work). Trace the path from input to the first visible result and the next usable action. Identify the minimum data each command needs. Keep unrelated reads, refreshes and automatic writes out of its availability check.

- Prefer local results and optimistic updates for safe, reversible edits. Keep provider work off the UI thread. Cancel superseded reads and ignore stale replies. Preserve accepted writes across view changes.
- If a worker handles one write at a time, queue eligible actions in order. Capture account, connection generation and message ID at input time. Correlate each reply to its operation. Recheck permissions and target identity before execution. Never redirect a queued action to the current cursor.
- Reapply outstanding edits over fresh data. On rejection, undo only that action's effect and keep later work intact. Reconcile uncertain outcomes before retrying. Explain conflicts, queue limits and any unavoidable wait.

## Follow a mailbox action

Trace Archive from the reader button and shortcut through `CommandRegistry.qml` and `Main.qml`. Follow connected mail through `LiveMailbox.qml` and `ProviderSetup`, and sample edits through `MailboxEdits.qml` and the bridge. Share one action between input paths. Keep mailbox invariants in Rust and view state such as the selected folder in the UI.

In the preview, Archive and Trash change a message's location while preserving its original folder and role. Restore returns it to that origin, including Sent or Drafts. Use Inbox as the fallback for older archived or trashed records without an origin. Undo reverses the most recent move. A repeated move to the same destination must leave the undo target and move revision intact. Check the sequence Archive → Trash → Restore → Undo → Restore.

Use message identity across reordering and filtering. Exercise removal of the selected row, the last row and an empty result. Avoid tying a new provider to a single service's folder or label semantics.

## Preserve the running mailbox

Distinguish closing a window from quitting the service (B01, B03 and B06). Recover from transient socket accept failures such as file descriptor exhaustion inside the listener loop. Back off between attempts, keep shutdown responsive and preserve the current mailbox. Exiting and restarting the preview loses in-memory changes.

Keep Qt dependencies out of shared mail logic so a headless client can reuse it. For new dependencies, check both desktop targets and update the relevant manifests and lockfile through their package tools.

## Check the result

The default Cargo workspace members include all Qt-free programs and libraries. Use `cargo test --locked -p plunder-core` for pure behavior. Use `bin/test` to include the bridge, Qt resources and UI. For build changes, run `bin/check` with the locked npm tools installed and compare the actual CI commands in `.github/workflows/release.yml`. Update contributor instructions if prerequisites change. Keep generated artifacts in `build/` and `target/`.
