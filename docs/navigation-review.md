# Desktop and tiled navigation

Reviewed on macOS 27.2.1 arm64 with Qt 6.12.1, using the offscreen software renderer and a disposable fictional mailbox. The [Qt test](../tests/ui.cpp) drives real key events. Run `bin/build` followed by `node tests/navigation.mjs` to regenerate the three-frame report. Open the printed HTML path to inspect the captures at full size. Run `bash .agents/skills/plunder-test/scripts/capture.sh` for the separate design comparisons.

## Keyboard results

| Logical pixels | Expected layout | Observed behavior |
| --- | --- | --- |
| 1440 × 1024, 1120 × 800 | Sidebar, list and reader | Sidebar occupies 232 px including its divider. Selecting a conversation keeps focus in the list. |
| 1119 × 800, 1024 × 768, 900 × 800 | List and reader | The sidebar moves into a drawer. The 360 px list allocation includes its divider and leaves the remaining width for the reader. |
| 899 × 800, 800 × 1000, 640 × 480 | One pane | Esc reveals the list. Return opens the selected message and focuses the reader. Esc restores the list. |

At each size, Tab left the list but Shift+Tab originally skipped it. Adding the list to the tab order fixed all eight cases. Tab and Shift+Tab also restored focus to the visible reader in single-pane mode.

The test moves down and back with J and K, then uses Down to scroll to the last conversation. It checks the account and message ID, focus and scroll offset across Return and Esc, then uses Up to verify the list still handles input. In the 800 × 1000 Tokyo Night recording, the first and last PNGs were identical. The middle frame showed the Personal message “Weekend in Oslo”.

## Visual comparisons

| Reference | Palette and size | Findings |
| --- | --- | --- |
| [Main](../design/wireframes/Main.html), [Inbox-Mac-Dark](../design/wireframes/Inbox-Mac-Dark.html) | Light and Mac dark, 1440 × 1024 | The three panes and focused row align. The sample sidebar includes unread counts and a Sample label. Workspace destinations remain absent. |
| [Omarchy-Inbox](../design/wireframes/Omarchy-Inbox.html) | Tokyo Night, 1440 × 1024 | The layout and selection were checked in the Mac build. Mac controls omit Linux keycaps. Follow-ups actions and destinations remain absent. |
| [Omarchy-List](../design/wireframes/Omarchy-List.html), [Omarchy-Reader](../design/wireframes/Omarchy-Reader.html) | Tokyo Night, 800 × 1000 | Each pane fills the window separately. Back names the current view “Unified inbox”. The sample reader offers Preview and the cover illustration has a different aspect ratio. |

After the focus fix, all five reference-state Qt captures matched their pre-fix PNGs byte for byte. The [design corrections](../DESIGN.md#12-mockup-corrections) and [row notes](../design/components/ConversationRow.md) take precedence over illustrated counts and fixture differences. Native Omarchy on Wayland, screen reader traversal, large text and translated navigation still need review.
