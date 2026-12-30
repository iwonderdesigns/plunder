// Collect the license texts of every Rust crate linked into the programs.
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const [target, output] = process.argv.slice(2)
if (!output) throw Error('Usage: node packaging/notices.mjs RUST_TARGET OUTPUT')
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--format-version', '1', '--filter-platform', target],
  { encoding: 'utf8', maxBuffer: 1 << 28 }))
const packages = new Map(meta.packages.map(p => [p.id, p]))
const nodes = new Map(meta.resolve.nodes.map(n => [n.id, n]))
const seen = new Set()
const visit = id => {
  if (seen.has(id)) return
  seen.add(id)
  // Development dependencies are not shipped.
  for (const dep of nodes.get(id).deps)
    if (dep.dep_kinds.some(k => k.kind !== 'dev')) visit(dep.pkg)
}
for (const p of meta.packages)
  if (['plunder', 'plunderd', 'plunder-dev', 'plunder_bridge'].includes(p.name)) visit(p.id)

const parts = ['Plunder includes the following Rust crates.\n']
const missing = []
for (const p of [...seen].map(id => packages.get(id)).filter(p => p.source).sort((a, b) => a.name.localeCompare(b.name))) {
  const dir = dirname(p.manifest_path)
  const files = readdirSync(dir, { withFileTypes: true })
    .filter(f => f.isFile() && /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(f.name)).map(f => f.name).sort()
  if (!files.length) missing.push(p.name)
  parts.push(`${'='.repeat(72)}\n${p.name} ${p.version}\nLicense: ${p.license ?? 'see below'}\n` +
    (p.repository ? `Source: ${p.repository}\n` : '') + (p.authors.length ? `Authors: ${p.authors.join(', ')}\n` : ''),
    ...files.map(f => readFileSync(join(dir, f), 'utf8').trim() + '\n'))
}
writeFileSync(output, parts.join('\n'))
console.log(`${parts.length ? seen.size : 0} crates, without a bundled license text: ${missing.join(', ') || 'none'}`)
