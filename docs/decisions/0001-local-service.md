# Share one sample mailbox between desktop and CLI

**Status** Accepted. [ADR 0002](0002-profile-database.md) supersedes the split account storage layout. See the [current architecture](../../ARCHITECTURE.md) and [ADR index](README.md).

The desktop and mail CLI must see the same changes while either client opens or closes. The preview puts ownership in [plunderd](../../apps/server/), a local process running as the desktop user. This implements the window and service separation in [B01, B03 and B06](../../DECISIONS.md).

## Startup and shutdown

On a fresh launch the desktop asks the service on the current protocol socket for its release, executable modification time and subscriber count. A higher release wins. Within one release a newer adjacent service executable counts as a rebuild. Before replacing an older idle service, the desktop checks the adjacent binary’s reported version. The running service checks its PID, active connections and background job again before retiring. The desktop waits for the lock to clear before starting its copy. It reuses a compatible server if replacement is declined. Password, disposable, safe-mode and custom backup or settings sessions opt out of retirement.

**Preferences → About → Restart server** also permits an explicit restart of the same release. The desktop finishes earlier mailbox commands and releases its subscription. It checks the current PID against the server it showed, then requests the same guarded retirement. A refusal reconnects to the running server. A successful restart requires a different PID, the bundled version and build stamp, and a fresh mailbox subscription. If the connection fails, **Reconnect** retries normal startup.

Older protocol 5 builds lack this handshake. Linux can request ordinary shutdown for a persistent mailbox after checking the socket peer PID, plain launch arguments and idle status. Other platforms require quitting these older builds once. Unversioned in-memory mailboxes remain isolated to protect unsaved mail.

For ordinary persistent profiles, the service checks for due connected mail on startup and roughly once a minute. One low-priority provider subprocess handles due syncs, automatic body caching and eligible scheduled sends under the existing send gate. Locking pauses the worker. Desktop subscribers receive counters and refresh their own local views. The service can run without a desktop subscriber.

The desktop subscribes to the resulting service. If the socket is absent or refuses a connection, the desktop starts the adjacent `plunderd` and retries for up to five seconds. The CLI connects on demand and reports an unavailable service. Run `build/plunderd` directly to use the CLI without the GUI.

Without a tray, closing the last window releases the subscription. With a tray, the desktop remains subscribed for unread counts and releases the selected reader detail. Quit, `plunder shutdown`, SIGINT or SIGTERM ends the service. Only a new profile loads [fictional mail](../../fixtures/inbox.json) as its starting state. The service merges two account tables into one ordered sample mailbox. A successful transaction precedes any mutation acknowledgement or subscriber update. An independent profile lock excludes other writers across protocol versions. The service refuses to reset an unreadable database or replace its missing key.

Each desktop subscription has a random editor session ID. A checkpoint holds only the fields needed to create a fresh draft. Save and recovery remove the checkpoint in the same transaction as the mailbox update. Discard deletes only that session’s checkpoint. Subscription loss promotes a pending copy into Drafts. Startup does the same for copies left by interrupted processes. A reconnect can therefore leave a separate recovered draft alongside the open editor.

## Encrypted profile upgrades

The [migration runner](../../crates/store/src/database/migrations.rs) uses SQLite’s `user_version`, independent of the IPC protocol. The service holds the profile lock, opens SQLCipher and checks the version before modifying the schema. Only an exclusively created database can start at version 0. Existing profiles must pass SQLite’s quick check. Unknown versions, incomplete table sets and unreadable snapshots stop startup without reseeding.

Version 1 originally had only the mailbox and recovery tables. Later builds added the Follow-ups worker and queue together, then preferences. Version 2 creates only the missing tables for those known layouts. Existing grants, preferences, event IDs, saved reminders and deliveries stay in place. A profile without a grant starts with Follow-ups off.

Version 3 moves messages to [account databases](../../crates/store/src/database/records.rs) named `work.sqlite` and `personal.sqlite`. Before upgrading an existing profile, the service checks free space and saves the encrypted source database as `mail.before-v3.sqlite`. The copy stays at the original version. A retry refreshes it from the unconverted source. It is independent of subsequent deletions in the live mailbox.

