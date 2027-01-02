# Plunder implementation milestones

## Current checkpoint · 31 December 2026

**Desktop notifications and connected mail features**

- A dedicated desktop progress stream includes bounded sender and subject fields from the newest eligible arrival on each page. CLI diagnostics stay counts-only.
- The service sends header previews via Linux D-Bus or macOS notification script input. Account filters, quiet hours, lock checks and one alert per check still apply. The sample arrival includes details too.
- Qt routes notification previews separately from streamed mailbox pages and checks the profile lock and active session before displaying mail.
- Sender and subject default to visible for unlocked profiles, including existing settings files. Preferences can switch back to generic notifications independently of quiet hours.
- Qt checks that preview settings survive a restart and two pages of new mail produce one sender and subject alert.
- Connected manual actions use a distinct bundle approval and a fresh single-message plugin workspace. The worker test runs the reviewed bundle without granting automatic hooks.
- The encrypted mailbox keeps reminder times with their messages through supported IMAP moves. Tests cover matching IDs in two accounts, stale approvals, completion and unified due order.
- More → Follow up offers an hour, a day or a week and lets readers complete reminders. The connected sidebar opens the unified list and the running service handles due alerts.
- The desktop test opens the one-message approval and checks its scope, account generation, message ID and one-hour deadline.
- The guides cover preview preferences, desktop history, local reminder lifetime and manual approval.

**M5.5 · Connected automatic Follow-ups**

- Connected afterSend and afterReceive require a separate bundle approval tied to one account and connection generation.
- The reviewed bundle schedules one recipient at a time and sees only the matching reminder when a reply arrives.
- Desktop status exposes opt-in settings for each connected account. Disabling or changing connection generation removes automatic tracking and leaves manual reminders alone.
- Accepted submissions capture To and Cc recipients once, excluding the sending identities and Bcc. The sender test verifies queueing alone creates no work and disable clears it.
- Sync reads Message-ID, In-Reply-To and References. New replies must match account and contact, be later than acceptance and respect the saved cancellation choice. Initial imports are excluded.
- Send, sync and scheduled checks drain bounded work after commit. A stopped worker leaves work for retry without resending mail. The host resolves the next local morning or selected time.
- The unified list, badge and due timer include automatic reminders. Tests cover worker retry, already-read replies, unrelated mail and keeping a message until both recipients reply.
- Connected Preferences offers an account picker, opt-in review, next-day time and reply cancellation. Disabling asks before automatic reminders are removed.
- Qt exercises keyboard consent and cancellation. The built worker check links an SMTP reminder to the local Sent copy and verifies that later settings changes preserve the original reply rule.
- The guide covers confirmation, matching, per-account consent and test-build prerequisites. Linux Qt checks include Plugin-Pane in Tokyo Night at 1100 × 800 and compact 640 × 480.

**M5.5 · Background reminders and completed history**

- A durable claim covers overdue manual and automatic reminders across accounts in one alert. The same deadline stays claimed through IMAP moves and a new deadline can notify again.
- The desktop service handles a generic reminder event independently of new mail. It carries no sender, account, subject or message ID and stays out of sync activity.
- The service checks deadlines even when sync is manual. Lock, notification preferences and quiet hours defer missed alerts. An attached service replaces the local reminder toast.
- Synthetic service tests exercise disabled alerts, simultaneous mail, coalescing and reopening the encrypted profile without duplicate delivery.
- Completing a reminder stores the deadline and completion time atomically. Rescheduling, disabling and stale duplicate actions create no history. Filing moves preserve records with the local message.
- The final matching reply records one completion in the same transaction as removing the last outstanding recipient. A delayed Sent copy can reconnect by Message-ID.
- Completed history groups by message, newest completion first, with the last deadline, reason and count. A new reminder on the same message keeps the previous history.
- Active and Completed share the connected reader and search. Completed rows show the time and reason, and More → Follow up shows the prior deadline and can set another reminder.
- The Qt fixture switches to Completed by keyboard, opens the original message and returns to Active in a compact window.
- Linux Qt checks passed for connected history and notification preferences. Compared Tokyo Night at 1440 × 1024 and 1100 × 800, plus the compact 640 × 480 list. Connected history uses the existing split reader and groups repeat completions.

**M5.6 · Connected permission checks**

- The host checks the bundled worker fingerprint and exact read, attachment and edit approvals. Cross-account, network and command requests remain denied.
- Saved connected drafts can request Draft Tools review for one account and revision. The worker receives only the subject, To field and body. Recovery copies and pending sends stay out.
- A review may include one selected saved UTF-8 attachment up to 32 KiB. Saving requires an exact proposal token and an expand-template grant. The normal draft transaction preserves recipients and files.
- Synthetic and built-worker checks verify that a review excludes Bcc, preserves saved files and rejects a changed token, account and replay. No send is queued.
- Drafts → More offers one review with optional attachment selection and a separate save decision. The sheet closes on lock and feedback uses a toast.

**M5.7 · Connected identities and privacy**

- Writing can default new drafts to a currently authorized alias for this connection. Reply hints and explicit saved choices take priority. The host also supports exact identity.use checks.
- The desktop report counts each cached message once per category. Opt-out removes consent, replacing the connection invalidates it, and reporting never changes image protection.
- Preferences lets each account show or hide cached message counts for remote images and likely tracking pixels. Report failures use a toast.
- Qt tests preview before save, opt-in counts and selecting a default address. Rust tests cover account boundaries, consent expiry and removed aliases. CTest now runs the built Draft Tools worker.
- Linux Qt previews compared against Tokyo Night Drafts, Privacy and Composing at 1440 × 1024 and 1100 × 800. The additional review sheet fits 640 × 480. The guide includes the synthetic worker check.

**M5.8 · Profile schedules and notification rules**

- Each profile can save or clear one daily local-time launch of another existing profile. Saving after the chosen time schedules tomorrow.
- An atomic checkpoint and shared lock prevent duplicate launches across windows and restarts. Late checks run once after the local time, without replaying previous days. Safe mode suspends launches.
- Desktop checks run every 30 seconds and resume when visible and unmasked after editing or reviewing. The existing launcher leaves drafts and the original window open.
- Preferences → Profiles exposes the destination, local clock, next date and removal action. Profile feedback uses toasts.
- The profile fixture saves and removes a schedule by keyboard and checks invalid clocks, early runs, a second window, missed days and independent profile preferences.
- A local notification rule stores one exact sender address per account generation. Clearing it leaves the existing All, Starred or Off setting intact.
- Sync applies the sender rule before counting eligible notifications or choosing a preview. It parses display names and leaves downloaded messages, badges and reminders intact.
- Notifications accepts a sender address per connected account. Press Enter or Save to change the rule. Clear and save to resume alerts.
- Rust verifies a newer muted message cannot replace another preview, including starred mail. Qt saves the address by keyboard on the selected account.
- Compared Linux Qt Profiles in Light and Notifications in Tokyo Night against the 1100 × 800 references. Daily switch settings appear inline and sender mutes sit alongside the account rules. Plugin integration remains open.

**M5.9 · Focus, private notes and Waiting for**

- Account Focus limits unified views, new mail alerts and reminder claims to the chosen connection. Direct account access stays available. Disabling it restores the original filters and pending deadlines.
- Preferences → Notifications selects Focus independently of alert settings. The unified inbox shows the focused name, badges follow the filter and drafts and pending sends remain visible.
- Preferences → Notifications can narrow a focused account to an exact sender address, a local label or both. Unified folders, badges and reminder claims use the same conditions. Direct account access stays unfiltered. Label Focus silences new arrivals because local labels are assigned after delivery.
- Synthetic checks cover combined conditions, invalid addresses, deferred reminders, sender mutes and smart-folder notifications. The Qt keyboard fixture saves a sender and adds a label. Reviewed Notifications on Linux at 1100 × 800 in Tokyo Night.
- Private notes use an explicit read and revision-checked write inside the encrypted profile. They move with supported IMAP archive and restore operations. Removing the cached header deletes its note.
- More → Private note opens a plain Markdown editor. Saving empty text removes the note. Failed writes leave the text available to copy and show toast feedback.
- Waiting for filters Follow-ups by tracked message, ordered by deadline. Multiple outstanding recipients share one row. The manual flag follows the reminder through moves and is removed on completion.
- Follow-ups has Active, Waiting for and Completed tabs. More → Follow up lets the reader include a manual reminder in Waiting for and complete it from the same reader.
- Synthetic two-account tests cover deferred deadlines, restoration of starred alerts, stale note writes and the absence of notes from search and reply data. Waiting for retains a single entry until the last matching reply.
- The reader keeps dirty note text in the hidden window and blocks accidental close. Tracked reminders carry a Waiting for reply label. Focus selection follows refreshed account state.
- Qt checks keyboard Focus selection, switching tabs, opening and editing a private note, keeping the reader body clean and sending the manual tracking flag.
- Linux Qt compared with the Tokyo Night Notifications and Plugin Workspace references at 1100 × 800 and 1440 × 1024. Connected Follow-ups retains its split reader with three tabs. The compact 640 × 480 list fits all three.
- Each note can track one open or completed task. The task shares the revision check, moves with the note and disappears when the note is removed.
- Local Notes, Tasks and Completed queries return the linked messages through the paged mailbox. Searching them never matches note text.
- More → Private note offers No task, Open task and Completed task. A task-only change uses the same save and unsaved-edit protection as the note.
- The connected Notes sidebar opens All notes, Tasks and Completed tabs. Open the linked message to edit the task or schedule a follow-up.
- Pausing Focus restores all accounts, alerts and reminder eligibility. The encrypted profile keeps the saved account, address and label for resume.
- Pause Focus and Resume Focus keep the saved account selected. Choose All accounts to clear the rule.
- The SDK models paused Focus, exact contacts and local labels. Its replay test preserves sender mutes and suppresses old arrivals after resume.

**M5.10 · Snippets, attachments and recurring mail**

- Each account has up to 32 named snippets. Saving rejects duplicate names and removal checks the displayed text and connection generation.
- The composer can save selected text, insert a snippet at the caret and remove an existing entry. Recipient, subject and account placeholders resolve before insertion.
- Type /name and press Ctrl+Space to replace that command. The shortcut opens the picker if there is no matching command.
- Storage tests exercise account isolation, duplicate creation and removal after a conflicting edit.
- The attachment query matches filename, sender or subject and groups files by message. It uses cached manifests, excludes trash and respects Focus.
- Attachments in the connected sidebar shows cached filenames. Use search or the unread filter, then open a message to download its files on demand.
- Preview requests validate the connection and attachment number, reuse encrypted cached parts and return a static PNG up to 480 × 320. The reader decoder limits previews to 3 MiB and six megapixels.
- Preview opens a keyboard-dismissible sheet for supported images, clears the image on close and leaves Save as available.
- Images and Cached tabs filter linked messages using known image extensions and cached attachment parts. A cached body alone does not qualify.
- The upload broker requires attachment read, network access to the host and a separate grant for the exact HTTPS destination. The tests cover revocation and account changes.
- The built-in WebDAV adapter constructs the destination before transferring any bytes. A confirmed HTTPS PUT requires a new resource, follows no redirects and stores no password. Verified with an injected transport.
- Upload… accepts a WebDAV folder and shows the resolved target. Only Upload once passes credentials and approval to the adapter. A failed transfer prompts a destination check.
- A local series accepts up to four explicit dates. Each occurrence gets its own draft, attachments, Message-ID, guard check and receipt. A bad date rolls back the series and a replay cannot queue it twice.
- Pending identifies each scheduled copy by local send date, account and position in its series.
- Cancel schedule lets the sender keep a series, cancel one copy or return all still-scheduled copies to Drafts. Already claimed and uncertain submissions retain their existing recovery state.
- Schedule send → Repeat daily or weekly lists two to four local times for approval. Plunder fixes the instants at approval and rejects nonexistent local times.
- Confirmed receipts queue an optional label or reminder for the Sent message. A delayed Sent copy waits for sync. Undo drops the action, and retrying the local work never submits mail.
- Preferences → Composing configures a local label or a one-day or one-week reminder. Existing accounts start with no action.
- The menu beside Send lets the sender override the account default for this composition. Every scheduled copy gets the reviewed action.

**M5.11 · Smart folder notifications**

