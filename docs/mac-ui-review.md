# Mac mail and desktop UI review · 31 December 2026

The [design guide](../DESIGN.md) and [Mac mail window references](../DESIGN.md#unified-mac-mail-window) incorporate the unified title bar, quieter sidebar, relocated Compose action and per-window sidebar choice introduced in `6f60e91`. The table records what changed after the initial review.

## Findings and verification

| Area | Change | How to check |
| --- | --- | --- |
| [Mac sidebar](../apps/desktop/qml/Sidebar.qml) | Raised the navigation hit area from 30 to at least 32 px. Kept the 2 px gap. | Compare [Main](../design/wireframes/Main.html) and [Mac dark](../design/wireframes/Inbox-Mac-Dark.html). Check the dock at 1440 and at 960 with automatic collapse off. |
| [Privacy screen](../apps/desktop/qml/PrivacyScreen.qml) | The mask uses the same list width as mail. Unified tabs now sit below the header without duplicating it. | Open two tabs, turn off automatic sidebar collapse, resize to 960 × 768 and toggle privacy. The list allocation stays 288 px including its divider. The first row starts at y = 100 with tabs. |
| [Sample selection](../apps/desktop/qml/SampleSelection.qml) | Added Select conversations, range selection, checkboxes, a count and bulk actions. Only the keyboard row has a focus ring. Edits use the existing service limit of 100 messages. | Compare [Bulk-Select](../design/wireframes/Bulk-Select.html). Select three rows, archive, verify in another window and undo. Change the mailbox from another client while selecting and check that the stale selection clears. |
| [Command palette](../apps/desktop/qml/SearchSheet.qml) | Grouped Mail, Commands and Go to in a bordered control with an accent fill. Added command icons. | Open Search, press Tab and type “archive”. Check the command icon, input focus and separate result ring against [Search-Commands](../design/wireframes/Search-Commands.html). |
| [Markdown editor](../apps/desktop/qml/DraftEditor.qml) | Grouped Source and Split beside the format selector. Inline replies retain the compact preview toggle. | Compare [Compose-Markdown](../design/wireframes/Compose-Markdown.html). Switch back with the keyboard and verify the source is unchanged. Live editing remains outside preview scope. |
| [Reader artwork](../apps/desktop/qml/Reader.qml) | Rounded the sample cover corners and capped the one-pane cover at 220 px. The desktop cap remains 240 px. | At 800 × 1000, compare the image and attachment position with [Omarchy-Reader](../design/wireframes/Omarchy-Reader.html). |
| [Time typography](../design/tokens.json) | Added a regular 12/16 monospace Time style to match the existing wireframes. Keycaps retain medium weight. | Check the list, reader, earlier messages and Follow-ups. |

## Coverage and limits

The checks used fictional mail on macOS 27.2.1 arm64 with Qt 6.12.1. The [screen inventory](../design/wireframes.json) lists logical dimensions.

| References and states | Result |
| --- | --- |
| Main and Inbox-Mac-Dark, Cocoa window | Compared 1440 × 1024 references with 1440 × 995 captures limited by the display. Header alignment, sidebar colors, 232/360 pane allocations, unread dots and attachment/star order held. Qt grabs omit native window buttons. Cocoa tests verified clearance, View menu, minimize and full-screen return. Also inspected 1024 × 768 and 640 × 480. |
| Omarchy-Inbox at 1440 × 1024, Omarchy-Reader and Omarchy-List at 800 × 1000 | Offscreen Tokyo Night on Mac. The one-pane transition and focused list were visible. Mac suppresses Linux keycaps. |
| Prefs-Accounts-Mac and Prefs-Notifications at 1100 × 800, Start-Email and Start-Manual at 900 × 680 | The control columns and setup field alignment held. The sample account reports Sample and limits sync controls. Setup uses two steps with separate mailbox permissions. The four-step provider discovery illustration exceeds current scope. |
| Compose at 800 × 680, Compose-Markdown at 1100 × 680, Search-Commands and Pending at 1440 × 1024 | Offscreen light palette. Compared editor crops, split preview, command selection and the pending simulation. Raw rich-text markup, a sheet for new mail and the smaller pending simulation are [known scope gaps](../README.md#designed-but-not-built-yet). |
| Bulk-Select at 1440 × 1024 and Privacy-Screen with tabs at 960 × 768 | Offscreen with Mac pane geometry and the classic palette. Checked the selection count, focus ring, action layout and masked list alignment. |
| Privacy-Screen and Plugin-Action at 1440 × 1024 | Checked the classic masked window and the Tokyo Night reminder popover with Tomorrow focused. |

The Qt checks passed for native menus, unified sidebar, keyboard round trips across eight widths, mirrored popups, reader scrolling, account setup, notifications, privacy masking, palette modes, draft formats, closing unsaved edits and pending simulation. The sidebar test includes 959/960, 1119/1120, 899/900, scroll preservation and disabled toggling while editing.

The initial `followUpAgenda`, `manualLock` and `reminderPopover` failures came from the Mac worker build. A standalone process terminated when it installed the named sandbox under SDK 27.2. The same probe succeeded under SDK 26.5 outside an existing sandbox. The [build configuration](../CMakeLists.txt) selects SDK 26 for the service and core tests when the default is 27 and the compatible SDK is installed. The worker still requires confinement. All three checks passed after the rebuild.

[Plugin-Workspace](../design/wireframes/Plugin-Workspace.html) at 1440 × 1024 and [Lock](../design/wireframes/Lock.html) at 900 × 680 were reviewed in Tokyo Night after the rebuild. The test schedules one reminder. The Mac lock screen delegates authentication to the system, so it presents one Unlock button.

This was a targeted review. Native Wayland, VoiceOver, large text, long translations, reduced motion, live sync under load, inactive Cocoa colors and exact-height unified 1440 × 1024 rendering remain unverified.
