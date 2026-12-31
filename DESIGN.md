# Plunder · Design guide

**Status** Draft updated 31 December 2026. For anyone building or reviewing Plunder's interface, including coding agents and plugin authors.

This guide turns the [plan](PLAN.md), the [product decisions](DECISIONS.md) and the nine [mockups](mockups) into rules you can build from. When sources disagree, follow this order: DECISIONS.md, PLAN.md, this guide, then the mockups.

The [design folder](design/README.md) shows these rules in use, as plain files any person or tool can open:

- [Tokens](design/tokens.json) in five themes.
- [Components](design/components): 23, each with usage notes and an HTML preview.
- [Wireframes](design/wireframes): 66 screens across mail, setup, composing, search, status, preferences, plugins, contacts and AI.

Open `design/index.html` in a browser to browse them all. The same material is on claude.ai as a [design system](https://claude.ai/artifact/U9t7PVUiVAQ3uMJrsQjbqR) and a [canvas](https://claude.ai/artifact/5nTAzP31GyLUi8bBRptj6P), for people the owner has shared them with.

This file is the source for the rules. If anything else disagrees with it, follow this file and correct the other.

- A code such as **U06** points to a confirmed decision.
- **Plan** marks a rule already in PLAN.md.
- **Proposed** marks a choice made here to fill a gap. Change these freely until the first design review.

Contents: [Principles](#1-principles) · [Layout](#2-layout) · [Color](#3-color) · [Type, spacing and shape](#4-type-spacing-and-shape) · [States](#5-states) · [Components](#6-components) · [Keyboard](#7-keyboard) · [Mail content and trust](#8-mail-content-and-trust) · [Writing](#9-writing) · [Plugins](#10-plugins) · [Accessibility](#11-accessibility) · [Mockup corrections](#12-mockup-corrections) · [Settled and open](#13-settled-and-open) · [Review checklist](#14-review-checklist)

## 1. Principles

The plan asks for "a quiet, fast desktop mail client" that works entirely from the keyboard.

1. **Keep pace with the user.** Show the effect of an action immediately and keep the next safe action available, even during first sync (P09–P10). Design the [pending state](#while-work-is-pending) alongside the finished screen.
2. **Mail comes first.** The message is the brightest, largest thing on screen. Color is reserved for selection, unread mail, accounts, labels and status.
3. **The keyboard is a complete path.** Every action has a named command. Focus is always visible, and going back returns you to where you were.
4. **Say what is true.** Show offline, stale, partial and uncertain states plainly. Never imply that a message was delivered, a search was complete or a plugin was contained unless the app knows it.
5. **Belong to the desktop.** Mac uses native window controls and menus. Omarchy uses its live theme, borderless and tiled. Structure and behavior stay the same on both.
6. **Customization cannot break legibility.** Themes and layouts can change almost everything (U05, U08), but contrast, focus and minimum sizes are enforced.

## 2. Layout

All sizes are logical pixels.

### Default window widths (Plan)

| Window width | Panes |
| --- | --- |
| 1120 and up | Sidebar 232, conversation list 360, reader takes the rest. Minimums 184, 288 and 480. |
| 900–1119 | Sidebar becomes a drawer. List and reader stay. |
| Below 900 | One pane. Shows the reader if a conversation is selected, otherwise the list. |

- Collapse a pane earlier if scaling or translation breaks a minimum. Never shrink text to fit.
- Panes resize by dragging, reset on double-click and are remembered per window.
- Back restores the selected conversation, keyboard focus and scroll position.
- When toolbar actions run out of room, move secondary ones into the overflow menu.
- The drawer opens with focus on the current view, dims the window with `scrim`, and closes on Escape or after a choice.
- When there is one pane, the list header holds: open sidebar, view title, filter, search, Compose. The reader toolbar starts with: open sidebar, then Back, a chevron with the view's name.
- When the toolbar is too narrow for a 240-wide search field, show a search icon button instead.

### Main window

Use this arrangement for Linux and classic Mac windows. The unified Mac mail window changes the first row as described below.

| Region | Contents, in order |
| --- | --- |
| Sidebar | Compose, mail views with unread counts, Accounts, Labels, plugin sections. Profile and Preferences stay pinned at the bottom. |
| List header | Current view and its menu, filter button. |
| List | Conversation rows. |
| Toolbar, 56 high | Archive, Trash, Mark read or unread, Label, Reply, More. Search sits at the trailing edge. |
| Reader | Subject and labels, collapsed earlier messages, open message, attachments, reply field. |

- Sidebar counts are unread conversations, on every mail view, account and label (Plan). Drafts shows its total.
- The reader shows the message date beside the subject and its time in the message header.
- A plugin workspace replaces the list and reader. The sidebar stays.
- Limit message text to about 72 characters per line, aligned to the leading edge of the reader. Images and wide mail may use the full width. *(Proposed)*
- Preferences is a 1100 × 800 window with a 248 sidebar. Each pane has labels on the left and one control column on the right.

### Unified Mac mail window

Use [Main](design/wireframes/Main.html) and [Inbox-Mac-Dark](design/wireframes/Inbox-Mac-Dark.html) at 1440 × 1024 for the docked state. [Start-Sample](design/wireframes/Start-Sample.html) shows the Sample label. This layout applies to the Cocoa mail window with expanded client area support (Qt 6.9+). Preferences and separate dialogs keep their own headers.

- **One 56 px row.** Hide the visible title while keeping the window name available to the system. Let AppKit position the window buttons. Measure their actual edge and clearance again after full screen or a display change, including when the system and app use opposite reading directions. Align controls to the buttons without moving the bottom divider. Blank space drags the window and double-click follows the system setting. Controls take precedence.
- **Docked.** Put the sidebar toggle at the trailing edge of the sidebar header. Reserve the space between the window buttons and toggle for the muted Sample label in sample mail. Start navigation directly below. Move Compose to a 36 × 36 square-pen button after Filter in the list header. Keep Search at the trailing edge of the reader toolbar. When visible, the 40 px tab strip sits below the header across the panes.
- **Hidden.** Move the toggle to the start of the list header or the single visible pane, after any native buttons on that edge. Move Sample into the visible toolbar. Keep Compose available in the single-pane reader after More. Preserve Back before the mail actions. Collapse Search to an icon and move secondary actions to More as space runs out.
- **Interaction.** The button and View menu share **Hide Sidebar** and **Show Sidebar**. Above the docking threshold, hiding affects only this window. Keep its choice across resizing, along with selection, query and scroll position. Return focus to mail if the focused sidebar disappears. Below the threshold the same command opens or dismisses the drawer without changing the docked choice. Keep it unavailable during lock, masking and modal editing.
- **Widths.** Dock by default at 1120 and above. Turning off **Collapse sidebar in narrow windows** permits docking from 960, with the sidebar and list shrinking toward their minimums. Below 900, keep one mail pane. The classic layout retains the full sidebar Compose button and uses the menu icon for its drawer.

## 3. Color

Components use semantic tokens only, never raw colors or theme keys.

### Tokens

The Light column follows the Mac mockups. See Inbox-Mac-Dark for the dark reference. Tokyo Night is the test fixture and comes from the mapping below.

| Token | Use | Light | Mac dark | Tokyo Night |
| --- | --- | --- | --- | --- |
| `surface-window` | List, reader, Preferences | `#ffffff` | `#1c1d21` | `#1a1b26` |
| `surface-sidebar` | Sidebar | `#d2e2f5` | `#24262c` | `#13141c` |
| `surface-raised` | Menus, popovers, palette | `#ffffff` | `#27292f` | `#24283b` |
| `selection-quiet` | Selected sidebar item, or a selected row without focus | `#bad3f5` | `#2f3f5c` | `#292e42` |
| `selection-strong` | Selected row in the focused list | `#0164f1` | `#0a5fe0` | `#292e42` with a `focus` outline |
| `selection-on-strong` | Everything on `selection-strong` | `#ffffff` | `#ffffff` | `#c0caf5` |
| `text-primary` | Main text | `#16181d` | `#f2f3f5` | `#c0caf5` |
| `text-muted` | Previews, times, descriptions | `#4a515c` | `#a9afba` | `#8b95bf` |
| `divider` | Decorative lines | `#dde1e7` | `#34373e` | `#292e42` |
| `divider-sidebar` | Lines on the sidebar | `#b3c7e0` | `#34373e` | `#292e42` |
| `control-border` | Fields, buttons, switches that are off | `#6b7280` | `#858c98` | `#717aa4` |
| `accent-fill` | Primary button, switch that is on | `#0164f1` | `#0a5fe0` | `#7aa2f7` |
| `accent-on-fill` | Text and icons on `accent-fill` | `#ffffff` | `#ffffff` | `#000000` |
| `accent-text` | Links, active icons, unread dot | `#0a50c2` | `#78b0ff` | `#7aa2f7` |
| `focus` | Focus ring | `#0a50c2` | `#78b0ff` | `#7aa2f7` |
| `status-success` | Connected, completed | `#146329` | `#5fd07a` | `#9ece6a` |
| `status-warning` | Needs attention, held | `#7a4b00` | `#f0b95a` | `#e0af68` |
| `status-danger` | Failed, destructive | `#a81e14` | `#ff8a80` | `#f7768e` |

### Mac mail sidebar

Use these overrides only in the unified Light and Mac dark mail window. Other themes and classic windows retain the shared roles above. Keep the conversation selection independent of window activation.

| Role | Use | Light | Mac dark | Shared fallback |
| --- | --- | --- | --- | --- |
| `mail-sidebar` | Dock and drawer background | `#f3f3f5` | `#252528` | `surface-sidebar` |
| `mail-selection` | Current view in an active window and navigation hover | `#dfe5ed` | `#414751` | `selection-quiet` |
| `mail-inactive` | Current view in an inactive window | `#e6e6e8` | `#363639` | `selection-quiet` |
| `mail-divider` | Sidebar edge and footer rule | `#d9d9dc` | `#39393d` | `divider-sidebar` |

### Following an Omarchy theme

Omarchy themes update live (U06). Read the current theme's `colors.toml` and map it as follows. *(Proposed)*

| Plunder token | Omarchy key | Minimum contrast |
| --- | --- | --- |
| `surface-window` | `background` | |
| `surface-sidebar` | `dark_background` | |
| `surface-raised` | `lighter_background` | |
| `selection-quiet`, `selection-strong`, `divider` | `selection` | |
| `text-primary` | `bright_foreground` | 4.5:1 |
| `text-muted` | `dark_foreground` | 4.5:1 |
| `accent-fill` | `accent` | |
| `accent-on-fill` | Best of `background`, `bright_foreground`, black, white | 4.5:1 |
| `accent-text` | `accent` | 4.5:1 |
| `focus` | `accent` | 3:1 |
| `control-border` | `dark_foreground` | 3:1 |
| `status-success`, `status-warning`, `status-danger` | `green`, `yellow`, `red` | 4.5:1 |
| `hue-*` account and label icons | Icon colors below, for a light or dark background | 3:1 |
| `scrim`, `shadow-popover`, `chip-*` | Not themed. Use the light or dark values. | |

**Contrast repair.** Check each foreground against all four theme surfaces. If it misses its minimum, blend it toward `text-primary` in 5% steps until it passes. Never adjust the surfaces.

This was calculated for the 24 themes installed with Omarchy on 28 December 2026:

- All 24 contain the required keys, and all reach the minimums after repair. `text-primary` never needed repair.
- **`text-muted` needed repair in all 24.** Using `dark_foreground` directly would make previews and timestamps hard to read everywhere.
- Repair pulls hues together. In Gruvbox, repaired red and yellow are nearly the same. Monochrome themes such as Vantablack and White start that way. **Status must therefore always carry an icon or a word.**

Read theme files only. Keep the last valid palette if a file is missing, half-written or malformed (Plan). Generic Linux uses the Light or Mac dark column, following the system preference.

### Account and label colors

Users choose from a small named set, shown with the account's icon and name (A09). *(Proposed values)*

| Name | Icon on light | Icon on dark, and chip fill |
| --- | --- | --- |
| Blue | `#0a5fe0` | `#7aa2f7` |
| Purple | `#6b4fd8` | `#bb9af7` |
| Teal | `#0b7a75` | `#5cc9c5` |
| Orange | `#a85400` | `#ff9e64` |
| Pink | `#b8327a` | `#f2a0cc` |
| Gray | `#5b6472` | `#a0a8c8` |

Label chips use the last column as their fill in every theme, with `#10111b` text. Accounts use a dot or icon, never a chip, so the two are easy to tell apart.

## 4. Type, spacing and shape

Use the system interface font, and the system monospace font only for times and keycaps. Sizes are proposed except reading text, which the plan sets at 16.

| Style | Size / line | Weight | Use |
| --- | --- | --- | --- |
| Title | 24 / 30 | 700 | Subject, workspace title |
| Heading | 16 / 22 | 600 | Preferences section, popover title |
| Reading | 16 / 26 | 400 | Message body, composer |
| Interface | 14 / 20 | 400 | Sidebar, buttons, fields, subject in list |
| Interface strong | 14 / 20 | 600 | Unread sender, sender in reader |
| Small | 13 / 18 | 400 | Preview, description, section label |
| Time | 12 / 16 | 400 | Message and reminder times, monospace |
| Keycap | 12 / 16 | 500 | Shortcut hints |

Message text size is a user setting and does not affect the interface. Interface text follows the system text scale.

| Property | Values |
| --- | --- |
| Spacing (Plan) | 4, 8, 12, 16, 24 |
| Radius | 4 for chips and keycaps, 8 for controls and rows, 12 for popovers and dialogs |
| Border | 1. Focus ring is 2. |
| Shadow | Popovers, palette and dialogs only. Panes are separated by dividers. |
| Icons | 20 in a 24 box, outline style, 1.5 stroke, one licensed family. Filled only for an active star or flag. |
| Pointer target | At least 32 × 32 |
| Motion | 120 ms for hover and popovers, 180 ms for drawers and panes. Never delay input for an animation. |

With reduced motion on, replace movement with an instant change. The undo countdown stays, as text.

## 5. States

Focus, selection, unread and hover are separate and can all apply to one row (Plan).

| State | Appearance |
| --- | --- |
| Hover | Subtle surface change. Never the only way to discover an action. |
| Selected, list focused | `selection-strong` |
| Selected, focus elsewhere | `selection-quiet`, no outline |
| Focused | 2 px `focus` ring. On `selection-strong` in Mac themes, use an inset white ring. |
| Unread | Dot plus a semibold sender. Read senders use regular weight. |
| Disabled | Muted and inert. Explain why if it isn't obvious. |
| Multi-selected | Checkbox plus `selection-quiet`. A bar shows the count and scope. |

### While work is pending

Design each interaction through the next input. Specify what the user sees immediately, where focus goes, which actions remain available and what happens if the request fails.

- **Start with what is known.** Show cached content and enable each command as soon as its target, permissions and required data are known. Use the same rules for buttons, menus and shortcuts. A body download or automatic read update should leave header actions available.
- **Keep the user moving.** Reflect reversible edits in the list, reader and affected counts immediately. Accept successive actions on other items while earlier writes finish. Keep navigation, typing and scrolling available. Avoid moving controls as progress appears.
- **Keep feedback honest.** Use local progress for work that must wait. Explain genuine conflicts and preserve required confirmations. A queued request can show as pending. Reserve success messages for confirmed outcomes, especially sending and permanent deletion.
- **Recover in place.** Restore only the change that failed. Preserve later actions, the current focus, scroll position and unsaved text. If the outcome is uncertain, identify the affected item and explain how to check it before retrying.

### Loading, empty and failed

- **Loading.** Show cached mail immediately. Use a progress line in the affected region, never a full-window spinner.
- **Empty.** One sentence, plus one useful action if there is one.
- **Failed.** Show the error beside the affected account or item with what happened, what is safe and what to do next. Keep cached mail visible.
- **Not downloaded.** Show headers with "Message not downloaded" and a Download action (P03).

### Account status

| State | Icon | Label |
| --- | --- | --- |
| Up to date | Check | Connected |
| Syncing | Progress | Syncing |
| Offline | Crossed cloud | Offline |
| Paused by the user | Pause | Paused |
| Blocked by the provider or network | Warning | Blocked |
| Sign-in expired | Key | Sign in needed |

## 6. Components

### Conversation row

The default **SingleStream** row is 96 high: sender and time, subject, then a two-line preview.

- A leading 24-wide gutter holds the unread dot. The star sits at the trailing edge beside the attachment icon, so a row can show both. Trailing order: attachment, star, time.
- In unified views, add the account's dot and name on the subject line.
- Truncate the sender before the time. Truncate the subject and preview at the end.
- If the preview is not stored locally, leave it out. Don't download mail to fill it (P03).
- Other layouts (U09): Compact 56 with two lines, Dense 32 with one, Traditional with columns, and Custom. *(Heights proposed)*

### Message header

- Avatar, sender, then "To me" with the account name. The time and message actions sit at the trailing edge.
- The sender's address is hidden behind a "Show address" button and shown on the recipient line. It is always visible when there is a warning. *(Proposed)*
- An earlier message collapses to one line: chevron, sender, start of the text, time. Activating it shows the full text in place.

### Toasts

A toast confirms a finished action, such as "Archived", with Undo when that action can be undone. It never takes focus. Conditions that last use a notice. *(Proposed)*

### Buttons and menus

- Use at most one filled primary button per surface. Other buttons are outlined.
- Icon-only buttons have an accessible name and a tooltip showing the shortcut.
- Popovers are anchored to their button, open with the first or suggested item focused, and return focus on close.

### Preferences

- Changes apply immediately. There is no Save button. Destructive actions ask first (Plan).
- Align every control, including switches, to the leading edge of the control column.
- Put short help text under the label. If a value comes from a TOML file, say which one (U03).

### Search and command palette

One palette has three modes: Mail, Commands and Go to (W06). Ctrl+K or Command+K opens Mail (Plan).

- Show the account scope and whether results are local or from the provider.
- Local results appear first. Provider results merge in without moving the highlighted item (Q01).
- Escape returns to the previous place with its focus intact.

### Composer

- Replies open inline. New messages open in a window. Either can be detached or reattached without losing the cursor or undo history (C03).
- The From identity is always visible, with the account's color and name.
- A reply adds "Re: " only if the subject does not already start with it.
- Closing with unsaved changes asks first, with "Keep editing" focused.
- Show the draft state in words: Saving, Saved, Couldn't save.
- After Send, show "Sending in 10 seconds" with **Undo** and **Send now** (D07).

### Pending mail

| State | Label | Actions |
| --- | --- | --- |
| Queued | Sending in 8 seconds, or Waiting for connection | Undo, Send now |
| Checking | Checking | |
| Held | Not sent, followed by the reason | Edit, Retry, View plugin |
| Dispatching | Sending | |
| Accepted | Sent | |
| Rejected | Not sent, followed by the reason | Edit, Retry |
| Uncertain | May have been sent | Check again, View sent mail, Send again anyway |

Uncertain mail never shows a plain Retry. "Send again anyway" warns that the recipient could receive two copies.

### Lock and privacy screen

- The lock screen shows the app name and unlock control only. It has no counts, names or subjects.
- Locked notifications say "New mail" without a sender or subject (B04).
- The privacy screen masks names, addresses, subjects, previews and content but keeps the layout in place (R10).

## 7. Keyboard

| Action | Linux | Mac |
| --- | --- | --- |
| New message | Ctrl+N | Command+N |
| Reply | Ctrl+R | Command+R |
| Search mail | Ctrl+K | Command+K |
| Next / previous conversation | J / K | J / K |
| Archive | E | E |
| Star | S | S |
| Dismiss, then go back | Escape | Escape |

- Single-letter keys pause during text entry, input-method composition and shortcut capture (Plan).
- Escape closes the topmost temporary surface before it navigates back.
- Tab moves between regions and controls. Arrow keys move within lists, menus and toolbars. *(Proposed)*
- Selection follows the message, not its position. When undo, sync or a filter moves rows, the same message stays selected and in view.
- With the list focused, E acts on the focused message even if the reader is empty. When a row leaves the view, move focus to the next row, or the previous row at the end. Each deliberate press can act on the new target immediately. Ignore held-key auto-repeat for Archive. Moving focus alone must never fetch the body or mark it read.
- Omarchy shows keycaps on Compose, Search and Reply. Mac shows shortcuts in menus and tooltips.
- Drag and drop always has a keyboard alternative.

## 8. Mail content and trust

- **Sender content stays in the reader.** It cannot style, cover or imitate app controls. Warnings, permission prompts and identity details sit outside it.
- **Plain text** follows the app theme. **HTML mail** always appears on a white sheet, including in dark themes (R11).
- **Remote images** are blocked by default (P06). Show one bar above the message: "Remote images blocked", with **Show once** and a menu to trust the sender or domain.
- **Tracking protection** is reported as a quiet detail that opens a list, not as an alert.
- **Suspicious mail** gets a warning with its reason and source, such as "The link text says northline.studio but opens another site."
- **Sender address** is one action away on every message, and always visible when there is a warning.
- **AI text** is labeled and shown before insertion. Generating never sends (Plan). Say whether a request stays on this computer or name the provider it goes to.

## 9. Writing

- Use sentence case on every platform: "Add account", "Mark complete".
- Name the action on the button: "Remove account", not "OK". Add an ellipsis only when more input is needed.
- Call the window **Preferences**, a person's setup a **profile**, and a mail login an **account**.
- Say "conversation" for a thread and "message" for a single mail.
- Avoid exclamation marks, blame and internal terms such as "dispatch", "sync cursor" or "FTS".

| Instead of | Write |
| --- | --- |
| Error: AUTH_EXPIRED | Work needs you to sign in again. Your downloaded mail is still here. |
| Delivered! | Sent |
| No data | No conversations match this search. |
| Transport failure, retry? | We couldn't confirm that this was sent. Check your sent mail before sending again. |

## 10. Plugins

- Standard plugins supply data, labels and actions. Plunder draws the controls, so theme, density and keyboard behavior come automatically.
- Fully custom interfaces run in an isolated surface (E01). They receive theme tokens, but cannot draw outside their frame.
- Plunder always owns access screens, destructive confirmations and account identity. Label these surfaces with the plugin's name so its role is clear.
- A plugin adds at most one icon to the message header by default. Others go in the overflow menu. *(Proposed)*
- Show access per account in plain words, such as "Read message headers · Work" (T03).
- If a plugin fails or is disabled, remove its controls and keep the user's place. A saved tab or list field shows a placeholder.

Use [Follow-ups](plugins/follow-ups/index.mts) as the reference for a message action, sidebar section, workspace and Preferences pane.

## 11. Accessibility

- Text meets 4.5:1. Focus rings, control borders and meaningful icons meet 3:1. This applies to user themes too.
- Never use color alone for unread, errors, connection or account identity.
- Every control has a role, name and state for VoiceOver and Orca. A row reads as sender, subject, time, then unread, starred and attachment.
- Announce new results, send status and errors without moving focus.
- Support large text, long translations and right-to-left layouts. Mirror panes and directional icons, but not times, addresses or keycaps.

## 12. Mockup corrections

The mockups remain the visual direction. Build these details differently.

| Mockup | Shows | Build |
| --- | --- | --- |
| All | KMail name, including the shortcut preset | Plunder (L01) |
| Mac inbox | Separate title and sidebar Compose button | Unified 56 px header, sidebar toggle and list Compose icon on supported windows |
| Inboxes | The star takes the unread dot's place, so a starred unread row is ambiguous | Separate positions |
| Inboxes | Read and unread senders both bold | Semibold for unread only |
| Omarchy inbox | Selected row and focused row look the same | Separate selection and focus |
| Appearance | Light, Dark, Follow Omarchy | Add System (Plan) |
| Appearance | Compact, Default, Relaxed density | The five list layouts (U09). Relaxed is left out for now (U14). |
| Accounts | Sync mail set to All time | 90 days by default (A05) |
| Preferences | Eight panes, plus Plugins | Add Profiles, Privacy and security, and AI (Plan) |
| Preferences | Switches align left in some panes and right in others | Leading edge of the control column |
| Plugin pane | Access without accounts | Access for each account (T03) |
| Plugin workspace | A message excerpt in a plugin limited to headers | Plunder-owned preview, or headers only (Plan) |
| Buttons | Mix of "Add Account" and "Mark complete" | Sentence case |
| Sidebar | "Settings" opens "Preferences" | Preferences in both places |

See the [screen inventory](design/wireframes.json) for the current references. The [drawer](design/wireframes/Drawer.html) illustrates the intermediate layout. Use the unified Mac rules above for its native header.

## 13. Settled and open

Settled by the owner on 28 December 2026 and recorded in [DECISIONS.md](DECISIONS.md):

1. **HTML mail in dark themes** (R11) keeps a white background. Sender content is not recolored.
2. **Relaxed density** (U14) is left out for now. The five list layouts cover density.
3. **Quit** (B06) also stops the mail service. Closing the last window does not (B01). Label the command "Quit Plunder" and say once that mail stops syncing until it is reopened.

**Brand update · 31 December 2026.** Use the [paper ship artwork](packaging/brand/Brand/) for Plunder’s identity. Use the supplied app tile for launchers, the standard mark on light surfaces and the reverse mark on dark surfaces. Preserve the proportions and clear space. The red pennant is decorative. Keep functional icons and theme colors independent.

## 14. Review checklist

- [ ] Uses semantic tokens only, in Light, Mac dark, Tokyo Night, one light Omarchy theme and one monochrome theme.
- [ ] Works at 640 × 480, 800 × 1000, 1024 × 768, 1100 × 800 and 1440 × 1024 as applicable.
- [ ] On Mac, check docked, hidden and drawer states, inactive selection, tab placement, native button clearance and focus after resizing. Verify the View command and toolbar button agree.
- [ ] Every action works from the keyboard, focus is visible, and Escape returns to the right place.
- [ ] With a slow dependency, the first input gives visible feedback and the next safe keyboard or pointer action works before the reply. Check idle and during sync.
- [ ] A failed or late reply preserves later actions, focus, scroll position and edits. Pending and confirmed outcomes are distinguishable.
- [ ] Matches its wireframe side by side at the listed size, and each component matches the sizes in its note.
- [ ] Anything specified but not built is listed in the README.
- [ ] Unread, selected, focused and hover states are distinct, including in combination.
- [ ] Loading, empty, offline, failed and not-downloaded states are designed.
- [ ] Passes with large text, a long translation, right-to-left layout, reduced motion and a screen reader.
- [ ] Copy follows section 9 and claims nothing the app cannot confirm.
- [ ] Screenshots use the fixed fixture: Monday 28 December 2026, 10:45, with fictional mail.
