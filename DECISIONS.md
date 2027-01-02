# Plunder · Product discovery log

This log records product choices for the [implementation plan](PLAN.md). Confirmed entries take precedence over earlier proposals. Open questions are not defaults.

## Confirmed by the owner · 28 December 2026

| ID | Decision | Implication |
| --- | --- | --- |
| P01 | Start with Gmail API, IMAP and JMAP. Keep the provider layer extensible. | Test all three adapters against shared account, inbox, send and synchronization scenarios. SMTP is the proposed outbound companion for IMAP. |
| P02 | Use one encrypted SQLite mail database per profile. | Required independently of whether the user enables the optional app lock. |
| P03 | Store headers locally and cache new inbox bodies for seven days from receipt by default. Allow per-account changes and clear automatic copies on archive or deletion. | Avoid automatic body or attachment downloads for previews, indexing or plugins. Show when content is unavailable offline. See S01 and S02 for retention and offline exceptions. |
| P04 | Offer an optional password or biometric app lock. | See B04 and S04–S05 for lock behavior. Offer password access where biometrics are unavailable. |
| P05 | Support OpenPGP and S/MIME. | See R01–R03. Key management and decrypted cache retention remain open. |
| P06 | Block remote images by default, with a user option to change this. | Include a per-message exception and a persistent preference. |
| P07 | Offer optional tracking pixel detection and suppression. | Control independently from remote image loading. Enabled by default. |
| P08 | Offer optional removal of tracking parameters from links. | Preserve the original message. Enabled by default. |

## Confirmed by the owner · 29 December 2026

| ID | Decision | Implication |
| --- | --- | --- |
| P09 | Show messages as they arrive during sync, especially the first sync. | Display the newest inbox page as soon as it is stored. Update the list as more headers arrive while sync continues. Fetch recent inbox bodies after headers under P03. Keep attachments on demand. |
| P10 | Keep everyday interactions fast, even during first sync and other background work. | Show useful local results immediately. Reuse encrypted cached data within disk and retention limits (P03, S01–S03). Run routine updates at low priority and yield to user actions. |

## Confirmed by the owner · 2 January 2027

| ID | Decision | Implication |
| --- | --- | --- |
| P11 | Offer circular sender avatars in the message list. Use a sender domain’s favicon when available and initials otherwise. | Cache icons on disk under P02 and S03. In selection mode the checkbox replaces the avatar. |

## Round 1 · Background behavior

| ID | Decision | Expected behavior |
| --- | --- | --- |
| B01 | Keep running after the last window closes | Sync, notifications and enabled plugins continue. |
| B02 | Start at login by default | Users can disable automatic startup. |
| B03 | Run an independent per-user mail service | Mail processing works without the graphical client. |
| B04 | Continue syncing and running authorized plugins under app lock | Hide sensitive notification content. The lock protects the interactive UI while the service retains needed access. |
| B05 | Provide a tray or menu bar icon | Show unread count, quick actions and sync status. |
| B06 | Quit also stops the mail service | Sync, notifications and plugins stop until Plunder is reopened or starts at the next login (B02). Closing the last window still leaves them running (B01). |

Distinguish closing the interface from quitting in any controls.

## Round 2A · Plugin installation and trust

| ID | Confirmed decision |
| --- | --- |
| T01 | Support an integrated browser for the official directory, GitHub repositories and local folders. |
| T02 | Require explicit approval of manifest permissions during installation. |
| T03 | Let users configure plugin permissions separately for each mail account. |
| T04 | Require explicit permission for each external domain. |
| T05 | Allow local commands and scripts only with approval of specific commands and arguments. |
| T06 | Allow autonomous sending subject to configurable plugin, account and recipient restrictions. |
| T07 | Automatically update plugins unless permissions change. Allow per-plugin overrides. |

These decisions describe the intended plugin system. They grant no access to any installed plugin. Release sequencing for the directory and external actions remains open.

## Round 2B · Plugin capabilities and development

| ID | Confirmed decision |
| --- | --- |
| E01 | Support SDK controls, custom layouts using the app component library and fully custom interfaces in isolation. |
| E02 | Permit communication between plugins through explicitly declared, permission-controlled APIs and events. |
| E03 | Support recurring schedules, timers and event triggers. |
| E04 | Provide both an integrated AI plugin builder and external coding-agent integrations. |
| E05 | Allow changes before sending with approval requirements configurable per plugin and action. |
| E06 | Provide private encrypted SQLite databases and key-value storage for plugins. |
| E07 | Allow replacements at supported extension points with a built-in fallback. |
| E08 | Implement as many bundled features as practical through the public plugin SDK. |
| E09 | Deliver a visual workflow builder as a bundled plugin. |
| E10 | Let plugins expose explicitly authorized commands through CLI, IPC and MCP. |

