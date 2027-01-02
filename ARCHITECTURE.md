# Plunder architecture

Plunder uses **one encrypted mail database per persistent profile** and two ways to reach it. The desktop and mail CLI share the sample mailbox through a long-running service. For connected accounts, the desktop runs provider commands in separate processes. Both roles use the same Rust executable, `plunderd`. This distinction matters when tracing a slow command, a database lock or a Keychain prompt.

This guide describes the implementation. See the [decision records](docs/decisions/README.md) for rationale, [product decisions](DECISIONS.md) for defaults, and the [engineering plan](PLAN.md) for proposed work. The [repository map](README.md#monorepo-layout) lists build targets and checks.

See [OS SDKs and compatibility](docs/platform-sdks.md) for native dependencies, deployment targets and older-system constraints.

## Processes and ownership

```mermaid
flowchart TB
    subgraph Desktop["plunder-desktop"]
        UI["Qt Quick views and commands"]
        Bridge["CXX-Qt mailbox bridge"]
        Setup["ProviderSetup and QProcess"]
        UI <--> Bridge
        UI <--> Setup
    end
    CLI["plunder CLI"] <-->|Unix socket| Service["plunderd service"]
    Bridge <-->|Unix socket| Service
    Setup <-->|private pipes| Provider["plunderd provider workers"]
    UI <-->|desktop preferences| Settings[("settings.toml")]
    Settings -->|notification policy| Service
    Service -->|background tick| Provider
    Provider -->|notification events| Service
    Service <-->|sample and service state| DB[("mail.sqlite")]
    Provider <-->|connected tables| DB
    Provider <-->|HTTPS or TLS| Remote["Gmail, JMAP, IMAP and SMTP"]
    Provider -->|Optional HTTPS favicon request| Website["Sender website"]
    Service -->|invoke| Plugin["Supervised plugin workers"]
    Provider -->|invoke| Plugin
```

| Where to start | Responsibility |
| --- | --- |
| [Main.qml](apps/desktop/qml/Main.qml) and [LiveMailbox.qml](apps/desktop/qml/LiveMailbox.qml) | Routes, selection, focus, pending edits and presenting results. Connected accounts replace the sample inbox in the main window. |
| [Desktop bridge](apps/desktop/bridge/src/lib.rs) | Sends work to Rust channels and queues replies back onto the Qt object thread. Request tokens distinguish superseded reads. |
| [Service entry point](apps/server/src/main.rs) and [IPC](crates/ipc/src/lib.rs) | Dispatch executable modes, own the sample store and editor sessions, serve requests and publish revisions. |
| [Domain](crates/domain/src/lib.rs), [core](crates/core/src/lib.rs) and [store](crates/store/src/lib.rs) | Shared command and identity types, sample mailbox transitions, persistence and recovery. The [fake provider](crates/providers/fake/src/lib.rs) supplies deterministic mail. |
| [ProviderSetup](apps/desktop/platform/providersetup.cpp) and [live provider](crates/providers/live/src/lib.rs) | Start and retire helpers, route requests, enforce account access, manage provider sessions and apply connected changes. |

### Service lifecycle and IPC

The desktop can start the adjacent service and reconnect to it. The [mail CLI](apps/cli/src/main.rs) expects a running service. Closing the last window leaves the service running. **Quit Plunder** requests shutdown. The service can continue background work without an open window. See [startup and shutdown](docs/decisions/0001-local-service.md#startup-and-shutdown) for replacement and special launch modes.

The default profile directory is `~/.plunder/preview/`. Clients and helpers must agree on the profile. `PLUNDER_RUNTIME_DIR` selects an explicit directory. IPC v5 uses `mail-v5.sock` in a private directory, checks the peer UID and carries length-prefixed JSON frames capped at 8 MiB. A connection carries a request and reply or a subscription stream. A service revision identifies the state used to assemble a page. Mixing revisions requires a fresh snapshot.

For a sample edit, the service serializes access to the mailbox, applies the command and commits the change before publishing the new revision. An editor checkpoint belongs to a session. Save and discard clear only that session’s checkpoint. On loss of the editor or a service restart, remaining checkpoints can become separate recovered drafts. A client must recheck the target before writing after reconnect, even if its numeric ID still exists.

### Connected workers and concurrency

Connected UI actions travel through child process arguments and private pipes. Structured input, including sign-in data, goes through standard input. The desktop can reuse a reader and a writer across requests. Each owns its [database handle and sessions](crates/providers/live/src/reader.rs). The [connection pool](crates/providers/live/src/connections.rs) checks access and backoff before reuse. Idle workers release request locks.

On an upgraded profile, [lock_profile](crates/providers/live/src/lib.rs) permits one reader, one sync operation and one interactive writer concurrently. Local checkpoints, saves and discards use `draft ALIAS --local` and share the writer slot with edits. Desktop setup and account changes take the reader and writer slots while sharing the profile with sync. [Connection locks](crates/providers/live/src/account_work.rs) let a conflicting change wait for the current operation while unrelated accounts continue. See [ADR 0003](docs/decisions/0003-account-sync.md). These locks govern provider operations. SQLite still serializes writes across all connections to the shared file.

With website icons enabled, [LiveMailbox](apps/desktop/qml/LiveMailbox.qml) groups visible senders by domain. [ProviderSetup](apps/desktop/platform/providersetup.cpp) keeps a small memory cache and sends misses through a separate `desktop-favicons` pipe. The [icon worker](crates/providers/live/src/favicons.rs) holds its own slot only while opening the profile. It returns disk hits first and fetches up to three icons concurrently outside transactions. An icon request leaves reading, editing and sync available. Dismissing the list or disabling lookups stops the worker.

## Data model and recovery

The [store](crates/store/src/database.rs) opens SQLCipher, validates the schema and coordinates upgrades. The [provider schema](crates/providers/live/src/lib.rs) adds connected tables and connection-local views. A helper opening a current database does not replay service draft checkpoints. The empty `connected.profile` marker lets the desktop and timer discover connected mail without opening every sample database.

The diagram shows selected connected foreign keys. An account alias is local to a profile. A header or draft uses the pair `(a, id)`, where `a` references the alias. The same message ID can occur in different accounts.

```mermaid
erDiagram
    accounts ||--|| connections : "has generation"
    accounts ||--o| account_secrets : "authenticates with"
    accounts ||--o| edit_grants : "may have"
    edit_grants ||--o| senders : "permits"
    senders ||--o| smtp_secrets : "may use"
    accounts ||--o| progress : "tracks sync"
    accounts ||--o{ sender_icons : "owns cached icons"
    accounts ||--o{ headers : "contains"
    headers ||--o{ parts : "caches"
    headers ||--o| inbox_bodies : "tracks retention"
    accounts ||--o{ local_drafts : "owns"
    local_drafts ||--o{ draft_files : "includes"
    local_drafts ||--o| submissions : "reserves"
    accounts ||--o{ receipts : "records"
```

| Data | Identity and lifetime |
| --- | --- |
| Sample mailbox | `mailbox` holds metadata and revision. `account_state` tracks account revisions. The `work_` and `personal_` tables hold messages, headers, FTS indexes and cached parts. A shared rank orders the two lists. See [records](crates/store/src/database/records.rs) and [paging](crates/store/src/database/headers.rs). |
| Connected mail | Capture account, connection generation and message ID at input time. Changing access rotates the generation. A late response from a previous connection must not authorize a write to its replacement. |
| Sender icons | The encrypted `sender_icons` table is keyed by domain across the profile. A generation check guards inserts. Deleting the account that populated an entry removes it. The cache holds up to 1,024 entries and 8 MiB of PNGs, evicting expired then oldest entries on insert. Icons expire after seven days and empty results after one hour. |
| Drafts | Sample `recovery` is session-scoped. Connected [local drafts](crates/providers/live/src/drafts.rs) have saved and recovery content plus a revision. A conflicting edit requires review or a separate copy. Local drafts block account removal. |
| Sending | Sample `outbox` uses simulated delivery. Connected [submissions](crates/providers/live/src/submission.rs) retain the draft revision, generation and Message-ID. A receipt records acceptance independently of later filing or plugin work. |

[ADR 0002](docs/decisions/0002-profile-database.md) covers schema 14, legacy files and credential migration. The [backup writer](crates/store/src/database/backup.rs) copies an allowlist into a fresh encrypted database. **Even an `all` sample backup excludes connected mail and credentials.** Restore accepts earlier three-file archives. Keep the original key or password material available for restore.

### Desktop preferences

The [desktop adapter](apps/desktop/platform/profilesettings.cpp) owns one `settings.toml` per profile. The [TOML parser and editor](crates/ipc/src/settings.rs) preserve unrelated keys and comments. Each save takes a nonblocking lock, reads the current file and publishes an owner-only replacement. The first save imports existing desktop INI and JSON preferences together. Windows restore the saved state when opened. [Tab restoration](apps/desktop/qml/WindowTabs.qml) restricts saved routes to built-ins and excludes search text and message IDs.

The [service](apps/server/src/background.rs) reads notification policy directly, including when all windows are closed. Malformed settings suppress alerts and select protective lock and remote-image defaults. Account preferences and grants stay encrypted. [ADR 0005](docs/decisions/0005-profile-preferences.md) describes migration and recovery. The [desktop tests](tests/ui.cpp) exercise restart, profile isolation and failed saves.

## Authentication and privacy

- **Profile unlock.** [Profile key lookup](crates/secrets/src/lib.rs) uses the canonical directory and one OS-held SQLCipher key per ordinary profile. Multiple processes can request that item. [Password profiles](crates/store/src/database/password.rs) derive their key at startup using a profile salt. Provider commands exclude password and disposable sample modes.
- **Provider sign-in.** [Authentication](crates/providers/live/src/auth.rs) uses browser OAuth with PKCE and a loopback callback for Gmail, TLS login for IMAP and bearer or Basic authentication for JMAP. Saved sign-ins and optional SMTP passwords live in encrypted tables. A Gmail refresh supplies the access token used by a session.
- **Authorization.** Read access, edit permission, sender setup and plugin grants are separate checks. Disconnect removes local credentials while retaining cached mail. Removing an account also removes its account data. Provider-side revocation is a separate action.
- **Sender avatars.** Initials are local. A separate opt-in allows the [restricted image loader](crates/providers/live/src/images.rs) to request only `https://<sender-domain>/favicon.ico` from public destinations, without redirects, credentials or cookies. Only bounded PNGs reach Qt. The sample mailbox never performs these lookups.
- **Display and logging.** Treat messages and plugin replies as untrusted. [Remote image loading](crates/providers/live/src/images.rs) is blocked by default. Tracking protection is independently controlled. The profile also contains operational files such as locks, preferences and [connection logs](docs/read-only-alpha.md#mailbox-connection-log). Keep secrets and message contents out of those files.

## Synchronization and user actions

A macro writer request carries one account generation, a reviewed definition
and either one message or up to 100 distinct ordered IDs with matching
per-message label and wake snapshots. Select All returns these fields while
omitting senders and subjects. The writer checks the selection before
applying each action across the group in recorded order. The desktop submits
up to 16 targets per frame to bound request size and provide cancellation
between groups. Each server step uses the normal provider edit pool. Only
the final step reports completed messages. A failed group can retain
earlier writes, so only a single server step accepts a bulk undo token.

The [background timer](apps/server/src/background.rs) checks for eligible work at startup and roughly once a minute while unlocked. [Account policy](crates/providers/live/src/policy.rs) determines whether a poll is due. Defaults are five-minute polling, 90 days of history and seven days of automatic inbox body retention from receipt. Manual sync and desktop refresh can also invoke provider work.

```mermaid
sequenceDiagram
    participant UI as Desktop
    participant R as Reader
    participant S as Sync worker
    participant DB as Profile database
    participant P as Provider
    S->>DB: Read account, cursor and retry state
    S->>P: Request a page
    UI->>R: Browse cached messages
    R->>DB: Query local headers
    R-->>UI: Return the current page
    P-->>S: Return changes
    S->>DB: Commit changes and applicable progress
    S-->>UI: Report committed desktop progress
    UI->>R: Refresh the visible range
```

This sequence shows a desktop sync. A background tick reports through the service. Each window resolves the opaque connection generation to an account locally. Gmail backfill checkpoints include the first page’s estimated total and the running header count. The worker estimates remaining minutes from completed pages after the first page in this run. It omits estimates during history replay and when the count reaches the estimate. [Sync](crates/providers/live/src/sync.rs) commits pages incrementally. A missing row in a bounded scan requires explicit reconciliation before deletion. [Gmail quota handling](crates/providers/live/src/quota.rs) shares cooldowns across sessions and reserves capacity for foreground work.

- **Open a message.** Use cached content when available. Fetch missing content on demand. The [automatic body cache](crates/providers/live/src/body_cache.rs) tracks inbox membership, expiry and a 128 MiB budget. Attachments are fetched separately. [Local search](crates/providers/live/src/search.rs) can run without provider login.
- **Edit during sync.** Keep reversible feedback local and queue eligible actions against their original targets. The [edit path](crates/providers/live/src/edits.rs) verifies permissions and reconciles provider results. A stale target or failed action must leave unrelated edits and selection intact.
- **Send or recover.** Saving a local draft does not submit it. Sending requires a writable account and sender setup. When acceptance is uncertain, check Sent for an unambiguous Message-ID match before deciding whether to retry. See [controlled sending](docs/read-only-alpha.md#controlled-sending).

## Plugin execution

[Plugin architecture and hooks](docs/plugin-architecture.md) maps the simulator contract to live operations and walks through a first plugin.

The [Rust host](crates/plugin-host/src/lib.rs) chooses operations and capabilities. [Worker supervision](apps/server/src/plugin_worker.rs) launches selected bundled scripts in disposable QuickJS processes. On macOS the [signed helper](apps/server/src/plugin_worker/macos.rs) starts in App Sandbox, checks its entitlement and network denial, and restricts new descriptors and processes before accepting input. A missing or unconfined helper fails the callback. See [ADR 0004](docs/decisions/0004-macos-workers.md). Linux uses a `plunderd` child with a [seccomp filter](apps/server/src/plugin_worker/linux.rs). QuickJS has a 64 MiB memory limit and a 250 ms execution deadline. The supervisor checks readiness, bounds input and output, and validates replies. The parent owns persistence and mail operations. A subject guard can allow or cancel a send. Follow-ups uses durable events and acknowledgments so a worker retry need not resend mail.

The [TypeScript simulator](sdk/simulator.mts) is a separate development tool. It runs trusted code with ordinary Node privileges. Installing arbitrary third-party code into the production worker is outside the current implementation.

## Verifying changes

Use synthetic profiles. The [testing workflow](.agents/skills/plunder-test/SKILL.md) covers isolated services, held dependencies and native checks. Useful starting points include [upgrade and recovery tests](crates/store/src/database/tests/upgrades.rs), [backup isolation](crates/store/src/database/tests/backups.rs), [connected import](crates/providers/live/src/consolidation.rs), [provider request tests](crates/providers/live/src/submission/web_tests/requests.rs), [CLI integration](tests/apps.test.mjs) and [desktop interactions](tests/ui.cpp). See [AGENTS.md](AGENTS.md#maintaining-architecture-documentation) for documentation requirements.
