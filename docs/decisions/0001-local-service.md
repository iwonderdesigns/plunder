# Share one sample mailbox between desktop and CLI

The desktop and mail CLI must see the same changes while either client opens or closes. The preview puts ownership in [plunderd](../../apps/server/), a local process running as the desktop user. This implements the window and service separation in [B01, B03 and B06](../../DECISIONS.md).

## Startup and shutdown

The desktop subscribes to an existing service. If the socket is absent or refuses a connection, the desktop starts the adjacent `plunderd` and retries for up to five seconds. The CLI connects on demand and reports an unavailable service. Run `build/plunderd` directly to use the CLI without the GUI.

Closing the last window releases the subscription. Quit, `plunder shutdown`, SIGINT or SIGTERM ends the service. Only a new profile loads [fictional mail](../../fixtures/inbox.json) as its starting state. SQLCipher stores the small synthetic mailbox as one versioned snapshot. A successful transaction precedes any mutation acknowledgement or subscriber update. An independent profile lock excludes other writers across protocol versions. The service refuses to reset an unreadable database or replace its missing key.

Each desktop subscription has a random editor session ID. A checkpoint holds only the fields needed to create a fresh draft. Save and recovery remove the checkpoint in the same transaction as the mailbox update. Discard deletes only that session’s checkpoint. Subscription loss promotes a pending copy into Drafts. Startup does the same for copies left by interrupted processes. A reconnect can therefore leave a separate recovered draft alongside the open editor.

## Local access

The service creates `~/.plunder/preview/mail-v5.sock` in a private directory. The protocol version in the socket and lock names lets a new build start alongside an older service without stopping it or touching its drafts. Legacy builds used `mail.sock`. Older memory-only services retain their own sample state until stopped by their matching clients. For independent sessions, set `PLUNDER_RUNTIME_DIR` to a short absolute path shared by the clients and their service. Its directory must belong to the current user and exclude group and other access. Tests and captures use temporary directories with `PLUNDER_DISPOSABLE_SAMPLE=1` to run SQLite in memory without touching the OS credential store. The flag requires an explicit runtime directory and no existing mailbox file.

A file lock ensures one service per protocol version in each directory and allows stale socket cleanup after a crash. Both ends check the peer's user ID. Other processes running as that user can read the mailbox, change it or shut the service down. This preview has no per-client grants. Keep real mail and credentials out of it.

## Requests and subscriptions

[Protocol v5](../../crates/ipc/src/lib.rs) carries JSON frames with a four-byte big-endian length and an 8 MiB limit. A connection serves one request. Status, page, detail, checkpoint, save, apply and shutdown each return one reply. Watch stays open for changes. The preview supports 32 concurrent connections.

A page covers at most eight records. It returns headers with bounded previews, or matching keys for a local search. Follow the returned `next` offset until it is null, including when a search page has no matches. Restart from zero if the revision changes between pages. The preview collects all fixture headers for counts, filtering and navigation. A large store will need a windowed model.

The desktop subscribes before reading the first page. Watch reports the current revision. Pages and subsequent updates carry account settings, the default sender and Undo state. Message updates include the changed header and its index. An account update has no header. Clients refresh cached names and inbox membership by stable account ID, leaving draft identities and body revisions intact. The client skips revisions it already has and reloads pages after a gap. Intermediate notifications may coalesce. Use the command reply to confirm success. The move revision advances separately so a stale Undo cannot reverse another client's move.

Detail requests carry both `accountId` and `id`. The reader accepts a response only for its current request, account, message and content revision. Selection changes and edits invalidate outstanding reads. The fake provider uses a fixed clock and can delay `work:3` by up to three seconds with `PLUNDER_FAKE_DELAY_MS`.

The service serializes mutations through the [encrypted store](../../crates/store/). A null save target creates a new draft. An edit includes the original recipient, subject and body. The service checks these against the account-scoped draft under the same lock as the write. If the draft disappeared or changed, the service preserves both versions by creating a fresh draft. Oversized edits leave the previous state intact. The [plugin simulator](../../sdk/) remains a separate trusted development tool.