These are product requirements. The release sequence for advanced capabilities remains open.

## Round 3A · Local storage and encryption

| ID | Confirmed decision |
| --- | --- |
| S01 | Configure body caching per account. Support indefinite retention, expiry after a chosen number of days and least-recently-used eviction at a size limit. |
| S02 | Allow offline pinning of messages, folders, labels and whole accounts. |
| S03 | Encrypt all sensitive application data, including attachments, drafts, indexes, plugin storage, cached content and backups. |
| S04 | Keep one SQLCipher key per profile in the OS credential store by default. Save account and SMTP credentials in encrypted SQLite. Offer master-password mode requiring initial unlock before background sync can start. |
| S05 | Support manual app locking and configurable triggers for inactivity, desktop lock and sleep. |
| S06 | Allow selective encrypted backup and restore, including downloaded mail and locally created data, with optional schedules. |
| S07 | Support manual settings export and import, human-readable dotfiles and optional sync through a user-selected storage provider. Handle credentials and private keys separately. |
| S08 | Omit a separate private session mode. |

B04 applies after initial storage unlock. A later app lock hides the interface while authorized background work continues.

## Round 3B · Email security and privacy

| ID | Confirmed decision |
| --- | --- |
| R01 | Design for OpenPGP and S/MIME now. Implement both after core mail workflows stabilize. |
| R02 | Configure encryption by account, identity and recipient with per-message overrides. |
| R03 | Keep indexing of decrypted content and plugin access to it independently configurable and off by default. |
| R04 | Block remote images by default. Allow one-message exceptions and trusted senders and domains per account. |
| R05 | Enable tracking pixel suppression and tracking parameter removal by default, with separate controls and a choice to open original links. |
| R06 | Combine provider classifications, local suspicious-message checks and optional security plugins. |
| R07 | Support disposable addresses and alias services through plugins using a native identity management API. |
| R08 | Configure read receipts by account and sender. Ask by default. |
| R09 | Provide a bundled privacy dashboard plugin backed by core reporting APIs. |
| R10 | Offer a manual privacy screen and automatic activation during screen sharing where supported. |
| R11 | Show HTML mail on a white background in every theme, including dark ones. Do not recolor sender content. |

## Round 4A · Accounts and synchronization

| ID | Confirmed decision |
| --- | --- |
| A01 | Offer automatic discovery by email address, provider setup wizards and advanced manual configuration. |
| A02 | Profiles have independent accounts, preferences, notifications and plugin configurations. |
| A03 | Implement scheduled profile switching and notification rules through a bundled automation plugin. |
| A04 | Default to automatic sync every five minutes. Preserve explicit per-account choices of real-time updates, periodic polling or manual sync. Fall back to polling when real-time updates are unavailable. |
| A05 | Default initial header and metadata indexing to **90 days**. Allow per-account changes including full history. Set body retention separately under P03. |
| A06 | Give each folder or label its own sync inclusion and offline retention controls. |
| A07 | Each sending identity has its own display name, address, signature, reply-to, encryption preferences and composition defaults. |
| A08 | Select identities automatically using the receiving address and configurable rules for recipients, domains, folders and conversation history. |
| A09 | Show account colors, icons and custom names throughout the interface. |
| A10 | Configure offline behavior per account. Provide a dedicated pending operations view for queued actions, failures and conflicts. |

## Round 4B · Inbox and organization

| ID | Confirmed decision |
| --- | --- |
| O01 | Preserve native folders and labels and add local labels usable across providers. |
| O02 | Offer unified Inbox, Sent, Drafts, Archive, Trash and Spam with configurable account membership and visibility. |
| O03 | Prefer provider threading, fall back to local threading and allow manual grouping and splitting. |
| O04 | Configure chronological order, automatic collapse and expansion. |
| O05 | Provide smart mailboxes with predefined conditions, a visual query builder, searches saved as smart folders, advanced expressions and plugin conditions. |
| O06 | Support provider, local and plugin-defined categories. Allow disabling categories entirely. |
| O07 | Prefer provider snooze, with local fallback, custom presets and recurring snoozes. |
| O08 | Support stars, flags, pinned conversations and sidebar favorites for folders, labels, searches, contacts and plugin views. Include a built-in Favorites smart folder for favorited content. |
| O09 | Offer profile-specific sidebar layouts with drag-and-drop ordering, visibility, nested sections, icons, colors and plugin contributions. |
| O10 | Deliver profile-aware Focus mode as a bundled plugin that filters mail and suppresses unrelated notifications. |
| O11 | Deliver private Markdown notes as a bundled plugin with links to messages, reminders and tasks. |
| O12 | Integrate a Waiting for mailbox into Follow-ups with manual tracking and automatic rules. |