- New unread arrivals can match any saved sender or subject query on the account. The existing arrival ledger prevents replay and simultaneous matches produce one alert.
- Notifications adds Smart folders only. It explains when a missing folder would silence alerts and keeps the existing sender mute and Focus rules.
- Synthetic arrivals cover multiple matches, empty and unread-only rules, missing matches and muted senders.
- Connected search includes known filenames. Use file:proof or type:pdf to narrow the query without fetching remote parts.
- Search and smart folders support from:, subject: and body:. New-mail alerts evaluate sender and subject conditions on headers. Content conditions use the local cache.
- Preview counts matching downloaded messages before saving a folder. Changing the query or unread filter invalidates the displayed preview.
- Per-account grants enable local TXT, Markdown, CSV and log indexing. The encrypted index supports content: searches. Revocation and source eviction remove indexed text.
- Optional Poppler and Tesseract processes use fixed paths and arguments, piped input, bounded output and an eight-second deadline. A synthetic PDF and raster both produced searchable text on Linux.
- Privacy and security shows per-account indexing modes, eligible local files, completed extractions and failures. Retry requeues failed items only. Off clears the encrypted index.
- Linux integration coverage verifies text-only exclusion, PDF and English OCR hits, one result per message and index removal after account reauthorization.
- Mailbox searches and arrival checks can use the same parameterized predicates for downloaded content.
- Unmatched arrivals retain eligible smart folders for 24 hours. Read receipts, removed folders and account changes cancel pending matches.
- Unlocked checks evaluate changed content in batches of 32. The newest eligible header supplies the preview and overlapping matches share one claim.
- Synthetic arrivals cover filename, type, body and extracted text matches, duplicate suppression after cache replacement, expiry and rule removal.
- Notifications and the connected-mail guide explain immediate header alerts and the 24-hour window for local content.

**M5.12 · External editor review, tracking commands and mailbox macros**

