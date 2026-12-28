# Share one sample mailbox between desktop and CLI

The desktop and mail CLI must see the same changes while either client opens or closes. The preview puts ownership in [plunderd](../../apps/server/), a local process running as the desktop user. This implements the window and service separation in [B01, B03 and B06](../../DECISIONS.md).

## Startup and shutdown

The desktop subscribes to an existing service. If the socket is absent or refuses a connection, the desktop starts the adjacent `plunderd` and retries for up to five seconds. The CLI connects on demand and reports an unavailable service. Run `build/plunderd` directly to use the CLI without the GUI.

Closing the last window releases the subscription. Quit, `plunder shutdown`, SIGINT or SIGTERM ends the service. All mail changes and drafts disappear when it exits. The next startup loads [fictional mail](../../fixtures/inbox.json) again.

## Local access

The service creates `~/.plunder/preview/mail.sock` in a private directory. For independent sessions, set `PLUNDER_RUNTIME_DIR` to a short absolute path shared by the clients and their service. Its directory must belong to the current user and exclude group and other access. Tests and screenshot captures use temporary directories.

A file lock ensures a single service per directory and allows stale socket cleanup after a crash. Both ends check the peer's user ID. Other processes running as that user can read the mailbox, change it or shut the service down. This preview has no per-client grants. Keep real mail and credentials out of it.

## Requests and subscriptions

[Protocol v2](../../crates/ipc/src/lib.rs) carries JSON frames with a four-byte big-endian length and an 8 MiB limit. A connection serves one request. Status, snapshot, apply and shutdown each return one reply. Watch sends an initial snapshot followed by the latest state after changes. Intermediate updates may coalesce. Clients should use the command reply to confirm success.

Message commands carry a `target` with both `accountId` and `id`. The sample provider uses `work` and `personal` as stable account IDs. A save with a null target creates a draft in the specified account. An edit requires a draft in that same account. Undo stores the full target with the previous folder.

The service serializes mutations through the [memory store](../../crates/store/). Each accepted change produces a bounded snapshot before replacing the current state. An oversized draft leaves the previous state intact. Undo applies to the last move across both clients. The desktop includes the move revision so a stale notification cannot reverse a newer action. Selection and search remain local to each window.

The preview supports 32 concurrent connections. Full snapshots suit the small fixture. Account-backed mail will need encrypted persistence, paged reads and revision-aware updates. The [plugin simulator](../../sdk/) remains a separate trusted development tool.