Version 4 adds an [attachment cache](../../crates/store/src/attachments.rs) to both account databases in the upgrade transaction. For the small synthetic part, SQLCipher stores up to 1 MiB as a BLOB alongside its message ID, provider part number and content revision. One statement commits bytes and identity together. No sender filename becomes a path and no temporary attachment file needs cleanup. The service accepts only the fake provider’s Work 1 part. Cache changes leave mailbox revisions alone and cannot evict draft material. This preview uses explicit eviction. Streaming larger files and automatic retention are still open.

Version 5 builds a separate [header table](../../crates/store/src/database/headers.rs) in each account from the same list of permitted fields as subscriber updates. Each message and its header commit together. Account renames use the current registry name when reading a page. A missing or mismatched header fails the read. The service maps a protocol offset to the current message key, looks up its rank and merges two indexed rank ranges. Page reads reuse the committed unread count and do not load body blobs. See the [store benchmark](../paging-review.md).

Version 6 adds a [local FTS5 trigram index](../../crates/store/src/database/search.rs) inside each encrypted account database. The migration indexes existing records. New mail, recovered checkpoints and edits update the index in the same transaction as the message and header. Promotion removes the previous rank before indexing the new one. Startup can rebuild a missing search table from local messages. An unreadable database still fails startup.

The service lowercases indexed fields and queries in Rust, escapes double quotes and binds the query as one literal phrase. Short strings, strings containing a null character and queries over 1,024 bytes use literal substring checks on the stored fields. An account name match uses the account’s message ranks directly, so renaming an account requires no index rewrite. Search has no network path.

Version 7 adds the [sample outbox](../../crates/store/src/outbox.rs) to the encrypted registry. The v5 service advertises `supportsOutbox`. One pending operation locks the saved content revision and folder per account and draft. Its immutable snapshot survives shutdown. The operation ID determines the simulated Message-ID. The service checks due times once a second and validates the draft again before dispatch. The fake provider has no network path.

Dispatch commits before the simulated attempt. A separate receipt models provider acceptance even when the response is lost. A restart during dispatch leaves the operation uncertain. A receipt check commits the Sent header, mailbox revision, acceptance and one after-send record together. If Follow-ups has a grant for the sending account at acceptance, the same transaction queues its header for the worker. Without a receipt, requeue requires an explicit duplicate-risk acknowledgment after checking. A new operation supersedes the original in one transaction. Terminal records retain status and recipient metadata and release the snapshot. Backup restore holds queued items and preserves uncertain ones.

Version 8 adds one encrypted progress row for the bundled Follow-ups plugin and Work account. Upgrading preserves queued events, saved reminders and grants. The previous implementation deleted acknowledged events transactionally, so the new checkpoint can start at zero. Startup discards any queued prefix covered by the checkpoint and checks that a failed event is still first. A missing checkpoint or inconsistent sequence stops the upgrade or reopen.

Version 9 adds account policy and access records. Only reproducible incoming fixture bodies participate. The store rechecks message identity and the stored digest before refetch. A single transaction updates the cached body, local search text and revision. Retention preserves the header. Optional password profiles derive the SQLCipher key before opening the listener. The salt resides alongside the profile and password input comes from a pipe.

Version 10 stores search options, history and parameterized expressions in the registry. Extracted text belongs to the encrypted account and references its cached part. A foreign key removes results on eviction. A replacement trigger invalidates old text. The service finds unfinished jobs by comparing cached revisions and extractor versions, so restart needs no in-memory queue. A completed job must still match the exact bytes at commit. Private searches skip history. The local expression evaluator is separate from the literal desktop search path.

Version 13 adds [notification destinations](../../crates/store/src/notifications.rs) to the encrypted registry. The existing profile lock and SQLCipher key cover the new table. Restoring a backup clears all destinations before publishing the restored profile.

