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

## Follow a mailbox action

For example, trace archive from the reader button and keyboard shortcut to `Main.qml`, through `dispatch` and `Command`, to the new snapshot. Share one action between input paths. Put the mutation and its invariants in the core. Keep view state such as the selected folder in the UI.

In the preview, Archive and Trash change a message's location while preserving its original folder and role. Restore returns it to that origin, including Sent or Drafts. Use Inbox as the fallback for older archived or trashed records without an origin. Undo reverses the most recent move. A repeated move to the same destination must leave the undo target and move revision intact. Check the sequence Archive → Trash → Restore → Undo → Restore.

Use message identity across reordering and filtering. Exercise removal of the selected row, the last row and an empty result. For future account-backed data, scope provider IDs by account. Avoid tying a new provider to a single service's folder or label semantics.

## Preserve the running mailbox

Distinguish closing a window from quitting the service (B01, B03 and B06). Recover from transient socket accept failures such as file descriptor exhaustion inside the listener loop. Back off between attempts, keep shutdown responsive and preserve the current mailbox. Exiting and restarting the preview loses in-memory changes.

Keep Qt dependencies out of shared mail logic so a headless client can reuse it. For new dependencies, check both desktop targets and update the relevant manifests and lockfile through their package tools.

## Check the result

The default Cargo workspace members include all Qt-free programs and libraries. Use `cargo test --locked -p plunder-core` for pure behavior. Use `bin/test` to include the bridge, Qt resources and UI. For build changes, run `bin/check` with the locked npm tools installed and compare the actual CI commands in `.github/workflows/preview.yml`. Update contributor instructions if prerequisites change. Keep generated artifacts in `build/` and `target/`.
