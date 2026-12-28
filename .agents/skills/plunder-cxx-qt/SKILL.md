---
name: plunder-cxx-qt
description: Change or debug Plunder's Rust to Qt boundary, including CXX-Qt QObjects, QML registration, queued callbacks, command serialization, worker shutdown and list model updates.
---

# Work across the Rust and Qt boundary

## Trace the current contract

- `apps/desktop/bridge/build.rs` declares the `Plunder` QML module. The root CMake file imports `plunder_bridge`. The desktop build links both the bridge and the static `Plunder.Ui` module into the app and test executable. Check the URI, QML import, registered type and linked targets together for missing-type failures.
- `apps/desktop/bridge/src/lib.rs` exposes `Mailbox.start()`, `dispatch(id, payload)`, `shutdown()`, and the `snapshot` and `disconnected` properties. `apps/desktop/qml/Main.qml` parses the snapshot and serializes command arguments. Compare field names and the serde tag with `crates/domain/src/lib.rs`. Trace subscriptions and replies through `crates/ipc/` and `apps/server/`.
- The preview sends a JSON snapshot of the whole mailbox. For large mail stores, follow the paging plan in M2 and use stable identities and targeted model notifications. Keep provider I/O and full-store scans off the GUI thread.

## Preserve thread and lifetime guarantees

Pass owned Rust data to the worker. Use the CXX-Qt thread handle and queue changes back to the object's thread. Mutate properties through their generated setters so bindings receive notifications. Keep pinned mutable access scoped to the callback. Avoid passing QObject references across threads.

The bounded channel uses `try_send`. A successful dispatch means the request entered the queue. Show completion from the resulting state or a correlated acknowledgement when completion matters. Handle invalid payloads, a full queue and disconnection without blocking input.

Keep startup idempotent. Dropping the preview object closes its sender. Handle receive and queue failures so no worker waits forever on a destroyed window. Release the UI subscription when the window closes. Only an explicit Quit should ask the service to stop.

When an editor outlives a connection, retain both the open edits and the original saved values. Wait for a fresh snapshot after reconnect. In the preview, `DraftEditor.qml` checks that the ID still names a draft matching the original account, recipient, subject and body. If it disappeared or another window reused the ID, save the edits as a new draft. Reconnecting alone never confirms a save. Keep the editor open until the service acknowledges it.

## Verify

Add Rust coverage for schema and state changes and a native assertion for the QML-visible result. Use `QTRY_COMPARE` or `QTRY_VERIFY` for queued updates. Exercise destruction with work pending, following `teardownWithUpdatesPending` in `tests/ui.cpp`. Run `bin/test -R '^(core|apps|desktop|qml)$'`. Use the CMake build to regenerate bindings and resources.