## Round 5A · Composition and editing

| ID | Confirmed decision |
| --- | --- |
| C01 | Support plain text, rich text and Markdown with conversion between formats. |
| C02 | Default to rich text initially, configurable per identity. |
| C03 | Open replies inline and new messages in separate windows. Support detaching and reattaching composers. |
| C04 | Offer Markdown source, live inline formatting and split preview. |
| C05 | No dedicated distraction-free writing mode. |
| C06 | Start with basic formatting, lists, links and images. Design for future rich-text extensions. |
| C07 | Support configurable external editors including as the default, with changes synchronized back to the draft. |
| C08 | Support separate and minimized draft windows, a draft switcher, autosave and session restoration. |
| C09 | Autosave locally with optional provider draft synchronization per account. |
| C10 | Support top and bottom posting, inline replies between quoted paragraphs and replying to selected text. |
| C11 | Provide slash commands extensible through the plugin SDK. |
| C12 | Include native spell checking and provide advanced writing assistance through plugins. |

## Round 5B · Signatures, templates and sending

| ID | Confirmed decision |
| --- | --- |
| D01 | Multiple signatures per identity with manual selection and rules for recipients, domains, new messages, replies and forwards. |
| D02 | Support plain text, rich text, HTML and Markdown signatures with embedded images and dynamic variables. |
| D03 | Templates support variables, conditional sections, prompts, attachments and plugin-provided data. |
| D04 | Provide snippets via a bundled plugin with automatic expansion, slash commands and dynamic variables. |
| D05 | Prefer provider scheduling, fall back to the local service and show when the computer must be running. |
| D06 | Use the bundled automation plugin for recurring mail with configurable schedules and approvals. |
| D07 | Default Undo Send to **10 seconds** per account with a visible countdown, immediate-send override and cancellation shortcut. |
| D08 | File picker, drag and drop, clipboard paste, inline images, previews, missing attachment reminders, size warnings, duplicate detection and cloud storage plugins. |
| D09 | Provide a bundled attachment browser plugin using attachment and search APIs. |
| D10 | Configure recipient and identity warnings per account and allow additional plugin checks. |
| D11 | **Design only** for optional mail merge. Cover personalization, previews, rate limits and delivery tracking. No implementation. |
| D12 | Offer configurable default send actions and plugin-defined combinations. |

## Round 6A · Search and filtering

| ID | Confirmed decision |
| --- | --- |
| Q01 | Return local results first and progressively merge provider results. Offer local-only search. |
| Q02 | Support Gmail-compatible operators, extended Boolean expressions, regular expressions and plugin-defined operators. |
| Q03 | Parse common natural-language queries locally. Offer optional AI assistance for complex queries. |
| Q04 | Support inline results and a dedicated search workspace with multiple tabs. |
| Q05 | Search attachment names and types and index text from downloaded PDFs and documents. Offer optional plugin-based OCR and additional formats. |
| Q06 | Provide a filter toolbar, expandable panel and quick-access filter chips. |
| Q07 | Save a search as a smart folder with a name, icon, keyboard shortcut, sidebar placement and optional prompts for parameters. |
| Q08 | Encrypt local search history. Support retention settings, individual deletion and private searches that skip history. |
| Q09 | Design the SDK for semantic search. Defer implementation. |
| Q10 | Use smart folders as live monitors via the bundled automation plugin. |

Use one smart folder model for saved queries. Proposed indexing behavior is to process downloaded attachments in the background, with optional OCR and no automatic downloads for indexing.

## Round 6B · Rules, automation and productivity