- Review edit compares the latest external result with its original in plain text. Restore uses the normal draft checkpoint and is available only while the result still matches.
- The desktop fixture checks picker contents, slash expansion with two fields, restoring the original, another editor round trip and preserving the body after failure.
- Linux Qt compared with Light Compose at 800 × 680, including the connected account selector, snippet picker and comparison sheets. The connected toolbar also includes attachment, spell and editor controls.
- The host registers Studio, Travel and Receipts tracking commands for Follow-ups. Send guards expose no mailbox commands.
- Follow-ups preferences offer a separate Tracking commands switch. The command list follows the active connection and bundled reminder scope.
- Approval checks the current command definition, generation, previous label and reminder. A missing worker rolls back both writes. Tests cover removal, replay and account isolation.
- The Follow up sheet previews label replacement and Waiting for alongside the chosen delay. Only Apply and remind submits the command.
- Qt verifies selecting Travel has no side effects before approval and submits the reviewed local command. Linux capture confirms the full Waiting for switch label is visible.
- Encrypted recordings store a name and ordered actions. Save, rename and removal check the previous definition. Archive must be last and cannot follow snooze.
- Local replay checks the saved definition, message, generation, label and wake time. Tests cover stale edits and removal.
- The recorder captures chosen actions only. Users can name, edit and remove steps and preview the sequence without touching mail.
- More → Macros records and replays against one selected message. The Qt fixture checks that saving does not dispatch an edit.
- Plugin authors can associate a declared message action with an ordered macro. SDK checks and the editor schema restrict available actions and surface package declarations.
- Macros lists declarative commands from the developer plugin library without loading JavaScript. Removed or replaced packages invalidate open reviews.
- Mark read or unread, star or unstar and archive use the existing provider edit path. All steps are checked before replay. An error stops subsequent actions and leaves confirmed changes in place.
- Synthetic IMAP verifies that denied approval leaves labels unchanged, then confirms a reviewed UID STORE and local label. Package tests cover replacement and removal.
- The desktop identifies each step’s destination, disables unavailable actions and requests explicit approval for server changes. Failure feedback warns that earlier steps may have completed.
- SDK tests package, install, list and remove a synthetic command without activating the plugin. The connected-mail and SDK guides document recording, review, permissions and partial failures.
- Local macros check the entire group for duplicate IDs and stale label or snooze state before applying changes.
- Server steps preflight all selected messages and reuse grouped or pooled provider edits. A failed step stops later actions.
- Intermediate server steps retain pooled execution and user activity history without inflating desktop progress.
- A single reversible server action can share one undo token across groups. Multi-step macros reject partial undo tokens.
- Select All carries wake times as well as labels for macro review without loading message text from other pages.
- The disposable [Stalwart harness](docs/local-stalwart.md#benchmark-mailbox-sessions) passed on both protocols with four labels, verified flags, archive and restore per run.
- SDK command reviews expose exact arguments and routes. Simulations require approval, recheck grants between targets and support cancellation. Native script execution remains open.
- Qt previews account, selected count, on-page subjects and action destinations. One account per run, groups of 16, stop between groups and partial-result toasts.
- The Qt fixture holds a 17-message replay open and checks approval, cancellation after 16, partial failure and full completion.
- The [mailbox guide](docs/read-only-alpha.md#record-and-run-a-mailbox-macro) explains selection scope, progress and how to check earlier actions after an interruption.
<!-- mail-features -->

**Linux x86_64 progress.** The [M4 workflow](#m4--synthetic-daily-workflow) and [M5 plugin](#m5--plugin-beta-verification) tables record work on all 23 sections. Both milestones remain open. The sample Work service and SDK share receipt IDs. Connected journal tests still use synthetic consumers. Production delivery to plugins stays disabled.

**Linux verification after the send and worker changes.** The locked Rust workspace suite passed 250 tests with 15 ignored. Five of those tests passed separately, including the two guarded transport exercises, implicit TLS SMTP restart, an IMAP download followed by a cached read and activity search during sync. Formatting, Clippy, TypeScript, all 49 SDK tests, both plugin suites and the design build check passed.

**Qt 6.8.2 on Linux x86_64.** Offscreen checks passed all four two-window `pendingReauthorization` cases alongside `connectedDrafts`, `liveBulk`, `draftFormats`, `externalDraftRecovery` and `liveMailbox`. QML passed. A separate Qt 6.12.1 runtime check passed the four Pending cases, `externalDraftRecovery`, `draftFormats`, `connectedDrafts` and `liveBulk`. Image isolation was skipped because sandboxed Qt WebEngine Quick was unavailable. Compared Light Pending at 1440 × 1024, Compose at 800 × 680 and Markdown split at 1100 × 680 with the design references. At 640 × 480 the held editor keeps Edit draft visible. Pending still places recovery actions in the editor instead of the reference table. The current rich editor still shows source tags and the Markdown editor lacks inline live editing.

**Linux installation check.** The [process tests](tests/apps.test.mjs) now forward desktop diagnostics so Qt warnings cannot fill a pipe and stall background startup. The prior 20 process tests passed in both the build tree and staged installation. The cloud build uses user-local Qt SVG support. The stripped installation environment lacks the system SVG plugin and reports icon decoding warnings. Its PNG capture verifies startup and rendering only. Icon fidelity remains open.

**M4.3 recovery.** Queued and scheduled messages stay held after sender removal. Pending preserves removed sender addresses and refreshes stale rows and identities, and Check Sent recognizes acceptance in another window. Gmail and JMAP loopback tests cover reauthorization during lookup. Obsolete responses cannot confirm delivery or change the new grant’s retry state. Linux tests cover two encrypted connections, a late loopback response and the offscreen desktop fixture. Keep the M3.2 and M0 / M4.5 checks open. See the [session handoff](docs/session-handoff.md) for the next checks. Synthetic Linux runs covered progressive sync, image isolation and [reader latency](docs/reader-review.md#synthetic-reader-latency-on-linux). The [Mac frame probe](docs/reader-review.md#encrypted-reader-frames-on-macos) covers cached reads through Qt. Live download latency and clean-install WebEngine checks remain open. Continue with synthetic mail only.

| Milestone | Current evidence | Still needed |
| --- | --- | --- |
| M0–M1 | Desktop builds, sample mailbox and bundled Follow-ups pilot | Clean-machine packaging and remaining native platform checks |
| M2 | Encrypted preview storage, draft recovery, outbox, backups and local search | Remaining recovery and scale acceptance in [the preview checklist](#m2-through-m4--first-usable-mail-preview) |
| M3 | Synthetic coverage across M3.1–M3.6 | [Controlled account acceptance](docs/read-only-alpha.md#controlled-acceptance-run) on macOS and Linux, plus latency measurements |
| M4 | Connected work across all eleven sections, including the reader and privacy controls below | Provider acceptance, remaining feature gaps and release-artifact demonstrations |
| M5 | [Simulator coverage and a bounded service pilot](#m5--plugin-beta-verification) | Production integrations, containment and independent plugin verification |
| M6 | Release criteria documented | Release candidate and stable v1 remain ahead |

The checkmarks below record individual outcomes. The milestone exit criteria in [PLAN.md](PLAN.md#11-delivery-sequence) remain separate.

## M3 · Private read-only provider alpha

The [read-only alpha](docs/read-only-alpha.md) offers individual accounts and a combined cached desktop view. Manual and scheduled sync, paged headers and offline reading stay isolated from the editable sample inbox. The following work has synthetic coverage. The live exit criteria in [PLAN.md](PLAN.md#m3--private-read-only-provider-alpha) remain open.

- M3.1 adds Gmail desktop OAuth, implicit TLS IMAP and same-origin JMAP bearer setup, scoped disconnect, reauthorization and removal.
- M3.2 adds resumable sync, stale cursor recovery and explicit body and attachment fetches.
- M3.3 adds unified counts, scoped caches, offline reads and new arrival events.
- M3.4 defaults provider access to reads and checks redaction and token destinations. M4 adds separate opt-in write grants.
- M3.5 covers the default 90-day range, all history, label overlap and five-minute automatic sync. Accounts without a saved schedule get the default. While unlocked, the service checks for due mail on startup and after the desktop exits. Quit stops both processes. Manual and custom schedules are preserved.
- M3.6 streams local results before provider IDs and reports partial coverage. Offline searches never open provider sessions.

On macOS arm64, the [Qt tests](tests/ui.cpp) cover account management (fa1aded), scheduled checks (382332e), duplicate IDs and notification coalescing (5b8e25f), scoped reads (4840f0e) and history selection (71d5e07, 3fbd498). The [search tests](crates/providers/live/src/search.rs) exercise delayed synthetic results (93a7027).

- [x] **M3.2 · Offline inbox reading (P03).** Sync queues newly imported inbox bodies for up to seven days from receipt. [Per-account settings](docs/read-only-alpha.md#synchronization) control retention. Synthetic tests cover unread state, foreground reads, archive, deletion, expiry and storage limits.
- [x] **M3.2 · Show mail during sync (P09).** In `0505294`, the [Qt test](tests/ui.cpp) on Omarchy x86-64 holds the next page during first sync, verifies visible headers and selection after insertion, then stops a scheduled sync with an open message. The [provider test](crates/providers/live/src/sync.rs) checks filtered and unified pages across an interrupted import. In `8e99f7e`, the desktop test opens mail during first sync, switches to Starred and back, and cancels downloads and scheduled sync independently. The [encrypted profile test](crates/providers/live/src/lib.rs) verifies concurrent reads and excludes duplicate syncs and account removal. Controlled provider verification remains open.
- [x] **M3.2 · Encrypted cache timing (P10).** The [release probe](docs/reader-review.md#encrypted-reader-timing-on-linux) in `13cb370` measured a median 249 ms to open the profile idle and 258 ms during sync. Looking up an 8 KiB cached body took under 1 ms. In `1b64d84` sync and PDF extraction request lower CPU priority.
- [x] **M3.2 · Reuse the encrypted reader (P10).** In `34230b6` and `f91ab2a`, the desktop reuses one encrypted connection for header pages, filters and message reads. The [synthetic release probe](docs/reader-review.md#encrypted-reader-timing-on-linux) measured a median 0.29 ms for a cached response while idle and 0.55 ms during sync. The desktop test covers reuse, lock, cancellation and failed replies.
- [x] **M3.2 · Unified inbox refresh (P10).** In `d3f2c15` and `14f80c9`, an index supports unified ordering and only IMAP loads all saved flags. [Mac release measurements](docs/reader-review.md#unified-inbox-refresh-timing) on 100,000 headers showed a median 48 ms to return the open message’s page during synthetic sync.
- [ ] **M3.2 follow-up · Slow content downloads.** A user reported that the read-only mailbox appears frozen during long downloads and gives no visible feedback. The delayed synthetic Qt test now covers feedback, cancellation and selection changes. Measure time to first feedback and display for cached and uncached messages on controlled accounts. In `cf0dc0f`, the [100,000-header Mac probe](docs/reader-review.md#encrypted-reader-frames-on-macos) measured 18.6 ms median to a warm cached frame idle and 21.4 ms during sync. The [Fedora ARM64 offscreen probe](docs/reader-review.md#encrypted-reader-frames-on-fedora-arm64) measured 16.2 ms idle and 16.9 ms during sync. In `77eb07e`, [loopback IMAP misses on Mac](docs/reader-review.md#uncached-imap-body-frames-on-apple-silicon) with a 250 ms delay showed progress before every body frame. Median feedback took 8.4 ms idle and 4.6 ms during sync. Repeat with real network stalls and keyring startup on controlled accounts when authorized.

## M4 · Connected mail progress

The [connected account guide](docs/read-only-alpha.md#editing-a-connected-mailbox)
covers opt-in edits, permission downgrade, individual and bulk commands,
encrypted local drafts and recovery. All verification so far uses synthetic
mail. M3 controlled acceptance and the M4 release demonstration remain open.

**M4.1 IMAP Archive and Restore**

- The new archive-only harness reproduces a missing destination on fresh Stalwart 0.15.5 with synthetic mail and no outbound delivery.
- Existing profiles rediscover destinations on sync. A writable account can create a missing special-use Archive on demand when supported, without adopting an ordinary namesake.
- Inbox keys remain compatible. Seven targeted IMAP tests passed, including rejection of overlapping UIDs in the wrong mailbox.
- Archive pages use the configured import window and filters. They skip new-mail notifications and automatic Inbox body downloads.
- A fresh encrypted profile reopen and body fetch succeeded from Archive on disposable Stalwart. The restore command still rejected the archived row.
- The disposable Stalwart test passed Archive, sync, encrypted reopen, body read, star and Move to Inbox. A separate IMAP connection verified folder counts.
- The Stalwart test now checks both destinations before sync and confirms the star and local label survive. An absent or ambiguous mapping leaves discovery to sync.
- The local Stalwart guide and seed helper cover missing Archive roles. Four offline script tests passed. The archive setup command never appends messages.
- The Qt provider fixture passed Archive by click and Move to inbox with E. Stalwart also passed read-only discovery of an external move and restore after enabling edits.
- The connected account guide covers role discovery, filter behavior, immediate moves and sync fallback. Native Stalwart 1.x verification remains open.
<!-- imap-archive -->

**M4.1 Gmail over IMAP**

- A scripted Gmail IMAP server advertised All Mail but no Archive role. Plunder returned no destination even with writable Inbox access.
- Discovery requires X-GM-EXT-1 and one selectable All Mail role. Localized names work. Ordinary IMAP accounts keep the existing Archive path.
- The Gmail Archive scan excludes Inbox, drafts, sent mail, spam and trash. Membership checks use the same filter so an external restore removes the cached archive row.
- A scripted round trip located the same Gmail message under different UIDs, changed only the Inbox label and verified the result without MOVE or EXPUNGE.
- The reader retains the Archive control for Inbox messages while permissions or missing mailbox roles block dispatch. Trash and read-state controls retain their access checks.
- Desktop account status distinguishes a missing Gmail All Mail role from a missing ordinary IMAP archive destination. No provider folder names or credentials are exposed.
- The reader and bulk toolbar explain missing All Mail visibility, read-only access and mixed selections, with a direct Accounts shortcut when applicable.
- A scripted two-message Gmail IMAP batch verifies that each Inbox UID becomes the matching All Mail UID and clears its pending edit.
- Qt tests cover the 800-pixel reader, read-only shortcut behavior, Accounts navigation, missing All Mail guidance and both enabled Archive controls after refresh.
- Documented the upgrade sync, Gmail All Mail visibility and Inbox label behavior. Disposable Stalwart Archive and Restore passed again. Live Gmail verification remains deferred.
- Added a folder-only IMAP discovery command using the sync lock and the current account grant. It skips accounts whose Archive destination is already known.
- Older imap.gmail.com profiles no longer receive generic MOVE guidance. Only advertised server capabilities and roles enable edits.
- The scripted Gmail test now loads pre-upgrade destinations and verifies the existing Inbox row becomes archivable without fetching or editing any message.
- Qt runs folder discovery on the existing background process and refreshes account status when the worker finishes.
- Desktop checks missing IMAP destinations once per connection per window after opening cached mail. Manual sync remains manual and bulk selection defers the background check.
- Removed the entire message strip beneath the toolbar. Account sign-in warnings use the existing feedback toast on status changes.
- Opening mail and selecting messages stay quiet. Invoking a blocked reader or bulk Archive action gives a dismissible toast without issuing any edit.
- Disposable Stalwart verified that background discovery resolves the destination with an empty local cache and leaves the server Inbox intact. Archive and Restore still pass.
- Qt exercises found and hidden All Mail, keyboard and pointer feedback, toast dismissal and unchanged list coordinates. Blocked requests never reach the edit worker.
- The upgrade guide now explains automatic discovery, the manual sync preference and Gmail visibility steps only if needed.
<!-- gmail-imap -->

- M4.1 offers edit access at setup and a direct permission control for existing connections. It adds explicit grants and generation checks, read status, stars, provider-dependent archive and trash, Gmail label IDs, and readback after ambiguous failures. Cross-page selection uses an account-scoped snapshot of up to 5,000 matches and lets users stop after a group. Test against controlled accounts before relying on provider behavior. Desktop bulk edits group selections by account and report partial confirmation. Grouped Undo records confirmed read, star and reversible archive changes in encrypted storage and verifies provider state before reversing. Trash, local labels and IMAP moves remain outside grouped Undo.
- M4.2 adds a separate encrypted draft store for connected accounts, a shared Drafts view with account-scoped opens, editor checkpoints, revision conflicts, Cc and Bcc, and plain-text quotes for reply, reply all and forward. Attachments are copied into encrypted storage and survive loss of the source file. Wide readers open replies inline with expandable quoted text and independent Cc and Bcc controls. Provider draft sync remains open.
- M4.3 and M4.10 support sending for Gmail, JMAP and TLS SMTP after per-account setup. Synthetic tests cover recipient handling, Undo, Pending, restart without automatic dispatch and a lost response. Accepted SMTP copies appear in local Sent with attachments and stay independent of IMAP cursor resets. Optional IMAP filing checks for server copies before uploading. Real delivery and provider-specific filing behavior still need controlled verification.
- M4.4 adds per-account format, Undo delay, missing attachment reminders and one new-message signature. Connected notifications can be muted or limited to starred arrivals per account. Advanced signature rules remain open.
- M4.5 adds address disclosure, reply actions, [isolated HTML rendering](docs/reader-review.md#connected-mail) for connected mail, plain-text fallback and attachment export. The reader supports one-time image approval and independent remote image and tracking pixel switches. Trusted senders, link opening and clean-system WebEngine checks remain open.
- M4.4 adds a retry screen for an unavailable account store. The startup test checks that a failed account lookup keeps sample commands disabled.
- M4.6 lets users choose the connected account before composing. The desktop test saves a checkpoint and reopens the draft under the chosen account. The debug sender supports verified JMAP identity selection persisted with the draft. Preferences can create and switch private profiles without closing the previous window. Gmail and SMTP aliases remain open.
- M4.7 uses connected accounts in the main sidebar, with cached Unified inbox, Starred, Sent, Archive and Trash, unread counts, local labels, local text search and unread filtering. Account smart folders store search text and unread filters in encrypted storage. Local snoozes survive sync and hide mail until the saved wake time without moving provider mail. The sample workspace is a separate session choice. Provider coverage depends on folder sync and role discovery.
- M4.8 adds list toggling for selected lines, keyboard-friendly formatting and posting above or below the quoted message. Check spelling uses AppKit on macOS and optional Enchant 2 on Linux, on demand.
- M4.9 adds an opt-in external body editor over standard streams. Reopening the draft after an adapter failure retains the previous successful edit. The controlled Gmail and JMAP draft-copy action checks the previous provider ID and Message-ID, preserves both versions and reconciles interrupted uploads. Automatic two-way draft sync remains open.
- M4.10 adds one encrypted message template per account with explicit insertion at the cursor and recipient, subject and account substitutions. In the controlled sender, local schedules persist in Pending and run on an eligible provider tick. Provider-side scheduling and conditional templates remain open.
- M4.11 restores connected built-in tabs and right, bottom or hidden reader positions separately from sample layouts. Account-specific tabs reopen in Unified inbox.
- M4.11 shows progress for scheduled and manual sync, with cancellation and a cache reload after stopping. A delayed synthetic poll in `liveMailbox` verifies that the current message remains readable.
- M3.2 follow-up now has cancellation, status and a delayed Qt regression in `liveMailbox`. Measure real fetch latency and background sync contention separately.

### Latest M4 checks · synthetic mail on macOS arm64 unless noted

- [x] **M4.1** · `76d9654` verifies grouped Undo against confirmed provider state. [Bulk workflow tests](tests/ui.cpp) include partial completion and cancellation.
- [x] **M4.3 / M5.1 · Connected acceptance journal.** In `8bb41e6` and `9f638aa`, [afterSend](docs/read-only-alpha.md#connected-acceptance-journal) commits with the receipt, including after **Check Sent**. Synthetic tests cover process exits on both sides of commit, replay and upgrades. A [test consumer](crates/providers/live/src/submission/after_send_tests.rs) verifies ordered replay and independent acknowledgments across accounts and plugins. Plugin delivery remains disabled.
- [x] **M4.3 · Optional IMAP Sent copies.** In `6f57392`, `0c74a78`, `89f6aba` and `bbbd274`, [account approval](docs/read-only-alpha.md#optional-imap-sent-copies) enables filing for future SMTP acceptances. Scripted IMAP and loopback TCP tests cover existing copies, delayed filing, folder and UID validity changes, lost replies, refusal and recovery without a second upload. The default stays off. Other clients’ sent mail and live provider verification remain open.
- [x] **M4.3 / M5.5 · Bundled Subject check.** In `ccd4f68` and `77e321f`, [account approval](docs/read-only-alpha.md#required-subject-check) enables a bounded QuickJS check before queued and scheduled dispatch. The encrypted restart fixture verifies an unavailable check holds mail until explicit editing and resubmission. Mac tests cover cancellation, revocation and preserved drafts. The connected editor already rejects empty subjects. The worker and service also check delayed submissions independently.
- [x] **M4.3 · Final dispatch checks.** In `9e7b8ea`, queued and scheduled mail stays cancelable when access, sender or draft state changes before the dispatch transaction. In `3256ffc`, [SDK tests](sdk/broker.test.mjs) cover replaced grants, new requirements, revision changes, cancellation and replay. Native plugin enforcement remains open under M5.5.
- [x] **M4.3 · Gmail and JMAP transport and recovery.** In `78e0ff2`, [synthetic HTTP tests](docs/read-only-alpha.md#gmail-and-jmap-submission-verification) verify recipients, Bcc handling, Unicode and binary attachment integrity across restart. Definite refusals permit editing. Ambiguous responses remain in Pending until one exact Sent match. Debug and release test builds passed on Apple Silicon. Authorization and real delivery remain open.
- [x] **M4.3 · SMTP transport and recovery.** In `6b73cab`, [loopback TLS tests](docs/read-only-alpha.md#loopback-smtp-verification) cover the envelope, Bcc privacy, Unicode, dot handling, attachment bytes and restart. Authentication failure, one rejected recipient and a temporary refusal of scheduled mail after DATA all allow explicit editing. A lost final reply stays uncertain. In `52d7aca`, simulated IMAP readback requires the exact Message-ID and cannot duplicate the local Sent copy. The test passed on Apple Silicon in debug and release test builds. CI includes it on Mac and both Arch targets.
- [x] **M4.3 · Pending recovery.** In `88f3887`, [connectedDrafts](tests/ui.cpp) checks **Not sent** and **Rejected** through close, reopen, keyboard activation of **Edit draft**, preserved text and an explicit new send. Compared [Pending](design/wireframes/Pending.html) at 1440 × 1024 in Light with Qt 6.12.1 offscreen on macOS arm64. Connected mail uses a list with status previews and recovery in the editor. The reference has a full-width table with inline actions. At 640 × 480 both editor messages fit with the 36 px button and visible focus. Native Cocoa and Wayland remain unverified.
- [x] **M4.5** · `8d9391c` through `65d17d8` add an encrypted HTML alternative, isolated rendering, plain-text fallback and independent HTML refresh. The [reader review](docs/reader-review.md#connected-mail) covers legacy MIME headers and cached mail.
- [x] **M4.5** · `0eaa9df`, `3a7f3b2` and `05284a7` cover scrolling over long HTML, one-time approval, the privacy shortcut and two independent persistent image settings. [Image worker tests](crates/providers/live/src/images.rs) cover destination filtering, decoding limits and likely tracking pixels.
- [x] **M4.9** · `7faec4f` and `11bf873` cover explicit [provider draft copies](crates/providers/live/src/draft_copy.rs) and interrupted uploads in the controlled workflow.
- [x] **M4.11** · `8d11867` adds [bounded feedback](apps/desktop/qml/controls/FeedbackToast.qml) with duplicate counts, error priority and a stable reader layout.
- [x] **M4.5** · On Omarchy x86-64, `78ccfb8` checks [image isolation](docs/reader-review.md#image-isolation-on-linux) across accounts, canceled responses, lock, reopen and a replaced connection. `8caa46c` waits for refreshed headers before reopening smart folders in the connected reader test.
- [x] **M4.5 · Reuse the HTML reader.** The [cached HTML probe](docs/reader-review.md#switching-cached-html-on-linux) checks that keyboard navigation between HTML messages and loading approved images keep one WebEngineView. Closing the reader, locking or opening plain-text-only mail releases it.
- [ ] **M4.5 · Show once images disappear.** The user sometimes sees approved images briefly before they vanish. In `a77287d`, the approved image and document survived reordering and refresh during scheduled sync. In `57cf0f0`, [reactivating the same row](docs/reader-review.md#reader-interaction-checks-on-apple-silicon) no longer tears down the approved document. In `ea88930`, [50 arrivals displaced the message](docs/reader-review.md#keeping-the-open-message-across-pages) without input. The reader now preserves the approved document through the page change and revokes its URLs on removal. Verify any remaining loss without displacement.
- [ ] **M4.5 · Trackpad momentum in HTML mail.** The user reports needing repeated swipes. In `a65131a`, [Newsletter.qml](apps/desktop/qml/Newsletter.qml) coasts on Linux after phased swipes without native momentum for pages that fit within the WebEngine surface. In `0a421ed`, a [synthetic Mac gesture](docs/reader-review.md#reader-interaction-checks-on-apple-silicon) continues into taller documents. Fedora ARM64 offscreen passed the synthetic momentum handoff and the short swipe without momentum. Check long Linux swipes without momentum. Test short and long HTML on physical Mac and Wayland trackpads. A flick should coast smoothly across the transition between the reader and WebEngine, stop on touch and leave mouse-wheel scrolling usable.
- [ ] **M4.5** · The [staged Linux check](docs/reader-review.md#reader-refresh-and-scrolling-on-linux) launched the system WebEngine helper. The [Apple Silicon test bundle](docs/reader-review.md#staged-webengine-on-apple-silicon) in `d114365` passed both connected reader tests with the bundled helper. Check the packaged app on clean installations of all three targets. Trusted sender rules, link confirmation, receipts and warning attribution remain open.
- [x] **M4.9 · Explicit copy conflicts.** In `c53e9f4`, a missing or changed provider copy stays unconfirmed after restart. [Regression tests](crates/providers/live/src/draft_copy.rs) cover late replies after edits or deletion and lookup without duplicate uploads. The desktop offers **Check copy** for an unresolved older revision. On macOS arm64 with Qt 6.12.1 offscreen, `connectedDrafts` verified Close focus, Escape and retained text. Compared with [Drafts](design/wireframes/Drafts.html) at 1440 × 1024 in Light. The connected editor shows a copy review sheet. The wireframe shows a two-version list and comparison banner, which remain open. No matching copy sheet reference exists. Cocoa stopped at window startup.
- [x] **M4.9 · Late updates and local-only drafts.** In `3d55ecf`, an initial save replayed after explicit deletion and restart returns stale. A new draft with the same ID in a different account still works. Clearing a recovery checkpoint leaves an empty editor usable. In `3877ee7`, a simulated acceptance during provider lookup leaves the receipt intact and the draft gone. A local-only account can save without granting copy access.
- [x] **M4.11 · Connected edit history.** In `7c4cbb1`, [provider activity](docs/read-only-alpha.md#connected-edit-history) searches encrypted edit attempts and reversals. Tests cover lost replies, mismatches, partial Undo, automatic read attribution, pagination during inserts, account removal and the 10,000-entry profile limit. On Apple Silicon, the release probe `cargo test --locked --release -p plunder-live latency::activity_search -- --ignored --show-output` searched for the oldest entry 30 times per phase. Rust median / p95 times were 1.37 / 1.43 ms idle and 1.35 / 1.67 ms during two synthetic commits of 50 headers each. This excludes process and keyring startup.
- [ ] **M4.9 / M4.11** · Reconcile inbound provider revisions while preserving both versions. Add desktop history, reversal from the history view and coverage beyond connected edits. Keep automatic provider writes gated.

## M4.3 · Completion checklist

Scope follows [PLAN.md](PLAN.md#m4--complete-daily-mail-workflow). Release builds allow sending after per-account setup. Real provider acceptance remains open.

- [x] Verify the shipped Subject check on connected sends. [Reproduce the supervised checks and loopback transport tests](docs/read-only-alpha.md#m43-verification). Third-party activation remains under M5.
- [ ] Verify controlled Gmail delivery and reconciliation. Deferred while M5.2 proceeds.
- [x] Verify controlled SMTP delivery and IMAP reconciliation on local Stalwart 0.15.5.
- [x] Verify controlled JMAP delivery and reconciliation on local Stalwart 0.15.5.

### Guard and transport evidence

- The reviewed worker receives a frozen subject-only object. Undeclared changes and malformed cancellations fail closed.
- Each approval binds the account connection, reviewed bundle, event and permissions. Missing or changed consent holds the send before subject disclosure.
- Replacing a required approval even on the same connection holds outstanding schedules and rejects late allow decisions.
- The service checks the approval shown by Preferences before disabling the guard. A stale dialog cannot remove a newer approval.
- An encrypted history records up to 100 guard transitions per account. Approval, cancellation, missing consent and worker failure remain distinct.
- The release service self-test runs the same supervised callback used for dispatch. Synthetic allow, cancel and safe mode checks passed.
- Gmail and JMAP loopback tests with the built worker passed acceptance, rejection, lost response and blank subject cancellation before provider contact.
- Loopback SMTP passed cancellation before credential lookup, acceptance, auth and recipient failure, scheduled refusal and lost acknowledgment with simulated IMAP matching.
- The local setup report checks sender, policy, worker and Pending without sending. No controlled profiles were available in the cloud. All three live acceptance rows remain open.
- [Disposable Stalwart](scripts/test-delivery.py) starts private HTTPS, IMAPS and SMTP listeners on loopback with a fresh test CA.
- The harness creates two local example.org accounts with temporary credentials and checks the recipient starts empty via verified IMAPS.
- The [controlled test](crates/providers/live/src/submission/delivery.rs) verifies both TLS logins and connection identities with test-only credentials.
- Both adapters pass the built Subject worker probes, reject malformed recipients and restore the canceled draft without delivery.
- SMTP delivered one matching Message-ID and subject to the separate IMAP inbox. Reopening the encrypted profile found one acceptance event and one local copy.
- Stalwart requires a recognized public suffix for JMAP identities. With example.org served locally, both adapters delivered unique markers exactly once and retained acceptance after restart.
- A second real send per adapter aborts the local receipt transaction. Restart leaves one Pending row, zero acceptance events and no replay. The recipient sees exactly four distinct messages across the four attempts.
- IMAP Check Sent stays uncertain without a copy and reconciles one exact client-filed Sent copy once indexed. [Setup notes](docs/local-stalwart.md#message-id-indexing-for-check-sent) explain the required header index.
- Stalwart returned unrelated JMAP candidates. Check Sent now checks up to 16 complete metadata rows for a single exact match. Ambiguous or incomplete results stay pending. Controlled restart and 139 provider tests passed.
- [Reproduction guide](docs/local-stalwart.md#disposable-delivery-test-on-linux) separates the disposable test from native 1.x setup. Native certificate reuse checks the requested hostname. Ten setup and profile tests passed. Gmail remains open.
<!-- m43-evidence -->

### Recovery backlog

Defer account removal during refresh retry, keyboard focus after recovery and further multi-window permutations. Reopen these during M4.3 only for a demonstrated delivery, authorization or data-loss defect.

<details>
<summary>Completed recovery coverage</summary>

Interrupted subject checks reopen on **Edit draft**. Ambiguous delivery stays read-only with **Check Sent**. Undo requires fresh attachment confirmation. See [send recovery checks](#send-recovery-checks). Pending refreshes retired rows and recognizes existing receipts. A late Gmail match cannot retire the draft after revocation or same-sender reapproval. The uncertain submission and attachment survive encrypted restart. A late 401, 429 or empty result cannot revoke or throttle the replacement account. Status and acceptance share a transaction after login and lookup. The replacement JMAP window requires a new lookup and records one event with the original send generation. Two Qt windows sharing a profile verify that reopening a stale row restores keyboard access to Check Sent after reauthorization. When the old check returns stale, the original text stays read-only until Escape refreshes Pending. A second window can confirm the single receipt while the first waits. Both lists then empty without another send. Opening Pending restores the frozen envelope address even for older drafts without a saved identity. A removed alias cannot be replaced by the default sender at dispatch. Pending shows the original sender, stops the countdown if authorization disappears and focuses Close when delivery is uncertain. Two-window tests restore Check Sent after sender approval and require an explicit keyboard action before reconciliation. The scheduler holds overdue messages missing their approved sender. Restoring the address cannot restart delivery without review. Removing an alias holds its queued, scheduled and checking messages immediately. Other senders and uncertain deliveries keep their states. Desktop tests remove and restore the sender during countdown and scheduling. Undo or cancellation stays focused and Send now stays hidden until review. Encrypted restart tests cover updating and replacing the primary sender during a required check. Restoring the address cannot revive a late approval. A changed alias invalidates its in-flight scheduled check across restart while unrelated primary mail stays queued. After two restarts, explicit edit and requeue produce one acceptance for the reviewed revision. Stale dispatches never reach transport. Reauthorization during JMAP sender verification discards late success, denial and retry instructions across restart. A concurrent alias change stops subsequent identity requests and preserves the newer sender list. SMTP setup checks account ownership after probing and holds the database writer lock while replacing credentials. Synthetic success and failure both stop on reauthorization. A stale sender removal locks the old confirmation and focuses Close. Reopening uses the refreshed account without replaying the request. An obsolete SMTP form clears and disables all four fields. Offscreen tests cover both setup and removal, including keyboard dismissal and reopening. A change to the primary sender or aliases before submit invalidates the review even within one connection. Tokyo Night at 1100 × 800 still uses a sheet for account actions. Cached mail stays available while stale account controls remain disabled after a failed refresh. Refresh accounts receives keyboard focus after closing a stale sheet. Repeated failures keep changes blocked until a successful read. Malformed or duplicate status rows leave the previous account list intact. Checked the retry state in Tokyo Night at 1100 × 800.

</details>

## M4 · Synthetic daily workflow

The sample service never submits to a network provider. The table combines earlier macOS arm64 work with synthetic Linux x86_64 coverage of each [M4 section](PLAN.md#m4--complete-daily-mail-workflow). Controlled provider acceptance, native platform checks and the two release-artifact demonstrations remain open.

| Section | Working sample path and evidence | Remaining work |
| --- | --- | --- |
| M4.1 | 17a4b76 and f9512d4 add atomic account-scoped bulk actions, stale selection rejection and grouped Undo. [Store tests](crates/store/src/database/tests/edits.rs). ccd15a8 refreshes cached flags when provider changes prevent Undo. [IMAP Archive and Restore](docs/local-stalwart.md#imap-archive-and-restore) passed on disposable Stalwart 0.15.5. [Gmail IMAP](docs/read-only-alpha.md#gmail-over-imap) passed scripted label, automatic discovery and Qt toast tests. | Live Gmail IMAP verification, native Stalwart 1.x verification, IMAP bulk Undo and provider conflict verification |
| M4.2 | 3abeeda adds CLI composition with Cc, quoted replies, forwards, signatures and bounded file copies in encrypted drafts. 57ac22e excludes the receiving account’s own aliases from Reply All. | Remaining attachment actions, compact inline replies and full recipient controls |
| M4.3 | [Send checks and verification](#m43--completion-checklist) | [Controlled delivery and reconciliation](docs/read-only-alpha.md#m43-verification) for Gmail, SMTP/IMAP and JMAP |
| M4.4 | 4ef904c and 93e20a1 add profile notification controls and keyboard navigation. 63c72f2 announces draft failures to assistive technology and suppresses announcements while masked or locked. | Remaining account rules and Preferences pages, screen reader and recovery review |
| M4.5 | 05fd582 covers visual masking over drafts and [inert image and URL policy tests](crates/mail/src/privacy.rs). e40995b rejects ambiguous URLs and directional controls in the inert review policy. | OS sharing detection, trusted senders, original-link review, receipt prompts and warning attribution |
| M4.6 | e4f401f checks automatic and explicit account selection and independent encrypted profiles with a checkpoint and pending send. fd51b7d selects a unique reply identity from To and Cc while preserving saved choices. | Cross-profile switching and live reconnect with multiple identities |
| M4.7 | f47daf2 adds local groups, category search, snooze, wake and Favorites across archive and unstar. 1b8d655 checks Favorites against local search across matching message IDs in two accounts and a restart. | Mixed-provider reconciliation, provider snooze, native grouping and category controls |
| M4.8 | 80bdb06 adds three source formats, emphasis, split preview and recovery format persistence. 72cfa75 preserves literal inline delimiters when converting to Markdown. Markdown conversion keeps bullet and decimal markers in plain text, rich source and preview. External editor recovery rejects plausible output after an incomplete input transfer. Light Compose comparisons still show literal rich tags and no inline Markdown mode. Bold and italic toggle off for a selected span or its enclosed text while preserving selection. List toggles preserve paragraph breaks and indentation across a multiline selection. Ctrl+B and Ctrl+I toggle emphasis in an editable rich or Markdown body. Qt tests cover nested italics and Markdown selection. Plain and rich addresses retain their line breaks through Markdown conversion and preview. Conversion escapes literal block markers while keeping inline decimals and hyphens readable. Rich emphasis preserves word boundaries and line breaks without leaking formatting markers into plain text. The Markdown toolbar wraps the selected words and ignores whitespace-only selections. The list tool recognizes Markdown dash, star and plus bullets without adding duplicate markers to existing items. The italic shortcut uses asterisks within a word and removes them on a second press. Markdown previews and conversions use image descriptions without revealing the image path or loading the image. Plain-text conversion retains web destinations once per styled link and omits local paths and URLs containing credentials. Task lists keep checked and unchecked markers in preview, rich and plain text. Converted quotes retain their depth on each hard-broken line. The preview escapes quote markers. Nested Markdown lists now retain their depth in split preview and plain text. Split preview displays Markdown strikethrough while literal rich tags remain escaped. Linux Compose captures still show source tags in rich mode. Inline code now uses fixed-width formatting with escaped contents. Plain conversion keeps the code text. Fenced and indented code retain whitespace in preview. Tabs expand to four spaces. The Compose comparison still shows markup in rich editing. Preview shows HTTP and HTTPS destinations as inert text once per styled link. Local paths and credential-bearing URLs stay hidden. Rich conversion preserves visible web destinations alongside styled labels. The Compose editor still uses source tags. | Full rich and inline Markdown editing, cross-platform spelling review and detachable editors |
| M4.9 | c691ffc tests offline JSON draft exchange, late edits and conflicts after discard or acceptance. 9f8a595 rejects empty decoded external edits. The [Qt recovery test](tests/ui.cpp) reuses a writable fixture to check empty, BOM-only, invalid UTF-8 and embedded NUL output followed by a valid edit. The conflict test waits for the revised header before reopening the draft and checking the older provider copy. JMAP uploads recheck the configured sender or alias after provider preparation. Revocation leaves no copy attempt. Each new mismatch versions the conflict. A delayed match cannot clear a newer mismatch, including repeated conflicts on one revision. A stale publish cannot clear a conflict and upload at once. Both legacy and versioned conflicts require explicit lookup before a new upload. The connectedDrafts revision check now reads the row with QVariant::toMap(). Linux Qt 6.8.2 exposed QJSValue and the Qt 6.12.1 runtime exposed QVariantMap. Both returned revision 5 with the fix. A change of grant during draft preparation or lookup takes precedence over a late offline error. Malformed UTF-16, embedded NUL and oversized input are rejected before starting the external editor. External editor tests cover the 2 MiB output boundary, rejection one byte over and a clean subsequent edit. External edits with CRLF or CR line endings return as LF before comparison and checkpointing. Cancellation and nonzero exit tests discard partial external output and verify a clean retry. Removing a JMAP alias during copy lookup leaves confirmation and conflict state untouched. All nine draft copy tests passed. A sender removed during login stops further provider access. Both successful and failed obsolete probes return stale. Unicode line and paragraph separators from the external editor now use the same newlines as draft checkpoints. | Automatic exchange and two-way provider draft reconciliation |
| M4.10 | e2d5514 and 3815310 cover per-account delays, local schedules, simple templates, attachment checks and [desktop simulation](tests/ui.cpp). 9dc1bf6 checks revised recipients after Undo Send, stale dispatch rejection and one acceptance event. | Provider scheduling, advanced rules, multiple templates and provider checks after recipient changes |
| M4.11 | e5aca8a adds three palette modes, built-in view tabs, reader position restoration, mouse navigation, previews and partial Undo. 5bec655 filters connected activity by original edits or Undo attempts. | Pinned and detachable tabs, independent split views, configurable gestures, remaining background cancellation and desktop activity history |

The [README](README.md#simulate-an-outgoing-message) explains how to try the simulations with fictional mail.

The order below is proposed. The IDs refer to the [engineering checklists](PLAN.md#11-delivery-sequence). The [product decisions](DECISIONS.md) define scope and the [release review](REVIEW.md#preview-checklist) defines the first usable preview. Record the commit, platform and test or artifact for completed work. Leave partial items open.

### Send recovery checks

A second encrypted window can read a confirmed receipt through Check Sent without creating a second event. Wrong revisions, generations, dispatch and Undo stay stale. A loopback Gmail lookup racing another window’s acceptance returns the committed receipt even when the provider still reports no match. Selecting a stale Pending row reloads the page and keeps the editor closed. The desktop closes the uncertain editor and announces an already confirmed acceptance without suggesting another send.

53a69c6 tests preflight holds, invalid Cc, lost replies and receipt reconciliation in the [simulated outbox](crates/store/src/database/tests/outbox.rs). 9e5dbf1 and 1cecceb test ordered afterSend replay, revocation and late acknowledgments across encrypted restarts with synthetic consumers. The Work pilot derives event metadata from the original sample operation and checks it against the SDK. Encrypted recovery tests preserve a failed job’s ID, header and storage across restart and suppress acknowledged replay. The service restart test reconciles in safe mode and drains the pending receipt after restart without resending.

A timed-out broker guard blocks transport until replaced. Queue time counts toward the two-second check and five-second overall budgets. Both web fixtures retain recipients, body and attachment on a missing guard decision and publish only the reviewed revision. An abrupt exit during a guard leaves the message held across restart with its attachment and explicit edit path intact. Two encrypted profile connections verify that a late approval cannot override Undo or reapproval. SMTP timeout coverage verifies no credential lookup and no retry before review.

A provider exit after a held check preserves the recipient and body, stops the countdown and focuses Edit draft after a fresh Pending list response. An interrupted transport reopens read-only with Check Sent focused. The synthetic first lookup stays uncertain and the second confirms acceptance without redispatch. Undo clears the attachment warning override, including a second queue attempt in the same open editor.

## Early M2 work · encrypted preview storage

Commit `c45b8a9` adds a [preview store](crates/store/src/database.rs) that commits the fictional mailbox and draft recovery copies to SQLCipher. Tests on macOS arm64 cover a temporary Keychain credential, abrupt exit, missing or incorrect keys, failed writes, editor loss and a second window. The initial preview used a single snapshot. Linux Secret Service verification, live attachment downloads, provider submission and scheduled backup remain open.

- [x] **M2.1 · Versioned preview migrations and recovery.** Commit `b2c3c00` introduced [schema 2](crates/store/src/database/migrations.rs) to upgrade the three version 1 layouts and recover startup drafts in one transaction. [Encrypted profile tests](crates/store/src/database/tests/upgrades.rs) on macOS arm64 cover interruption, disk exhaustion, rejected profiles, retained Follow-ups state and retry. The isolated Keychain test also passed.
- [x] **M2.1 · Account-scoped message storage.** Commit `4eebba4` introduced [schema 3](crates/store/src/database/records.rs) to split Work and Personal into separate SQLCipher files. Verified overlapping local and provider IDs, unified order, recovery of drafts from both accounts, isolated edits, stale files and interrupted migration on macOS arm64.
- [x] **M2.1 · Attachment lifecycle.** Commit `2c7a853` introduced schema 4 to cache the sample JPEG on explicit CLI fetch. [Encrypted store tests](crates/store/src/database/tests/attachments.rs) on macOS arm64 cover restart, account isolation, failed writes, upgrade rollback and eviction with a pending draft.
- [x] **M2.1 · Backup recovery.** Commit `ad0b090` added [offline backup and restore](README.md#back-up-and-restore-the-sample-mailbox) for the registry and both encrypted accounts. [Recovery tests](crates/store/src/database/tests/backups.rs) on macOS arm64 cover drafts, attachments, paused grants, incomplete archives, incorrect keys and an isolated Keychain round trip.
- [x] **M2.2 · Large mailbox paging.** Commit `5659d3c` added account-scoped header pages in schema 5. [Release measurements](docs/paging-review.md) cover 100,000 Work and 32 Personal messages on macOS arm64. Store and Qt tests cover overlapping IDs and selection across updates.
- [x] **M2.2 · Full-text search.** Commit `f5c346f` introduced encrypted account indexes and merged pages of 50 matching keys in schema 6. [Tests](crates/store/src/database/tests/search.rs) cover duplicate IDs, revision changes, draft edits, literal search terms, missing indexes and [release latency](docs/paging-review.md#encrypted-search) on macOS arm64.
- [x] **M2.2 · Windowed navigation.** Commit `657bce8` added [bounded desktop windows](docs/paging-review.md#desktop-navigation) that keep the selected account and message across scrolling, updates and search. Tested on macOS arm64 with 267 inbox conversations in Qt and 100,032 messages in the store.
- [x] **M2.3 · Optimistic mutations.** Commit `691b2ed` reconciles read, star, label and move actions with service revisions. [Store tests](crates/store/src/database/tests/edits.rs) cover failed writes and restart. [Desktop tests](tests/ui.cpp) exercise concurrent CLI edits and Undo before confirmation.
- [x] **M2.3 · Durable outbox.** Commit `2ff2e03` introduced schema 7 and [encrypted pending simulations](README.md#simulate-an-outgoing-message). [Store tests](crates/store/src/database/tests/outbox.rs) and [CLI checks](tests/apps.test.mjs) on macOS arm64 cover restarts, delayed submission, cancellation, rejection, lost replies, failed local acceptance and backup holds. Live submission and desktop sending remain open.
- [x] **M2.4 · Plugin recovery.** Commit `3222cef` introduced schema 8 to record the bundled Work plugin’s last acknowledgment and retry state. [Encrypted recovery tests](crates/store/src/database/tests/plugin_recovery.rs) on macOS arm64 interrupt writes before and after commit, reopen a hot journal and check for duplicate effects. [Service tests](tests/apps.test.mjs) exercise the simulated send and receive hooks.
- [x] **M2.5 · Retention and offline access.** Commit `5bd1f01`. [Store tests](crates/store/src/database/tests/offline.rs) cover overlap, label changes, eviction, refetch, rollback and search. The password startup and Qt lock tests exercise service availability before and after unlock on macOS arm64.
- [x] **M2.6 · Backups and settings.** Commit `90b4bfe`. [Recovery tests](crates/store/src/database/tests/backups.rs) and [portable TOML tests](crates/store/src/portable.rs) on macOS arm64 cover selection, restart, scheduled slots, conflicting edits and the portable allowlist. Native Linux transfer remains unverified.
- [x] **M2.7 · Local search.** Schema 10 adds [CLI queries and smart folders](README.md#local-queries-and-smart-folders). [Recovery tests](crates/store/src/database/tests/local_search.rs) and [process tests](tests/apps.test.mjs) on macOS arm64 cover private history, prompt binding, background PDF and text extraction, pause, retry, restart and eviction. [Release measurement](docs/paging-review.md#local-expressions) covers 100,032 messages.

## Starting point

Commit `e239531` runs a fictional mailbox shared by the desktop and CLI. The service keeps it in memory until shutdown. The developer CLI scaffolds plugins and runs trusted Node tests. Live accounts, durable mail and isolated plugin execution remain open.

| Evidence at the checkpoint | Coverage |
| --- | --- |
| [CI configuration](.github/workflows/release.yml) and [local checks](bin/check) | `bin/check` passed on Omarchy x86-64 with Rust 1.100.1, Qt 6.12.1, CMake 4.5.1 and Node 26.13.1. |
| [Application tests](tests/apps.test.mjs) and [window tests](tests/ui.cpp) | Local install and launch, shared mailbox, service recovery, draft protection, selection, keyboard navigation and right-to-left layout. |
| [Design comparisons](.agents/skills/plunder-test/SKILL.md#inspect-native-rendering) | Five Linux captures covered the desktop inbox in three palettes and the tiled list and reader. Native macOS behavior and the remaining reference states are open. |

## M0 · Reproducible builds — in progress

- [x] **M0.2 / M0.4 · Automate the installation check.** The [installed application suite](tests/installed.mjs) landed in `acfb94d`. The local Omarchy x86-64 run verified all four installed programs from an empty directory, an offscreen capture and early exit on Quit. The [native shortcut test](tests/ui.cpp) checks service shutdown before fixture cleanup.
- [x] **M0.2 / M0.4 · Record the native build and test matrix.** All three jobs passed at `79fda21`. The platform evidence below includes a separate Omarchy Wayland launch.
- [x] **M0.1 · Finish contributor setup.** The [contributor guide](CONTRIBUTING.md) links the issue, proposal and review templates and [private reporting instructions](SECURITY.md). In a fresh Omarchy x86-64 clone of `79fda21`, `npm ci --ignore-scripts`, `bin/check` and all seven suites in `ctest --preset desktop` passed. With the desktop running offscreen in an isolated profile, the CLI archived and restored message 1. The service survived desktop exit and stopped on request. The checkout stayed clean.
- [x] **M0.5 · Document provider and distribution requirements.** The [readiness checklist](docs/provider-and-release-readiness.md) covers controlled accounts, Gmail consent, IMAP with SMTP, JMAP submission capabilities, package identifiers and signing prerequisites. Fixture jobs use no provider or signing credentials.
- [ ] **M0.4 · Verify development packages on clean systems.** Test unsigned artifacts on all three targets without developer tools or Node. Check Qt plugins, QML, fonts, icons and any required WebEngine helpers.
- [ ] **M0.5 · Start provider registration.** Confirm the owner, domains and consent materials before submitting. Track each approval independently.

**Exit** — A contributor can reproduce the fixture build, launch and tests on both desktops. Record outstanding package limitations by architecture before claiming support.

### Platform evidence · 28 December 2026

[Preview run #1](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588) built `79fda21` on native CPUs. Each job checks its architecture before building. The [installed suite](tests/installed.mjs) stages all four programs, starts the desktop outside the checkout and checks offscreen rendering and Quit. It uses the runner's Qt installation and Node test harness. Use the [installation guide](README.md#verify-an-installation) to reproduce these checks.

| Target | Observed result | Still needed |
| --- | --- | --- |
| Omarchy 4.6.3 x86-64, Hyprland 0.57.2, Qt 6.12.1 | The native launcher opened a tiled 939 × 970 inbox. Setting the desktop ID before Qt startup resolved the duplicate portal registration. The [Wayland check](tests/wayland.sh) verifies registration and capture. The 1440 × 1024 headless Sway capture still matched the earlier Tokyo Night reference. | Verify the eventual native package, upgrades and removal. |
| Arch Linux x86-64 | [Native x86-64 job](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588/job/161872809654) passed `bin/check`, including all five CTest suites, with Qt 6.12.1, Rust 1.101.0, CMake 4.5.2 and Node 26.15.1. Separately, a fresh Arch base container with Qt and fonts ran the staged binaries without Node, Rust, CMake or a C++ compiler. Service startup, CLI listing, shutdown and offscreen rendering worked. | Clean graphical machine with the native package. |
| Arch Linux ARM64 | [Native aarch64 job](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588/job/161872809514) passed `bin/check` in the pinned Omarchy builder, including all five CTest suites, with Qt 6.12.1, Rust 1.101.0, CMake 4.5.2 and Node 26.15.1. | Verify a clean native installation and a Wayland session on ARM64. |
| macOS 26.7.3, Apple Silicon | [Native arm64 job](https://github.com/iwonderdesigns/plunder/actions/runs/52337736588/job/161872809191) passed all seven CTest suites, including the installed app bundle, with Homebrew Qt 6.12.1, Rust 1.100.1, CMake 4.5.1 and Node 24.24.0. | Verify the bundled frameworks on a clean Mac and review a native interactive session. |

## M1 · Internal mailbox demonstration — in progress

Use the existing shell and [local service](docs/decisions/0001-local-service.md). The first two changes below establish the model used by M2.

- [x] **M1.1 · Scope message identity to the account.** Commit `f2d1d4b` uses inbox ID 3 and draft ID 12 in both Work and Personal. On macOS 27.2.1 arm64 with Qt 6.12.1, the [core](crates/core/src/lib.rs), [CLI](tests/apps.test.mjs) and [desktop](tests/ui.cpp) tests verified isolated Archive, Undo and draft edits, ambiguous ID rejection and selection across CLI moves.
- [x] **M1.1 · Page the inbox.** Commit `a5c7e31` adds [eight-row pages and revisioned updates](docs/decisions/0001-local-service.md#requests-and-subscriptions), a fixed sample clock and on-demand details. On macOS 27.2.1 arm64 with Qt 6.12.1, [IPC tests](crates/ipc/src/lib.rs) covered a revision change between pages. The [native tests](tests/ui.cpp) verified that a late Work response cannot replace Personal’s reader, body search leaves headers free of details and a narrow list waits for the reader to open. The preview still collects all fixture headers locally.
- [x] **M1.1 / M1.2 · Share commands across the preview.** Commit `3c15307` connects the [window command registry](apps/desktop/qml/CommandRegistry.qml) to the existing menus, buttons, shortcuts and help sheet. On macOS 27.2.1 arm64 with Qt 6.12.1, [native tests](tests/ui.cpp) checked command IDs, bindings, Undo from the menu and toast, modal focus, empty folders, disconnected state and draft editing.
- [x] **M1.2 / M1.5 · Sample Accounts pane.** Commit `6597e6d` shares names, colors, unified inbox membership and default sender through protocol v4. [Native tests](tests/ui.cpp) exercise a second window with an open draft, CLI listing, narrow layout and right-to-left placement. Compared Prefs-Accounts (Tokyo Night) and Prefs-Accounts-Mac (light) at 1100 × 800 on macOS arm64 with Qt 6.12.1. Preferences still opens as an in-window sheet with a mail icon. Live controls are disabled and Linux rendering remains open.
- [x] **M1.2 / M1.5 · Sample Appearance pane.** Commit `6280fb4` adds [per-window appearance controls](apps/desktop/qml/AppearancePane.qml). Compared Prefs-Appearance at 1100 × 800 in Tokyo Night on macOS arm64 with Qt 6.12.1. The fixed palette selector remains available. Follow Omarchy requires a detected theme. [Native tests](tests/ui.cpp) cover layout switching, selection, reader placement, keyboard focus, narrow windows and system versus live colors. Traditional uses fixed columns and Custom can swap sender and subject. Theme editing, persistence and native Linux review remain open.
- [x] **M1.2 / M1.5 · Sample Shortcuts pane.** Commit `6280fb4` connects [Shortcuts](apps/desktop/qml/ShortcutsPane.qml) to the window command registry. Compared the Prefs-Shortcuts conflict at 1100 × 800 in Tokyo Night on macOS arm64 with Qt 6.12.1. [Native tests](tests/ui.cpp) cover keyboard reassignment, cancellation, sequence prefixes, presets, resets and a 640 × 480 window. Saved bindings and native Linux review remain open.
- [x] **M1.2 · Platform menus.** Commit `c45b8a9` shares window commands with the [Mac menu bar](apps/desktop/qml/MacMenuBar.qml) and [F10 menu](apps/desktop/qml/ApplicationMenu.qml). On macOS arm64 with Qt 6.12.1, [AppKit tests](tests/macmenus.mm) exercised Settings, New message, Close window with unsaved text and Quit. [Offscreen tests](tests/ui.cpp) checked tiled navigation, disconnected state, close versus service shutdown and right-to-left placement. Native Wayland review remains open.
- [x] **M1.2 / M1.5 · Desktop and tiled navigation on Mac.** Commit `43d8d73` includes the [navigation review](docs/navigation-review.md) covering eight window sizes, five design comparisons and a Shift+Tab fix. The [capture script](tests/navigation.mjs) records the scrolled list, reader and return to the same row.
- [ ] **M1.2 / M1.5 · Finish the shell review.** Check native Wayland navigation, assistive technology, text scaling and translations. Capture the remaining reference states as their screens land.
- [x] **M1.3 · Offline fixture reader.** The [reader review](docs/reader-review.md) for `43d8d73` records plain text, a restricted newsletter sheet, the sample attachment preview, frame timings and zero loopback connections on macOS. Native Linux checks and general HTML isolation remain open.
- [x] **M1.6 · Close, receive, reopen and quit on Mac.** Commit `a81c520` added the [background delivery check](docs/decisions/0001-local-service.md#background-delivery-check) that verified the same service PID, zero subscriptions after client exit, one reply after replay, one subscription on reopen and shutdown on Quit. Tested with native AppKit menus and offscreen Qt.
- [x] **M1.6 · Menu bar counts and quick actions.** Commit `52dd504` and the [status item review](docs/decisions/0001-local-service.md#native-status-item) cover native Mac registration, hidden-window updates, duplicate launches, disconnected state and offscreen operation without a tray.
- [x] **M1.6 · Login startup and opt-out.** Commit `d615199` added [General preferences](README.md#start-at-login) to control per-user startup. Tests cover both registration formats in temporary directories, a hidden desktop and service-only startup.
- [x] **M1.6 · Generic new mail alerts.** Commit `57b4a31` added [service tests](apps/server/src/main.rs) that verify one alert on macOS after a headless delivery and silence on failure and replay. Both platform commands use generic text.
- [x] **M1.6 · Manual Mac desktop lock.** Commit `420d525` and the [lock check](docs/decisions/0001-local-service.md#manual-desktop-lock) cover native menus and the Qt lock screen with simulated authentication results, hidden delivery, draft continuity and locked relaunch.
- [x] **M1.6 · Linux password unlock.** Commit `86c2090` and the [Linux PAM check](docs/decisions/0001-local-service.md#linux-password-unlock) exercised the lock window with a disposable non-root account on Fedora 45 under headless Weston. The Qt regression test uses a fake verifier.
- [x] **M1.6 · Configurable automatic locking.** Commit `15e35f0` and [Privacy preferences and lock triggers](docs/decisions/0001-local-service.md#automatic-locking) cover idle input, simulated Mac workspace notifications and a private Linux session bus.
- [x] **M1.4 / M1.6 · Bundled Follow-ups worker.** Commit `4b13dd0` adds [Work-only delivery](docs/decisions/0001-local-service.md#follow-ups-delivery), verified on macOS with no desktop and with a locked draft. Replay produced one completion.
- [x] **M1.4 · Follow-ups message action.** Commit `ec4214c` adds the [reader popover](apps/desktop/qml/ReminderPopover.qml) for Winter field notes. Compared Plugin-Action at 1440 × 1024 in Tokyo Night on macOS. Verified keyboard scheduling, custom time, optional reply cancellation and live revocation.
- [x] **M1.4 · Follow-ups sidebar and agenda.** Commit `c47cd7c` adds the [workspace](apps/desktop/qml/FollowUpAgenda.qml) with the saved Work reminder, host preview and actions. Compared Plugin-Workspace at 1440 × 1024 in Tokyo Night on macOS. Checked drawer navigation, filtering, completion, rescheduling and revocation.
- [x] **M1.4 · Follow-ups preferences.** Commit `f3b53e4` adds the [Follow-ups pane](apps/desktop/qml/FollowUpPane.qml) for the Work grant, five persistent settings and separate reminder removal. Compared Plugin-Pane at 1100 × 800 in Tokyo Night on macOS. Automatic reminders await a send path.
- [ ] **M1.6 · Finish background integration.** Check physical lock and sleep events, full Omarchy unlock, live Mac unlock, native alert presentation under lock, real login sessions and native Wayland lifecycle checks.

**Internal proof** — Launch an installed fixture build, open a message, switch to tiled mode, close the window and reconnect to the same mailbox. Verify that reading the fixture made no unexpected network requests. Complete the M1.4 Follow-ups demonstration with the M5 worker below. It can proceed alongside mail development.

## M2 through M4 · First usable mail preview

Each row describes the subset needed for the preview. Keep the remaining [engineering tasks](PLAN.md#11-delivery-sequence) open even after the preview ships.

| Milestone and prerequisite | Changes in order | Evidence to advance |
| --- | --- | --- |
| **M2 · Durable offline mail** after M0 and the M1 models | Prototype encrypted SQLite and OS credential access. Add per-account migrations, protected files, draft autosave, a durable outbox, backup and restore. Add local search and on-demand content caching. | Interrupt saves, migrations and submission. Recover confirmed drafts and attachments after restart. Check database side files, indexes and backups for plaintext. Measure paging and search with 100,000 headers. |
| **M3 · Read-only provider alpha** after M2 recovery and M1 reader checks | Run one provider contract suite against the fake adapter, Gmail API, IMAP and JMAP. Add sign-in, newest-page-first sync, a configurable 90-day default header import, on-demand bodies and attachments, and revocation. Leave write grants disabled for this read-only acceptance run. | Test each adapter and a mixed two-account profile. Read cached mail offline, recover an invalid cursor and remove one account without disturbing the other. A local-only search issues no provider request. |
| **M4 · Read, organize and send** after M3 | Enable scoped writes, archive and Undo, rich-text compose and reply, attachments, offline drafts and a 10-second Undo Send default. Connect Gmail submission, SMTP and supported JMAP submission. | Send to a controlled mailbox once. Cancel before submission and observe no delivery. Interrupt after submission and verify that an uncertain result requires reconciliation before retry. |
| **Preview release · applicable M6 checks** after the M4 subset | Prepare a signed, notarized Apple Silicon DMG and native Arch-family packages for x86-64 and ARM64. Test clean install, upgrade, rollback and removal. | Complete the [preview checklist](REVIEW.md#preview-checklist) across the target matrix. Mail works without AI, third-party plugins or a Plunder account. Document limitations by provider and platform. |

## M5 · Plugin beta verification

**M5.2 permission broker and platform checks**

- The [host policy](crates/plugin-host/src/lib.rs) denies cross-plugin operations. Reminder edits need storage alone and the send check receives only the subject.
- The broker checks the selected account, connection generation, bundle fingerprint and callback before granting capabilities. Tests reject stale scopes and Personal access by Follow-ups.
- Subject checks use the shared broker before projection and retain the transactional approval check at dispatch. All 47 regular submission tests passed.
- Schema 11 pins legacy Work approval to the reviewed Follow-ups bundle. Changed scopes keep reminders dormant until reapproval. Backup restore omits active approval. All 61 regular store tests passed.
- A stale scope blocks new events, retries and late effects. A restart test confirms that only the original queued event remains after reapproval. All 62 regular store tests passed.
- The Work consumer uses the trusted grant from encrypted storage. Forged header fields cannot substitute for approval and edits omit mail. The broker and all 36 service tests passed.
- A restart test proves stale settings cannot release dormant mail, explicit removal clears the queue and a new installation rejects the old acknowledgment. All 63 regular store tests passed.
- The original macOS pilot used a deprecated named profile. [ADR 0004](docs/decisions/0004-macos-workers.md) replaces that implementation with a signed App Sandbox helper. The results below describe the original pilot.
- The native macOS test checks file and loopback socket access before and after confinement and verifies parent access. Its Apple Silicon object compiled. Linux ARM64 policy and probe code passed a target check.
- The [broker guide](crates/plugin-host/README.md) describes the two reviewed integrations and reapproval rules. Other grant types and independently verified platform containment remain open.
- [Desktop preview on 5b8c54a](https://github.com/iwonderdesigns/plunder/actions/runs/52841795099) passed on Arch Linux x86_64, Arch Linux ARM64 and macOS Apple Silicon. Native CI covers the reviewed pilots. Independent confinement review remains open.
- [Extended policy](crates/plugin-host/src/policy.rs) checks plugin, artifact, account and generation. Draft read, per-action edits, attachment reads and decrypted access require separate grants. The bundled pilots cannot opt in.
- Network policy accepts exact approved DNS names over HTTPS. Tests reject credentials, nonstandard ports, IP literals, wildcard grants and off-scope intermediate hops.
- Command checks compare absolute paths and ordered arguments without shell parsing. Relative names, traversal, extra or merged arguments are denied.
- Mail policy checks every To, Cc and Bcc address against explicit approval. It denies empty or duplicate envelopes, loops and excessive ancestry. No transport is invoked.
- The broker checks the frozen envelope against the final one, consumes each reservation once and invalidates it on revoke or replacement. Seven policy and pilot tests passed.
- The supervisor waits for child readiness under the same timeout before writing input. Missing or invalid startup responses keep the request pipe untouched. The release protocol for standalone checks is unchanged.
- The developer CLI runs JSON permission scenarios locally and reports expected and actual outcomes. No mail profile, network access, external command or plugin activation is needed.
- The CLI exports an [11-check scenario](sdk/permission-checks.json) with --example. A process test covers positive and negative decisions, failed expectations and missing consent.
- [Permission testing](sdk/README.md#check-plugin-permissions) is available to authors. Remaining platform review stays in the activation backlog. Additional permissions have no production executors yet.
- Draft Tools expands subject, recipient and text file placeholders and reports missing inputs. The compiled worker and two JavaScript tests passed.
- The new plunder draft-review command authorizes one draft read and shows the proposed body and missing fields without changing the draft. A disposable profile exercised the compiled worker.
- Draft Tools can save an approved expansion with --apply. The existing import transaction preserves other fields and rejects a changed draft. A live sample run saved once and rejected a stale token.
- The --file option grants access to one saved UTF-8 attachment for the file placeholder. A sample run inserted the selected text without reading a filesystem path in the worker.
- A fresh review of the saved draft approves the displayed To and Cc for one cancellable sample outbox simulation.
- The CLI walkthrough and process test cover file selection, edits, fresh To and Cc review, simulation and cancellation.
<!-- m52-broker -->

**M5.3 plugin authoring**

- Native Draft Tools preview runs the built-in example or a JSON fixture without opening a mailbox.
- Preview --watch reruns on edits to scaffold files or a Draft Tools fixture, including after a failed preview.
- Process tests verify native fixture results and a changing source digest without executing the scaffold.
- The SDK and coding-agent guide link the fixture exercise to saved draft review and describe the scope of reloads.
- Package --executable emits a self-contained .plunder-plugin and separate source and archive digests.
- Inspect returns executable permissions, events, actions, views, preferences and checksums without loading the plugin.
- Install requires the executable SHA-256 and stores one version per plugin ID under the developer home without service activation.
- List reports installed contributions and digests. Remove deletes the selected developer copy while preserving the original archive.
- Process tests rebuild a scaffold byte for byte and check checksum rejection, duplicate installation and independent removal.
- Preview --installed runs trusted plugin lifecycle callbacks and reports activated settings, actions and views in a fresh QuickJS runtime.
- Fixture callbacks run with temporary storage, settings and synthetic headers. Preview reports resulting view rows and beforeSend decisions.
- Preview --native compiles SDK source in memory. Watch mode refreshes native previews on code, package and fixture saves.
- An authored send hook reloads and matches the installed preview. Follow-ups exercises action results and storage reset.
- The SDK guide and coding-agent skill cover the local author walkthrough, archive pins and native preview scope.
- Native reports include the display name, permission list, preference controls, sidebar metadata and synthetic header for Qt captures.
- Qt draws synthetic access reviews offscreen before any profile, tray or service initialization.
- Preference captures show active toggles, time fields and cancellation text in the host theme.
- Each active view gets a header-only workspace pair, with the 232 px navigation rail collapsed at tiled width.
- Action previews use the authored icon, label and checkbox in a 320 px host popover over synthetic headers.
- Use --capture DIR before --watch to refresh PNGs and list output paths in the native report.
- Process tests check 12 Follow-ups images, PNG geometry and distinct populated and empty workspaces.
- The repeatable guard exercise scaffolds, checks transport and opt-out, reloads, captures permission review and verifies the installed package using public APIs.
- The sidebar rehearsal uses only mail.headers. Simulator tests, live reload, Qt empty and populated states and installed preview passed without private host APIs.
- The SDK guide includes the two tasks and capture instructions. Both generated entries passed strict type checking. An independent new contributor still needs to record their result.
<!-- m53-author -->

**M5.4 concurrent plugins**

- The explicit Check operation runs two supervised workers against one sample revision. Only the subject goes to the guard.
- Draft-review --check reports the guard decision and Draft Tools result without changing the draft or sending mail.
- Two CLI clients check Work and Personal drafts together. Opposite decisions stay with their drafts and approval tokens cannot cross accounts.
- The bridge exposes service availability and queues both checks off the UI thread. Safe mode suppresses registration.
- The Work reminder action uses the window command registry, shortcut help and conflict editor. Removing its grant unregisters the shortcut.
- Check draft opens a read-only review of the current revision through Ctrl+Shift+D or the draft header. Both commands support shortcut reassignment.
- Plugin upgrade compares the installed and proposed archives. A newer compatible package requires both digests and explicit approval for expanded access.
- The installed CLI suite verifies reviewed upgrades, removed grants, rejection of a stale installation digest and preservation of the working package on host incompatibility.
- The Qt test reassigns a conflicting shortcut, checks Work and Personal drafts by keyboard and pointer, and verifies command removal on scope revocation.
- The mail guide covers plugin shortcuts and the SDK guide covers upgrade review. Live-provider concurrency remains unverified.
<!-- m54-concurrent -->

**M5.5 SDK service integration and send guards**

- Subject placeholders cancels double-brace templates independently of blank-subject policy. Its SDK tests cover enabled, disabled and transport behavior.
- The host registry preserves Subject check scope keys and tests that identical permissions cannot share approvals.
- Follow-ups and Subject check validate bundled manifests and invoke declared SDK hooks through one adapter. All 37 server tests passed.
- Plunderd --check-send-guards verifies both workers independently using opposing synthetic subject decisions.
- Provider dispatch resolves callbacks by plugin ID. Non-dispatch commands start with an empty registry. All 47 default submission tests passed.
- Queued and scheduled claims check every required approval before disclosure and again before transport. Any cancellation, unavailable guard or stale grant prevents delivery.
- Provider status lists sendGuards for each account. Manage send-guard pins changes to the connection and individual approval while retaining legacy subject-check commands.
- Readiness probes all required guards with synthetic subjects. Account status reports the latest revision and outcome for each current approval without mail content.
- Built-worker tests passed for synthetic dispatch, loopback SMTP and simulated Gmail and JMAP, including encrypted profile reopen. Revoking a guard mid-check prevents further disclosure.
- The controlled sending guide explains per-account CLI approval, the two-guard probe, decision reporting and explicit recovery for held revisions.
<!-- m55-guards -->

**M5.5 account-scoped Follow-ups**

- The host requires distinct Work and Personal approvals for the same reviewed bundle. All nine host tests passed.
- Schema 12 keeps the Work journal and settings, seeds independent Personal defaults and suspends active grants during restore.
- Approvals, stale scope recovery, preferences and clearing target one account. The portable Work settings import leaves Personal defaults intact.
- The journal freezes the originating account and settings. Paused queues and acknowledgements are independent. All 63 active store tests passed.
- Sample headers use the originating mailbox and selected thread. The Winter field notes reply still maps to Work thread 1.
- Worker checks cover Personal scheduling, outgoing receipts, mismatched storage and unmapped provider events. All 38 server tests passed.
- The CLI enables, configures, schedules, lists and revokes reminders separately for Work and Personal. Status exposes times and thread keys without contact details.
- Encrypted profile tests confirm Personal can drain while Work is paused, and a restored queue waits for its own approval. All 65 active store tests passed.
- Process tests schedule matching IDs at different times and verify one Personal reminder after repeated acceptance checks. Revoking Personal leaves Work unchanged.
- The sample guide covers Personal setup, scheduling, receipt handling and revocation. Desktop account selection and additional agenda threads are covered below.
- Agenda snapshots now expose every mapped sample thread with an account-specific version, without exposing private plugin contact IDs. Older clients retain their original Work row.
- Edits use the selected journal snapshot and row instead of always targeting Work thread 1. Legacy queued edits remain readable. All 21 focused service tests passed.
- New account-aware IPC operations preserve Work compatibility. Clearing or disabling Personal now cancels only the Personal worker.
- Subscribers receive time-ordered rows from enabled, unpaused account sidebars. Existing Work-only protocol fields remain available for older desktops.
- Paged profiles can request bounded agenda previews across folders. The encrypted paging test verifies matching numeric IDs stay distinct across accounts and no bodies cross the window.
- Preferences now selects Work or Personal and scopes permission review, retry, defaults, clearing and revocation to that account.
- Reader actions and shortcuts use the selected message’s own account grant and defaults, independently of the account selected in Preferences.
- The combined agenda counts reminders by due date, filters by account, subject or sender, and opens the selected message in its own mailbox. Completion and rescheduling use the selected row.
- The workspace shows each conversation with its time and account. Tests cover Personal approval, scheduling, opening and completing matching numeric IDs, stale edits and simulated sent reminders.
- Documented the combined sample agenda, per-account grant lifecycle, selected message routing and reminder edit versions. Manual connected reminders are covered in the current checkpoint.
<!-- m55-accounts -->

**M5.2 Linux worker isolation**

- Both worker modes bypass the service runtime and its reactor descriptors. The worker flag test passed.
- Linux children install a [seccomp allowlist](apps/server/src/plugin_worker/linux.rs) before reading input. Setup errors stop the callback. Both Subject decisions passed on x86_64.
- Only reads from stdin and writes to stdout are allowed. Both built callbacks passed with the descriptor filters.
- The Linux filter limits mmap to private anonymous memory and rejects PROT_EXEC in mmap and mprotect. Both callbacks still run.
- Linux applies a 256 MiB total virtual address ceiling alongside the 64 MiB JS heap cap. The subprocess limit test and both callbacks passed.
- An isolated native child confirms EPERM for filesystem metadata and opens, chdir, Unix and TCP sockets and a signal permission check with resource limits unchanged.
- Previously usable file descriptors, stderr and reversed stdin and stdout operations returned EPERM after confinement. The permitted stdout marker still reached the parent.
- The kernel accepted private writable memory and a read-only transition. Shared mappings, executable allocations and executable permission changes failed with EPERM.
- The [process suite](tests/apps.test.mjs) checks for a filter beyond the inherited count before supplying either job, then verifies successful replies. The debug binaries passed locally.
- [Worker verification guide](crates/plugin-worker/README.md) records the Linux policy and failure behavior. Third-party loading remains disabled pending the broker and platform verification.
<!-- m52-linux -->


The reviewed Follow-ups bundle runs in the sample service. Controlled sending supports the bundled Subject check with separate account approval. The [developer CLI](sdk/README.md#local-source-review)
can inspect source archives. The [trusted simulator](sdk/simulator.mts) runs separately.
Scenario modules under sdk exercise proposed policies with synthetic inputs and caller-owned
checkpoints. They do not persist user data or grant capabilities to installed plugins.

| Section | Verified path | Still needed before release |
| --- | --- | --- |
| M5.1 | [Static v1 schema](sdk/manifest.schema.json), adapter, migration guide, shared event cases and connected acceptance journal. 683c553 adds simulator event IDs shared across observers and stable on receipt replay. [Shared fixtures](sdk/conformance.json) distinguish incoming and outgoing IDs for the same message. Simulator acknowledgments require successful callback completion under the current grant. | Production event envelopes, authorized delivery, acknowledgements and compatibility review |
| M5.2 | [Account-scoped sample service](apps/server/src/follow_ups.rs), fresh bounded QuickJS child, safe mode, encrypted retries and revocation. 7017ef1 snapshots approved permissions and hooks in the simulator. The store distinguishes a committed acknowledgment from a stale result so discarded replies do not wake clients. Stored Work rows are checked before dispatch and again before commit. Safe-mode revocation discards a pending receipt even after a new grant and repeated reconciliation. [Worker limits](apps/server/src/plugin_worker.rs) and cancellation tests are detailed below. Worker children set hard zero core and file-size limits and Linux evaluation threads set no_new_privs. Subprocess tests check parent limits stay unchanged. The Follow-ups worker rejects extra header fields, malformed recipients and cross-account rows before activation. Work storage rejects duplicate reminder IDs, extra fields and mismatched thread or contact identity on both sides of the worker. Fresh worker tests check typed preferences, action arguments and exact receipt fields before activation. Linux workers disable dumpability before reading input, including systems using piped core collectors. Linux children lower the file descriptor limit to zero after startup. File open and socket pair probes fail while the existing callback pipes work. A single enum binds worker flags to bundled scripts and excludes other service commands and extra arguments. QuickJS contexts omit promises, proxies, typed arrays, weak references and performance timers. Only Follow-ups gets dates and regular expressions. The supervisor reaps children after rejected output or pipe errors before returning to its caller. Workers enforce a one-second CPU ceiling while preserving stricter inherited limits. Linux workers set both process-count limits to zero. Privileged processes remain exempt under Linux rules. The subject worker and its parent enforce a six-byte decision limit. Oversized output fails without waiting for EOF. The service rejects unknown settings, malformed toggles and invalid reminder defaults before passing a job to QuickJS. Reminder and edit payloads must match their exact fields, operation and supported date range before dispatch. The broker rejects unrepresentable calendar dates in stored reminders and worker replies while allowing past reminders. Persisted reminders must fit the 64 KiB worker reply budget before dispatch. Boundary tests cover the exact limit and one extra byte. Subject checks reject combined permissions, nested events and unreviewed manifest versions. Follow-ups checks both callbacks and their exact permission list against the reviewed version. All 32 server tests passed. The child and parent accept only allow or cancel. Empty, padded, mixed-case and NUL-bearing decisions fail closed. Follow-ups rejects unexpected top-level fields and incomplete callback requests. All 33 server tests passed. The standalone worker applies the same reminder integrity and reply size checks as the service before running a callback. The worker rejects invalid reminder results before writing to stdout. Process tests cover dates outside the four-digit calendar. Draft Tools uses draft read, selected attachment read, reviewed write and sample send grants. | Production integration of additional grants. Platform backlog includes replacing the deprecated macOS profile and independent verification before third-party loading |
| M5.3 | Scaffold, static check, contribution list, deterministic source archive and checksum inspection. ebd9070 checks entry and test syntax without executing either module. Inspection caps reads at the checked size plus one byte and rejects malformed UTF-8 and unpaired surrogates before preview or packaging. The inspect command accepts a separately reviewed SHA-256 and rejects a mismatched or malformed digest. The --compare-to option validates both archives, rejects different plugin IDs and reports added and removed permissions and events without executing either plugin. Archive comparisons identify changed files even if the version stays the same and keep source text out of the report. Source review reports added and removed message actions, views and settings, plus changed preference definitions. Archive comparisons accept a reviewed baseline digest and reject substituted source before printing a diff. Comparison output distinguishes upgrades, downgrades and same-version changes. Reviewers can pin the new and baseline digests together. Neither archive can be substituted without failing the check. Comparisons flag author, entry, minimum host, name and translation changes without printing untrusted metadata values. Malformed archive, manifest and TypeScript diagnostics identify the failed input without quoting its source. Static source review reports each UTF-8 file digest separately from the archive pin. Packaging can require a reviewed digest and refuses changed inputs before creating the archive. Archive comparisons report added, removed and changed locales without printing translation text. Inspection rejects nested input, combined field names and missing file objects before serialization. The CLI can preview archived actions, views and preferences after digest verification without extracting or executing the plugin. Directory checks and previews accept a reviewed SHA-256 digest and reject changed files before reporting metadata. Directory check and preview compare against a pinned baseline archive. A synthetic update produced the same changes before and after packaging. Directory and archive previews list sorted translation keys by locale without emitting translation values. Source comparisons report added, removed and changed translation keys by locale. Unchanged translations are omitted. Source comparisons identify which preference labels, types and defaults changed without printing their values. Directory and archive comparisons flag relative order changes among retained permissions, events, message actions and views. Native Draft Tools fixture preview and static directory preview refresh on save. Executable packages install into the developer library. QuickJS loads trusted source or installed callbacks with fixture and code reload. Qt desktop and tiled captures and both [authoring rehearsals](sdk/README.md#new-contributor-exercise) pass locally. | Independent contributor validation deferred by request. Production activation depends on M5.2 |
| M5.4 | [Concurrent sessions](sdk/broker.test.mjs), conflicting shortcuts, scope reduction and incompatible upgrades. 6af8a3e checks revocation during activation, startup and queued callbacks. Session-bound [retry handles](sdk/README.md#retrying-an-observer-in-the-synthetic-broker) target only failed observers. The broker sequences acceptances within each grant and rejects old retries after reapproval. A stalled async startup or shutdown cannot reserve an account slot indefinitely. Timed-out observers lose access without affecting transport or other accounts. Concurrent bundled checks and registered desktop commands work across the sample accounts. Local upgrades compare permissions and events before replacement. | Live-provider concurrency and third-party service activation remain outside the sample workflow |
| M5.5 | [Follow-ups](plugins/follow-ups/index.mts) uses SDK views and hooks. [Blank subject](plugins/blank-subject/index.mts) runs in the simulator and debug outbox. 3671fee runs both bundles alongside separate guards in the SDK broker. The QuickJS adapter rejects mismatched receipt identity, account, version or callback before activation. [Process tests](tests/apps.test.mjs) replay the same receipt against empty, pending and completed reminder state. A shared SDK adapter handles activation and hooks. [Independent send guards](docs/read-only-alpha.md#multiple-required-send-guards) run at provider dispatch. | Work and Personal have independent grants, settings and scheduling in the [sample desktop and CLI](README.md#follow-ups-while-locked). The second guard is CLI-managed. [Connected reminders](docs/read-only-alpha.md#connected-follow-ups) support manual scheduling, completion and [automatic tracking](docs/read-only-alpha.md#automatic-reminders-for-connected-accounts) on confirmed sends and replies. [Deadline alerts and history](docs/read-only-alpha.md#reminder-alerts-and-history) cover connected accounts. |
| M5.6 | Connected Draft Tools enforces separate read, attachment and body edit grants. Send guards and policy tests cover scopes, revocation, loops, redirects, command arguments and recipients. | Keep external commands, plugin network and plugin sending disabled pending dispatch verification |
| M5.7 | Connected default aliases and opt-in remote image and tracker reports in Preferences. [Policy fixtures](sdk/privacy.mts) cover optional security findings. | Bundled plugin integration for optional security findings and approved aliases |
| M5.8 | Native daily profile launch with a durable once-per-day claim and per-account sender mutes. [Automation fixtures](sdk/automation.test.mjs) cover scheduling, preferences and replay. | Route rules through the bundled automation plugin and verify independent plugin configurations |
| M5.9 | Account, sender and local label Focus filter unified mail and alerts. Encrypted message notes, manual tracking and an automatic Waiting for list are available in the reader. | Bundled Focus integration, plugin disable handling and independent task integration |
| M5.10 | Connected snippets support selected text, field expansion and slash commands. The reader previews images and supports per-file WebDAV approval. The service schedules bounded series and tracks individual copies. Confirmed sends support local labels and reminders. | Live WebDAV and delivery validation, general cloud plugin integration, automation plugin scheduling and plugin-defined send actions |
| M5.11 | Connected smart-folder alerts match headers immediately and downloaded content for 24 hours, respecting Focus and sender mutes. Preview saved searches and opt into encrypted text, PDF and image indexing with cache eviction. | Third-party extraction plugins |
| M5.12 | Native external editing includes comparison and restore. Bundled Follow-ups, user recordings and installed declarative commands have desktop previews. Macros run on one message or a selection from one account. Stalwart IMAP and JMAP verified grouped replay and restore. [Command fixtures](sdk/commands.mts) cover stale results, macro approval, routing and removal. | Native script actions and production plugin dispatch. Gmail validation deferred. |

### Worker deadline checks

- In `9f68012`, the host rejects invalid UTF-8 and stops reading after 64 KiB plus one byte. In `ef457d4`, a timeout terminates and reaps a stalled child. A fresh runtime works after a QuickJS interrupt.
- In `5abe6ad`, disabling or clearing Follow-ups cancels delivery without charging a retry. In `f8d3d09`, three failures pause the original job until explicit resume. The test verifies one acknowledgment.
- The [trusted SDK broker](sdk/README.md#callback-deadlines) limits asynchronous waits. A timeout removes shortcut and storage access. Synchronous JavaScript still requires process isolation.

## M5 and M6 · Plugins and stable v1

- [ ] **M5 · Plugin beta.** Begin the broker and worker alongside M2–M4 once service events are defined. Specify grants, event ordering and timeouts. Use Follow-ups for M1.4 to exercise a message action, sidebar view, preferences and a matching reply through the public SDK. Verify denied access, revocation, worker crashes and shutdown on every target before enabling third-party loading.
- [ ] **M4 completion and v1 requirements.** Finish multi-account workflows, all three editor formats and core preferences. Verify system contacts with fallback, autocomplete, invitations and SDK support (K12). Verify summaries, assisted composition and custom prompts (F13), including operation with no AI configured.
- [ ] **M6 · Release candidate.** Run the seven-day soak and the [release checks](PLAN.md#11-delivery-sequence) on the advertised packages. Require evidence for account isolation, recovery, plugin containment, accessibility, privacy and rollback. Publish compatibility and known limitations with the release.

## Decisions that affect scheduling

| Needed by | Decision |
| --- | --- |
| Before publishing source | Review bundled dependencies and assets. The [MIT license](LICENSE) is chosen. |
| Before real-data beta | Decide what encrypted backup and master-password recovery can restore. |
| After core mail stabilizes | Schedule OpenPGP and S/MIME implementation and decide how decrypted content may be cached. |

Keep advanced agents and full calendar implementation for later releases. Semantic search, mail merge and the TUI remain design-only under the current decisions.
