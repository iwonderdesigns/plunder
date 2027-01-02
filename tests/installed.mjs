// Run the same integration suite from an empty directory against a fresh install.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { accessSync, constants, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { delimiter, join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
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
  const brand = new URL('../packaging/brand/', import.meta.url)
  if (mac) {
    accessSync(join(appDir, 'plunderd'), constants.X_OK)
    const plist = join(prefix, 'plunder-desktop.app', 'Contents', 'Info.plist')
    const field = key => execFileSync('plutil', ['-extract', key, 'raw', plist], { encoding: 'utf8' }).trim()
    const [, version] = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8').match(/^version = "(.+)"$/m)
    assert.equal(field('CFBundleShortVersionString'), version)
    assert.equal(field('CFBundleVersion'), version)
    assert.equal(field('CFBundleIconFile'), 'Plunder.icns')
    const icon = readFileSync(join(appDir, '..', 'Resources', 'Plunder.icns'))
    assert.equal(icon.toString('ascii', 0, 4), 'icns')
    assert.deepEqual(icon, readFileSync(new URL('macOS/Plunder.icns', brand)))
  } else {
    const entry = readFileSync(join(prefix, datadir, 'applications', 'plunder.desktop'), 'utf8')
    assert.match(entry, /^Exec=plunder-desktop$/m)
    assert.match(entry, /^Icon=plunder$/m)
    const icons = join(prefix, datadir, 'icons', 'hicolor')
    const svg = readFileSync(join(icons, 'scalable', 'apps', 'plunder.svg'))
    assert.deepEqual(svg, readFileSync(new URL('Brand/app-icon.svg', brand)))
    for (const size of [16, 22, 24, 32, 48, 64, 96, 128, 256, 512, 1024]) {
      const path = `${size}x${size}/apps/plunder.png`
      const png = readFileSync(join(icons, path))
      assert.deepEqual(png, readFileSync(new URL('linux/hicolor/' + path, brand)))
      assert.equal(png.readUInt32BE(16), size)
      assert.equal(png.readUInt32BE(20), size)
    }
  }

  const tests = fileURLToPath(new URL('apps.test.mjs', import.meta.url))
  execFileSync(process.execPath, [tests, ...programs], { cwd, env, stdio: 'inherit', timeout: 45000 })

  // Each capture starts a fresh disposable profile. The hook can activate
  // shortcuts only. The desktop test verifies cancellation and confirmed shutdown.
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
  const quit = capture('quit.png', 'Ctrl+Q')
  if (process.platform === 'linux') {
    assert.ok(existsSync(quit), 'First Ctrl+Q exited without confirmation')
    assert.ok(!readFileSync(quit).equals(png), 'Ctrl+Q left the reader unchanged')
  } else {
    assert.equal(existsSync(quit), false, 'Quit shortcut did not exit')
  }

  // Opt in from a live Omarchy session. The portal and GTK launcher must both
  // discover the temporary desktop entry and its executable on the same bus.
  if (process.env.PLUNDER_TEST_WAYLAND === '1') {
    assert.ok(!mac && env.WAYLAND_DISPLAY && env.XDG_RUNTIME_DIR, 'A Linux Wayland session is required')
    const shot = join(root, 'wayland.png')
    const probe = fileURLToPath(new URL('wayland.sh', import.meta.url))
    const runtime = join(root, 'session')
    mkdirSync(runtime, { mode: 0o700 })
    execFileSync('dbus-run-session', ['--', 'bash', probe], {
      cwd: '/', stdio: 'inherit', timeout: 20000,
      env: {
        ...env, PATH: bin + delimiter + env.PATH,
        XDG_DATA_DIRS: join(prefix, datadir) + delimiter + (env.XDG_DATA_DIRS || '/usr/local/share:/usr/share'),
        XDG_RUNTIME_DIR: runtime, WAYLAND_DISPLAY: resolve(env.XDG_RUNTIME_DIR, env.WAYLAND_DISPLAY),
        QT_QPA_PLATFORM: 'wayland', GDK_BACKEND: 'wayland', GIO_USE_VFS: 'local',
        QT_LOGGING_RULES: 'qt.qpa.services.debug=true', QT_FORCE_STDERR_LOGGING: '1',
        PLUNDER_DISPOSABLE_SAMPLE: '1', PLUNDER_RUNTIME_DIR: join(root, 'wayland-runtime'),
        OMARCHY_LOOK_SCREENSHOT: shot, OMARCHY_LOOK_KEYS: '', OMARCHY_LOOK_DELAY_MS: '600',
      },
    })
    assert.equal(readFileSync(shot).toString('ascii', 1, 4), 'PNG')
  }
} finally {
  // The private D-Bus session can exit before the documents portal unmounts
  // its FUSE filesystem. Never traverse a mounted portal during cleanup.
  if (process.platform === 'linux' && process.env.PLUNDER_TEST_WAYLAND === '1') {
    const mounted = () => readFileSync('/proc/self/mountinfo', 'utf8').includes(' ' + root + '/')
    for (let i = 0; i < 100 && mounted(); i++) await sleep(50)
    assert.ok(!mounted(), 'Portal still mounted, leaving temporary installation at ' + root)
  }
  rmSync(root, { recursive: true, force: true, maxRetries: 3 })
}
