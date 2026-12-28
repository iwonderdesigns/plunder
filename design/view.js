// Viewer for the preview pages. ?theme=<id> picks a theme and is carried across links.
const themes = ['light', 'mac-dark', 'tokyo-night', 'catppuccin-latte', 'vantablack']
const app = document.querySelector('.pl-app')
const asked = new URLSearchParams(location.search).get('theme')
const links = [...document.querySelectorAll('.pl-app a[href]')].filter(a => /^[\w-]+\.html$/.test(a.getAttribute('href')))
const targets = links.map(a => a.getAttribute('href'))

function show(theme) {
  app.dataset.theme = theme
  document.body.style.background = getComputedStyle(app).backgroundColor
  links.forEach((a, i) => a.setAttribute('href', `${targets[i]}?theme=${theme}`))
}

document.body.style.margin = 0
if (themes.includes(asked)) show(asked)
else document.body.style.background = getComputedStyle(app).backgroundColor

// Opened on its own rather than inside the index: add a way back and a theme picker.
if (window.top === window) {
  const bar = document.createElement('div')
  bar.style.cssText = 'display:flex;gap:16px;align-items:center;padding:8px 16px;font:14px/20px system-ui,sans-serif;background:#fff;color:#16181d;border-bottom:1px solid #6b7280'
  bar.innerHTML = '<a href="../index.html" style="color:#0a50c2">All components and screens</a><label>Theme <select></select></label>'
  const select = bar.querySelector('select')
  for (const id of themes) select.add(new Option(id, id, false, id === app.dataset.theme))
  select.addEventListener('change', () => show(select.value))
  document.body.prepend(bar)
}
