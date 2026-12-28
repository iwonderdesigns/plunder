// Run the same integration suite from an empty directory against a fresh install.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { accessSync, constants, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const [cmake, build, config, bindir, datadir] = process.argv.slice(2)
// Keep socket paths short even on macOS runners with a long TMPDIR.
const root = mkdtempSync('/tmp/plunder-install-')
try {
  const cwd = join(root, 'empty')
  mkdirSync(cwd)
  const env = {
    ...process.env, TMPDIR: root, HOME: root,
    XDG_CONFIG_HOME: join(root, 'config'), XDG_DATA_HOME: join(root, 'data'),
    XDG_CACHE_HOME: join(root, 'cache'), XDG_STATE_HOME: join(root, 'state'),
  }
  for (const name of ['QT_PLUGIN_PATH', 'QT_QPA_PLATFORM_PLUGIN_PATH', 'QT_QPA_PLATFORMTHEME',
    'QML_IMPORT_PATH', 'QML2_IMPORT_PATH', 'LD_LIBRARY_PATH', 'DYLD_LIBRARY_PATH',
    'DYLD_FRAMEWORK_PATH', 'OMARCHY_LOOK_SCREENSHOT', 'PLUNDER_RUNTIME_DIR']) delete env[name]

  // Stage even absolute install destinations under the disposable directory.
  const args = ['--install', build, '--prefix', '/preview']
  if (config) args.push('--config', config)
  execFileSync(cmake, args, { cwd, env: { ...env, DESTDIR: root }, stdio: 'inherit' })

  const prefix = join(root, 'preview')
  const bin = join(prefix, bindir)
  const mac = process.platform === 'darwin'
  const appDir = mac ? join(prefix, 'plunder-desktop.app', 'Contents', 'MacOS') : bin
  const desktop = join(appDir, 'plunder-desktop')
  const programs = [join(bin, 'plunder'), join(bin, 'plunderd'), join(bin, 'plunder-dev'), desktop]
  for (const file of programs) accessSync(file, constants.X_OK)
  if (mac) {
    accessSync(join(appDir, 'plunderd'), constants.X_OK)
  } else {
    const entry = readFileSync(join(prefix, datadir, 'applications', 'plunder.desktop'), 'utf8')
    assert.match(entry, /^Exec=plunder-desktop$/m)
  }

  const tests = fileURLToPath(new URL('apps.test.mjs', import.meta.url))
  execFileSync(process.execPath, [tests, ...programs], { cwd, env, stdio: 'inherit', timeout: 45000 })

  // The capture hook uses its own disposable service. Prove rendering works
  // first, then verify Quit exits before the fallback screenshot timer fires.
  const capture = (name, keys) => {
    const path = join(root, name)
    execFileSync(desktop, [], {
      cwd, stdio: 'inherit', timeout: 10000,
      env: {
        ...env, QT_QPA_PLATFORM: 'offscreen', QT_QUICK_BACKEND: 'software',
        OMARCHY_LOOK_SCREENSHOT: path, OMARCHY_LOOK_KEYS: keys,
        OMARCHY_LOOK_SIZE: '800x1000', OMARCHY_LOOK_DELAY_MS: '1500',
      },
    })
    return path
  }
  const png = readFileSync(capture('reader.png', ''))
  assert.equal(png.toString('ascii', 1, 4), 'PNG')
  assert.equal(existsSync(capture('quit.png', 'Ctrl+Q')), false, 'Quit shortcut did not exit')
} finally {
  rmSync(root, { recursive: true, force: true })
}