| ID | Confirmed decision |
| --- | --- |
| W01 | Offer a simple rule editor and advanced branching workflow editor backed by the same automation engine. |
| W02 | Allow TypeScript rule expressions through the existing plugin runtime and permissions model. |
| W03 | Support full dry-run simulation, previews, conflict checks and execution history. |
| W04 | Support local and provider-side rules. Show where each rule runs and whether the computer must be running. |
| W05 | Support multi-select, all matching results and bulk rule execution with background progress, cancellation and undo where possible. |
| W06 | Provide a unified palette with distinct command, navigation and mail search modes. |
| W07 | Include platform, Gmail and Vim-style shortcut presets, custom bindings and key sequences. |
| W08 | Provide macro recording and replay through the automation engine. |
| W09 | Make every main-window view tab-capable, including plugin views. Support pinning, reordering and session restoration. |
| W10 | Support horizontal and vertical splits with views detachable into independent windows. |
| W11 | Support configurable mouse and trackpad gestures, including plugin actions. |
| W12 | Maintain searchable, filterable activity history with action attribution and reversal of supported operations. |

## Round 7A · AI architecture and privacy

| ID | Confirmed decision |
| --- | --- |
| AI01 | Support commercial providers, local models including Ollama, custom OpenAI-compatible endpoints and plugin-provided models. |
| AI02 | Put the shared AI service and SDK in the core. Deliver individual AI features as plugins. |
| AI03 | Select models per feature, account and plugin with a global default. |
| AI04 | Configure remote sharing by account, provider, plugin and data type, including an always-ask option. |
| AI05 | Enforce strict local-only AI globally and per account through the core, including plugin requests. |
| AI06 | Support configurable redaction and optional local restoration of placeholders. |
| AI07 | Use user-supplied credentials, local models or existing authorized AI tools. |
| AI08 | Track usage, estimated costs and plugin attribution. Provide budgets, spending limits and warnings. |
| AI09 | Scope encrypted, inspectable and editable memory by profile, account and plugin. Support retention controls and disabling memory. |
| AI10 | Provide request previews and optional encrypted history with configurable retention and a logging off switch. |
| AI11 | Allow ordered fallback among approved providers within privacy policies. |
| AI12 | Provide an AI management workspace in the sidebar with configuration in Preferences. |

These choices define product capabilities. They do not authorize sharing actual mail with a model.

## Round 7B · AI-powered mail workflows

| ID | Confirmed decision |
| --- | --- |
| F01 | Summarize individual messages, conversations, selections, folders, smart folders and date ranges. |
| F02 | Offer inbox briefings with configurable schedules, content, prompts and account selection. |
| F03 | Suggest short replies and complete drafts with alternative responses and writing styles. |
| F04 | Build editable writing profiles per identity from explicitly selected examples. |
| F05 | Provide mailbox chat in a dedicated workspace and contextual sidebar with direct source-message citations. |
| F06 | Configure autonomy by agent, account and action with previews, approvals and activity history. |
| F07 | Support custom agents with instructions, tools, triggers, scoped memory and permissions. |
| F08 | Provide reusable prompts with variables, keyboard shortcuts, slash commands, context menus and import/export. |
| F09 | Support automatic categorization and prioritization with user-defined criteria, confidence thresholds and correction feedback. |
| F10 | Extract structured information from mail and attachments using built-in, user-defined and plugin-provided schemas. |
| F11 | Permit approved plugins and MCP servers as agent tools with tool-specific grants and confirmation policies. |
| F12 | Configure workflow previews per agent. Always require approval for actions designated sensitive. |
| F13 | Ship shared AI infrastructure, summarization, assisted composition and custom prompts in v1. Introduce advanced agents later. |

## Round 8 · CLI, external automation and platform integrations

| ID | Confirmed decision |
| --- | --- |
| X01 | Aim for CLI parity with underlying application services wherever practical. |
| X02 | Support human-readable text, JSON, JSON Lines, CSV and custom output templates. |
| X03 | Accommodate a future TUI in the architecture. Defer implementation. |
| X04 | Expose CLI, authenticated local IPC and an optional local HTTP API. |
| X05 | Provide an MCP server with granular grants for search, read, draft, send, organization and plugin tools. |
| X06 | Give each integration its own permission profile, expiration, revocation and activity history. |
| X07 | Offer live event subscriptions via CLI, IPC and optional webhooks. |
| X08 | Provide the full Omarchy integration set with a separately installable Shell plugin. |
| X09 | Ship basic native macOS integrations first. Introduce advanced integrations later. |
| X10 | Provide a global compact floating composer that expands into the full editor. |
| X11 | Provide global quick search across mail, contacts, attachments, commands, smart folders and plugin content. |
| X12 | Ship coding-agent skills for all major development and customization workflows. |