The registry retains the mailbox revision, account settings, undo target, recovery checkpoints, Follow-ups state and per-account revisions. Each sample account has a local message primary key, unique provider IDs and a rank for unified ordering. Existing rows start at zero and descend in their original order. A delivery or draft promoted to the front uses the next positive mailbox revision. On startup the service checks account identity, revisions, record counts, keys and ranks. It rebuilds the small in-memory view with current display names. Loading bodies separately inside the service remains open.

Version 14 stores the sample accounts, registry and connected mail in one SQLCipher file, `mail.sqlite`. The [account migration](../../crates/store/src/database/records.rs) attaches old Work and Personal files only for upgrade. It copies messages, ranks, attachments and extracted text, rebuilds derived headers and search indexes, and checks account identities and revisions before committing. Sample smart folders and after-send records have separate names from their connected equivalents.

The first provider open [imports connected mail](../../crates/providers/live/src/consolidation.rs) under the provider lock. It preserves account generations, local drafts, queued work and saved credentials. The empty `connected.profile` marker lets the desktop and timer discover connected profiles without unlocking every sample mailbox. Connected workers use their own connections to the shared file. Opening an up-to-date profile through a provider helper does not replay the running service’s draft checkpoints.

The schema changes, version stamp and startup draft recovery share a transaction. Each valid checkpoint creates a separate draft and advances the mailbox revision once. The store validates the resulting messages before retiring any checkpoints. A failure rolls back the transaction. After interruption, reopening lets SQLite recover its journal before retrying the upgrade. There is no automatic downgrade.

## Offline mailbox backups

The [backup command](../../crates/store/src/database/backup.rs) holds the service and profile locks. It runs the current schema’s startup checks and rolls back draft recovery. Even a full sample backup builds a fresh encrypted database from an allowlist of sample tables. Connected rows, sign-ins, notification destinations and free pages from the shared file stay out of the archive. Backup v2 stores the eight bytes `PLUNDR02`, then one length-prefixed SQLCipher file (little-endian u64 length), then an HMAC-SHA256 tag over the preceding bytes. Restore also accepts `PLUNDR01`, which stored the registry, Work and Personal files in that order. HKDF-SHA256 derives the authentication key from the OS-held profile secret with the context `Plunder preview backup v1`. The format and file sizes are visible. The command syncs the temporary archive before publishing it without replacement.

Restore uses fixed filenames inside a private sibling directory and validates lengths, authentication and exact end of input before opening the databases. Normal startup validation and checkpoint recovery run there. The restored Follow-ups state moves to a pending table until the next grant. Without an active state row, the worker cannot consume the saved queue and incoming mail cannot enqueue headers. Explicit revocation clears both pending state and events.

