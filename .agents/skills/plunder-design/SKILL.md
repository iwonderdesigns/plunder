---
name: plunder-design
description: Implement or audit Plunder's native Qt Quick interface against the design system, including layouts, keyboard focus, themes, accessibility, preferences and plugin surfaces.
---

# Apply the Plunder design system

## Find the source for the change

Check the current working tree before coding. Re-read changed guidance and inspect existing controls, including uncommitted edits by other contributors. Use the project precedence in `AGENTS.md`. Apply the corrections in section 12 of `DESIGN.md` even if an older illustration differs.

Read the matching sections of `DESIGN.md` and `design/README.md`. Look up the screen ID and logical dimensions in `design/wireframes.json`, then inspect `design/wireframes/<id>.html`. Read the relevant `design/components/<Name>.md` and its HTML example. For inbox work start with Main, Omarchy-Inbox, Omarchy-Reader and Omarchy-List. The older mockups carry a previous name.

Before implementing, make a short checklist for the affected controls. Include exact geometry, padding, type weight and line height, icon size and order, colors, visibility rules and behavior in each relevant state. Check nested controls too. For example, a toolbar search field can involve TextField, IconButton, Icon and Keycap. Use the written component notes for details omitted by a screen.

Trace the semantic values from `design/tokens.json` through `apps/desktop/assets.mjs` and `apps/desktop/platform/theme.cpp`. Reuse the shared controls in `apps/desktop/qml/controls/`, such as `Ink`, `Glyph`, `Tool`, `Sheet` and `ActionMenu`. Screens live one level up. Build native controls from the references. Use the guide's hierarchy and named roles for type, surfaces, selection and focus. For a requested design-system edit, regenerate with `node design/build.mjs` and inspect the generated diff. Leave the design sources intact when implementing an existing reference.

Check icons against `design/components/Icon.html`. The asset compiler already converts CSS `#rrggbbaa` to Qt `#aarrggbb`. Verify opacity on scrims, shadows and popovers without converting a second time.

## Review the interaction

- Apply [While work is pending](../../../DESIGN.md#while-work-is-pending) before choosing a loading state. Walk through two consecutive actions with a slow provider. Identify the immediate visible change, next focus target, available commands and recovery path. Review every disabled control against the data or permission it actually needs.
- Check the same sequence by keyboard and pointer. For example, focus an unopened row and press E three times with the first write still pending. Each press should act on the newly focused row. Check the empty list, a rejected middle move and a late refresh after the user navigates away.
- At 1120 logical pixels and above, start with a 232-pixel sidebar and a 360-pixel list. Between 900 and 1119, switch the sidebar to a drawer. Below 900, give the list or reader the available width. Test both sides of an affected breakpoint.
- Keep focus distinct from selection and unread status. Verify the command with a pointer and keyboard. Escape dismisses the topmost surface first. Returning to the list restores the selection and scroll position. Single-letter shortcuts must stay inactive during text entry.
- Route window close and editor cancel through the same unsaved-draft check. Focus **Keep editing** in the confirmation. Verify that it preserves the text and that **Discard** closes the window only if the user requested window close.
- Check right-to-left layouts with an RTL locale. Verify leading and trailing edges in the window, drawer, popup content and toast. Inspect field padding on the glyph side, including fields without a frame.
- Give icon-only controls accessible names and tooltips. Check long subjects, empty states, narrow panes, large text, dark mode and high contrast. Preserve native Mac command conventions and Linux keycaps.
- Follow the contrast rules in section 3 of `DESIGN.md` for Omarchy changes. Keep the last valid palette through a partial theme update. Use semantic colors in QML and retain the original theme surfaces.

## Recheck previously missed details

Use the latest notes for exact values. When touching these areas, check the following examples in the rendered UI.

- **ConversationRow and NavItem** — Check an unread, starred message with an attachment. Preserve the unread gutter, trailing attachment, star and time order, account indication and selected colors. Verify unread counts and the Drafts total. Track selection by message identity through undo and filtering.
- **Keycap, Button and IconButton** — Give each shortcut key its own cap on Linux. Check menu chevrons, target sizes and the focus ring on filled controls. Check platform differences against section 7.
- **Search and filters** — Use the same folder, unread and query predicates for the result count and the displayed rows. A new query starts at the top. Clearing it or toggling unread keeps the selected message if it still matches.
- **Drawer and reader** — Check the selected view on opening the drawer, focus on return, narrow toolbar action order, search collapse, address disclosure, message date and time placement. Archived or trashed drafts and sent mail still show recipient details. Match the Restore label to the destination and disable key repeat for the archive shortcut.
- **Reader focus** — On narrow layouts, opening the reader or resizing into it should focus the scrollable message. Verify arrow keys, Page Up/Down, Home/End and Space/Shift+Space. Changing messages resets scroll to the top. Escape returns focus to the list.
- **Popover, Select and Toast** — Check anchoring, padding, shadow, dismissal and focus return. A toast announces completion without taking focus. Its Undo must apply to the action just confirmed.

## Verify

Run `node design/build.mjs --check` and `bin/test` for native changes. Work through section 14 of `DESIGN.md`. Use the fixed fictional mailbox and the side-by-side comparison workflow in `.agents/skills/plunder-test/SKILL.md`. Match the reference state, size and theme, then inspect at actual size. Verify dimensions against component notes in the rendered controls or Qt tests. Check all affected uses of a shared control.

Correct unintended discrepancies and capture again. Maintain the README's “Designed but not built yet” list for outstanding scope. Report the references, platforms and states actually checked, assumptions, remaining deviations and any checks that could not run.
