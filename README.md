# Plunder

Plunder is an open-source desktop email client in development for macOS and Linux, with a focus on Omarchy. The design pairs a keyboard-driven inbox with a TypeScript plugin SDK.

This repository contains a Qt Quick desktop app, a mail CLI, a local Rust service and a plugin developer CLI. Without connections, the desktop opens sample mail. **Preferences → Accounts → Add account** connects [controlled test accounts](docs/read-only-alpha.md). Choose **Read and edit** or **Read-only** before sign-in. Connected accounts replace the samples in the main window. While Plunder is unlocked, the local service imports recent headers automatically and checks for mail about every five minutes, even after the last window closes. It caches new inbox bodies for up to seven days from receipt, clearing automatic copies on archive or deletion. Choose **More → Sync settings** to adjust offline days, change the interval or switch an account to manual sync. Existing read-only connections need [explicit authorization](docs/read-only-alpha.md#editing-a-connected-mailbox) for edits. Encrypted local drafts work with either permission. In Release builds, [set up sending](docs/read-only-alpha.md#controlled-sending) for each writable account under **Preferences → Accounts → More → Set up sending**.

- [User guide](#run-the-website) · Explore the sample inbox, shortcuts and test account setup.
- [Current architecture](ARCHITECTURE.md) · [Architecture decision records](docs/decisions/README.md)
- [Implementation milestones](MILESTONES.md) · [Product decisions](DECISIONS.md) · [Engineering plan](PLAN.md) · [Release review](REVIEW.md) · [Design guide](DESIGN.md)
- [Design system and wireframes](design/README.md): open `design/index.html` in a browser
- [Mac inbox](mockups/macos.png) · [Omarchy inbox](mockups/omarchy.png) · [Tiled reader](mockups/omarchy-tiled.png)
- [Composer snippets and external edit review](docs/read-only-alpha.md#snippets-and-external-edits) · [Smart folder alerts](docs/read-only-alpha.md#smart-folders)
- [Connected Focus, private notes and Waiting for](docs/read-only-alpha.md#focus-and-private-notes)
- [Connected Draft Tools, default senders and privacy reports](docs/read-only-alpha.md#review-a-connected-draft)
- [OS SDKs and compatibility](docs/platform-sdks.md)
- [Plugin architecture and hooks](docs/plugin-architecture.md) · [Plugin authoring guide](sdk/README.md) · [Follow-ups example](plugins/follow-ups/index.mts)
- [Contributing and review](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Report a security issue privately](SECURITY.md)
- [Provider and release prerequisites](docs/provider-and-release-readiness.md)
- [How to publish a release](docs/releasing.md)
- [Controlled provider alpha](docs/read-only-alpha.md)
- [Coding agent guide](AGENTS.md) · [Plunder skills](.agents/skills/) · [Optional external skills](.agents/external-skills.md)

The original mockups show the earlier working name, KMail.

## Monorepo layout

Run commands from the repository root. Cargo manages the Rust crates, CMake assembles the native application, and npm manages the website, TypeScript SDK and design tools. The desktop preview and simulator can still run without installing npm packages.

| Path | Responsibility | Focused check |
| --- | --- | --- |
| [apps/site](apps/site/) | Next.js homepage and user guide | `npm test --workspace @plunder/site` |
| [apps/desktop](apps/desktop/) | `plunder-desktop` and its CXX-Qt bridge | `bin/test -R '^(desktop\|qml)$'` |
| [apps/cli](apps/cli/) | `plunder` for interactive and JSON access to mail | `bin/test -R apps` |
| [apps/server](apps/server/) | `plunderd` runs the local service, provider commands and supervised plugin workers | `bin/test -R apps` |
| [apps/dev-cli](apps/dev-cli/) | `plunder-dev` scaffolds, packages and previews trusted plugins with synthetic fixtures | `bin/test -R apps` |
| [crates](crates/) | Domain types, mail, core, encrypted preview store, fake and controlled alpha providers, release checks and local IPC | `cargo test --locked` |
| [tests](tests/) | Cross-process and native Qt tests | `bin/test` |
| [sdk](sdk/) | TypeScript plugin contract and simulator | `npm test --workspace @plunder/sdk` |
| [plugins/blank-subject](plugins/blank-subject/) | Bundled Subject check and its tests | `npm test --workspace @plunder/subject-check` |
| [plugins/subject-placeholders](plugins/subject-placeholders/) | Optional [subject template guard](docs/read-only-alpha.md#multiple-required-send-guards) | `npm test --workspace @plunder/subject-placeholders` |
| [plugins/follow-ups](plugins/follow-ups/) | Bundled example and its behavior tests | `npm test --workspace @plunder/follow-ups` |
| [design](design/) | Tokens, components, wireframes and generator | `npm test --workspace @plunder/design` |
| [fixtures](fixtures/) | Fictional data compiled into the preview | `cargo test --locked` |

The root [Cargo workspace](Cargo.toml) builds the three command-line programs and shared Rust crates with `cargo build --locked` in `target/debug/` without Qt. Use the `desktop` [CMake preset](CMakePresets.json) through the scripts below to build the bridge and GUI together. The [npm workspace list](package.json) explicitly names trusted packages. Adding a directory under `plugins/` does not enroll it in the test runner.

## Run the website

With Node.js 24 or later and npm, run these commands from the repository root.

```sh
npm ci --ignore-scripts
npm run dev --workspace @plunder/site
```

Open the [homepage](http://localhost:3000) or [user guide](http://localhost:3000/docs). Edit the [homepage](apps/site/app/page.tsx), [interactive demo](apps/site/app/preview.tsx) or [guide](apps/site/app/docs/page.tsx). The site uses the Next.js App Router and serves its artwork and fonts from [public/assets](apps/site/public/assets/).

For a production preview, run `npm run build --workspace @plunder/site`, then `npm start --workspace @plunder/site`.

## Run the desktop preview

The desktop starts [the local service](docs/decisions/0001-local-service.md) automatically. Closing the window leaves the service running. **Quit** or `plunder shutdown` stops it. The next launch restores saved drafts, account settings and mailbox changes. The sample mailbox never connects to a provider or sends messages. The service can run the bundled [Follow-ups example](#follow-ups-while-locked). The plugin simulator runs separately.

The default profile lives in `~/.plunder/preview/`. One SQLCipher database, `mail.sqlite`, holds the registry, the fictional Work and Personal accounts, connected mail and saved sign-ins. Sample commands and backups use only sample tables. Unlock macOS Keychain or Linux Secret Service to access it. Keep the complete directory, including journals, together. Moving it changes the credential lookup. The service refuses to reset a missing or inconsistent upgraded database.

**Preferences → About** shows the desktop and running mail server versions. **Restart server** keeps the window open and starts the `plunderd` next to this desktop. It can pick up a rebuild with the same version number. Finish pending edits and sync first. If another desktop is connected or the server is busy, Plunder reconnects without forcing it to stop. A newer server requires an updated desktop. [Special startup modes](docs/decisions/0001-local-service.md#startup-and-shutdown) keep their existing server.

**Profile upgrade.** A fresh desktop launch can [replace an idle older service](docs/decisions/0001-local-service.md#startup-and-shutdown). Use **Quit Plunder** first if the old desktop is still in the tray or you started the service with custom options. On first open, the rebuilt service [upgrades the profile to schema 14](docs/decisions/0001-local-service.md#encrypted-profile-upgrades). For version 1 or 2 it first saves an encrypted copy as `mail.before-v3.sqlite`. Upgrading from version 3 adds attachment caches. Version 5 builds header tables and version 6 indexes local text for both sample accounts. Version 7 adds the encrypted sample outbox. Version 8 records Follow-ups acknowledgments and retry state. Version 9 adds body retention and offline pins. Version 10 adds local query history, smart folders and extracted document text. Version 14 folds `work.sqlite` and `personal.sqlite` into the profile database. The first provider open imports `readonly.sqlite`. Each upgrade removes its source files after commit. Keep enough free space for the import and journal. Upgrades from version 3 onward do not make a new backup. Older services cannot open the upgraded profile. The copy includes drafts and plugin data as of the upgrade and does not track later changes or deletions. It requires the original profile key. Use the [offline backup commands](#back-up-and-restore-the-sample-mailbox) for current data. Lost keys cannot be recovered. If space runs out, free space and relaunch.

Use **Minimize draft** (the down arrow in the editor) to read other messages while you write. Choose **Resume draft** at the bottom of the window or press the Compose shortcut to return. Each window holds one open draft. During sync you can start a message, reply to downloaded mail and save locally.

While connected, the editor requests a local recovery copy every 500 ms while edits are pending. **Recovery copy saved** confirms that the current text reached the store. An unexpected disconnect or restart restores that copy as a separate draft. **Save draft** commits the draft and clears the recovery copy together. **Discard changes** clears the connected editor’s copy. Edits since the last confirmation can still be lost if the app crashes. Keep the editor open on save failure or while disconnected.

Install Git, CMake 3.24+, a C++17 compiler, stable Rust with Cargo, Node.js 24+ and Qt 6.8+ with Quick Controls, Widgets, Network, SVG and Qt Test. CMake fetches CXX-Qt build support and Cargo dependencies on the first build. Allow several minutes to compile the Qt bindings.

Plunder supports the current and previous stable macOS majors on Apple Silicon. Use the macOS 27 SDK to target macOS 26.0. `bin/build` stages the signed App Sandbox helper needed for plugin callbacks. For a distributable build use [the pinned Qt packages and release checks](docs/releasing.md#macos-build-environment). Homebrew libraries can require a newer OS.

For formatted mail in connected inboxes, install Qt WebEngine Quick alongside the same Qt version before running `bin/build` (Homebrew `qtwebengine` or Arch `qt6-webengine`). Builds without this module keep the text and structured newsletter previews.

On Omarchy or Arch Linux with Rust installed via rustup, install the build and check packages with `sudo pacman -S --needed base-devel git cmake nodejs npm dbus openssl pam qt6-base qt6-declarative qt6-svg noto-fonts`. For macOS, use the Xcode command line tools and a Qt 6 installation. Set `CMAKE_PREFIX_PATH` to the Qt prefix if CMake cannot find it.

```sh
bin/run           # build all four programs and launch the desktop
bin/test          # build and run all CTest suites
cargo test --locked  # Rust tests without Qt
```

<a id="mac-keychain-prompts-during-development"></a>

**Mac Keychain prompts during development.** The default linker signature identifies `plunderd` by its code hash. A changed service can therefore look like a new requester to [Keychain](https://developer.apple.com/library/archive/documentation/Security/Conceptual/CodeSigningGuide/AboutCS/AboutCS.html). Each persistent OS-backed profile uses one Keychain item for its SQLCipher key. The shared database holds account passwords, OAuth credentials and SMTP passwords. A one-time approval can prompt again when another helper opens the same profile.

**Upgrading connected mail.** Quit older builds first. The first open can request access to the old connected database key and each saved sign-in. Plunder verifies the database under the shared key and commits the sign-ins before removing the old items. A denied read stops the upgrade until you retry. Failed removals are retried on later opens. Earlier versions cannot use the migrated credentials. A copy of the connected database made before the key change requires its original key.

For a stable local service identity, use **Quit Plunder**, then choose an existing development signing certificate you control. Use the same 40-character hash in each shell where you run `bin/build` or `bin/run`.

```sh
security find-identity -v -p codesigning
export PLUNDER_CODESIGN_IDENTITY="<chosen certificate hash>"
bin/run
```

Both copies of `plunderd` use the same signature. The build caches the signed helper under `build/development-signing` and seals the outer app ad hoc. This is for local development only. macOS may request access to the signing key and ask once per existing item when switching identities. Only grant persistent access if you trust the requesting service and the builds signed with that identity. Leave the variable unset for the default build. Never delete profile keys to clear prompts.

Use **Ctrl+Shift+P** (Command+Shift+P on Mac) to cover the current mail window, including open drafts, and again to reveal it. The layout stays in place with bars over names, subjects and text, and connected accounts are numbered. Times, labels and unread counts stay visible. This is a visual mask. It does not authenticate the user or detect screen sharing on its own.

Use **Ctrl+T** to add a mailbox tab, **Ctrl+Tab** to cycle tabs and **Ctrl+Shift+W** to close the current tab. Use Command on Mac. With the Outlook preset on Mac, **Option+Command+T** opens a new tab. Mouse Back and Forward over the tab bar switch tabs. Up to eight built-in routes, their reader positions and the active tab restore from the profile’s `settings.toml`. Sample and connected tabs are stored separately. Account-specific tabs reopen in Unified inbox to keep aliases private. Search text and message IDs are excluded. Separate windows use the last saved layout when opened.

Click a conversation to select it alone. Hold Shift and press Up or Down to extend or shrink the range from that conversation. Shift+click or press and hold another row to select everything between the two, including both ends. Command+click (Ctrl+click on Linux) adds or removes individual conversations. In selection mode, click a checkbox or press Space to toggle a row.

In connected mail, hover over a row or focus it to select or star a message. Right-click or press **Shift+F10** for filing options. A number opens related messages in the same account. Each row still represents one message. Search the current view with `from:maya has:attachment` or widen the scope to downloaded mail.

With the list visible, press **Command+A** (**Ctrl+A** on Linux) to select every row on the loaded page. In a text field, the shortcut selects the text. For connected mail with more results, choose **Select all** followed by the matching count to include up to 5,000 messages. Press **E** to archive the selection. Escape or **Done** clears the selection.

In sample mail, **Select conversations** also enters selection mode. Use the toolbar to archive, move to trash, mark read or unread, or label up to 100 messages. Undo reverses the last move as a group.

In the search palette, press **Tab** to cycle through Mail, Commands and Go to. Type to filter actions or destinations. Use the arrow keys and Return to choose.

With the default bindings, press **?** for keyboard help. Use **J/K** to select a conversation, **Enter** to open it, **Esc** to return, **S** to star and **E** to archive. Use **Ctrl+Z** to undo the last move, **Ctrl+K** to search this view, **Ctrl+N** for a new draft and **Ctrl+R** to reply. Use Command in place of Ctrl on macOS.

In connected mail, select an account to see **All mail**. Archiving removes the Inbox marker and leaves the message visible there. Pressing **E** again leaves it archived. Use **Move to inbox** to bring it back, or press **E** in **Archive**.

The [command registry](apps/desktop/qml/CommandRegistry.qml) defines the preview’s actions and keyboard bindings. On macOS, the system menu bar uses those actions. On Linux, press **F10** or choose **More → Application menu**. F10 also works from the list when the reader is hidden. **Ctrl+W** (Command+W on Mac) closes the window and checks for unsaved edits. **Quit Plunder** stops the shared service. On Linux, **Ctrl+Q** asks before the first keyboard quit in a profile. Press Escape to keep Plunder running. After you confirm, the shortcut quits immediately. Choosing Quit from the menu or tray still quits immediately. Mailbox shortcuts pause while a menu, drawer or sheet has focus.

In **Preferences → Shortcuts**, choose Plunder, Gmail, Vim, Outlook or Apple Mail. Changes apply immediately in this window. New windows in the same profile remember your preset, custom bindings and single-key setting. Press **?** in the mailbox to check the active shortcuts.

| Preset | Search | Reply all | Forward | Archive | Trash | Read / unread |
| --- | --- | --- | --- | --- | --- | --- |
| Gmail | / | A | F | E | # | Shift+I / Shift+U |
| Outlook on Linux | Ctrl+E | Ctrl+Shift+R | Ctrl+F | Backspace | Delete | Ctrl+Q / Ctrl+U |
| Outlook on Mac | Option+Command+F | Shift+Command+R | Command+J | Control+E | Delete | Command+T / Shift+Command+T |
| Apple Mail on Linux | Ctrl+Alt+F | Ctrl+Shift+R | Ctrl+Shift+F | Ctrl+Alt+A | Backspace | Ctrl+Shift+U toggles |
| Apple Mail on Mac | Option+Command+F | Shift+Command+R | Shift+Command+F | Control+Command+A | Delete | Shift+Command+U toggles |

Gmail also uses **C** to compose, **R** to reply and **X** to toggle the focused row in a selection. With Outlook on Linux, **Insert** toggles the star. Use the menu or tray to quit. With Apple Mail, Forward takes the default Follow up shortcut. You can give Follow up a different binding in the Plugins section.

Reply all and Forward use an open message in connected mail. Reply all needs additional recipients. Forward keeps the attachment review. Trash moves mail to Trash and never permanently deletes it. In search fields, typing and deletion edit your query.

Select a binding to record a letter, number, slash, a supported modified key or two unmodified keys in sequence. Enter applies, Backspace retries and Esc cancels. Reassigning a shortcut explicitly clears the conflicting binding. Reset one changed binding or restore all defaults. Esc stays reserved for going back.

Below 1120 pixels, mailboxes move into a drawer by default. Below 900 pixels, the list and reader share one pane. In **Preferences → Accounts**, rename or recolor either sample account, choose the default sender for new messages or change which accounts appear in the unified inbox and CLI list. The service restores these choices on restart. Replies and saved drafts keep their sender.

Use **Preferences → Appearance** to compare list layouts, change preview lines, adjust message text size or move the reader to the bottom. Hidden opens messages one at a time. Turn off automatic sidebar collapse to keep it visible down to 960 pixels. These choices persist across restarts. Reader position is saved per tab.

Plunder saves appearance, tabs, shortcuts, update choices, image privacy, notifications, automatic locking and scheduled profile openings together in `settings.toml` in your profile directory. The first save imports your previous desktop preferences. Other windows pick up changes when reopened. Account settings and plugin permissions stay in the encrypted database. Start at login follows the operating system’s login entry.

Under **Appearance → Message list**, turn on **Show sender avatars** for initials. Selection checkboxes take their place without moving the text. For connected mail, **Use sender website icons** also lets Plunder request `/favicon.ico` over HTTPS from visible senders’ domains. This can reveal your IP address and when you browse the list. Both switches start off and remember your choice for this profile. They are independent of images inside messages.

Icons are decorative and do not verify a sender’s identity. Initials stay visible during loading and on failure. Plunder caches icons for seven days in the profile’s encrypted database and remembers failed lookups for one hour. The cache holds up to 1,024 domains and 8 MiB of image data.

The default follows Omarchy when available and otherwise follows the OS. Choose **System** to follow only the OS or **Follow Omarchy** to use a detected theme. The current theme menu also offers fixed palettes. Set `PLUNDER_THEME` to `light`, `mac-dark`, `tokyo-night`, `catppuccin-latte` or `vantablack` to preview a specific palette at launch.

### Try the other programs

With the desktop open, run these in a second terminal from the repository root. Watch the first conversation disappear and return in the desktop.

```sh
build/plunder status
build/plunder list
build/plunder --json show 1
build/plunder archive 1
build/plunder undo
build/plunder-dev plugin test plugins/follow-ups
```

Use the IDs printed by `list` to target a specific account. For example, `build/plunder archive personal:3` leaves `work:3` in the inbox. A bare number works only when unique across all folders and accounts. JSON output includes both `accountId` and `id`. Changing **From** while editing a saved draft creates a copy in the other account and keeps the original.

Preview with `build/plunder bulk-preview archive work:3 personal:3`. Stop there to cancel without changes. To reverse only part of the latest move, run `bulk-preview undo work:3`, then `bulk --revision N undo work:3` using the returned revision. Ordinary Undo restores the remaining group.

For the sample mailbox, use **bulk** with 1–100 distinct account-qualified IDs. For example, `build/plunder bulk archive work:3 personal:3` moves both messages together. One `build/plunder undo` restores the group, even after restart. Other actions are `trash`, `star`, `unstar`, `read`, `unread`, `label Studio` (also Travel or Receipts) and `unlabel`. Flags and labels set an explicit value. Use `bulk --revision N` with the revision from `--json status` before reviewing a selection to reject intervening edits. If the mailbox changes during submission, review the selection and retry. Connected mail has a separate [account-scoped edit command](docs/read-only-alpha.md#editing-a-connected-mailbox).

The CLI reads up to eight headers per page from encrypted account tables. The [paging benchmark](docs/paging-review.md) measures the store with 100,032 synthetic messages. `build/plunder --json list` includes previews and omits full bodies and earlier messages. Use `build/plunder --json show work:1` for detail. The desktop keeps small profiles local. Above 96 messages, it requests [windows of up to 96 headers](docs/paging-review.md#desktop-navigation) as you scroll, with the current selection available even outside that range. The reader and draft editor still fetch details on demand. Desktop search uses [encrypted FTS5 indexes](docs/paging-review.md#encrypted-search) and returns up to 50 matching account and message keys per page. It looks for literal, case-insensitive substrings in sender names, addresses, subjects, local bodies, labels, account names and attachment filenames. For example, search for `Paris` or `Cover.jpg`. Short queries of one or two characters can take longer. Searching never fetches attachments or remote content.

Connected inboxes display [sanitized HTML](docs/reader-review.md#connected-mail) on a white sheet when available. Select **Show plain text** to switch views. If a connected message has no formatted version, choose **Check for HTML…** below the sender to request the HTML version while keeping the saved text. Links appear as text.

Remote images are blocked by default. Use **Show once** above a connected HTML message to load its images. Plunder keeps an encrypted copy for repeat visits, up to 64 MiB across the profile. The shield opens **Preferences → Privacy and security**. **Block remote images** and **Block tracking pixels** are independent profile settings. Loading images can reveal your IP address and when you read mail, even with pixel protection enabled.

Open **The winter issue** in Personal to see the local newsletter with remote images blocked. Choose **Show plain text** to read its alternative. **Winter field notes** in Work has a bundled attachment preview. The [offline reader review](docs/reader-review.md) explains the limits and network test.

Reading **Winter field notes** leaves the attachment cache untouched. To try the encrypted cache, run these commands against the rebuilt service.

```sh
build/plunder attachment status work:1
build/plunder --json attachment fetch work:1
build/plunder --json attachment fetch work:1
build/plunder attachment evict work:1
```

The first fetch on a cache miss reports `provider`. Later fetches report `cache`, including after a normal profile restart. The CLI reports the actual byte count of the small [sample JPEG](fixtures/cover.jpg). The reader's 2.4 MB label is fictional. Eviction removes the cached copy and leaves the preview, message and drafts available. These commands never open or export the file.

Read, star, label and move changes appear immediately in the desktop. The service confirms each change after saving it to the encrypted mailbox. If an edit fails, the desktop shows the latest confirmed state with any remaining edits applied. Pressing **Undo** while a move is pending queues it for that specific move. A later move by another client supersedes it.

To exercise a longer list after building, run `QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests windowedNavigation`. This test uses an isolated disposable service with 267 inbox conversations.

To try a slow read, start a fresh sample service with `PLUNDER_FAKE_DELAY_MS=2000 build/plunderd`, then launch the desktop. Press **J** twice to select Linear and once more for Nora Ellis. Both messages have ID 3. Nora’s message should stay visible when Linear’s reply arrives.

### Local queries and smart folders

The CLI searches across the sample accounts without contacting a provider. Quote the entire expression for the shell. Results include up to 200 matching account and message keys, a total and a count of rows with insufficient local information. The desktop search field continues to use literal matching.

```sh
build/plunder search --private 'account:work (from:Maya OR label:Studio) -is:read'
build/plunder search 'subject:"Winter field notes" after:2026-12-25'
build/plunder smart save proofs 'account:work from:$person has:attachment'
build/plunder smart run proofs person=Sam
build/plunder smart
build/plunder history
```

Use `favorites` for a private search of starred mail outside Trash. Set local groups with `thread work:3 proofs` or `category work:3 studio` and search with `thread:proofs` or `category:studio`. Pass an empty name to clear. Use `snooze work:3 60` to hide an inbox message for 60 minutes, `search is:snoozed` to find it and `wake work:3` to restore it early. The sample service checks for due messages every minute and on startup.

Adjacent clauses mean AND. Uppercase `OR`, `AND`, `NOT` and parentheses control grouping. Use `from:`, `to:`, `subject:`, `body:`, `account:`, `in:`, `label:`, `filename:`, `has:attachment`, `is:read`, `is:unread`, `is:starred` and bounded `regex:` patterns. Dates accept YYYY-MM-DD, today or yesterday against the sample clock. The lower bound `after:` includes that date and `before:` excludes it. Smart folder prompts bind as values after parsing. Remove a folder with `smart remove NAME`.

The encrypted profile keeps 50 distinct recent CLI searches by default. Use `history forget ID` or `history limit N` (0–1000). Zero clears and disables history. Private queries and smart folder runs skip Plunder history. Your shell may still record command lines.

On a fresh sample profile, try the PDF and text fixtures. Existing profiles keep their original attachment metadata.

```sh
build/plunder attachment fetch work:7
build/plunder attachment fetch personal:9
build/plunder index
build/plunder search --private 'sunflower OR observatory'
build/plunder attachment evict work:7
```

Wait for `pending` to reach zero. The first search should find both documents. After eviction, only the text letter matches. Use `index pause`, `index resume` or `index retry work:7` to control extraction. Jobs survive restarts. Search never fetches bytes. PDF extraction runs in a time-limited child process, with no OCR. The desktop attachment preview remains limited to the sample JPEG.

### Offline bodies and startup unlock

The sample mailbox defaults to keeping cached bodies indefinitely. Use `build/plunder offline work days 30` for expiry since last use, `build/plunder offline work bytes 1048576` for a least-recently-used budget or `build/plunder offline work forever` to stop expiry. Substitute `personal` for the other account. Check effective totals with `build/plunder offline work`. The service sweeps at startup, on policy changes, on status requests and every minute.

```sh
build/plunder offline work pin label:Studio
build/plunder offline work pin message:1
build/plunder offline work pin folder:inbox
build/plunder offline work unpin label:Studio
```

Use `account` for the entire account. Pins overlap and take priority over the budget. The report includes failed loads and an `overBudget` flag. Only inbound bodies matching the compiled fixture are replaceable. Eviction drops body text from local search and retains the header and preview. Opening the message retrieves its matching fixture body. Local drafts, sent mail, unmatched content and attachment bytes are outside the body budget.

OS credential storage is the default. For a separate new password profile, set an absolute `PLUNDER_RUNTIME_DIR` for all clients and pipe one password line from a password manager to `build/plunderd --password-stdin` at each start. The service waits for unlock before opening its socket or starting background work. Keep `password.salt` with the profile. This option does not convert an existing profile. Desktop locking after startup leaves the service running.

### Simulate an outgoing message

Save a synthetic draft with `build/plunder compose work [FILE ...]` or substitute `personal`. Use `auto` to follow the source account for replies and forwards, or the profile default for new drafts. Supply JSON on standard input, for example:

```json
{"to":"team@example.invalid","subject":"Proofs","body":"Please review.","signature":"Alex","envelope":{"format":"markdown","cc":["studio@example.invalid"]}}
```

Use `plain`, `markdown` or `rich` source. For a quoted reply or forward include `"replyAll":{"accountId":"work","id":1}` or `forward` with the same key shape. The sample stores one primary address and optional Cc recipients. Replies include the available Cc list. Up to 16 attachments totaling 1 MiB are copied into the encrypted draft. The desktop editor uses source text with an optional split preview. Rich source supports `<b>` and `<i>`. Use Bold or Italic on a selection. Switching formats can discard unsupported markup, links or images. Use **Undo conversion** before editing further to return to the original. Saved formats survive reopening. The editor preserves the saved envelope when editing in the original account. Inspect recipients and files with `--json show` before simulation.

External editors can read JSON from **draft-export work:12** and return it to **draft-import** on standard input. Change only the top-level body and keep the original snapshot intact. Export includes cleartext content and attached bytes. Use a private pipe or protected editor buffer. Plunder creates no editor file. Keep your edited version if the original changed, was moved or is pending submission.

The CLI can simulate submission of a saved draft. No email leaves the computer. These commands change the sample mailbox. On the desktop, select a saved sample draft and choose **Simulate send… → Queue simulation**. **Undo** cancels a queued simulation and **Send now** completes it immediately. Reopen the queue with **More → Pending mail**. An uncertain operation only offers a receipt check.

On a fresh profile, try the Work draft with ID 12. Replace `OPERATION` with the identifier printed by the queue command.

```sh
build/plunder outbox queue work:12 lost-reply
build/plunder outbox
build/plunder outbox now OPERATION
build/plunder outbox check OPERATION
```

The default delay is 10 seconds. To replace one account’s settings, pass JSON such as `{"undoSeconds":30,"format":"markdown","template":"Hello {{recipient}}, {{body}}","signature":"Alex","signatureDomain":"example.invalid"}` to `build/plunder sending work` on standard input. The delay accepts 0–300 seconds. New CLI compositions can request `"useTemplate":true`. An explicit signature overrides the domain rule. Templates and signatures apply when creating the CLI draft. Review the actual saved body if the recipient changes.

Append `--at UNIX_MS` to a queue command to use a future local deadline. The service must run to process it. A missing attachment warning blocks queueing until the draft is corrected or you append `--allow-missing`. The CLI shows remaining seconds when queried. During that window, `outbox cancel OPERATION` unlocks the draft and `outbox now OPERATION` skips the delay. If the deadline has passed, go straight to `check`. The service processes overdue operations after restart. Queued items restored from backup stay on hold. Cancel a held item to edit or queue it again.

| Simulation | Result |
| --- | --- |
| `accept` | The fake provider accepts the message and the draft moves to Sent. |
| `offline` | The draft stays on hold with zero attempts. |
| `guard-hold` | Simulate a plugin veto before submission. Cancel to edit the draft. No plugin code is run. |
| `reject` | The provider refuses the attempt. Cancel to unlock the draft. |
| `lost-reply` | The response is lost. Checking finds the receipt and moves the draft to Sent once. |
| `unknown` | Checking finds no receipt. The operation stays uncertain across restarts. |

An uncertain submission never retries automatically. **Sending again could produce two copies.** After checking an unresolved operation, `build/plunder outbox requeue OPERATION --accept-duplicate-risk` starts a separate `accept` simulation with a new identifier and cancellation window. Use `--json` for the operation ID, scheduled time in Unix milliseconds, draft revision and attempt count.

### Back up and restore the sample mailbox

Choose **Quit Plunder** first. Closing a window leaves the service running. After building and opening the current preview at least once, run the following from the repository root. Choose a new archive filename and a short, unused profile path.

```sh
build/plunderd backup "$HOME/sample.plunder"
build/plunderd restore "$HOME/sample.plunder" "$HOME/.plunder/recovered"
PLUNDER_RUNTIME_DIR="$HOME/.plunder/recovered" bin/run
```

For a custom source profile, set `PLUNDER_RUNTIME_DIR` to its original absolute path for both commands. Only switch to the recovered path after restore succeeds. Neither command replaces an existing destination.

**Keep the original Keychain or Secret Service entry.** The archive requires that key even if the source files are gone. Restore registers the same key for the new profile. The original mailbox stays in place. The [archive](docs/decisions/0001-local-service.md#offline-mailbox-backups) includes account settings, messages, saved drafts, confirmed recovery copies, cached attachments and Follow-ups data. Check the recovered mailbox before enabling Follow-ups again. Queued work resumes only after you grant access.

The sample archive has a 256 MiB database limit. Even the default `all` snapshot excludes connected mail, sign-ins, desktop platform settings and older migration copies. Existing three-file sample archives can still be restored. For password profiles, use `--password-stdin` before the command, with the original profile directory and its `password.salt` available. The restored profile uses that same password.

For a selective snapshot, append a comma-separated group list to `backup FILE`. The service builds a new encrypted database containing just those groups. Restore to a new directory and inspect it before use. A partial archive is not a complete recovery point.

| Group | Includes |
| --- | --- |
| `mail` | Non-draft messages, cached attachments and body access records |
| `drafts` | Drafts, recovery copies and unresolved submission state |
| `settings` | Account and retention settings, smart folders, search preferences and Follow-ups preferences |
| `plugins` | Follow-ups reminders, pending events and acknowledgments, held until a fresh grant |

To schedule backups, start the service with `build/plunderd --backup-every 60 /absolute/backup/directory all`. Choose an existing directory and a positive interval in minutes. The service checks once per minute and writes once per time slot while running. It leaves older archives in place. Large snapshots can delay service requests while the mailbox is locked.

### Transfer portable settings

With the service stopped, use `build/plunderd settings export /path/preferences.toml`. The file contains only five Follow-ups choices for time, cancellation, automatic scheduling, reader action and sidebar visibility. No account names, grants, lock settings, credentials or message content travel in that file. Importing never enables a disabled plugin. Use `settings diff` to check for differences and `settings import` to apply a file.

Sync is off by default. Choose a local path outside the profile, optionally in a folder synchronized by your storage provider. Use `settings sync FILE` for a single pass or append `--sync-settings FILE` when starting the service for minute-by-minute sync. A first sync creates a missing file. If existing choices differ on both sides, sync stops until you explicitly import or export. Files with unknown fields or invalid values are rejected. Use a dedicated file because exports rewrite the TOML.

### Start at login

On first launch with the default profile, an installed preview enables **Preferences → General → Start at login**. This applies to Mac apps under `/Applications` or `~/Applications` and Linux desktop executables installed in a `bin` directory. The normal `bin/run` build and isolated profiles skip registration. In **Preferences → Notifications**, toggle desktop alerts for connected mail or pause alerts from 10 PM to 7 AM. The reading defaults in General are read-only previews.

Plunder writes a per-user LaunchAgent (`~/Library/LaunchAgents/com.iwonderdesigns.plunder.login.plist`) or XDG autostart entry (`$XDG_CONFIG_HOME/autostart/com.iwonderdesigns.plunder.login.desktop`, normally under `~/.config`). It starts the desktop with `--background` and leaves the window hidden. Without a tray, the desktop exits after connecting to the service.

Turning the switch off removes the entry for future logins. Removing the file outside Plunder also persists across launches. Plunder leaves edited entries alone. The switch reports the installed entry. OS permissions and session settings can still prevent it from running.

### Software updates

Use **Check for updates…** in the application menu or **Preferences → General → Updates**. Preview builds follow published 0.x prereleases. Stable builds follow stable releases. Package builds check daily while the desktop is running. Development builds default to manual checks. Turn off automatic checks in General to check only on request.

Checks contact GitHub over HTTPS. They do not include messages, account identifiers or search terms. The CLI and desktop share a local release cache. Run `plunder update check --json` to refresh it or `plunder update status` to read it offline. The advisory result compares upstream releases with the running executable. It cannot tell whether a particular system repository has been refreshed.

Mac builds with Sparkle use its own check schedule and installation prompts. Automatic downloads and installation on quit are opt-in. Homebrew uses the same bundle. On Arch and Omarchy, use normal system upgrades after enabling the [signed repository](docs/releasing.md#update-distribution). A standalone package installed with `pacman -U` does not configure that repository. Quit and reopen after a system upgrade so the desktop and service use the same version.

### Menu bar and system tray

When a tray is available, closing the window keeps a menu bar item on macOS or a tray icon on Linux. The number counts unread inbox messages in accounts included in Unified inbox. The menu shows the breakdown and sample service connection state. Select the count to open the inbox, or choose **Open Plunder** to return to the current view. **New message**, **Search** and **Preferences** use the same actions as the window. Reopening the desktop for the same profile activates the existing window.

**Quit Plunder** stops the desktop and its service. If the service stops separately, the menu drops the count and **Open Plunder** reconnects. Without a tray, closing the last window releases the desktop subscription. The mail service still runs and the CLI remains available.

### Lock Plunder

Choose **Lock Plunder** from the tray or menu bar to hide mail, drafts and unread counts. The lock survives closing and restarting the desktop.

- **macOS** — Use **File → Lock Plunder** or **Command+Shift+L**. Choose **Unlock** to authenticate with macOS.
- **Linux** — Use **F10 → Lock Plunder** or **Ctrl+Shift+L**. Enter your Linux login password and press **Enter**. The desktop uses PAM for the current OS account. The preview requires a single password prompt. Accounts requiring additional challenges or password changes cannot unlock through this screen.

A cancelled or failed attempt keeps the desktop locked.

In **Preferences → Privacy and security**, turn on **Lock Plunder automatically**. This is off by default. Enabling it starts with 10 minutes of inactivity in Plunder, desktop lock and sleep. Choose **Never** to use only system events, or choose a timeout from one minute to one hour. The two system triggers can be switched independently. At least one trigger must remain selected while automatic locking is on.

Settings persist per profile. Only a running desktop can observe these events, including when hidden in the tray. Desktop and sleep detection depends on OS signals. A Linux screen saver can also trigger the desktop lock setting. Wake and desktop unlock leave Plunder locked until you authenticate.

The lock protects the desktop interface. The service continues to receive sample mail and the CLI remains available to your OS user. Lock your computer before leaving it unattended.

### Try a delivery with no windows open

Close the last window with **Command+W** on Mac or **Ctrl+W** on Linux. Leave the service running. From the checkout, run the following commands.

```sh
build/plunder --json status
build/plunder --json receive-sample
build/plunder --json receive-sample
build/plunder --json status
```

On a fresh profile, the first delivery adds Maya’s fictional **Re: Winter field notes** to Work. The retry reports `received: false`. The service process ID stays the same and the revision advances once. The unread count goes up by one if Work is in the unified inbox. Reopen the desktop to see the reply. Repeating the command preserves any read or archive changes. The reply is stored once per profile.

The default service requests one notification after saving the reply. Unlocked profiles show the sender and subject by default. To keep those details out of new alerts and desktop notification history, turn off **Preferences → Notifications → Show sender and subject**. Plunder suppresses new alerts while locked. Previously delivered alerts may remain in your desktop history.

The local service handles alerts for both automatic checks and manual sync. Click an alert to open one message, see the matching messages together or review **Follow-ups**. Plunder brings the window forward or starts the desktop if needed. Unlock before viewing mail. The [interactive diagram](docs/notifications.html) shows both delivery and click handling.

Linux requires a desktop notification service with action support for clicks. macOS uses Notification Center through the Plunder app bundle. OS permissions and Focus settings can suppress alerts. Profiles started with `PLUNDER_RUNTIME_DIR` stay silent.

The encrypted profile keeps up to 1,024 notification destinations for up to seven days across restarts and upgrades. A click or a reported dismissal removes the destination. Plunder never reposts old alerts.

On Omarchy 4.6.3, you can click a live notification after `plunderd` restarts in the same desktop session. Cards replayed from history or restored after Omarchy Shell restarts lose the action that opens the original mail. Other Linux desktops must also deliver the click to the new service connection. See [restart behavior and verification](docs/decisions/0001-local-service.md#notification-restarts-and-history).

With a tray, expect one live subscription while the window is closed. Without a tray, expect zero after the last client exits. For an isolated repeatable check, run `bin/test -R '^desktop$'`. On macOS, run `QT_QPA_PLATFORM=cocoa QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests statusTray deliveryWhileClosed` after building to exercise the native Close Window and Quit commands. See the [background delivery check](docs/decisions/0001-local-service.md#background-delivery-check).

### Follow-ups for connected mail

Open a downloaded message and choose **More → Follow up**. Choose one hour, 24 hours or one week, then **Set reminder**. Open **Follow-ups** in the sidebar to see reminders across your accounts, earliest first. Use **More → Change follow-up** to reschedule or mark one complete.

This works on read-only accounts. Each approval lets the bundled plugin use the selected sender, subject and message date once. The reminder stays with your [local copy](docs/read-only-alpha.md#connected-follow-ups).

For future messages sent from Plunder, open **Preferences → Follow-ups**, select the connected account and turn on **Remind me after sending**. Sending requires edit access and a configured sender. Choose a local time for the next day. By default the reminder stays open until all tracked recipients reply. You can turn off reply cancellation for future messages.

In **Follow-ups → Completed**, search past reminders and open the original message. Repeated completions share one row, with the latest date and reason. Use **More → Follow up** to set another reminder.

The running service checks for due reminders about once a minute, including while the window is closed. The default profile receives one generic desktop alert for a batch of missed deadlines. **Preferences → Notifications** controls desktop alerts and quiet hours. [Delivery and history details](docs/read-only-alpha.md#reminder-alerts-and-history) cover the limits.

### Follow-ups while locked

Start the stopped service with `PLUNDER_SAFE_MODE=1 build/plunderd` to pause plugin execution while preserving pending work. Restart without the variable to resume. Follow-ups and Subject check callbacks run in [bounded child processes](crates/plugin-worker/README.md). Linux workers require seccomp filter installation before receiving mail data. Third-party packages cannot run in the service.

The bundled Follow-ups worker is off by default. Open **Preferences → Follow-ups**, choose **Work** or **Personal**, turn on **Enabled** and review access. Each sample account has its own grant, stored reminders, default time and reply settings. Enabling one leaves the other unchanged.

Open a sample message and choose **Follow up** or press **Ctrl+Shift+F**. Plunder uses that message’s account even when Preferences shows the other one. **Due today**, **Upcoming** and **Completed** combine reminders from accounts with the sidebar enabled. When a view has several reminders, select a conversation row or search by sender, subject or account. You can open the original message, mark the reminder complete or reschedule it. The gear opens settings for the selected reminder’s account.

For a separate Personal schedule, run these commands against a running sample service.

```sh
build/plunder follow-ups enable personal
build/plunder follow-ups set personal time 11:30
build/plunder follow-ups set personal automatic true
build/plunder follow-ups remind personal:3
build/plunder --json follow-ups status personal
```

Wait for `pending` to reach zero. The status lists thread keys, completion flags and due times in Unix milliseconds. The manual reminder is due tomorrow at 11:30 UTC on the sample clock. Use `set personal cancel false` after `follow-ups` to turn off reply cancellation for new reminders. Only Work has a simulated incoming reply. Replace `personal` with `work` to manage Work. The bare `follow-ups` command and portable settings file still use Work. Each account requires separate approval after backup restore.

Run `build/plunder follow-ups disable personal` to revoke Personal and **erase its queue and reminders**. Work keeps its settings and saved reminders.

Choose a default time in half-hour steps for Tomorrow, Next Monday and the CLI. The cancellation switch applies to new reminders. Changing these defaults keeps existing reminders unchanged. With **Remind me after sending** on, a [simulated submission](#simulate-an-outgoing-message) schedules a reminder when acceptance is confirmed. An uncertain attempt waits for a matching receipt. The CLI counts these reminders in `build/plunder follow-ups`. The desktop agenda includes both automatic and manual reminders. Automatic reminders require an active grant and automatic scheduling enabled for the sending account at acceptance. Hide the sidebar or message action independently while the worker continues running. **Remove stored reminders** clears queued and saved reminders while retaining the grant. Disabling Follow-ups revokes access and deletes those reminders. Both actions require confirmation in the desktop.

Use a running sample profile that has **not** received the reply yet. For this check, leave reply cancellation on. Schedule a reminder for Maya’s **Winter field notes**.

```sh
build/plunder follow-ups enable work
build/plunder follow-ups remind work:1
build/plunder follow-ups
```

To schedule from the desktop, enable Follow-ups in Preferences, then open **Winter field notes** and choose **Follow up** beside the sender time. In a narrow reader, use the clock icon. Choose a preset or pick a date and enter a 24-hour time. The picker covers December 2026 through November 2028 on the sample clock. Scheduling again replaces the reminder for this conversation. Leave **Cancel if Maya replies** checked for the following test.

The **Follow-ups** sidebar shows **Due today**, **Upcoming** and **Completed**. The CLI reminder appears in Upcoming. Search within a view by sender, subject or account, open the conversation, or mark the reminder complete. Rescheduling keeps its reply setting and can reopen a completed reminder. Plunder draws the preview from the mailbox. The plugin receives no message body. This pilot uses the fixed sample date and has no reminder alarms.

Once the queue drains, expect one active reminder. Lock Plunder or close its window, then deliver the reply twice.

```sh
build/plunder receive-sample
build/plunder receive-sample
build/plunder --json follow-ups
```

When `pending` reaches zero, expect one delivery, one completed reminder and zero active reminders. Replaying an old reply never runs the hook again. For a fresh isolated check without changing your profile, use `bin/test -R '^apps$'`.

`build/plunder follow-ups disable work` revokes access and **deletes the queued events and saved reminders**. After three failures on one event, that account stays paused across restarts. Run `build/plunder follow-ups enable work` to retry the pending event without clearing saved data. If the sidebar is missing after enabling Work on an older build, use **Quit Plunder** and relaunch the rebuilt app to restart the service.

### Service compatibility

The desktop, CLI and service use protocol v5. This build starts a separate sample mailbox if an older service is still running on an unversioned socket or another protocol. Earlier drafts stay in the older service until it exits. Use its matching client to copy any drafts you need before quitting that service.

For a headless session, run `bin/build` and start `build/plunderd` in the foreground. Use `build/plunder shutdown` from another terminal to stop the service. The mail CLI expects a running service. Use `--help` on each command-line program for its options.

### Verify an installation

Run `bin/test -R '^installed$'` to build and stage all four programs in a temporary directory. The test starts outside the checkout, checks the Linux desktop entry or macOS app bundle, runs the process tests against installed binaries and exercises the desktop's offscreen capture and Quit shortcut. It uses isolated sample mailboxes and removes the temporary installation afterward.

On an Apple Silicon development Mac with Homebrew Qt, `qtsvg` and `qtwebengine`, run [`bin/test-mac-reader`](bin/test-mac-reader) in an active desktop session. It stages an ad-hoc signed test bundle under `build/mac-reader.*` and opens synthetic mail in Cocoa windows using the bundled WebEngine helper. The bundle contains test executables and stays available for inspection. Keep it out of release artifacts.

Run `bin/test -R '^(installed|desktop)$'` to include the native keyboard test that confirms Quit stops the service. Both suites also run in [CI](CONTRIBUTING.md#build-a-fresh-checkout) weekly and before releases. On a Mac desktop, run `QT_QPA_PLATFORM=cocoa QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests macMenuBar` after building to exercise the actual AppKit menu bar with an isolated sample service. The offscreen suite covers the F10 menu. This checks the installed layout using the host's Qt libraries and Node for the test harness. Clean-machine package checks are tracked in [M0](MILESTONES.md).

On Omarchy, run the optional launcher check from a live Wayland session with `gtk-launch`, `dbus-run-session` and the desktop portal available.

```sh
PLUNDER_TEST_WAYLAND=1 bin/test -R '^installed$' -V
```

This briefly opens the staged desktop in your compositor. A private session bus and temporary data paths let the launcher find the desktop entry without installing it in your profile. The check looks for an inbox capture and successful Qt portal registration as `plunder` without a duplicate registration error. It uses the Qt 6.12 portal diagnostic messages. The regular CI run stays offscreen.

The [optional IMAP Sent setting](docs/read-only-alpha.md#optional-imap-sent-copies) files newly accepted SMTP messages for test accounts whose providers do not save them. It defaults to off.

To [set up local Stalwart on macOS or Linux](docs/local-stalwart.md), follow the installation, TLS and verification steps. You can [seed the local inbox and verify both adapters](docs/local-stalwart.md#4-seed-and-verify-synthetic-mail) with `scripts/seed-stalwart.py apply`. For [IMAP Archive and Restore](docs/local-stalwart.md#imap-archive-and-restore), sync the account and use **Unified inbox** and **Archive** to check both moves. For [Gmail over IMAP](docs/read-only-alpha.md#gmail-over-imap), Plunder automatically looks for All Mail to enable Archive and Restore on accounts with automatic sync. For opt-in Gmail and Stalwart checks, see [local live test profiles](docs/read-only-alpha.md#local-live-test-profiles). Run `python3 tests/live_profiles.py` to check the runner offline.

The [loopback SMTP test](docs/read-only-alpha.md#loopback-smtp-verification) uses Python 3 and OpenSSL to exercise encrypted submission, rejection and restart without real accounts. CI runs it separately from `bin/check`.

### Designed but not built yet

These are specified in the [design guide](DESIGN.md) and missing from the preview:

- Native script steps, cross-account macro replay and combined undo for multi-step [mailbox macros](docs/read-only-alpha.md#record-and-run-a-mailbox-macro).
- Interactive authored plugin surfaces in the live mailbox. The [Qt preview command](sdk/README.md#capture-the-qt-surfaces) exports static PNGs for trusted developer fixtures.

- The full-width connected Pending table with inline actions. Connected failures and plugin holds reopen in the draft editor. Inline plugin review and retry remain open.
- Beta and nightly channels, channel switching and Linux packaging beyond Arch. Sparkle, the Homebrew tap and pacman hosting need [release configuration](docs/releasing.md#update-distribution) before the first live rollout
- Automatic two-way provider draft synchronization, importing Sent mail from other IMAP clients, selections over 5,000 results and Undo for Trash, local labels and IMAP moves
- Connected Follow-ups for messages sent by other clients and a full timeline of repeated completions (section 10)
- Server-side search, automatic discovery, and push sync
- Pause syncing, Linux fingerprint unlock, custom notification schedules and Archive and Reply buttons on alerts (Tray-Notifications)
- Full sender styling, clickable links, trusted sender and domain controls, and inline attachment previews (section 8, Mail content and trust)
- In-place rich rendering, continuous spell checking, separate compose windows, switching between multiple open drafts, multiple signature rules and reopening editor sessions (section 6, Composer)
- Multi-account smart folders, advanced query editing, document text results and search history. Connected smart folders are saved per account.
- Arbitrary provider folders and conversation-wide actions. Connected mail shows related messages across cached folders and supports moves to provider roles such as Archive.
- Pinned and detachable tabs, independent split views, configurable gestures and a desktop activity view. The [connected edit history](docs/read-only-alpha.md#connected-edit-history) is available through the service command
- Inline mail result rows and provider matches in the palette (section 6, Search and command palette)
- Configurable Traditional columns, arbitrary Custom fields including plugin fields and contact photos beyond website icons and initials (sections 5 and 6)
- Resizable, remembered panes (section 2)
- Interface text that follows the system text scale (section 4)
- Choosing a color for a connected account. Colors are currently assigned in account order (section 3)
- A separate Preferences window, additional account settings and a theme editor (section 2)

Update this list when you build one of them.

## Review a sample draft with Draft Tools

Select a saved Work or Personal draft and choose **Check draft** or press
**Ctrl+Shift+D**. Draft Tools and Subject Check run together. The review
shows the suggested text and any issues without changing the saved draft.
Subject Check receives only the subject. For the same checks in the CLI,
run `plunder draft-review work:16 --check` using your own draft ID.

Enabling the Work Follow-ups action also registers **Ctrl+Shift+F** for
the supported sample conversation. Customize these bindings in
**Preferences → Shortcuts → Plugins**. Reassigning a shortcut clears the
old binding in this window. On macOS use Command in place of Ctrl.

With the sample service running, save a plain text draft containing
`{{subject}}`, `{{recipient}}` or `{{file}}`. Attach a small UTF-8 text
file for the last placeholder. Substitute your draft ID and attachment name.

```sh
plunder draft-review work:16 --file agenda.txt
plunder draft-review work:16 --file agenda.txt --apply PREVIEW_TOKEN
plunder draft-review work:16
plunder draft-review work:16 --queue SAVED_TOKEN
```

The first command previews the proposed body. Only the named saved attachment
(up to 32 KiB) is shared with the bundled action. Review the result before
using the printed token. After applying, check the saved body, recipients and
attachment list and use the new token to simulate sending. The outbox command
printed on success cancels the simulation. This workflow never contacts a
mail provider.

## Check the whole repository

With the desktop prerequisites and npm installed, run the same checks as Linux CI. Run `bin/setup-hooks` once to enable [pre-push checks](CONTRIBUTING.md#pre-push-checks) based on the files you change. If you manage Rust with rustup, install the check tools with `rustup component add rustfmt clippy`.

```sh
npm ci --ignore-scripts
bin/check
```

This checks Rust formatting, lints the default Rust workspace members, type-checks the site, SDK and plugin sources, tests each npm workspace and runs the remaining native and core checks. For Node-only work use `npm run typecheck` and `npm test`. Keep the root `Cargo.lock` and `package-lock.json` in version control. Build output and local npm dependencies are ignored.

## Run the plugin tests

The [M5 checklist](MILESTONES.md#m5--plugin-beta-verification) distinguishes the bounded service pilot from the synthetic SDK scenarios. The [blank-subject guard](plugins/blank-subject/index.mts) runs in the simulator and as an [optional check for controlled sending](docs/read-only-alpha.md#required-subject-check). The [source review commands](sdk/README.md#local-source-review) inspect declarations without running plugin code.

Use Node.js 24 or later. The simulator runs trusted local code with synthetic mail.

```sh
node sdk/plugin.test.mjs
```
