// Compile design data (never the HTML UI) into Qt resources.
import { readFileSync, writeFileSync } from 'node:fs'
const read = path => readFileSync(new URL('../../design/' + path, import.meta.url), 'utf8')
const tokens = JSON.parse(read('tokens.json'))
const assets = { palettes: {}, icons: {}, sizes: {}, type: {} }

// CSS writes #rrggbbaa. Qt reads eight digits as #aarrggbb.
const qtColor = css => css.replace(/^#(.{6})(..)$/, '#$2$1')
const forTheme = (value, id) => typeof value === 'string' ? value : value[id] ?? value.light

const shadow = tokens.shadow.tokens.find(({ name }) => name === 'shadow-popover')
for (const { id } of tokens.color.themes) {
  assets.palettes[id] = Object.fromEntries(tokens.color.tokens.map(({ name, value }) =>
    [name, qtColor(forTheme(value, id))]))
  const [, y, blur, color] = forTheme(shadow.value, id).split(' ')
  assets.palettes[id][shadow.name] = qtColor(color)
  assets.sizes['shadow-y'] = parseInt(y)
  assets.sizes['shadow-blur'] = parseInt(blur)
}
for (const group of tokens.type.groups)
  for (const style of group.styles)
    assets.type[style.name.slice(5)] = {
      size: parseInt(style.fontSize), height: parseInt(style.lineHeight),
      weight: style.fontWeight, mono: group.family === 'mono',
    }
for (const { name, value } of [...tokens.spacing.tokens, ...tokens.radius.tokens])
  assets.sizes[name] = parseInt(value)

// Lucide outlines from the project's component library (design/LUCIDE-LICENSE).
const standalone = svg => svg.replace('<svg ', '<svg xmlns="http://www.w3.org/2000/svg" ')
for (const [, name, svg] of read('components/Icon.html').matchAll(/<span title="([^"]+)">(<svg.*?<\/svg>)/gs))
  assets.icons[name] = standalone(svg)

// Window chrome has no equivalent in the mail icon sheet.
assets.icons.sidebar = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="2" y="4" width="20" height="16" rx="3"/><path d="M9 4v16"/></svg>'

const cover = read('wireframes/Omarchy-Inbox.html').match(/<svg class="pl-photo".*?<\/svg>/s)
if (!cover || !assets.icons.inbox)
  throw Error('Design assets missing. Check Icon.html and Omarchy-Inbox.html.')
assets.cover = standalone(cover[0]).replace('<svg ', '<svg width="800" ')
  .replace('height="240"', 'height="280"')
writeFileSync(process.argv[2], JSON.stringify(assets))
