# Share one sample mailbox between desktop and CLI

The desktop and mail CLI must see the same changes while either client opens or closes. The preview puts ownership in [plunderd](../../apps/server/), a local process running as the desktop user. This implements the window and service separation in [B01, B03 and B06](../../DECISIONS.md).

## Startup and shutdown

The desktop subscribes to an existing service. If the socket is absent or refuses a connection, the desktop starts the adjacent `plunderd` and retries for up to five seconds. The CLI connects on demand and reports an unavailable service. Run `build/plunderd` directly to use the CLI without the GUI.

Closing the last window releases the subscription. Quit, `plunder shutdown`, SIGINT or SIGTERM ends the service. All mail changes and drafts disappear when it exits. The next startup loads [fictional mail](../../fixtures/inbox.json) again.

## Local access

The service creates `~/.plunder/preview/mail.sock` in a private directory. For independent sessions, set `PLUNDER_RUNTIME_DIR` to a short absolute path shared by the clients and their service. Its directory must belong to the current user and exclude group and other access. Tests and screenshot captures use temporary directories.

A file lock ensures a single service per directory and allows stale socket cleanup after a crash. Both ends check the peer's user ID. Other processes running as that user can read the mailbox, change it or shut the service down. This preview has no per-client grants. Keep real mail and credentials out of it.

## Requests and subscriptions

[Protocol v4](../../crates/ipc/src/lib.rs) carries JSON frames with a four-byte big-endian length and an 8 MiB limit. A connection serves one request. Status, page, detail, apply and shutdown each return one reply. Watch stays open for changes. The preview supports 32 concurrent connections.

A page covers at most eight records. It returns headers with bounded previews, or matching keys for a local search. Follow the returned `next` offset until it is null, including when a search page has no matches. Restart from zero if the revision changes between pages. The preview collects all fixture headers for counts, filtering and navigation. A large store will need a windowed model.

The desktop subscribes before reading the first page. Watch reports the current revision. Pages and subsequent updates carry account settings, the default sender and Undo state. Message updates include the changed header and its index. An account update has no header. Clients refresh cached names and inbox membership by stable account ID, leaving draft identities and body revisions intact. The client skips revisions it already has and reloads pages after a gap. Intermediate notifications may coalesce. Use the command reply to confirm success. The move revision advances separately so a stale Undo cannot reverse another client's move.

Detail requests carry both `accountId` and `id`. The reader accepts a response only for its current request, account, message and content revision. Selection changes and edits invalidate outstanding reads. The fake provider uses a fixed clock and can delay `work:3` by up to three seconds with `PLUNDER_FAKE_DELAY_MS`.

The service serializes mutations through the [memory store](../../crates/store/). A null save target creates a new draft. An edit includes the original recipient, subject and body. The service checks these against the account-scoped draft under the same lock as the write. If the draft disappeared or changed, the service preserves both versions by creating a fresh draft. Oversized edits leave the previous state intact. The [plugin simulator](../../sdk/) remains a separate trusted development tool.
