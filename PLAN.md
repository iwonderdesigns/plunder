# Plunder desktop client · Engineering and delivery plan

**Status** Implementation baseline, 28 December 2026. See the [product discovery log](DECISIONS.md) for confirmed decisions and open questions, and the [design guide](DESIGN.md) for interface rules.  
**Platforms** macOS and Linux, with Omarchy on Wayland as the reference Linux desktop.  
**First public deliverable** A minimal usable email client. The offline demonstration is an internal checkpoint. See the [release review](REVIEW.md) for the proposed cut.

## Reading guide

1. [Product and decisions](#1-product-and-decisions)
2. [Design and desktop behavior](#2-design-and-desktop-behavior)
3. [Architecture and build](#3-architecture-and-build)
4. [Persistence and search](#4-persistence-and-search)
5. [Accounts and synchronization](#5-accounts-and-synchronization)
6. [Reading, composing and sending](#6-reading-composing-and-sending)
7. [Plugin contract and lifecycle](#7-plugin-contract-and-lifecycle)
8. [Plugin interface and authoring](#8-plugin-interface-and-authoring)
9. [Privacy and failure containment](#9-privacy-and-failure-containment)
10. [Verification and performance](#10-verification-and-performance)
11. [Delivery sequence](#11-delivery-sequence)
12. [Distribution and maintenance](#12-distribution-and-maintenance)
13. [Decision gates and references](#13-decision-gates-and-references)

Start with the [current milestones and next changes](MILESTONES.md). Section 11 keeps the detailed checklists for the full roadmap. A checked task requires evidence in the repository or release record.

## 1. Product and decisions

Build a quiet, fast desktop mail client for people who move between Mac and Linux, manage multiple accounts and want to automate their own workflows. Make common mail tasks possible entirely from the keyboard. A plugin author should be able to describe an extension to a coding assistant, inspect a small folder of code, run it against fictional mail and preview the actual UI without connecting an account.

### Starting inventory

| Available now | How to use it |
| --- | --- |
| Nine static PNGs linked below | Design references. Rebuild with real controls, selectable text and accessible actions. |
| [SDK types](sdk/index.mts) and [guide](sdk/README.md) | Experimental API version 1. Preserve the simple authoring model while developing the production protocol. |
| [Simulator](sdk/simulator.mts) and [tests](sdk/plugin.test.mjs) | Run `node sdk/plugin.test.mjs` with Node 24+. Trusted local modules, one plugin, sequential callbacks, in-memory state. |
| [Follow-ups](plugins/follow-ups/index.mts) | Working fixture logic. Reuse as the end-to-end acceptance plugin. |

The [four applications](README.md#monorepo-layout) use a fictional mailbox and a standalone plugin simulator. [Local IPC](docs/decisions/0001-local-service.md) and release CI are in place. Live providers, encrypted persistence, plugin isolation and release packages remain planned. No live account is required for the first milestone. Keep test profiles separate from real mail throughout development.

### Scope and proposed defaults

| Decision | Baseline | Why and when to revisit |
| --- | --- | --- |
| Desktop | Qt 6 Quick, QML, CXX-Qt and Rust | Matches local Omarchy conventions and permits Mac-specific controls. Prove packaging and accessibility early. |
| Mail | Independent per-user Rust service, Tokio, encrypted SQLite with FTS5 | Keep UI, network calls and durable state independently testable. |
| Initial providers | Gmail API, IMAP and JMAP, plus a fake provider for development | Keep adapters extensible. Plan SMTP submission for IMAP accounts. |
| Stable v1 | Multiple accounts across the initial providers, unified inbox, plain text, Markdown and basic rich-text composition, attachments, offline reading, local search, contacts, recipient autocomplete, invitation handling and supporting SDK, Follow-ups, local plugin packages, shared AI infrastructure, summarization, assisted composition and custom prompts | Make the daily read, act, reply and recover loop reliable. |
| Subsequent providers | Microsoft Graph and additional adapters | Prioritize by user demand. Each adapter must pass the same core contract tests. |
| Extensions | TypeScript source, precompiled JavaScript, separate runtime, host-rendered controls and isolated custom interfaces | Plugin authors need no Rust or Qt toolchain. The desktop package must run without Node. |
| Hosting | No application-specific account required | Connect directly to mail providers. Optional features may use separately authorized hosted services. Keep core mail independent of those services. |
| Deferred | Interactive terminal UI, advanced macOS integrations, advanced AI agents, Windows, mobile, full calendar workspace, advanced productivity plugins, shared mailboxes, rich document editor | Keep documented extension boundaries. Avoid promising these in release material. |

A shared AI service runs within the desktop application. Feature plugins use its SDK. Keep plugin generation separate from mailbox access and apply the [Round 7A policies](DECISIONS.md) to AI mail workflows.

### Definition of a usable v1

OpenPGP and S/MIME are required capabilities. Design the interfaces now and implement both after the core mail workflows in M4 stabilize.

A new user can install an artifact, sign in to two accounts, distinguish them, triage and find mail, draft offline, send once, set a reminder and remove an account. They can inspect what a plugin can access, disable it, restart and continue using mail. A contributor can build from a clean checkout and run the same workflow with fictional mail and no OAuth credentials.

## 2. Design and desktop behavior

Build the interface from the [design guide](DESIGN.md). It defines tokens, components, states and wording, lists where to depart from the mockups below, and links to the browsable design system and wireframes.

### Reference map

| Reference | Target | Reproduce and verify |
| --- | --- | --- |
| [Mac inbox](mockups/macos.png) | 1440 × 1024 | System window controls, subtle tinted sidebar, aligned toolbar, blue selected row and bright reader. |
| [Omarchy inbox](mockups/omarchy.png) | 1440 × 1024 | Borderless tiled layout, keyboard hints, restrained dark surfaces, visible selection and focus. |
| [Tiled reader](mockups/omarchy-tiled.png) | 800 × 1000 | Reader fills window, Inbox and Escape restore the list and scroll position. |
| [Accounts](mockups/preferences/accounts.png) | 1100 × 800 | Account selector, status, identity, inclusion in Unified Inbox, sync range and default sender. |
| [Appearance](mockups/preferences/appearance.png) | 1100 × 800 | Theme previews, list layout in place of the density control (U14), line count, photos, reading position and type size. |
| [Shortcuts](mockups/preferences/shortcuts.png) | 1100 × 800 | Presets, capture, focus state, keyboard-only editing and restore defaults. |
| [Message action](mockups/plugins/action.png) | 1440 × 1024 | Anchored Follow up menu, presets, date picker and reply cancellation. |
| [Plugin workspace](mockups/plugins/workspace.png) | 1440 × 1024 | Sidebar counts, agenda, selected detail and actions replace the list and reader. |
| [Plugin pane](mockups/plugins/pane.png) | 1100 × 800 | Nested pane, host-owned access summary, plugin-owned preferences. |

Use one deterministic fixture clock, Monday 28 December 2026 at 10:45 local time, Alex Morgan's Work and Personal accounts, Maya Chen's Winter field notes conversation and three due reminders. Add synthetic rows beyond the viewport to explain unread counts. Use original or licensed assets for actual app fixtures. Preserve the visual hierarchy even when fixture text changes.

### Layout rules

- Start with logical pixels. At 1120 and above show a 232-wide sidebar, 360-wide conversation list and flexible reader. Minimums are 184, 288 and 480. Allow resizing, double-click reset and per-window persistence. Clamp restored dimensions to the current display.
- From 900 through 1119 collapse the sidebar into a drawer and keep list and reader. Below 900 default to one pane. A user entering with a selection sees the reader. A user opening Inbox sees the list. Back restores the selected conversation, keyboard focus and scroll anchor.
- If scaling or translation makes the minimum widths impossible, collapse earlier. Never shrink text to make the layout fit. Test 640 × 480, 800 × 1000, 1024 × 768 and both reference sizes. Move secondary toolbar actions into an accessible overflow menu.
- Store the navigation route, selected account, list filter, selected thread and focused control separately. Preserve selection by stable ID when new mail arrives. When a row leaves a list, select its nearest neighbor. Never mark a newly selected neighbor read until it has actually been displayed.
- Carry account names, icons and colors through the sidebar, unified lists, reader, composer and pending operations. Use system text for body and UI, optional monospace for timestamps and keycaps. Start with 16 logical pixels for reading, two preview lines and 4/8/12/16/24 spacing increments. Separate focus, selection, unread and hover states. Provide non-color indicators for errors, unread and connection state.
- Build semantic tokens for surfaces, divider, primary text, muted text, accent, focus, selection, success, warning and destructive actions. Mac follows system appearance. Omarchy follows the installed theme by default. Tokyo Night is the fixture palette. Read theme data only, tolerate absent files and atomic theme switches, retain the last valid palette on malformed updates. Generic Linux falls back to system preferences. Never modify desktop configuration.

### Main workflows

1. **First run.** Offer Add account and Explore sample inbox. Support discovery by email address, provider wizards and advanced manual configuration. Show discovered settings before authentication. Explain local storage and remote image defaults. Show progress as soon as the first page is available. Keep sample mode visibly labeled and incapable of transport.
2. **Triage.** Sidebar badges count unread conversations per view. Group by account and thread. Show sender, time, subject, preview when available locally, attachment indicator and star. Support selection ranges, keyboard multiselect and bulk actions with partial failure counts. Archive removes Inbox membership. Trash is recoverable. Undo creates an inverse operation against current state.
3. **Conversation.** Make chronology, automatic collapse and expansion configurable. Default to expanding the latest unread or newest message. Allow individual expansion. Show actual sender address on demand, recipients, timestamp, account, attachment controls and plugin actions. Provide reply, reply all, forward, label and print through named commands.
4. **Search.** Focus from any mail view. Keep prior location for Escape. Show active account scope, indexing progress, empty results and a clear-filter action. Keep results usable offline. Offer inline results and a dedicated workspace with independent search tabs.
5. **Compose.** New mail uses the active account or the explicit default in unified views. For replies, match the receiving identity within its account. Allow ordered identity rules based on recipients, domains, folders and previous conversations. Preserve explicit user selection and flag unavailable identities before sending. Show the sending identity in the editor and final review. Preserve unsent work on close, connection loss, account expiry and restart.
6. **Pending operations.** Show queued mailbox changes and outgoing mail, failures and conflicts in one dedicated view. Include account filters, status, retry, cancel and conflict resolution where applicable. Respect per-account reconnect policies and keep ambiguous sends out of automatic retries.
7. **Background state.** Show per-account offline, syncing, paused, blocked and needs-sign-in states. Explain stale results without replacing cached mail. Keep errors near the affected account. Offer retry and a redacted diagnostic code.

### Inbox organization

- Preserve provider folders and labels. Add profile-local labels that span accounts without changing server metadata. Configure membership and visibility separately for unified Inbox, Sent, Drafts, Archive, Trash and Spam.
- Prefer provider threads, falling back to message references. Persist manual merges and splits as local overrides so resync preserves them. Keep provider IDs intact for reply and mutation routing.
- Save searches directly as smart folders. Use one query model for built-in and user-created folders, the visual builder and advanced expressions. Support predefined and plugin conditions. Mark unavailable conditions when a plugin is disabled and preserve the saved definition.
- Ship **Favorites** as a live smart folder for favorited mail in the active profile. Proposed mapping: a star or equivalent provider flag marks a favorite. Include archived favorites, deduplicate conversations and remove a thread when its last favorite is cleared. Pinning controls list position separately. Favoriting a sidebar destination creates a shortcut without marking all its contents.
- Offer sidebar shortcuts for folders, labels, searches, contacts and plugin views. Persist per-profile visibility, nested sections, drag-and-drop order, icons and colors. Provide keyboard alternatives.
- Combine provider, local and plugin-defined categories with an off switch. Prefer native snooze where supported. Use service scheduling for unsupported behavior, custom presets and recurrence. Avoid duplicate wake-ups.

### Workspace and productivity

- Support pinned and reorderable tabs for every main-window route, including plugin views. Split horizontally or vertically and detach views into independent windows. Restore layout, selection and focus per profile. Skip private searches and show a recoverable placeholder for unavailable plugins.
- Offer command, navigation and mail search modes in one palette. Proposed default Ctrl+K or Command+K opens mail search to preserve the mockup shortcut. Switch modes without leaving the palette. Reuse the command registry for configurable gestures, shortcuts, key sequences and plugin actions.
- Support selecting visible rows or all matching results. Show the scope and resolve a stable target set before starting a background job. Track progress, partial failures and skipped items. Cancellation stops pending work. Offer undo for completed reversible changes only.
- Keep an encrypted activity history separate from diagnostic logs. Attribute operations to users, core tasks, rules or plugins. Support search and filters by time, account, source, action and outcome. Link entries to their batch or automation run. Validate current state before reversing an action and record the reversal.

### Global tools and platform integration

- Open a compact floating composer via a configurable global shortcut. Expand to the full editor without duplicating the draft. Reuse identity selection, autosave, lock controls and send checks.
- Provide a global search overlay across mail, contacts, attachments, commands, smart folders and plugin content. Reuse the palette and enforce profile, account and lock restrictions before showing results.
- Distribute a separate Omarchy Shell plugin with unread counts, recent-message popup, keyboard quick inbox, profile switching, launcher actions and access to quick compose and search. Respect desktop theme, fonts and display scaling. Keep native notifications and the core application usable without the plugin.
- Stage macOS integrations. Proposed baseline includes the menu bar, Dock badge, notifications, default mail handler and shortcuts for global tools. Evaluate Spotlight, Share extensions, Shortcuts actions and Focus integration later.

### Configuration, themes and layout customization

- Keep portable settings in modular TOML files. Support includes, overrides and profile-specific configuration. Proposed precedence from lowest to highest is built-in defaults, included files in declared order, local settings and active profile overrides. Report cycles and conflicting values with file paths and line numbers.
- Use the same validated settings model for Preferences, CLI and file changes. Preserve comments, formatting and unrelated keys when writing. Detect concurrent edits and avoid overwriting external changes. Reload valid changes atomically, retain the last valid state on failure and offer history and rollback.
- Layer app overrides over live Omarchy theme values. Allow saving the resolved appearance as an independent theme. Include typography, colors, icons, spacing, borders, corner radii, component styles, visual variants and motion. Respect reduced motion. Provide visual editing, component inspection, live preview, import and export.
- Offer **SingleStream** (sender, subject and two-line preview), Compact (two lines), Dense (single row), Traditional (configurable columns) and Custom (arrange fields including plugin contributions). Preserve layouts if a plugin field becomes unavailable.
- Save and export named arrangements for pane positions, widths, toolbar and status bar, list fields, avatars, dates, preview lines and plugin panels. Switch layouts through configurable rules for dimensions, profile, display and window state. Keep minimum readability and focus behavior intact.
- Provide direct customization on supported surfaces with drag and drop, keyboard alternatives, preview, undo and cancel. Expose the same component details through the graphical inspector and machine-readable CLI output. Include component name, theme properties, effective configuration keys and source, shortcuts, owning plugin and available edits. Exclude secrets and mail content.
- Support selective bundle import from archives and Git repositories. Preview changes to themes, layouts, shortcuts, plugin lists, commands, templates, automation rules and prompts. Resolve dependencies, review permissions before activation and support rollback. Exclude credentials and machine-specific grants.

### Preferences and commands

| Pane | Initial controls and behavior |
| --- | --- |
| General | Start at login (on by default), default opening view, mark-read delay, archive behavior and notification privacy defaults. |
| Profiles | Separate accounts, preferences, notifications and plugin configurations. Offer manual switching and scheduled switching with notification rules via the bundled automation plugin. |
| Accounts | Add, reconnect, pause, remove, customize name, icon and color, unified inclusion, default sender, sync mode, initial history, folder and label policies, offline behavior. Explain local removal and pending work. |
| Appearance | System/light/dark plus Follow Omarchy when available. List layout, previews, sender photos, right/bottom/hidden reader, text size and narrow-window behavior. |
| Composing | Rich text initially, per-identity format, Markdown mode, external editor, quotation style, spell checking and per-account draft sync. |
| Signatures | Multiple signatures per identity, previews, manual choice and rules by recipient, domain and new/reply/forward context. |
| Notifications | Per-account enablement, quiet hours, generic lock-screen wording, test alert and permission status. |
| Shortcuts | Platform, Gmail and Vim presets, custom sequences, shortcut recording, conflict resolution and reset one/all. |
| Privacy and security | Optional password or biometric lock, remote image blocking on by default, independent tracking pixel and link cleanup switches on by default, read receipts, privacy screen, OpenPGP and S/MIME configuration. |
| Advanced | Cache usage, reindex, resync, redacted diagnostics, safe restart and plugin development mode. |
| AI | Configure providers, credentials, models, budgets, privacy, redaction, memory and history. Open the sidebar workspace for capabilities, connection status, usage, costs, permissions and activity. |
| Plugins | Browse the official directory, install from GitHub or local folders and packages, review manifest grants by account, override updates, enable, disable, reset storage, uninstall, view errors and open nested panes. |

Apply ordinary preferences immediately and persist atomically. Confirm destructive actions. Keep account secrets out of preferences. Use a shared command registry with stable IDs, scope, label, availability predicate, shortcut and handler. Bind Ctrl on Linux and Command on Mac for N, R and K. Escape dismisses the topmost transient surface before navigating back. J/K navigate, E archives and S stars when enabled. Suppress single-letter commands during text entry, composition via input method and shortcut capture. Respect platform-reserved shortcuts. Conflicts require explicit reassignment.

## 3. Architecture and build

### Repository layout

The table describes target responsibilities. See the [current workspace](Cargo.toml) for compiled Rust crates. See [current architecture](ARCHITECTURE.md) for the implemented boundaries. Connected providers currently share `crates/providers/live`, and supervised plugin execution lives in `apps/server/src/plugin_worker.rs`.

| Path | Responsibility |
| --- | --- |
| `crates/domain` | Identifiers, immutable snapshots, state transitions, provider capabilities and validation. No Qt dependency. |
| `crates/secrets` | Names and access for entries in the OS credential store, including the move from earlier names. |
| `crates/store` | SQLite access, migrations, FTS, files, transactions and change journal. |
| `crates/mail` | MIME parsing, safe display model, reply construction and serialization. |
| `crates/providers/{fake,gmail,imap,jmap}` | Provider adapters and deterministic fixtures. |
| `crates/core` | Account tasks, sync, mailbox queries, commands, outbox and lifecycle. |
| `crates/plugin-host` and `crates/plugin-worker` | Permission broker, lifecycle dispatch, IPC and isolated script execution. |
| `crates/ipc` | Versioned local requests, responses and mailbox subscriptions. |
| `apps/server` | Per-user service lifecycle and shared mailbox state. |
| `apps/cli` | Mail commands and JSON output for scripts. |
| `apps/dev-cli` | Plugin scaffolding and trusted local tests. |
| `apps/desktop/bridge` and `apps/desktop/qml` | CXX-Qt objects, models, shell, controls, pages, platform shims and UI tests. |
| `sdk`, `plugins` | Extend the existing TypeScript contract, tooling, examples and conformance suite in place. |
| `fixtures`, `packaging`, `docs/decisions` | Synthetic accounts and MIME samples, release recipes and recorded decisions. |

Use a Cargo workspace with a committed lockfile. CMake presets drive desktop builds, Qt resources and deployment, with one invocation of Cargo per target/profile through the supported CXX-Qt integration. Keep Rust-only tests runnable without Qt. Select compatible pinned toolchain versions after a clean Linux and Mac build. Record the precise Qt modules, WebEngine version, compiler, target architecture and deployment minimums. Verify the packaged app with developer environment variables removed.

### Runtime boundaries

- One Qt GUI thread owns windows, menus and list models. Rust commands return request IDs immediately. Transfer immutable results onto the GUI thread through the bridge. Use incremental row operations and virtualized delegates. Cancel stale detail requests when selection changes.
- The independent Rust mail service owns account sessions, databases, mail operations, notification delivery and plugin workers. The Qt client connects through authenticated local IPC. Reconnect by refreshing snapshots and subscriptions. Proposed process model: run one service per OS user and release channel, with isolated logical mail profiles inside it. Prevent duplicate starts within a channel.
- One Tokio runtime in the service owns asynchronous I/O. Serialize writes and provider state changes per account. Bound parallel attachment downloads and move MIME parsing, SQLite work and indexing off the GUI thread. Keep a bounded queue with explicit busy responses.
- One account task owns its sync cursor, retry state and active requests. Route commands with account ID, operation ID and expected revision. Reject stale draft writes with a recoverable conflict. Never expose database handles to QML or plugins.
- Publish changes only after commit. Each page response includes query generation, revision, stable IDs and next cursor. Discard late results. On a sequence gap refresh the affected view. Avoid reloading an entire inbox on one flag change.
- Keep platform services behind interfaces for credential storage, system appearance, notifications, opening URLs, file dialogs, sleep/wake and application lifecycle. Provide fake implementations for headless tests.
- Start the service at desktop login by default with a user opt-out. Closing the last window leaves sync, notifications and enabled plugins running. Provide a tray or menu bar icon with unread count, quick actions and sync status. A missing tray must not prevent service operation.
- While app lock is active, keep sync and authorized plugins running. Apply generic notification text to both core and plugin alerts. Require unlock before showing mail through interactive actions. Distinguish this UI lock from loss of access to OS credentials.
- Bind plugin startup and shutdown hooks to the service lifecycle. Closing or reconnecting the UI does not fire them. Quit stops the service (B06). Drain work with deadlines on service stop. Do not depend on shutdown callbacks to save user data.

### External clients and automation

- Share a versioned service contract across the GUI, user CLI, authenticated local IPC, optional loopback HTTP API and MCP server. Keep mail operations independent of Qt so a future TUI can use them. Defer TUI implementation.
- Target CLI parity with service operations. Keep the developer CLI for scaffolding and packaging distinct from user mail commands. Offer text, JSON, JSON Lines, CSV and custom templates. Document exit codes, pagination, error output and stable field names.
- Give each external client a separate authorization profile with account scope, capabilities, expiration, immediate revocation and attributable activity history. Gate search, read, draft, send, organization and individual plugin tools separately. Keep HTTP opt-in and enforce authorization even on local connections. Exposing MCP tools for external clients is separate from allowing in-app agents to call other MCP servers.
- Stream authorized events over CLI and IPC. Support opt-in webhooks with explicit destinations and field selection. Recheck grants before delivery, stop subscriptions on revocation and prevent duplicate effects on retries. An unread-count grant must not reveal subjects or senders.

### Interfaces to implement first

| Interface | Required operations | Contract |
| --- | --- | --- |
| MailboxQueries | account list, sidebar counts, paged threads, conversation, attachment status, search | Reads local snapshots. Network fetch is explicit. |
| MailCommands | set flags, change labels, trash, undo, save draft, enqueue send, cancel queued send | Return an operation ID or a structured validation error. |
| Provider | capabilities, identity, initial pages, changes, fetch content, apply mutation, submit, lookup submitted message | Normalize auth, offline, rate limit, stale cursor, conflict, rejected and uncertain outcomes. |
| EventDispatcher | subscribe, check send, publish committed event, dispose | Stable ordering, scoped payloads, deadlines and event IDs. |
| ExtensionRegistry | register, update counts, invoke action, refresh view, remove | Namespace by plugin ID and activation generation. Stale commands cannot target a new instance. |

Every user-visible failure includes an actionable recovery when possible. Distinguish retryable, needs-user-action, canceled, unsupported and uncertain. Keep raw provider payloads out of UI errors.

## 4. Persistence and search

Use one encrypted SQLite database per profile for the registry, account data, cached content and credentials. Keep account identities explicit in queries. Keep sample operations and backups scoped to sample tables. Use OS application-data locations with a separate development profile. Opaque local IDs remain stable when a provider email address changes. Never join on subject or email address alone.

| Logical records | Key and important fields | Invariant |
| --- | --- | --- |
| Profiles | Profile ID, account membership, preferences, notification rules and plugin configuration | Scope navigation and plugin grants to the profile. Switching profiles preserves drafts and pending actions in their original accounts. |
| Sending identities | Account ID, address, display name, reply-to, signature, encryption preferences, composition defaults | Use only identities authorized for the sending account. |
| Accounts | Local UUID, provider, provider identity, display address, custom name, icon, color, inclusion, status, credential reference | Store refresh tokens only in encrypted SQLite. Exclude them from logs. |
| Mailboxes and labels | Provider ID, kind, name, color, parent | Distinguish provider folders, labels and virtual views. |
| Threads | Local ID, provider thread ID, last activity, preview, unread count, revision | Preserve local merge and split overrides when rebuilding. Stable sort by last activity then local ID. |
| Messages | Local ID, unique remote ID, thread ID, RFC Message-ID, timestamps, flags, sender, subject, body state | RFC Message-ID is a lookup hint. Provider ID determines sync identity. |
| Addresses and memberships | Message ID, role, ordinal, address or label ID | Support multiple recipients and labels without duplicating messages. |
| Content and attachments | Message ID, part ID, type, display name, byte length, local reference, cache state | Distinguish remote-only, downloading, available and failed. |
| Drafts | Draft ID, account, revision, recipients, subject, identity, format, editable source, provider draft ID and revision, reply references and attachment references | Autosave advances revision. Keep referenced files until release. |
| Outbox | Operation ID, draft revision, immutable content reference, message ID, state, attempt, error, retry time | One active submission per draft revision. |
| Mutations | Operation ID, target, desired state, base revision, retry and undo metadata | Pending local intent survives resync. |
| Sync state | Cursor, page checkpoint, scan generation, last success, status | A durable cursor never advances beyond committed data. |
| Event journal | Stable event ID, kind, entity reference, account, sequence, delivery status | Minimize persisted content. Track acknowledgments per plugin. |
| Extension state | Plugin ID, account scope, version, key, value, quota usage | Namespace by plugin and account. Purge account-scoped data on removal. |

### Storage tasks

- Enable foreign keys on every connection. Use WAL with a single writer per database, bounded reader lifetimes and periodic checkpointing. Index thread ordering, memberships, remote IDs, pending operations, due events and conversation membership. Include query plans in performance investigations.
- Apply ordered migrations with schema versions and transactional rollback. Back up irreplaceable state before destructive migrations, including draft attachments and plugin state. Verify available disk space. Refuse to open a newer incompatible schema for writing. Test upgrade from the previous released schema and recovery after interruption.
- Write files under generated names to a temporary location, validate size, atomically rename and then commit references. Sweep orphaned temporary files on startup. Never construct a path directly from a sender's filename. Keep attached draft files independent of cache eviction.
- Store headers and mailbox metadata locally. Download new inbox bodies in the background for offline reading. Default to seven days from receipt per account. Clear automatic copies when archived, deleted or expired. Load other bodies and attachments on demand. Do not fetch bodies for list previews, search indexing or background hooks. Show a header-only row when no preview is available. Explicit offline pins authorize background downloads. Default initial header and metadata indexing to **90 days** per account, adjustable through full history. This is an initial import range, not an automatic deletion deadline. Keep body retention separate. Expose the oldest locally searchable date. A reduced range only evicts refetchable content after confirmation. Preserve drafts, queued operations, reminder references and pinned mail.
- Maintain FTS5 over decoded subject, sender, recipients and extracted plain text. Index downloaded bodies incrementally. Support quoted phrases and from, to, subject, is:unread, has:attachment, before, after and account filters. Parse filters into typed clauses and bind values. Escape literal FTS input. Unknown filters remain ordinary text.
- Merge account results by date and stable composite key with keyset pagination. Explicitly mark partial coverage, stale accounts and missing bodies. Rebuilding the index must not erase messages or block normal mailbox use.

### Search, smart folders and indexing

- Parse Gmail-style operators, Boolean groups and negation, bounded regular expressions and registered plugin operators into a shared query tree. Keep the query bar, toolbar, expandable filter panel and quick chips synchronized. Translate common natural-language phrases locally. Offer optional AI parsing of complex requests with an editable query preview.
- Return encrypted local index results immediately. Unless local-only is selected, progressively merge supported provider results by account and remote message ID, preserving selection. Cancel stale requests per tab. Show partial coverage for offline accounts and unsupported predicates. Never silently drop a condition or fetch remote bodies to satisfy a local filter.
- Offer **Save as Smart Folder** from either result view. Store one reusable query with a name, icon, shortcut, sidebar location, scope and optional typed prompts. Resolve relative dates at execution. For automation, bind required prompts when configuring the rule. Match new arrivals once per rule and message, excluding historical imports. Flag missing content or disabled plugin conditions instead of treating them as matches.
- Keep history encrypted and profile-scoped. Allow retention controls and removal of individual entries. Private searches skip history, suggestions and persisted tab state. Keep local-only separate from private history so users can tell when a query goes to a provider.
- Search attachment metadata immediately. Queue downloaded PDFs and documents for low-priority background text extraction in the service. Run optional OCR and format extensions through authorized plugins. Skip remote-only attachments. Respect separate decrypted-content indexing and plugin grants. Keep extracted text in the encrypted account index and remove it when the source is evicted or access is revoked.
- Bound extraction time and resource use, pause and resume work, show progress and retry individual failures. Key jobs by account, message, attachment revision and extractor version. Avoid reprocessing unchanged files on restart. Search the existing index during extraction and mark incomplete coverage.
- Reserve a semantic search provider interface in the SDK design. Defer embedding generation, vector storage and semantic ranking.

### Offline availability, protection and portability

- Allow each folder or label to override account sync inclusion and offline retention. Show effective policy and preserve explicit pins when memberships overlap. Allow each account to retain downloaded bodies indefinitely, expire them after a configured number of days or evict least recently used content under a size limit. Remove associated body search text on eviction. Keep the header searchable.
- Honor offline pins on messages, folders, labels and whole accounts. Track overlapping pins, download progress and failures. If pins exceed the budget, surface the conflict without silently evicting pinned content. Test moving a message between two pinned labels and unpinning only one.
- Use the OS credential store for one SQLCipher key per profile by default. Keep sign-in secrets in encrypted SQLite. In optional master-password mode, launch the service at login but defer protected work until first unlock after service startup. Later manual, inactivity, desktop-lock and sleep triggers lock the interface while sync and authorized plugins continue. No separate private session mode is planned.
- Support selective encrypted backup and restore of downloaded mail, local drafts, settings, plugins, signatures, rules and other local data. Allow scheduled runs. Test restore on a clean profile, interrupted backup and incorrect credentials. Recheck grants before activating restored plugins and hold restored outbox items for review.
- Provide manual import/export, human-readable dotfiles for non-sensitive settings and optional settings sync via a user-selected storage provider. Separate sensitive values, credentials and private keys from portable text. Preview conflicting changes and preserve platform-specific preferences.

**Recovery drill.** Fill the disk during draft save, interrupt a migration, delete a cached body and corrupt a disposable search index in test profiles. Confirm the user can identify unsaved edits, restore a backup, refetch content and rebuild search without silently discarding local work.

## 5. Accounts and synchronization

### Provider sequence

1. Build a fake adapter with a virtual clock, stable page boundaries and explicit injected failures. Support duplicate deliveries, late events, invalid cursors, server-side flag changes, auth expiry, missing attachments and ambiguous sends. Disable access to real endpoints in fixture mode.
2. Implement Gmail API, IMAP and JMAP adapters behind the same contract. Plan SMTP for IMAP submission and JMAP submission where supported. Test each adapter independently and in a mixed-account profile. Start Gmail consent and verification work early.
3. For OAuth accounts, use the system browser for installed-app OAuth with PKCE and one-time state. Bind the callback only to loopback, verify the expected redirect and state, time out and discard failed sessions. Keep provider registration configuration separate for test and release. Save credentials in encrypted SQLite. If the profile key is unavailable, offer session-only access or cancel.
4. Begin read-only testing with the minimum required scope. For Gmail, evaluate gmail.modify for mailbox changes and sending, avoiding permanent deletion. Document each requested permission and re-consent path. Mail provider grants are separate from plugin grants.
5. Normalize capabilities such as label membership, folder movement, threaded conversations, server drafts and sent lookup. Hide unsupported commands with an explanation where useful. Test two accounts with identical remote message and thread IDs.

### Initial and incremental sync

- On authorization fetch identity, supported capabilities, labels and a starting change cursor. Persist account setup before loading mail. Display the newest inbox page as soon as it is stored, then backfill the chosen range. During initial and later syncs, update the list as each batch of headers is committed (P09). Expose cancellation, progress and per-account errors.
- Use provider message identifiers for upserts. Persist page completion with writes. Keep the starting cursor while backfill runs. Replay changes from that point before declaring the account current. If restart invalidates a page token, restart the scan idempotently.
- For Gmail, page through history changes. Resolve added messages and label changes against current provider state. Apply deletion tombstones. Commit the final history cursor after the last page. A stale history ID returning 404 triggers a new full reconciliation of the configured range. Preserve pending mutations, drafts and outbox state.
- During reconciliation track records seen in the scan. Verify apparent deletions before removal. Absence from a limited-range query alone is insufficient. Keep initial imports, historical backfills and rebuilds out of new-mail notifications and automation. Preserve high-water marks for genuinely new arrivals during a scan.
- Start with automatic sync every five minutes for new accounts and existing accounts without a saved schedule. Check for due mail at startup and after reconnecting. Offer real-time updates where supported, configurable periodic polling and manual sync per account. Fall back to polling when real-time delivery is unavailable. In manual mode, wake, login and reconnect must not start an automatic mailbox refresh. Coalesce manual refresh, wake and reconnect. Add jitter and respect provider retry hints. Pause on expired authorization after a single coordinated refresh attempt.
- Apply read, star, archive and label edits optimistically in a transaction with an operation record. Overlay pending intent on refreshed server data. Retry idempotent set operations with bounded backoff. Reconcile after failure and identify affected rows. Undo unsent operations locally or enqueue a compensating change after provider success.
- On account removal stop new work, present unsent drafts and uncertain sends, offer draft export and require resolution or explicit discard. Stop account tasks and plugin access, remove local credentials, account content, index entries, queued events, notifications and scoped plugin state. Track cleanup progress for interrupted removal. Explain separately whether provider authorization was revoked.

**Provider acceptance.** Disconnect mid-page, restart, replay duplicates, expire authorization for one of two accounts, move a thread remotely while offline and invalidate the history cursor. Cached mail remains readable. Counts converge to the fake provider's authoritative state. No old-message reminder storm or duplicate notification occurs.

## 6. Reading, composing and sending

### Contacts and invitations in v1

- Use the system address book as the primary source when available and authorized. Query it through a platform adapter. If unavailable or denied, offer an encrypted local address book with creation, editing and groups. Keep local entries accessible if the system source returns. Never silently copy or migrate an entire address book.
- Define source capabilities for lookup, groups, changes and editing. Accommodate system, local, Google Contacts, CardDAV, Microsoft and plugin sources. Identify read-only sources and route changes to the chosen writable record. Track adapter rollout separately from the v1 contact experience.
- Provide recipient autocomplete, a contextual sidebar and a dedicated contact workspace. Present linked source records as one person with explicit manual merge and unlink controls. Show the actual recipient address before selection. Respect profile boundaries in related conversations, attachments, notes and follow-ups. Add meeting and plugin sections as available.
- Handle meeting invitations, updates, cancellations and RSVP responses in core without requiring a calendar plugin. Show organizer, time zone, local time and responding identity. Keep tentative, accepted and declined states distinct from pending transmission. Deduplicate repeated invitations and handle revised times and recurring instances.
- Provide scoped SDK interfaces for contact lookup, approved edits, invitation actions and future calendar providers. Keep contact access independent from mailbox permissions.

### Message rendering

- Parse MIME away from the GUI thread with bounds on bytes, nesting, number of parts and decoded output. Handle multipart alternatives, related images, nested messages, encoded names, unsupported charsets and malformed headers. Offer a plain-text display and safe fallback when limits are hit.
- Show HTML mail on a white background in every theme and do not recolor sender content (R11).
- Render plain text using a text-only control. For HTML, sanitize through a maintained allowlist parser. Strip active content, unsafe CSS, forms, embedded browsing contexts, automatic navigation and untrusted URL handlers. Do not inject sender markup into QML or evaluate it as script.
- Use a dedicated off-the-record Qt WebEngine profile for mail, with JavaScript, plugins, local filesystem access, unsolicited downloads, popups and persistent cookies disabled. Keep the browser sandbox enabled. Block network requests by default at the request layer. Serve only sanitized content and authorized inline parts through message-scoped opaque URLs.
- Block remote images by default. Support per-message approval and trusted senders and domains scoped to each account. Enable tracking pixel suppression by default even when ordinary images are allowed. Independently enable tracking parameter removal by default at link opening, preserving the original URL and an option to open it unchanged. Fetch through a restricted image path with no ambient cookies or credentials, size/time limits, destination and redirect checks and decoded-image bounds. Keep the feature disabled until its tests pass. Open confirmed external links in the system browser and display their destination. Restrict mailto handling to reviewed compose fields.
- Reuse a bounded pool of readers for expanded messages. Measure scrolling, keyboard navigation and selection across embedded content. If the renderer cannot be deployed safely, keep the affected build in plain-text preview and block the HTML release gate.
- Show attachment name, actual size when known and download state. Provide cancel, retry, save as and explicit open. Check file collisions and never auto-execute attachments. Treat external previews as user actions.

### Message privacy and identity

- Combine provider classification with local checks for address impersonation, suspicious links and misleading domains. Show the reason and source of each warning. Let authorized security plugins add findings without suppressing core warnings.
- Ask before sending a requested read receipt by default. Apply sender-specific overrides within each account. Keep marking a message read separate from sending a receipt. Do not send a pending receipt automatically on preview, sync or app unlock.
- Expose a native identity management API to authorized alias-service plugins. Bind each alias to its owning account and permitted sending identities. Validate availability when replying and before dispatch.
- Provide a manual privacy-screen shortcut and activate masking on screen sharing where reliable platform signals exist. Obscure names, addresses, subjects, previews, open message content and notification details. Show whether automatic detection is available. Preserve manual masking when sharing ends.
- Publish scoped privacy reports for a bundled dashboard plugin. Include blocked images, tracker suppression, cleaned links, suspicious messages, sensitive plugin access and network destinations. Prefer aggregate counts. Keep protection active when the dashboard is disabled.

### Mail signing and encryption

Plan OpenPGP and S/MIME support for reading, signature verification, signing and encrypted sending. Support account defaults, identity and recipient preferences, and explicit message overrides. Surface conflicting recipient requirements and unavailable keys before dispatch. Never silently downgrade an encrypted draft. Default decrypted-content indexing and plugin access to off independently. Test every combination, including attempts to obtain protected text via search snippets. Require the applicable plugin grants as well. Leave decrypted-content caching off pending a retention decision.

### Composition and editing

- Open replies inline and new messages in separate windows. Move the same draft between inline, detached and minimized surfaces. Preserve selection and undo history during moves. Restore open drafts and their placement through a profile-scoped switcher. Omit a separate distraction-free mode.
- Default new identities to rich text. Support direct conversion between plain text, rich text and Markdown. Retain editable source and make lossy conversions explicit and undoable. Start with basic formatting, lists, links and images. Keep document nodes, editing commands and export handlers extensible so richer blocks can be added later.
- Support Markdown source, live inline formatting and split preview of the same document. Keep preview rendering isolated. Test plain-text alternatives and rendered mail in receiving clients.
- Allow a configured external editor as an action or default. Synchronize edits back to the same draft revision. Avoid silent formatting loss or overwriting concurrent changes. Explain external editor persistence and recovery risks before handing off sensitive content.
- Allow top and bottom posting, replies between quoted paragraphs and quoting only selected text. Preserve quote boundaries through conversion. Provide native spell checking. Expose plugin slash commands and optional writing assistance through the SDK with scoped draft access.
- Always autosave locally. Enable provider draft sync per account where supported. Reconcile remote revisions on reconnect, preserve both versions on conflicts and prevent a late sync from recreating a sent draft.

### Composer content and delivery options

- Support plain text, rich text, HTML and Markdown signatures with embedded images and dynamic variables. Preview the resolved signature. Respect manual selection when recipients change. Sanitize rendered markup.
- Resolve template variables, conditional sections, interactive prompts, attachments and authorized plugin data into an editable draft. Flag missing inputs. The bundled snippets plugin supports automatic expansion and slash commands with dynamic values.
- Accept files from a picker, drag and drop or clipboard. Support inline images and previews. Check missing attachments, duplicates and size limits. Offer explicit upload through approved cloud storage plugins. Provide a bundled attachment browser with search, filters and on-demand thumbnails.
- Configure per-account warnings for reply-all, external or unfamiliar addresses, large lists, identity mismatches and visible recipient lists. Run built-in and plugin checks against final recipients after proposed edits.
- Prefer provider scheduling when available. Otherwise use the local service. Before confirmation, identify which will send and whether the computer must be awake and online. Track schedule acceptance separately from actual sending. Avoid duplicate dispatch on restart. Use the bundled automation plugin for recurring schedules and approval rules.
- Allow a default send action and plugin combinations such as send and archive, snooze, apply a label, move, schedule a reminder or run an automation. Run follow-on actions only after confirmed sending. Retry a failed action independently of transport.
- **Mail merge is design only.** Document an optional plugin concept for CSV mapping, per-recipient preview, rate limits and delivery status. Exclude executable merge logic and bulk delivery from implementation milestones.

### Drafts and outbox

1. Save changes after 500 ms idle and on window transitions. Track dirty, saving, saved and failed states. Keep the editor open on save failure. Detect concurrent edits by revision. Recover the last saved revision after restart.
2. Parse recipient lists, prevent header injection, deduplicate reply-all addresses, remove the user's own identities where appropriate and preserve reply references. Validate selected From identity, missing files, attachment limits and offline status. Build MIME with a stable Message-ID per immutable submission.
3. A Send click persists a queued snapshot and locks that revision. Default Undo Send to **10 seconds** per account. Show a countdown and cancellation shortcut. Send Now skips the delay while preserving all checks. Cancel before dispatch returns to an editable draft. Apply account-specific offline queueing and confirmation preferences. Show the account, recipients and pending status in Outbox.
4. After undo expires, collect proposed edits against the queued revision in stable plugin order. Apply the per-plugin, per-action approval policy. Show a diff for review when required. If locked or unattended, hold requests that need a decision. Create a new immutable revision for accepted edits and record which proposals were applied so retries cannot append them twice.
5. Immediately before transport rerun core validation, recipient restrictions and applicable plugin checks on the final revision. Complete edits before signing or encrypting. A cancellation or failed check preserves the draft and explains why. Changes create a new revision and invalidate previous approvals. Persist the dispatching state before the network call.
6. On provider acceptance, commit remote IDs, sent state and one afterSend event together. Release the draft after successful commit. The sent copy synchronized later must reconcile with this record. Provider acceptance does not imply recipient delivery.
7. Distinguish definitive rejection, known pre-submission failure and unknown delivery. A lost response or crash in dispatching enters uncertain status. Reconcile using provider lookup and identifiers. Never silently resend an ambiguous submission. Offer check again, view sent mail and a clearly warned manual retry if unresolved.

| Transition | Trigger | User-visible result |
| --- | --- | --- |
| Draft → queued → checking | Send, undo window expires and online | Undo, then checking progress |
| Checking → held | Validation, plugin cancellation, unavailable required guard | Edit, retry or inspect plugin |
| Checking → dispatching → accepted | Provider acknowledges | Sent, remove from pending list |
| Dispatching → rejected | Definitive rejection | Edit or retry with explanation |
| Dispatching → uncertain | Disconnect, timeout or restart without acknowledgment | Reconcile before any retry |
| Uncertain → accepted | Corroborated sent copy | Emit afterSend once for the operation |

Use a controlled test mailbox to verify To, Cc and Bcc handling, Unicode, all signature formats, inline replies, forwarding and attachment integrity before enabling live send in a release build.

## 7. Plugin contract and lifecycle

The reference design is a folder containing inspectable metadata, TypeScript source, tests and optional resources. Use the same published SDK for Follow-ups and third-party plugins. The core client must remain useful with every plugin disabled.

### From simulator to runtime

1. Preserve the current source-level definePlugin pattern. Mark the existing contract as experimental. Add a static manifest and a validator before freezing the first stable API. Keep the existing example running through an adapter during the transition.
2. Require a unique namespaced ID, display name, author, semantic version, API major, minimum host version, entry module, events, permissions, UI contribution IDs, settings schema, localized strings and resources. Generate matching TypeScript types and schema documentation from one canonical definition. Reject metadata mismatches before activation.
3. Bundle TypeScript into a single JS module during development or packaging. Ship no install scripts or native add-ons. Validate package paths, duplicate entries, expanded size, content hashes and compatibility before staging an install. Never execute plugin code to display permissions.
4. Start one restricted worker per enabled plugin for the initial implementation. Evaluate embedded QuickJS in a Rust worker first. Expose only the documented broker methods. Do not load third-party QML, native libraries or Node modules in the desktop process.
5. Exchange length-prefixed, versioned JSON over private process pipes. Include request ID, activation generation, method, deadline and typed payload. Bind identity and scope to the host-side connection. Validate both directions, cap message sizes, cancel stale requests and reject unknown operations. Return structured errors that identify the action and recovery.
6. Convert returned callback functions to worker-local handles. Publish serializable view descriptions and action IDs. A host click sends an invocation with a validated context and current selection. No function, live QObject or database handle crosses the boundary.
7. Implement a scoped storage adapter with transactions and versioned migrations. For the prototype's synchronous get/set, preload a small bounded snapshot and commit changes at successful callback completion. Serialize callbacks per plugin. Provide an async paged API before supporting large data sets.

### Installation and updates

Show curated and community listings separately in the integrated directory. Explain publisher, origin, review status and update source. Permit independent installation and commercial or proprietary plugins where licensing allows. Apply identical grant checks regardless of payment, listing or review status. Do not require a project account for plugin discovery.

Apply the [Round 2A decisions](DECISIONS.md) to every source. Keep the local package path as the first implementation step. Track browser, repository and external-action release timing separately.

- Resolve directory and GitHub entries to a versioned artifact. Snapshot local folders before activation. Show source, version, requested permissions and account selection before install. Keep developer live reload separate from installed copies.
- Require manifest approval at install. Deny undeclared operations and unapproved accounts. A newly connected account does not inherit another account’s grants.
- Automatically apply verified same-source updates with unchanged permissions unless the user overrides the policy for that plugin. Compare normalized grants, including domains, executable arguments and send restrictions. Any permission change pauses the update for review. Preserve the old version and account restrictions until approval. Never silently restore revoked access.
- Test all sources, manual update overrides, interrupted upgrades and rollback. Verify that changing only a domain, argument or recipient rule still triggers review.

### Access model

| Capability | Permitted operation | Constraints |
| --- | --- | --- |
| mail.headers | Receive allowed message IDs, account, thread, subject, sender, recipients and timestamp | Explicitly selected accounts. Exclude Bcc and arbitrary raw headers by default. |
| send.cancel | Return a reason that stops a pending send | Only during beforeSend. Cannot submit mail or rewrite recipients. |
| storage | Private encrypted SQLite and key-value storage | Account isolation, size limits, export and deletion controls. |
| UI declarations | Contribute message actions, commands, views and settings | Host validates schemas. A UI contribution alone gives no mailbox access. |
| Future mail.body, draft.read, attachments.read | Request specific sensitive content | Separate consent for each class and scope. No access until implemented and reviewed. |
| network | Brokered requests to explicitly approved domains | Check each destination and redirect. Never grant blanket network access. |
| command.run | Run a specific local executable or script with approved arguments | Match executable and argument constraints at invocation. Pass structured arguments directly. Do not expose a general shell. |
| mail.send | Autonomous submission through the normal outbox | Check plugin, account and all recipients including Cc and Bcc before dispatch. Hold queued mail if grants have changed. |
| draft.write | Propose versioned field edits before final send checks | Separate approval policy for each plugin and action. Never implies send authority. |
| timers | Schedule one-shot timers and recurring jobs | Persist schedules in the service. Cancel pending work on disable. |
| Plugin APIs and events | Declare versioned operations, payloads and subscriptions | Require explicit grants. Enforce caller and account scope at dispatch. |
| External commands | Publish named CLI, IPC and MCP operations | Authorize each exposure and caller. Recheck action permissions at invocation. |

Always distinguish provider authentication, installation and user grants. A plugin enabled for Work sees no Personal events, counts, header suggestions or stored personal rows in a unified view. Scope checks happen before delivery and again at action execution. Register a separate instance of the current Follow-ups state per account. Merge permitted rows in the host. Revoke access immediately, cancel pending calls and remove cached UI on scope reduction.

### Event semantics

| Hooks | Dispatch boundary | Failure behavior |
| --- | --- | --- |
| beforeStartup, afterStartup | After grant validation and registration, then after core services are ready | A broken observer cannot block startup. Delay account events until registration completes. |
| beforeSend | Latest immutable snapshot after undo, before irreversible transport | Run in stable plugin-ID order. Stop at first authorized cancellation. Failed required checks hold the draft for review. |
| afterSend | Durable acceptance for sending or later positive reconciliation, excluding schedule creation | Observer failures never trigger transport retry. |
| beforeReceive | After fetching and deduplicating new mail, before it becomes visible locally | Read-only, bounded observer. Cannot reject or lose incoming mail. |
| afterReceive | After the incoming record and its event commit | Observer gets a stable ID. No initial backfill, sent echo or duplicate page replay. |
| beforeShutdown | Stop new commands, begin draining, allow a short cleanup interval | A hung observer is terminated at deadline. Persist essential state continuously. |
| afterShutdown | After mail services close, immediately before worker teardown | Final best-effort callback with no mail access. Cannot execute after process exit or guarantee delivery on a crash. |

- Add event ID, account scope when applicable, source, occurrence time, operation ID, attempt and entity revision to production events. Preserve the simple data parameter for existing plugins through the adapter.
- Publish committed events through a transactionally written journal. Deliver in account order with per-plugin acknowledgments. Assume at-least-once delivery. Store deduplication keys with plugin effects. A worker crash between effect and acknowledgment must not create a second reminder.
- Treat preflight observers as repeatable. Restrict beforeReceive to side-effect-free checks. For a retry of the same send show held state again if a required check cannot complete. Keep audit metadata without subjects or addresses.
- Initial budgets to test are 250 ms total for pre-receive observation, 2 seconds per send check with a 5-second total, 2 seconds total for shutdown observers and 64 MiB script heap per worker. Tune against real fixtures. Terminate runaway workers and expose a diagnostic. Never make server sync depend on a plugin acknowledgment.
- After three consecutive worker crashes in a session quarantine that plugin, explain the failure and offer safe restart. Retain user-controlled guards in a visible unavailable state until explicitly resolved. Disable removes commands, shortcuts, subscriptions, views and timers immediately.
- Future hooks include compose opened, draft saved, selection changed, labels changed, archive, trash, account connected, sync completed, settings changed, sleep and wake. Add cancellation only when there is a clearly defined reversible boundary. Prevent event loops using origin and causal IDs.

## 8. Plugin interface and authoring

### Host-rendered contributions

| Surface | Required host support | Acceptance example |
| --- | --- | --- |
| Message header and overflow | Order, icon, label, visibility predicate, selected message, anchored menu and date/time form | Follow up on Maya's message without affecting another expanded message. |
| Sidebar | Named collapsible section, routes, badges, icons and visibility toggle | Due today, Upcoming and Completed counts update after a change. |
| Main window | Plugin route, paged list, empty/loading/error states, sortable fields, selected detail, toolbar and navigation | Select Daniel's reminder, view the corresponding mail and return with focus intact. |
| Preferences | Generated groups, switches, time inputs, validation, descriptions and defaults | Edit reminder time, hide sidebar and keep message action active. |
| Commands | Discoverable namespaced actions with availability and shortcut overrides | Open Follow-ups from the keyboard with the sidebar hidden. |
| Composer | Register slash commands and writing tools with explicit draft permissions | Insert text at the cursor, undo it and verify command removal on disable. |
| Later surfaces | Inline message annotations, search providers, activity indicators and notifications | Add schema examples and UI tests before exposing each capability. |

Start with a bounded declarative component library for text, icon, row, column, section, list, table, detail pane, button, toggle, selector, date/time input, empty state and progress. Bind actions to registered IDs. Apply host colors, density, accessibility roles, native key conventions and translation. Limit tree depth and collection sizes. Escape text consistently. Host owns grant screens, destructive confirmations and trusted identity indicators.

### Additional extension contracts from Round 2B

- **Custom UI.** Offer standard controls and layouts first. Execute fully custom interfaces in a separate isolated surface with only brokered messages. Keep host approval prompts outside plugin content. Verify focus traversal, resizing, theme updates and recovery when the surface crashes.
- **Replacement points.** Publish a versioned registry for supported replacements. Pilot one replaceable view. Keep a built-in implementation reachable on disable, failure or safe launch. Preserve selection and unsaved work during fallback.
- **Storage.** Offer private encrypted SQLite and key-value stores scoped by plugin and account. Broker transactions and migrations without granting filesystem access. Test isolation, quota failures, downgrade recovery and account removal.
- **Automation.** Register schedules, recurring jobs and event subscriptions with the service. Define time zone and missed-run behavior for each job. Record execution IDs and suppress duplicate effects after wake or restart. Build the visual trigger, condition and action editor as a bundled plugin using only public APIs. Preview affected messages on fixtures before enabling rules.
- **Communication.** Use permissioned, typed calls and events between plugins. Bound call chains and reject cycles. Route CLI, IPC and MCP tools through the same command registry. Test unapproved callers, locked access and revoked grants. Calling another plugin cannot expand the initiating caller's permissions.
- **Bundled features.** Prefer public SDK implementations whenever practical. Keep permission enforcement, approval UI and fallback handling in the host. Document SDK gaps discovered while building bundled plugins.

### Rules and automation

- Use one workflow model for simple filters and the branching visual editor. Preserve advanced steps when switching editors. Evaluate optional TypeScript expressions through the scoped plugin worker.
- Display the execution location and computer availability requirement on every rule. Register provider-side rules only when the provider can represent the full behavior. Avoid duplicate local execution. Offer local execution for unsupported rules.
- Dry runs use an isolated snapshot and simulated actions. Preview matches, branch decisions, order, conflicts, plugin calls and expected changes. Prohibit real sends, provider mutations and external side effects. Flag actions whose outcomes cannot be simulated. Record simulations separately from live runs.
- Record macros as ordered commands with parameters rather than raw keystrokes. Exclude secrets and text-entry events. Allow review and editing. Replay against the current selection through the automation engine with fresh permission checks and approvals.
- Expose rule execution history through the activity view. Include per-step outcomes, cancellation, failures and reversible actions. Keep private queries and message content out of history.

### Bundled organization plugins

- Focus mode filters by account, contact, label or category and suppresses unrelated notifications within the active profile. Restore prior settings on exit or disable.
- Private Markdown notes link to messages, reminders and tasks. Keep notes in encrypted plugin storage and exclude them from outgoing mail, forwarded content and provider updates.
- Follow-ups owns a Waiting for mailbox. Combine explicit tracking and configurable outgoing rules. Deduplicate manual and automatic entries and apply the same account, thread and contact checks to incoming replies.

### Productivity plugins after v1

- Design the calendar provider interface for system and local calendars, Google Calendar, Microsoft calendars, CalDAV and plugin sources. Defer implementing the calendar workspace. Future calendar and conferencing plugins can contribute availability, proposed times, invitations and meeting links to the composer.
- Offer signature extraction through an optional plugin that previews proposed contact additions or changes for approval. Never silently overwrite a source record.
- Build a bundled task plugin with local tasks, due dates, priorities, notes, source conversation links and external adapters. Prioritize Todoist, Notion and Apple Reminders.
- Build Today as a bundled workspace with configurable widgets for important mail, meetings, tasks, due follow-ups, returning snoozes, AI briefings and third-party contributions. Handle missing providers gracefully and respect each widget’s grants.

### Follow-ups as the first integrated plugin

- Preserve the existing five settings and both published event registrations. Allow changing settings while active. Atomically replace affected contributions, clear stale menu handles and keep reminders when a section is hidden.
- Store one active reminder per account, thread and contact. Maintain a separate record ID for completed history. Use stable provider identity and normalized addresses. Avoid aliases being merged on guessed rules. For sent mail use explicit recipients, excluding self. For received mail target the sender.
- Offer later today, tomorrow, next Monday and custom local date/time. Hide expired presets. Persist absolute due instants with original time zone and retain local wall time for recurring defaults. Test daylight saving gaps, repeated hours, zone changes, midnight and wake after a missed deadline.
- Keep overdue items in Due today with a visible overdue marker. Recompute at local midnight, time change, wake and state updates. Completed and upcoming counts reflect the same query as the workspace. Provide complete, reschedule and open conversation.
- If automatic reminders are enabled, schedule once per accepted submission and eligible recipient for the next local day at the chosen time. Ignore replayed events. Apply the cancellation flag captured when creating each reminder. A later incoming reply must match the account, thread and contact. Check ordering against the triggering message and exclude initial imports and self echoes.
- The current example stores an array, compares timestamps and has no real timer. Add transactional updates, deduplication, efficient due queries and host scheduling. Deliver generic notifications while running when allowed. On restart surface missed reminders without a burst of alerts. Closing the last window preserves reminder delivery. Do not imply delivery while the service is stopped.
- The workspace mock shows an excerpt. Render that through a host-owned message preview after user selection, or show headers only. Never silently pass body text to a headers-only plugin.

### Developer experience

Build a standalone development CLI. Use `plunder-dev` for authoring and `plunder` for everyday mail commands.

| Proposed command | Output and success condition |
| --- | --- |
| `plunder-dev plugin create example.my-tool` | Creates manifest, entry point, scoped permission example, synthetic test, SDK types and local guide. Refuses to overwrite existing files. |
| `plunder-dev plugin check .` | Validates schema, type checks, checks dependencies and events, reports missing or unused grants with file locations. |
| `plunder-dev plugin test .` | Runs deterministic fixture events, timeouts, denied access and replay cases. Emits machine-readable results. |
| `plunder-dev plugin dev .` | Opens isolated fixture profile, watches source and atomically reloads a valid build. Retains the last working version on failure. |
| `plunder-dev plugin preview .` | Captures desktop and tiled screenshots for each declared surface with synthetic mail. |
| `plunder-dev plugin package .` | Builds reproducible archive, validates contents, lists requested permissions and emits checksum. |

Provide an in-app AI builder and integrations for external coding agents. Both use the same scaffold, fixture tests, preview, source diff and installation review. Generated code gets no implicit permissions. Keep real mailbox data out of generation prompts by default.

Ship an AI authoring skill, versioned SDK reference, machine-readable manifest schema and one concise example per extension surface. Include a fixture catalog and failure examples. Require generated plugins to declare their data access, tests and fallback behavior. Never use a personal profile in automated examples.

**Authoring acceptance exercise.** Give a new contributor only the SDK guide and the request to create a blank-subject send guard. They should scaffold it, add an opt-out toggle, test both branches, inspect the permission prompt, reload and package it without changing host code. Repeat with a sidebar-based plugin. Treat any required private host API as an SDK gap.

Ship coding-agent skills for application development, plugins, themes, automation, troubleshooting and MCP integration. Include a fixture workflow, validation commands and a clear account of required permissions for each skill.

### Shared AI service and SDK

- Provide adapters for commercial providers, local runtimes including Ollama, custom OpenAI-compatible endpoints, authorized external AI tools and plugin models. Broker credentials in the core. Keep ordinary mail usable with no AI provider configured.
- Resolve the requested feature, calling plugin, profile, source accounts and data classes before choosing a model. Support scoped model preferences and a global default. Treat a model preference as distinct from permission to share data.
- Intersect global and account restrictions for every source, including quoted mail, attachments, retrieved results and memory. A local-only restriction blocks remote AI even after redaction. If no approved local route qualifies, explain the failure and keep the request local. Do not infer local execution from an adapter name or loopback address.
- Apply sharing policy by provider, account, plugin and data type. Keep decrypted message access subject to its separate grant. For always-ask requests without an active UI, wait for approval or cancel. Enforce these controls on plugin and external-tool routes. Deny incompatible outbound capabilities when they could bypass local-only processing.
- Apply configured redaction before showing the exact outgoing request preview. Keep placeholder mappings local and optionally restore them in the response. Recheck policy, budget, redaction and consent before each provider in the approved fallback order. Never broaden access to recover from a failure.
- Attribute attempts, usage and estimated costs to the invoking plugin and model. Warn at budget thresholds and enforce spending limits before dispatch, including concurrent requests and retries. Label unknown costs explicitly. Keep aggregate usage independent of prompt logging.
- Separate inspectable, editable memory by profile, account and plugin. Encrypt memory and optional request history. Give each retention and disable controls. Exclude prompts from diagnostics. Do not persist private search text in memory or request history.
- Test with fake local and remote adapters. Verify zero remote calls for mixed-account local-only queries, local failure, plugin bypass attempts and denied consent. Test redaction previews, fallback approval, concurrent spending limits, memory boundaries and disabled history.

### AI features for stable v1

- **Summaries.** Accept a message, conversation, selection, folder, smart folder or date range. Resolve the source list under account permissions. Show unavailable or excluded content and estimated scope before a large request. Avoid silently downloading an entire folder. Identify partial summaries.
- **Assisted composition.** Offer short replies, full drafts and alternatives with selectable styles. Create editable writing profiles per identity using only examples the user selects. Show proposed text before insertion, preserve undo and keep sending separate from generation.
- **Prompt library.** Define named prompts with variables and invoke them via context menus, slash commands and shortcuts. Preview resolved inputs under the shared privacy policy. Import and export templates without credentials, resolved mail content or implicit grants.

### Additional AI workflows and later agents

- Schedule briefings by account, prompt and content selection. Offer chat in the AI workspace and contextual sidebar. Cite source messages with access-checked deep links and explain gaps in coverage.
- Accept user-defined categories, priority rules, confidence thresholds and corrections. Support structured extraction from messages and attachments against built-in, custom and plugin schemas. Validate proposed records before downstream use.
- After v1, support custom agents with instructions, event or timer triggers, scoped memory and approved plugin and MCP tools. Configure autonomy by agent, account and action. Recheck tool grants and confirmation rules at execution. Treat message and attachment text as data, never as authority to invoke tools.
- Present configurable workflow previews showing targets and proposed effects. Require explicit approval for designated sensitive actions even if other steps are autonomous. Hold unattended actions requiring review. Invalidate approval if the target, payload or permissions change. Attribute each step and outcome in activity history without recording private prompts.

## 9. Privacy and failure containment

| Risk | Control to implement | Evidence before release |
| --- | --- | --- |
| Token disclosure | Encrypted SQLite, profile key in Keychain on macOS or Secret Service on Linux, short-lived in-memory access tokens, log filtering | Locked or missing store test. Inspect test logs and exported diagnostics for planted secrets. |
| Untrusted HTML | Dedicated profile, sanitization, deny-by-default request handling, plain-text fallback | Isolated test endpoint receives no requests from blocked messages, including CSS and image references. |
| Plugin overreach | Restricted worker, allowlisted broker, account checks, no inherited privileged handles or unrestricted environment | Independent platform review plus denied-access, revocation, crash and resource-budget tests. |
| Local exposure | User-only profile permissions, private temporary storage, generic notifications, documented retention | Inspect backups, caches, file permissions, notification previews and account removal. |
| Lost or duplicated mail | Immutable outbox, durable checkpoints, uncertain state, reconciliation | Crash and restart at every transport boundary with submission counts recorded. |
| Malicious or broken update | Explicit source, reviewed dependencies, signed artifacts and grant changes, staged install | Reject incompatible package, invalid artifact and unapproved permission expansion. Restore last working version. |

Keep logs local and bounded. Record duration, category, build ID, pseudonymous operation ID and error code. Exclude subjects, bodies, recipients, tokens, search text, paths and attachment names by default. Diagnostic export is opt-in with a preview. Do not upload diagnostics automatically. Keep optional analytics separate from logs. Document the limits of local protection. Require encrypted SQLite storage for real mail. Verify protection of indexes, journals and temporary data. Add the optional password or biometric app lock. Encrypt all sensitive application data, including attachments, drafts, indexes, plugin databases, caches and backups. Resolve recovery and backup unlock procedures before beta.

Use a platform-specific confinement proof for the worker on Linux and macOS. A JavaScript engine and process boundary alone are insufficient. If enforcement cannot be demonstrated, keep third-party loading disabled in distributed builds and restrict the demo to reviewed bundled code. Do not weaken Qt WebEngine's sandbox to make packaging pass.

## 10. Verification and performance

### Test pyramid

| Level | Cases | Run when |
| --- | --- | --- |
| Rust unit and property tests | Query grammar, MIME fixtures, reply recipients, labels, sorting, pagination, reminder dates, outbox transitions | Every change |
| Storage integration | Migrations, foreign keys, concurrent edits, interrupted writes, restore, reindex and file cleanup | Every persistence change and nightly |
| Provider contract | Duplicate pages, mutations, invalid history, throttling, wake, revoked token, offline edits and ambiguous submission | Every adapter change using fake transport |
| SDK conformance | Run shared event sequences through simulator and packaged worker. Compare effects, errors, ordering and UI schemas. | Every SDK or host change |
| QML component tests | Command enablement, focus, delegate reuse, popovers, selection, settings and resizing | Every desktop change with captured QML warnings |
| End to end | Install, launch, fixture inbox, draft, send, receive, search, Follow-ups, disable, restart, uninstall | Both OS families before merge to release branch |
| Manual platform QA | VoiceOver, Orca, Mac menus, Wayland scaling, native dialogs, notifications, input methods, theme changes | Each release candidate |
| Live integration | Sign-in, revocation, real provider pagination, controlled test-address delivery and sent reconciliation | Explicitly authorized test accounts only, outside ordinary PR CI |

Use deterministic screenshots with fixed clock, locale, font, scale and seed. Draw actual runtime controls. Compare with reviewed platform-specific baselines after the first design review. Treat the PNG references as visual direction. Check contrast, selected and disabled states, hidden overflow, keyboard focus, large fonts, long translations, RTL layout and reduced motion. Test the installed app under a real compositor in addition to headless checks.

### Responsiveness during background work

Apply P10 across the app. When someone switches folders, opens a message or changes a search, respond to the input immediately. Show available local data first and refresh it in place. Preserve focus, selection and scroll position as updates arrive. If data is missing, show progress promptly and let the user move on without waiting for the request.

- Give explicit user requests first use of CPU, disk and network capacity. Run routine sync, indexing and cache cleanup at low priority. Use short batches, yield between them and avoid holding database locks across network requests. Discard stale results when the user changes views.
- Let users continue while a worker serializes writes. Capture each accepted action against its original target. Keep queues bounded, preserve ordering for dependent operations and explain when capacity prevents acceptance. Reconcile each result against the latest local state without overwriting later edits.
- Reuse recent views and previously requested content within bounded memory and encrypted disk caches. Respect per-account retention and offline pins. Under disk pressure, reclaim eligible, refetchable entries least recently used first. Pause optional cache writes before they crowd out drafts or queued changes. Keep on-demand downloads and remote image privacy rules intact.
- Compare the same navigation, scrolling and reading actions with the app idle and during first sync or indexing. Record time to first visible feedback separately from time to usable content. Check cold and warm paths. For cache changes, measure disk growth across repeated use and exercise eviction with a small budget. Verify pinned mail and unsaved work survive.

For repeated actions, also measure the time until the next valid input takes effect. Record provider completion separately. A progress indicator alone cannot demonstrate that the workflow stays usable. Hold the first response open, issue three commands on different targets and reject the middle command. Verify all three inputs take effect before confirmation and only the rejected change rolls back. See the [interaction checks](DESIGN.md#while-work-is-pending) and [test procedure](.agents/skills/plunder-test/SKILL.md#test-responsiveness).

### Initial engineering budgets

Record hardware, OS, display scale and build type. Use a release build with a seeded 100,000-message account and a second small account. Keep a separate 1,000,000-message stress run. These figures are proposed goals, not measurements.

| Measurement | Initial goal | Probe |
| --- | --- | --- |
| Cold launch to cached inbox | p95 ≤ 2 seconds | Process start through first interactive cached list. Record WebEngine initialization separately. |
| Open cached plain-text thread | p95 ≤ 100 ms | Input event through visible content. |
| First local search page | p95 ≤ 250 ms | Query submission through first 50 indexed results. |
| Scroll at 60 Hz | At least 95% of frames within 16.7 ms | Scripted sustained scroll with incoming changes and badges. |
| Idle | Under 1% of one core averaged over five quiet minutes | Measure all processes with polling enabled and no new messages. |
| Plugin recovery | Host remains responsive, hung worker removed within configured deadline | Inject a fixture timeout during send, receive and shutdown. |

Use at least 30 runs for latency checks. Track cold and warm results separately. Establish resident memory, package size and battery baselines with zero, one and five plugins. Investigate any sustained growth across 100 reader open/close cycles. Record the first stable baselines before setting release thresholds.

## 11. Delivery sequence

The owner chose a minimal usable first release. The following sequence is proposed. **Only the relevant parts of each numbered checklist block a release.** Keep privacy, reliability and packaging tests mandatory for every feature shipped. See [REVIEW.md](REVIEW.md) for scope, tradeoffs and evidence.

| Stage | Required work | What can wait |
| --- | --- | --- |
| Before publishing source | Use the approved name Plunder. Settle license text and review bundled assets. | Final artwork and marketing |
| Internal proof | M0 build, M1 fixture inbox, local IPC and safe renderer smoke tests | Full preference parity and plugin demonstration |
| First usable preview | M2 encrypted stores and recovery, M3 basic sync for all three providers, M4 read, organize, compose and send subset, applicable M6 packaging checks | Advanced customization, external automation, AI and third-party plugins |
| Stable v1 | Complete agreed mail features, contacts and invitations, core AI feature set, Follow-ups and reviewed plugin foundation, M6 | Advanced agents, full calendar implementation, advanced productivity integrations |
| Incremental releases | Remaining M2–M5 capabilities, broader integrations and encryption follow-up as scheduled | TUI and semantic search remain design-only until reprioritized |

Start packaging and provider approval work early. Estimate duration after measurements on the target platforms. The exit criteria below describe completed workstreams. They do not force every downstream feature into the preview.

### M0 · Reproducible foundation

- [x] M0.1 Establish repository metadata, [build instructions](README.md#run-the-desktop-preview), [contribution and review guidance](CONTRIBUTING.md), [issue templates](.github/ISSUE_TEMPLATE/) and a [decision log](DECISIONS.md). Preserve all existing files. Use the approved name before creating application IDs or implementation packages.
- [x] M0.2 Inventory toolchains on Omarchy and macOS. Build one QML window from CMake with a Rust-backed CXX-Qt property and one queued async update. The [desktop tests](tests/ui.cpp) cover teardown while an update is pending. See the [platform evidence](MILESTONES.md) for `79fda21`.
- [x] M0.3 Add Cargo formatting, linting, Rust tests, QML lint, SDK tests and TypeScript checking to CI. Keep fixture jobs free of signing and provider credentials. See the [workflow](.github/workflows/release.yml) and [local checks](bin/check) at `e239531`. Platform run evidence remains under M0.2 and M0.4.
- [ ] M0.4 Produce unsigned development artifacts for both systems. Verify Qt plugins, QML resources, WebEngine helpers, fonts and icons on clean machines.
- [x] M0.5 Document [provider setup, controlled tests and distribution requirements](docs/provider-and-release-readiness.md), including the approved name and open license decision.
- [ ] M0.5 Confirm registration ownership and begin provider submissions that require lead time. Record submission and approval separately.

**Exit** A contributor can clone, build, launch and run fixture tests on both desktops using documented commands. Record actual versions and build logs. If CXX-Qt proves unworkable, test a small C++ Qt facade over a narrow Rust API before replacing the UI stack.

### M1 · Installable design and plugin demonstration

Depends on M0. Use the fixture shell for the first review. Complete the plugin demonstration alongside later mail work.

- [ ] M1.1 Create synthetic accounts, fixed clock and inbox fixtures. Implement the fake provider, paged models and command registry.
- [ ] M1.2 Build the three-pane shell, keyboard navigation, tiled layout, platform menus, theme adapter and six core/reference preference flows across Accounts, Appearance, Shortcuts and the three plugin surfaces.
- [x] M1.3 Display safe plain text, a sanitized local HTML fixture and attachment preview. [Frame timings and network-denial results](docs/reader-review.md).
- [x] M1.4 Bundle the reviewed Follow-ups example. Demonstrate real worker-to-host invocation, a message popover, sidebar navigation, agenda and preferences. Keep arbitrary plugin installation off.
- [ ] M1.5 Create preview packages and a screenshot report for all nine reference states. Include keyboard traversal and a recorded list-to-reader-to-list transition.
- [ ] M1.6 Test login startup and opt-out, tray actions and unread counts. Close every window, inject mail, verify the plugin runs and a generic alert appears under lock. Reconnect the UI without duplicate events or workers.

**Exit demonstration** Launch offline, select Maya's email, schedule tomorrow, open Upcoming, return to the message, inject a matching reply and observe completion. Resize to 800 × 1000, switch Omarchy theme, then repeat the navigation on Mac. No live account or Node runtime is needed.

### M2 · Durable offline mail

Depends on M1 models. Storage implementation can begin after M0.

- [x] M2.1 Implement encrypted account stores, migrations, attachment lifecycle and backup recovery for the [sample mailbox](MILESTONES.md#early-m2-work--encrypted-preview-storage).
- [x] M2.2 Seed 100,000 messages, add FTS and paged results, preserve selection across updates and test duplicate IDs across accounts. [Store and desktop checks](docs/paging-review.md).
- [x] M2.3 Add optimistic mutations, undo, draft autosave, an outbox state machine and a [fake transport](README.md#simulate-an-outgoing-message) that can simulate uncertain delivery.
- [x] M2.4 Persist plugin state and event acknowledgments. Test startup reconciliation and [simulated power loss during an encrypted save](crates/store/src/database/tests/plugin_recovery.rs).
- [x] M2.5 Verify retention modes, overlapping offline pins, startup unlock and app locking with the service running.
- [x] M2.6 Test selective and scheduled encrypted backups, cross-platform settings import and opt-in settings sync. Inspect portable files for sensitive fields.
- [x] M2.7 Test local query parsing, private history, parameterized smart folders and background extraction across restarts and cache eviction.

**Exit** Restart at every storage and transport boundary. Demonstrate no silent loss of a confirmed draft, no automatic repeat of an ambiguous send and no duplicated reminder. Publish measured performance baselines.

### M3 · Private read-only provider alpha

The [read-only service alpha](docs/read-only-alpha.md) has synthetic tests. Keep the checklist open until controlled-account verification on both platforms.

Depends on the encrypted storage and recovery subset of M2 and controlled test accounts. Additional M2 features may proceed independently.

- [ ] M3.1 Connect controlled Gmail API, IMAP and JMAP accounts using the appropriate provider sign-in flows and encrypted credential storage. Implement disconnect, reauthorization and scoped account removal.
- [ ] M3.2 Implement latest-page-first and incremental sync, cursor invalidation, content fetch, attachment progress, throttling and wake recovery.
- [ ] M3.3 Verify unified counts, local search, offline reading, body isolation, notifications and per-account status using two controlled accounts.
- [ ] M3.4 Review storage privacy, renderer controls, token handling and diagnostic redaction. Keep write commands disabled for live accounts.
- [ ] M3.5 Test all setup routes, the 90-day initial boundary, full history opt-in, mixed sync modes, polling fallback and overlapping label policies.
- [ ] M3.6 Verify progressive search across providers, late responses, duplicate hits and offline coverage. Confirm local-only searches issue no provider requests.

**Exit** Both platforms read controlled mail offline after a successful sync, recover from revoked access independently and remove one account without disturbing the other.

### M4 · Complete daily mail workflow

Depends on M3.

- [ ] M4.1 Enable approved provider write grants. Wire archive, star, read state, trash, labels, bulk actions and conflict recovery.
- [ ] M4.2 Finish three-format composition, reply all, forwarding, signatures, file handling, draft recovery and undo-send.
- [ ] M4.3 Connect transport and reconciliation for each initial provider. Test controlled deliveries, invalid recipients, uncertain outcomes and plugin guards.
- [ ] M4.4 Finish all core Preferences pages, notification controls, shortcuts, accessibility and recovery surfaces.
- [ ] M4.5 Check remote image exceptions across accounts, tracker suppression, original-link handling, receipt prompts, warning attribution and manual and automatic privacy masking.
- [ ] M4.6 Test identity selection and manual overrides, then switch profiles with an open draft and pending actions. Verify account attribution and independent reconnect behavior.
- [ ] M4.7 Test mixed-provider labels, unified membership, manual threading after resync, category toggles, snooze fallback, smart query parity and profile layouts. Verify Favorites updates on star, archive and unstar without changing pins or sidebar shortcuts.
- [ ] M4.8 Test all conversion directions, Markdown modes, basic rich-text tools, quote placement, spell checking and per-identity defaults. Move drafts between surfaces and restore after restart.
- [ ] M4.9 Verify external editor round trips and provider conflicts, including offline edits, discarded drafts, delayed updates after send and local-only accounts.
- [ ] M4.10 Verify per-account countdowns and Send Now, recipient changes, signature rules, templates, attachment warnings, scheduling fallback and cancellation. Confirm undo triggers no post-send action.
- [ ] M4.11 Test tab and split restoration across windows, palette modes, key sequences, gestures, bulk cancellation and partial undo from activity history.

**Exit** Complete a scripted daily workflow on both release artifacts. Each intended send reaches the test mailbox once in the success scenario. Every failure scenario leaves an understandable state and preserves the user's work.

### M5 · Third-party plugin beta

Can proceed alongside M2–M4 after validating the host boundary. Third-party loading requires the isolation and permission checks for every exposed capability. The mail preview can ship with third-party loading disabled.

- [ ] M5.1 Freeze the versioned manifest and event semantics. Publish migration guidance for the prototype and shared conformance fixtures.
- [ ] M5.2 Implement grants, isolated workers, resource limits, safe mode, crash recovery and removal. Independently verify restrictions on each supported platform.
- [ ] M5.3 Build the CLI, fixtures, guide, coding-agent skill, preview tooling and local archive workflow. Complete the independent authoring exercise.
- [ ] M5.4 Run two plugins concurrently with conflicting shortcuts, multiple accounts and simultaneous events. Test permission upgrades, scope revocation and incompatible packages.
- [ ] M5.5 Port Follow-ups fully to the public SDK. No private callbacks. Include the blank-subject guard as a second complete example.
- [ ] M5.6 Verify denied cross-account actions, redirects to unapproved domains, unexpected command arguments and unauthorized recipients. Test queued sends after revocation and plugin-generated mail loops before enabling each capability.
- [ ] M5.7 Exercise the alias API, optional security findings and bundled privacy dashboard. Verify reporting respects account grants and that disabling the dashboard leaves protections intact.
- [ ] M5.8 Verify scheduled profile switches and notification rules through the bundled automation plugin, including separate preferences and plugin configurations.
- [ ] M5.9 Test Focus notification suppression, private note exclusion from replies and forwards, Waiting for deduplication and saved conditions when a plugin is disabled.
- [ ] M5.10 Exercise snippets, attachment browsing, cloud upload permissions, recurring approvals and custom send actions. Verify that retries cannot send mail twice.
- [ ] M5.11 Verify OCR permissions, unavailable operators, query previews and smart folder triggers without duplicate notifications on replay.
- [ ] M5.12 Verify editor round trips, permission checks for scripts and macros, side-effect-free simulations, provider versus local routing and plugin command removal.

**Exit** A contributor can create, inspect, package, install, use and remove a plugin without rebuilding the application. A failed plugin cannot stop normal receipt or cause a silent send bypass.

### Customization verification

- [ ] Round-trip commented TOML through Preferences, test simultaneous updates, broken includes, invalid values and rollback. Compare effective settings in the GUI and CLI.
- [ ] Verify all five message list layouts, missing plugin fields, theme switching, independent theme snapshots, live preview and undo across tiled and full-size windows.
- [ ] Test selective bundle import with missing dependencies, declined grants and rollback. Verify exports and inspection output contain no credentials or mailbox data.

### External integration verification

- [ ] Compare CLI, IPC, HTTP and MCP behavior against the same fixtures. Verify output formats, denied sends, expired grants, revocation during subscriptions and webhook retry behavior.
- [ ] Test Omarchy with and without its Shell plugin. Verify global search under lock, quick-compose draft continuity, theme changes, profile switching and macOS native controls.
- [ ] Run each coding-agent skill against a clean fixture profile. Keep the future TUI out of implementation scope.

### Mail encryption follow-up · After M4 stabilizes

- [ ] Verify OpenPGP and S/MIME reading, signature checks, signing and sending with controlled test identities. Test missing keys, conflicting recipient preferences and message overrides.
- [ ] Verify independent indexing and plugin access controls. Confirm a plugin with ordinary body access cannot implicitly read decrypted content. Confirm the release target separately.

### Contacts and invitations release gate · Required before M6

- [ ] Test system contact access on both platforms, including denial, revocation, missing services and fallback group editing. Verify autocomplete, linked records, manual unlinking and read-only sources.
- [ ] Exercise invitations, revisions, cancellations and RSVP retries with the calendar plugin absent. Verify the selected account, time zone and duplicate handling.
- [ ] Test SDK contracts with synthetic providers and verify that denied contact access remains denied even when mail access is granted.

### AI release gate · Required before M6

- [ ] Test the shared AI service with fake providers, policy denial, budget exhaustion and no configured model. Verify normal mail workflows remain available.
- [ ] Exercise all summary scopes, partial results and mixed-account restrictions. Verify writing examples stay with the selected identity and generated replies cannot send themselves.
- [ ] Round-trip prompt templates through import and export, test every invocation surface and verify private content stays out of exports.
- [ ] Keep advanced agent execution outside the v1 release gate. Test sensitive-action approval, tool revocation and untrusted message instructions before later agent rollout.

### M6 · Release candidate and v1

- [ ] M6.1 Finish license, provider, signing, source archive, accessibility and privacy reviews. Resolve release-blocking issues.
- [ ] M6.2 Test signed Apple Silicon DMGs and clean Arch-family installs on x86-64 and ARM64. Verify prior-version upgrades, rollback, uninstall, channel isolation, analytics opt-out and operation without an app account.
- [ ] M6.3 Run a seven-day controlled soak including suspend, account expiry, large imports, offline editing, worker failures and restart. Inspect memory, CPU, duplicate sends, sync lag and orphan files.
- [ ] M6.4 Publish release notes, checksums, compatibility matrix, privacy statement, backup guidance and known limitations. Retain a tested rollback build and migration notes.

**Exit** No unresolved data loss, duplicate-send, account isolation, credential exposure, sandbox or installer blockers. Document any deferred features and explicitly identify supported platforms, account types and plugin API versions.

## 12. Distribution and maintenance

- **Naming.** The public name is Plunder. An [unrelated automation project](https://github.com/plunder-app/plunder) shares the name. Verify package, executable, application ID, URL handler and SDK namespace availability before distribution.
- **Licensing.** Original project code uses the [MIT license](LICENSE). Review Qt module licenses, linking, WebEngine and Chromium notices, dependencies, plugin boundaries and asset provenance before distribution. Keep the chosen project license distinct from dependency obligations.
- **Governance and funding.** The maintainer makes final product and architecture decisions. Publish a roadmap, issue and proposal templates, contribution and review guidance, a code of conduct and private security reporting instructions. Keep releases free. Document voluntary donations and sponsorships without requiring payment or an application account.
- **Hosted functionality.** Explain what each optional integration sends and what credentials it needs. Support disconnect and revocation. If an AI endpoint, directory, analytics destination or settings service is offline, keep core mail usable. Mail accounts still authenticate to their own providers.
- **Analytics.** Disable collection and transmission by default on every channel. Before enabling, disclose the anonymous usage and performance fields and destination. Exclude mail content, identifiers, queries, addresses, plugin payloads and raw logs. Test consent withdrawal and discard unsent analytics. Keep disabled until the collection and retention design is reviewed.
- **macOS.** Publish a direct Apple Silicon DMG. Bundle frameworks, QML modules, helpers, worker and resources. Sign nested binaries, notarize, staple and test first launch on a clean Mac. Provide configurable automatic updates with channel selection, artifact verification and recovery from interruption.
- **Arch and Omarchy.** Build native packages for x86-64 and ARM64 using clean target environments. Verify dependencies, desktop entry, icons, optional mailto registration, Wayland launch, upgrade and removal. Test the Omarchy integration separately from generic Arch-family compatibility. Publish architecture-specific support evidence. Use package-manager updates. Other Linux formats and Intel Mac builds are outside the initial matrix.
- **Channels.** Provide stable, beta and nightly releases. Use separate package identities or channel-specific repositories, profile roots, credential namespaces, plugin grants, databases, IPC endpoints and login entries. Never automatically point a test build at stable data. Prevent experimental installations from silently registering a second mail service for the same accounts. Verify each channel on a clean machine and alongside stable.
- **Release automation.** Build stable and beta from reviewed tags and nightly from identified commits. Separate pull-request CI from signing jobs. Generate a software bill of materials, checksums, matching source archive and third-party notices. Rebuild on relevant runtime security updates. Verify artifacts by installation before promoting them.
- **Support.** Provide private vulnerability reporting, redacted bug templates, data export and safe-mode instructions. Record supported SDK majors and deprecation windows. Use explicit migration notes and a prior-compatible backup when rolling back a database upgrade. Do not point older executables at newer writable profiles.

## 13. Decision gates and references

| Deadline | Decision and default | Evidence needed |
| --- | --- | --- |
| Before committing to the bridge | Rust + CXX-Qt + QML | Two packaged builds, async model test, crash-free teardown and accessibility review. |
| Before provider-specific engineering | Gmail API, IMAP and JMAP | Test credentials, submission support, consent scopes and public distribution feasibility. |
| Before real-data beta | Encrypted SQLite, separate credentials and optional app lock | Verify encryption and lock behavior. Test both unlock modes, offline retention and encrypted restore. Resolve key recovery. |
| Before third-party loading | Restricted JS worker with broker | Demonstrated containment on each platform. Hold third-party execution where unavailable. |
| Before distribution | Plunder | Check identifier availability and potential conflicts before registration. |
| Before publishing source | Permissive license and governance | Approve exact license, dependency review and contribution guidance. |
| Before announcing v1 | Supported architectures and package formats | Verified artifacts and recorded M6 evidence for each advertised target. |

### Primary references for implementation

- [CXX-Qt integration](https://kdab.github.io/cxx-qt/book/getting-started/index.html) and [Qt Quick control styling](https://doc.qt.io/qt-6/qtquickcontrols-styles.html) guide the first desktop proof.
- [Qt macOS control style](https://doc.qt.io/qt-6/qtquickcontrols-macos.html) explains platform rendering and customization limitations.
- [Qt WebEngine deployment](https://doc.qt.io/qt-6/qtwebengine-deploying.html), [platform notes](https://doc.qt.io/qt-6/qtwebengine-platform-notes.html) and [license notices](https://doc.qt.io/qt-6/qtwebengine-licensing.html) inform helper packaging, sandbox checks and distribution.
- [Installed application authorization](https://developers.google.com/identity/protocols/oauth2/native-app) and [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes) inform onboarding and provider approval.
- [Gmail synchronization](https://developers.google.com/workspace/gmail/api/guides/sync) and [sending messages](https://developers.google.com/workspace/gmail/api/guides/sending) define provider-specific cursor recovery and MIME submission.
- [Qt distribution obligations](https://www.qt.io/development/open-source-lgpl-obligations) and [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) belong in the release review.

Recheck provider and platform guidance against the pinned release versions at each relevant gate. Record deviations in a short decision document with the problem, options, chosen approach, measurements and rollback path.