## Round 9 · Configuration, themes and customization

| ID | Confirmed decision |
| --- | --- |
| U01 | Use human-readable TOML with comments. |
| U02 | Support modular files, includes, overrides and profile-specific settings. |
| U03 | Synchronize Preferences and files in both directions, preserving comments, formatting and manual edits wherever possible. |
| U04 | Reload valid changes automatically with validation, diagnostics, history and rollback. |
| U05 | Theme colors, typography, icons, spacing, borders, radii, individual components, animations and visual treatments. |
| U06 | Follow Omarchy themes live with application-specific overrides and independent saved themes. |
| U07 | Provide a visual theme editor with live preview, inspection, creation, import and export. |
| U08 | Combine layout presets and individual controls in named, reusable, exportable layouts. |
| U09 | Support SingleStream, Compact, Dense, Traditional and Custom message lists with field arrangement and plugin fields. |
| U10 | Switch layouts using configurable dimension, profile, display and window-state rules. |
| U11 | Offer direct manipulation, live preview and undo on all supported customization surfaces. |
| U12 | Share configuration bundles via archives and Git repositories with selective import, dependency resolution and permission review. |
| U13 | Expose an inspector in the application and CLI with machine-readable output for coding agents. |
| U14 | Leave out the Relaxed density shown in the Appearance mockup for now. The U09 layouts cover density. |
| U15 | Persist all desktop preferences across restarts using the same per-profile settings store. Keep account data protected under S03. |

SingleStream is the working name for the layout showing sender, subject and a two-line preview.

## Round 10 · Contacts, calendars and productivity

| ID | Confirmed decision |
| --- | --- |
| K01 | Prefer the system address book when available. Fall back to a basic local address book with creation, editing and groups. |
| K02 | Support system and local contacts, Google Contacts, CardDAV, Microsoft contacts and plugin address books. |
| K03 | Offer a contextual contact sidebar and a dedicated contact workspace. |
| K04 | Offer signature-based contact suggestions through an optional plugin. Require approval before applying changes. |
| K05 | Show linked records as a unified contact. Preserve sources and allow manual merge control. |
| K06 | Handle invitations and RSVPs in core. Design for a future calendar plugin and defer its implementation. |
| K07 | Accommodate system, local, Google, Microsoft, CalDAV and plugin calendar sources. |
| K08 | Integrate meeting scheduling into the composer through calendar and conferencing plugins. |
| K09 | Provide a bundled task plugin supporting local tasks and external providers. |
| K10 | Prioritize Todoist, Notion and Apple Reminders integrations. |
| K11 | Build Today as a customizable bundled plugin with an extensible widget system. |
| K12 | Ship contacts, recipient autocomplete, invitation handling and supporting SDK interfaces in v1. Introduce advanced productivity features later. |

## Round 11 · Identity, licensing and delivery

| ID | Confirmed decision |
| --- | --- |
| L01 | Use **Plunder** as the public name of the desktop email client. |
| L02 | Use the MIT license for the client. |
| L03 | Allow commercial, paid and proprietary plugins where licensing permits. |
| L04 | Keep the client free and open source. Support voluntary donations and sponsorships. |
| L05 | Require no application-specific account. Features may connect to hosted services with their own authentication. |
| L06 | Offer optional anonymous usage and performance analytics. Keep collection off by default. |
| L07 | Initially distribute Linux packages for Arch Linux and Omarchy. |
| L08 | Initially distribute a signed and notarized macOS DMG by direct download. |
| L09 | Support the current and previous stable major macOS releases on Apple Silicon and both x86-64 and ARM64 Linux. |
| L10 | Support configurable automatic updates on macOS, package-manager updates on Linux and selectable release channels. |
| L11 | Provide stable, beta and nightly channels with isolated experimental data profiles. |
| L12 | Support curated and community plugin listings with visible trust indicators and independent installation. |
| L13 | Use maintainer-led governance with structured community proposals, a public roadmap and documented contribution processes. |
| L14 | Release a minimal usable mail client first and add functionality incrementally. |
| L15 | Mark every release below 1.0 as a prerelease. |

## After discovery

The [design guide](DESIGN.md) applies these decisions to the interface and links to the design system and wireframes.

See the [release review](REVIEW.md) for proposed sequencing and unresolved choices. The MVP is an early usable release. F13 and K12 remain commitments for v1. Specific release assignments beyond confirmed choices are planning recommendations.
