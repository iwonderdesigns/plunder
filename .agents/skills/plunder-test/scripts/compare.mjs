// Called from capture.sh with an isolated profile and the built Qt application.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { relative } from 'node:path'

const [app, output, ...args] = process.argv.slice(2)
const screens = JSON.parse(readFileSync('design/wireframes.json')).flatMap(page => page.screens)
const themes = JSON.parse(readFileSync('design/tokens.json')).color.themes.map(theme => theme.id)
const cases = args.length ? [args] : [
  ['Main', 'light'],
  ['Inbox-Mac-Dark', 'mac-dark'],
  ['Omarchy-Inbox', 'tokyo-night'],
  ['Omarchy-Reader', 'tokyo-night'],
  ['Omarchy-List', 'tokyo-night', 'Escape'],
]

const sections = cases.map(([id, theme, keys = '']) => {
  const screen = screens.find(s => s.id === id)
  if (!screen || !themes.includes(theme) || args.length > 3)
    throw Error('Expected a wireframe ID, theme ID and optional quoted shortcut sequence')
  const { width, height } = screen
  const reference = relative(output, 'design/wireframes/' + id + '.html')
  const png = output + '/' + id + '.png'
  const size = width + 'x' + height
  execFileSync(app, [], {
    stdio: 'inherit',
    env: { ...process.env, PLUNDER_THEME: theme, OMARCHY_LOOK_SIZE: size,
      OMARCHY_LOOK_KEYS: keys, OMARCHY_LOOK_SCREENSHOT: png },
  })
  // Check the PNG header before displaying at the reference's logical size.
  const data = readFileSync(png)
  if (data.toString('ascii', 1, 4) !== 'PNG' ||
      data.readUInt32BE(16) !== width || data.readUInt32BE(20) !== height)
    throw Error('Expected a ' + size + ' PNG for ' + id + '. Check display scaling and minimum window size.')
  console.log(png)
  return `<section>
    <h2>${id} · ${theme} · ${size}</h2>
    <div class="pair" style="width:${width * 2 + 16}px">
      <figure><figcaption>Design reference</figcaption>
        <iframe title="${id} wireframe" src="${reference}?theme=${theme}" width="${width}" height="${height}"></iframe></figure>
      <figure><figcaption>Native Qt preview · ${process.platform}</figcaption>
        <img src="${id}.png" alt="${id} capture" width="${width}" height="${height}"></figure>
    </div>
  </section>`
})

const report = output + '/compare.html'
writeFileSync(report, `<!doctype html>
<meta charset="utf-8">
<title>Plunder design review</title>
<style>
body { font: 15px system-ui; margin: 16px; }
h2 { font-size: 16px; margin-top: 28px; }
.pair { display: flex; gap: 16px; }
figure { margin: 0; }
figcaption { padding-bottom: 8px; font-size: 20px; }
iframe, img { border: 0; display: block; outline: 1px solid GrayText; }
</style>
<label><input type="checkbox"> View at actual size</label>
${sections.join('\n')}
<script>
const actual = document.querySelector('input')
function resize() {
  for (const pair of document.querySelectorAll('.pair')) {
    pair.style.zoom = actual.checked ? 1 : Math.min(1, document.body.clientWidth / parseInt(pair.style.width))
  }
}
actual.onchange = resize
window.onresize = resize
resize()
</script>`)
console.log(report)
