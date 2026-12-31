# Plunder design system files

The [design guide](../DESIGN.md) in plain files. No Claude account or network connection is needed, and nothing here depends on a build.

**To browse,** open [index.html](index.html) from a local copy of the repo. GitHub shows HTML files as source.

| Path | What it holds |
| --- | --- |
| [tokens.json](tokens.json) | Every color, type style, space, radius and shadow, with usage notes. The source for tokens.css and for a Qt Quick theme. |
| [tokens.css](tokens.css) | The same values as CSS variables. Generated. |
| [components.css](components.css) | Component styles for the previews. |
| [components](components) | One note, with sizes and states, and one HTML preview for each component. |
| [wireframes](wireframes) | 66 screens as standalone HTML. [wireframes.json](wireframes.json) lists their page, title and size. |

The app is built in Qt Quick. This HTML is a visual reference, not production code.

## For coding agents and other tools

1. Read [DESIGN.md](../DESIGN.md) for the rules. If anything here disagrees with it, the guide is right.
2. Take exact values from `tokens.json`. Use token names, never raw colors. Eight-digit colors are in CSS order, `#rrggbbaa`. Qt reads `#aarrggbb`, so convert them.
3. Read `components/<Name>.md` before building a component, and `components/<Name>.html` for its structure and states.
4. Find the screen in `wireframes.json` and open `wireframes/<id>.html`. Add `?theme=tokyo-night` to see another theme.

Theme ids are `light`, `mac-dark`, `tokyo-night`, `catppuccin-latte` and `vantablack`.

## Mac mail window

Compare [Light](wireframes/Main.html), [Mac dark](wireframes/Inbox-Mac-Dark.html) and [Sample](wireframes/Start-Sample.html) against the [unified header rules](../DESIGN.md#unified-mac-mail-window). The circles stand in for native window buttons. Qt window grabs omit those AppKit controls. Offscreen Qt uses the classic header even on macOS.

The viewer scopes `color.mailWindow` in tokens.json to `.pl-unified`. Add `is-inactive` to that shell to inspect inactive selection. Keep the four values aligned with [theme.cpp](../apps/desktop/platform/theme.cpp), which supplies them on Cocoa. Keep them out of the shared palette so classic windows and Omarchy retain their colors.

See the [desktop UI review](../docs/mac-ui-review.md) for observed differences and test coverage.

## Changing something

Edit `tokens.json`, a component or a wireframe, then regenerate `tokens.css` and `index.html` with Node.js 24 or later:

```sh
node design/build.mjs
node design/build.mjs --check
```

The check fails if a generated file is out of date, a link between screens is broken, a screen uses an icon that `Icon.html` does not list, or a color in the guide differs from `tokens.json`.

Icons are [Lucide](https://lucide.dev) 0.460, used as a placeholder under the [ISC license](LUCIDE-LICENSE).
