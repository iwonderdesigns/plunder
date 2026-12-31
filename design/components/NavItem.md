# NavItem

Opens a mail view, label, account or plugin view.

- Place it on surface-sidebar.
- Count unread conversations, not messages.
- Mark the current page with selection-quiet, weight and aria-current.
- Make it 36 high with 12 of side padding and 12 between icon and label.
- In the unified Mac mail sidebar, use `mail-sidebar` and a 32 high target with 2 between rows. Use `mail-selection` for the current view and `mail-inactive` when the window loses activation. Section labels occupy 32 with 8 above and 6 below.
- Show the count on every mail view, account and label that has unread conversations. Drafts shows its total. Some wireframes leave these out.
- Color account and label icons with their hue, and other icons with text-muted, or accent-text when current.

[Preview and markup](NavItem.html)
