// Run after bin/build. All captures come from the isolated Qt Test mailbox.
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const dir = mkdtempSync(resolve('build/navigation-'))
execFileSync(resolve('build/plunder_tests'), ['keyboardRoundTrip'], {
  stdio: 'inherit',
  env: { ...process.env, QT_QPA_PLATFORM: 'offscreen', QT_QUICK_BACKEND: 'software',
    QT_QUICK_CONTROLS_STYLE: 'Basic', PLUNDER_THEME: 'tokyo-night',
    PLUNDER_NAVIGATION_CAPTURE: dir },
})
const frames = [
  ['01-list', 'Select', 'Down', 'The last conversation is selected in the scrolled inbox.'],
  ['02-reader', 'Read', 'Return', 'The reader has focus. Tab and Shift+Tab return to the message.'],
  ['03-back', 'Return to list', 'Esc', 'The list has focus at the original selection and scroll offset.'],
]
const cards = frames.map(([file, title, key, caption], index) => {
  const png = readFileSync(join(dir, file + '.png'))
  if (png.readUInt32BE(16) !== 800 || png.readUInt32BE(20) !== 1000)
    throw Error('Expected 800 × 1000. Check display scaling.')
  return `<section>
    <h2><kbd>${key}</kbd>${index + 1}. ${title}</h2>
    <p>${caption}</p>
    <a href="${file}.png"><img width="800" height="1000" src="${file}.png" alt="${caption}"></a>
  </section>`
})

const report = join(dir, 'index.html')
writeFileSync(report, `<!doctype html>
<html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Plunder · Keyboard navigation</title>
<style>
body { margin: 3vw; font: 16px/1.5 system-ui; color: #192033; background: #f5f6fa }
main { display: grid; gap: 2vw; grid-template-columns: repeat(auto-fit, minmax(min(310px,100%),1fr)) }
h2 { font-size: 18px } kbd { float: right; background: white; border: 1px solid #bac2d3; border-radius: 5px; padding: 2px 7px; font: 14px/1.5 monospace }
section { display: flex; flex-direction: column } section p { margin: 0 0 18px } a { margin-top: auto }
img { display: block; width: 100%; height: auto }
</style>
<h1>Plunder · Keyboard navigation</h1>
<p>Qt on ${process.platform === 'darwin' ? 'macOS' : process.platform} · Tokyo Night · 800 × 1000 · Select a capture to see it at full size.</p>
<main>${cards.join('\n')}</main>
</html>`)
console.log(report)