The new canonical profile path gets the same OS-held key before the directory is published by exclusive rename. A crash can leave private temporary files or an unused credential. A retry accepts the same credential and refuses a different one. The archive is independent of later edits, revocations and deletions. Keep it private and remove obsolete copies. See the [recovery steps](../../README.md#back-up-and-restore-the-sample-mailbox).

[Selective backups](../../crates/store/src/database/selection.rs) seed new encrypted files with the chosen groups, leaving unrelated records out of the archive. The scheduled path holds the mailbox mutex while capturing a consistent slot. Only a full snapshot retains search history. A selective mail restore rebuilds extracted text from the restored parts. For password profiles, restore derives the same key from the original salt and supplied password and stages the salt before publication.

## Local access

The service creates `~/.plunder/preview/mail-v5.sock` in a private directory. The protocol version in the socket and lock names lets a new build start alongside an older service without stopping it or touching its drafts. Legacy builds used `mail.sock`. Older memory-only services retain their own sample state until stopped by their matching clients. For independent sessions, set `PLUNDER_RUNTIME_DIR` to a short absolute path shared by the clients and their service. Its directory must belong to the current user and exclude group and other access. Tests and captures use temporary directories with `PLUNDER_DISPOSABLE_SAMPLE=1` to run SQLite in memory without touching the OS credential store. The flag requires an explicit runtime directory and no existing mailbox file.

A file lock ensures one service per protocol version in each directory and allows stale socket cleanup after a crash. Both ends check the peer's user ID. Other processes running as that user can read the mailbox, change it or shut the service down. This preview has no per-client grants. Keep real mail and credentials out of it.

## Requests and subscriptions

[Protocol v5](../../crates/ipc/src/lib.rs) carries JSON frames with a four-byte big-endian length and an 8 MiB limit. A connection serves one request. Status, sample delivery, page, detail, checkpoint, save, apply and shutdown each return one reply. Watch stays open for changes. The preview supports 32 concurrent connections.

A header page covers at most eight records with bounded previews. A search page returns up to 50 matching keys. The service seeks below the previous rank in each account, takes at most 51 hits per account and merges in descending mailbox order. It encodes the distance from one above the current revision to the last returned rank as an increasing cursor. Pass `next` unchanged as the next `offset` until it is null. Restart from zero if the revision changes between pages. Small profiles and older services retain the original collection path.

The service advertises `windowed` on watch events for profiles above 96 messages. The desktop then uses the additive `Window` request with a view, unread filter, search, selected message key, fallback position and optional viewport center. The service reuses matching positions for one view until a mailbox commit or filter change. It computes sidebar counts and search previews across all matching rows. Only the requested [header window](../../crates/store/src/window.rs), selection, reminder header and metadata cross the socket. The window shrinks for unusually large headers.

Qt uses the filtered total for its virtual list and keeps a bounded array of headers. Scrolling can change that array without moving the selection. The bridge coalesces pending requests. Navigation, revision changes and disconnection invalidate older replies. If a selected key disappears, the service clamps the previous position to the new result range.

The desktop subscribes before reading the first page. Watch reports the current revision. Pages and subsequent updates carry account settings, the default sender and Undo state. Message updates include the changed header and its index. An account update has no header. Clients refresh cached names and inbox membership by stable account ID, leaving draft identities and body revisions intact. The client skips revisions it already has and reloads pages after a gap. Intermediate notifications may coalesce. Use the command reply to confirm success. The move revision advances separately so a stale Undo cannot reverse another client's move.

When a v5 page advertises `supportsEdits`, the desktop sends an account-scoped `Edit` with a request token, base revision, content revision and desired change. Older services continue to receive `Apply`. Under the mailbox lock, the service checks the target and content revision. It accepts an already satisfied flag or label without advancing the revision. Moves require the expected source folder, and label replacements check the previous label. A rejected move can never acquire another client's Undo.

The desktop merges watch updates into confirmed headers. It overlays outstanding edits for display until both the command succeeds and the headers reach its revision, in either order. A rejection removes only that overlay. Undo requested before confirmation waits for the matching move revision. Disconnect clears speculative display state and reconnect reloads the encrypted mailbox. These requests have no offline retry queue. Draft recovery remains a separate encrypted checkpoint.

Detail requests carry both `accountId` and `id`. The reader accepts a response only for its current request, account, message and content revision. Selection changes and edits invalidate outstanding reads. The fake provider uses a fixed clock and can delay `work:3` by up to three seconds with `PLUNDER_FAKE_DELAY_MS`.

The service serializes mutations through the [encrypted store](../../crates/store/). A null save target creates a new draft. An edit includes the original recipient, subject and body. The service checks these against the account-scoped draft under the same lock as the write. If the draft disappeared or changed, the service preserves both versions by creating a fresh draft. Oversized edits leave the previous state intact. The [plugin simulator](../../sdk/) remains a separate trusted development tool.

## Native status item

The [status item](../../apps/desktop/platform/statustray.cpp) uses the window’s existing subscription. SQLCipher commits precede the unread totals in both paged snapshots and change events. For older protocol v5 snapshots the desktop can derive the total from its headers. Only accounts participating in the unified inbox contribute. A hidden window clears the selected reader detail, invalidates pending detail callbacks and requests no new bodies until visible. The preview reports sample service connectivity because it does not sync with a provider.

When a tray is available, a profile-specific lock and user-local activation socket in the desktop cache let another launch raise the window. No commands or mail cross that socket. If the tray or activation endpoint is unavailable, the desktop retains its normal window-only lifecycle. A separate CLI shutdown removes the displayed count. Open Plunder can start the service again.

On macOS 27.2.1 arm64 with Qt 6.12.1, the [statusTray test](../../tests/ui.cpp) registered the Cocoa status item. Closing the window, delivering the reply twice and marking it read produced totals of 8, 9 and 8. The test checked activation, inbox navigation, compose, disabled Quit while editing, search, preferences, disconnect, reconnect and explicit Quit. A separate two-process launch of the app bundle left one live subscription and the original service PID. The offscreen run checked the missing-tray path. Native Wayland remains unverified.

For the visual review, the light [Tray-Notifications reference](../../design/wireframes/Tray-Notifications.html) at 900 × 680 was compared with the Qt menu grab. The operating system controls menu dimensions, spacing and focus. The Qt menu places totals and account counts on one line. The fixture has four unread in each account. The reference illustrates five and three. The updated Mac capture places Lock Plunder directly above Preferences. Pause syncing remains unimplemented. The grab covers the Qt menu content only, excluding system bar placement.

## Background delivery check

The `receive-sample` CLI operation asks the server to load one [compiled reply](../../fixtures/reply.json). Clients cannot supply arbitrary mail through this operation. The account and provider ID identify a delivery. The server assigns its own local ID using the same allocator as drafts and uses the current account name. It commits the row and provider identity together before publishing a header update. Receiving the same item again skips the write and notification, even after an archive or a database reopen.

`plunder --json status` reports the service PID, live watch subscription count, committed revision and unread count for the unified inbox. A CLI read does not subscribe. The count excludes unread mail outside Inbox and accounts excluded from the unified view.

The [Qt lifecycle test](../../tests/ui.cpp) ran offscreen and with AppKit on macOS 27.2.1 arm64, Qt 6.12.1. It checked the following sequence with an isolated service and a desktop client that exits on close.

| Action | Subscribers | Unified unread | Result |
| --- | ---: | ---: | --- |
| Open the first window and archive Work 1 | 1 | 7 | The next message becomes selected. |
| Close the last window and release the client | 0 | 7 | The same process still answers status. |
| Deliver the same reply twice | 0 | 8 | One revision is committed. |
| Open a new window | 1 | 8 | The reply appears once. Work 1 remains archived. |
| Mark the reply read and retry delivery | 1 | 7 | Only the read action changes the revision. |
| Quit Plunder | — | — | The service stops answering. |

The [process tests](../../tests/apps.test.mjs) also exercise the CLI without any desktop process. The [storage tests](../../crates/store/src/database.rs) verify deduplication after reopening encrypted SQLite. This demonstration uses synthetic delivery. Provider synchronization, real login-session checks, native notification presentation under app lock and third-party plugin support remain open.

## New mail alerts

The service calls a [notification adapter](../../apps/server/src/notifications.rs) after a sample insert or the first eligible page of a mail check. Initial imports stay silent. Background jobs use a private progress pipe. Manual sync helpers send the same preview and message keys to the profile service over IPC. The tray has no delivery role.

Unlocked profiles show sender and subject by default. Preferences can request generic “New mail” alerts. The lock marker suppresses alerts. Desktop notification history may retain earlier previews. Linux sends the title and body over session D-Bus and retains the submitting connection for the default action. On macOS the service passes the approved preview and an opaque request identifier over stdin to a short-lived Notification Center adapter in the app bundle. Delivery is best effort and replay never retries a notification. Run `cargo test --locked -p plunderd` to check policy and preview behavior without displaying an alert.

### Opening an alert

Each posted alert has a random UUID in the profile’s encrypted registry. The destination contains a sample key, a set of connected account, generation and message ID triples, or a link to Follow-ups. The registry also records creation and expiry times. It keeps the newest 1,024 destinations for up to seven days. Previews and Wayland activation tokens stay out of this table. A click consumes the destination atomically. A reported dismissal discards it. Account changes and unlocked background checks remove disconnected, replaced or revoked connections from saved batches. A batch with no remaining messages is discarded.

On Linux, the worker associates the returned notification number with the D-Bus session ID and the unique sender of the Notify reply. It restores those bindings and listens for actions at startup, even before the next arrival. Only the default action opens mail. This requires the same session and notification service to retain the alert and deliver its signal to the new connection. Signals sent while the service is down or only to the original connection cannot be recovered. The [restart test](../../apps/server/tests/notification_restart.rs) uses a private bus and a synthetic password profile.

On macOS, the service saves the request identifier before submission. The app returns it to the profile service when Notification Center reports a click or dismissal. A failed submission removes the record.

The [IPC protocol](../../crates/ipc/src/lib.rs) carries manual arrivals in `NotifyMail`, current account generations in `NotificationConnections` and macOS clicks or dismissals in `NotificationResponse`. Only a `Watch` subscription with `desktop: true` can claim the `activation` field. Omitted flags default to false. One window receives the destination even when the mailbox revision has not changed. With no desktop connected, the service launches its adjacent desktop executable. The latest unclaimed click waits in memory for up to a minute. A restart during this handoff loses the pending navigation. Restarting the service never reposts an alert.

The desktop waits for unlock and any active editor. A connected mail alert resolves the account, connection generation and message ID against the cached headers. A single-message alert opens the reader. A batch opens a filtered list and skips missing or replaced records, even if only one remains. Reminder alerts open Follow-ups. See the [interactive diagram](../notifications.html).

### Notification restarts and history

The desktop controls how long a card remains live. The seven-day limit applies to Plunder’s saved destination. It cannot extend the card’s lifetime or recover a lost action.

| Event | Result on Omarchy 4.6.3 |
| --- | --- |
| Close the mail window | A live click raises the desktop or starts it if needed. |
| Restart `plunderd` and then click a live card | The new process can resolve the original destination on the same session bus. |
| Click while `plunderd` is stopped | The action signal is lost. Quitting Plunder also stops the service. |
| Restart Omarchy Shell or replay a card from history | The restored card has no sender action. The shell may focus an application window but cannot select the original mail. |
| Dismiss a card or let it time out | The [Linux worker](../../apps/server/src/notifications/linux.rs) discards the destination on `NotificationClosed`, including expiry. |

The live restart check used Quickshell `0.3.2.r7.g2b4501a-15` on a private D-Bus session. An offscreen `NotificationServer` tracked a synthetic alert from the built `plunderd`. After killing and restarting only `plunderd` with the same temporary encrypted profile, invoking the original default action delivered the expected message key to a desktop subscriber. A control click before restart also passed. The history and shell restart behavior follows the installed Omarchy notification plugin’s `restoreRows` and `invokeSenderAction` code. Plunder uses standard notification actions and supplies no executable command in the card.

### Checking notification routing

Run these checks from the repository root after `bin/build`. The Linux restart test starts a private `dbus-daemon` and a test notification server. It verifies a grouped click after a crash, before any new delivery, and checks that no old alert was reposted.

```sh
cargo test --locked -p plunderd --test notification_restart
cargo test --locked -p plunderd -p plunder-store -p plunder-live --lib --bins notification
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software PLUNDER_THEME=light build/plunder_tests notificationActivation notificationDuringSync notificationPreferences
```

The [storage tests](../../crates/store/src/database/tests/notifications.rs) cover upgrades, encrypted reopen, profile isolation, expiry, capacity and account replacement. The [Qt tests](../../tests/ui.cpp) hold a reader request open during sync and activate another alert before releasing it. The new list accepts keyboard input and the old response cannot take over the reader. Native macOS Notification Center delivery and activation still need verification with the packaged app.

## Connected reminder alerts

The background provider command checks encrypted reminder deadlines after processing committed mail and reply events. The service authorizes a deadline check only when desktop notifications are eligible. The provider records due account, message and deadline keys in one transaction, then sends a single boolean event over the private progress pipe. The service checks lock and quiet hours again before delivery. The event bypasses sync progress and uses a dedicated generic notification even when sender previews are enabled.

The [reminder tests](../../crates/providers/live/src/reminders.rs) cover coalescing, rescheduling and restart. Manual completion and the final matching reply each record history in the transaction that removes the active reminder. History joins the downloaded header for display and stores no separate body or subject.

## Manual desktop lock

The desktop records an empty `desktop.locked` marker in the runtime directory before hiding its window. The marker survives process exit. Another desktop watching the same profile locks when it detects the marker. Each locked window requires its own authentication. Removing the marker alone cannot reveal a running window. The marker is a UI preference under the OS user's control. It does not restrict that user's access to the service, CLI or files.

A separate Qt window keeps the editor, draft checkpoints and subscription alive in the hidden window. The locked tray replaces the unread badge with the envelope and removes account details. On macOS a new [LocalAuthentication context](https://developer.apple.com/documentation/localauthentication/lapolicy/deviceownerauthentication) handles each unlock attempt. Plunder only receives the result.

Run `QT_QPA_PLATFORM=cocoa QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests manualLock lockedLaunch otherWindowLocks` on Mac after building. The tests inject authentication outcomes in temporary profiles. They exercise a failed attempt, duplicate suppression, a successful return to a draft after delivery and reopening a locked background instance. A real password or Touch ID interaction remains a separate manual check.

The native Mac Qt capture was compared with [Lock](../../design/wireframes/Lock.html) at 900 × 680 in Tokyo Night. It uses the 32 px lock glyph, title, 16 px spacing and a 300 × 36 focused Unlock button. macOS presents the authentication choices, so the Qt screen omits the password and fingerprint fields. It also omits the provider sync claim while delivery is synthetic.

## Linux password unlock

The [Linux adapter](../../apps/desktop/platform/applock_linux.cpp) uses the OS account for the process UID. It selects the `system-auth` PAM service where present and falls back to `login` elsewhere. It requires a single hidden password challenge, successful [authentication](https://man.archlinux.org/man/pam_authenticate.3.en), a successful [account check](https://man.archlinux.org/man/pam_acct_mgmt.3.en) and the same username at completion. A worker handles PAM while the Qt event loop stays responsive. Passwords stay out of IPC, application logs and the mailbox database. The field clears after submission and when hidden. Normal OS authentication policy applies, including any failed-attempt limits.

Run `bin/test -R '^desktop$'` for the simulated password flow. The test opens the F10 menu at 640 × 480, checks that Quit fits, locks the window, exercises rejection and retry, and checks masking, clearing and focus. It never submits credentials to the host OS.

The Linux check used a temporary Fedora 45 aarch64 container with Qt 6.12.1, PAM 1.7.2 and Weston 15.0.2. A small harness loaded the actual Qt lock window and adapter. A disposable unprivileged account rejected an incorrect password and unlocked with its generated password both offscreen and under headless Wayland. The 900 × 680 Tokyo Night render was compared with [Lock](../../design/wireframes/Lock.html). The password field and button measure 300 × 36. A persistent label replaces the placeholder. Fingerprint and provider sync controls remain absent. The full desktop on Omarchy with its own PAM policy and compositor still needs verification.

## Automatic locking

The desktop originally saved the opt-in flag, timeout and two system triggers in `auto-lock.json` beside the lock marker. [ADR 0005](0005-profile-preferences.md) moves these options into the profile’s `settings.toml`. Changes use atomic replacement. An unreadable settings file selects the enabled defaults and displays an error. Keyboard, pointer, touch and wheel input in Plunder restart the idle timer. Incoming mail does not. A lock during authentication invalidates that attempt. Locking a hidden desktop keeps it hidden. A failed marker write still hides this session but cannot guarantee a locked restart.

On macOS the observer uses the distributed screen-lock notification, workspace session deactivation and impending sleep. Linux listens for [logind](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html) lock and locked-state changes for the current session, system sleep preparation and the desktop screen saver. Delivery varies by desktop and locker. No signal unlocks the app.

The `automaticTriggers` and `autoLockPreferences` Qt tests exercise settings, input, hidden windows, rejection of an empty trigger set and authentication interrupted by another lock. On macOS, `workspaceTriggers` posts process-local notifications. The native Mac Qt screen was compared with [Prefs-Privacy](../../design/wireframes/Prefs-Privacy.html) in Tokyo Night at 1100 × 800. Independent desktop and sleep switches add two rows. Unimplemented privacy settings are disabled. Keyboard navigation was also checked at 640 × 480.

A Fedora container with a private D-Bus exercised session filtering, Lock, LockedHint, screen saver activation and both values of PrepareForSleep. Testing did not suspend or lock a physical machine. Live Omarchy and macOS lock and sleep checks remain open.

## Follow-ups delivery

The [worker](../../apps/server/src/follow_ups.rs) is a serial service task. Protocol v5 status advertises `supportsFollowUps` so the CLI can detect older services before sending a new operation. Only the bundled plugin can run. Each explicit account grant covers `mail.headers` for matching replies and `storage` for reminder rows. The host supplies the fixture thread and clock. The CLI defaults to a next-day reminder. The desktop sends the chosen future timestamp and cancellation flag with the message key. The service checks the grant and fixture key before queuing these options with the frozen header. Watch events advertise action availability separately from mailbox revisions, including grant and pause changes. Older services omit this field and the reader hides the action. No body, preview, attachment or header from another account crosses the worker boundary.

The [store](../../crates/store/src/follow_ups.rs) uses tables in the existing encrypted database. A new arrival in an approved mailbox and its queued header commit together. Manual reminder requests join the same ordered queue. The service wakes the consumer on startup and after writes. It releases the mailbox mutex before running JavaScript on a blocking thread. A successful result updates storage, advances the acknowledged event ID, clears its failure count and removes the oldest event in a single transaction. A crash can repeat a callback before that commit. It cannot commit its effect twice. Disabling clears the grant, items and queue. Monotonic event IDs prevent a late result from affecting a later grant.

Each sample account has an encrypted preferences row that persists all five bundled options independently of its grant. Watches include the options and a version for conditional updates. A stale window cannot overwrite a newer change or revoke a replacement grant. The service captures settings at enqueue time, so hiding a contribution cannot invalidate an accepted job. Hiding the reader action keeps the explicit CLI command available. Removing reminders clears pending events and plugin items in one transaction without revoking access. A confirmed sample submission queues the operation ID, local draft ID, subject, recipient and current settings for `afterSend`. Repeated receipt checks never enqueue the event again. Existing accepted submissions are never replayed to a new grant. The fake provider gives each sent draft its own thread. The CLI counts automatic reminders alongside manual ones.

The desktop merges enabled account agendas by due time. Each row carries its account, sample thread, message key, time, completion state and a version derived from the account, acknowledged event and position in that snapshot. The desktop joins these rows to local headers and requests short previews outside the viewport on paged profiles. Neither the private plugin ID nor its contact field is needed to identify an edit. Legacy Work commands still address the original conversation. While holding the mailbox lock, the service rejects stale versions, edits during pending deliveries and requests after revocation. Accepted edits join the same queue and call the bundled sidebar actions. The worker publishes a watch update after committing, even if the mailbox revision is unchanged.

The [adapter](../../apps/server/src/follow_ups.js) accepts JSON data and exposes no OS modules, module loader or host callbacks. Each invocation gets a fresh QuickJS runtime with a 64 MiB memory limit, 512 KiB stack limit and a 250 ms interrupt budget. The host caps output at 64 KiB. Schema 12 scopes settings, grants, stored items and progress to each sample account. Journal IDs remain globally unique. The worker selects the oldest eligible event across active accounts. Three failures on the same event pause that account across service restarts. A fresh enable command resets the retry count and resumes the pending event. Late results from a revoked grant cannot pause a replacement grant. This in-process pilot does not provide process isolation for untrusted code.

The [process tests](../../tests/apps.test.mjs) exercise the installed CLI and service with zero subscribers. The [Mac desktop test](../../tests/ui.cpp) schedules a reminder, locks an open draft, delivers the reply twice and verifies one completed reminder while the screen remains locked. Simulated authentication restores the draft. [Recovery tests](../../crates/store/src/database/tests/plugin_recovery.rs) interrupt a child process with a flushed, uncommitted SQLite transaction and again just after commit. Reopening replays only outstanding work. Tests also cover failed acknowledgment writes, revoked grants, duplicate results and encrypted journals.
