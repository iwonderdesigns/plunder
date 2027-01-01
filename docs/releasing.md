# Releasing Plunder

Run `/release patch`, `/release minor` or `/release major` in Claude Code, or `bin/release minor` followed by `bin/release push` in a terminal.

1. `bin/release` changes the version in `Cargo.toml` and `Cargo.lock` and commits `release: vX.Y.Z` on `main`. It requires a clean working tree and a local `main` that matches `origin/main`.
2. `bin/release push` pushes that commit. The [release workflow](../.github/workflows/release.yml) runs only for pushes to `main` whose newest commit has this exact name and matches `Cargo.toml`.
3. The workflow tests and packages each platform, then installs every package in a clean environment and checks its version.
4. When all of them pass, it creates the `vX.Y.Z` tag and GitHub release. Versions below 1.0 are marked as prereleases. If any job fails, nothing is published.

| File | Target |
| --- | --- |
| `Plunder-X.Y.Z-arm64.dmg` | macOS 26 or later, on Apple Silicon, signed and notarized |
| `plunder-X.Y.Z-1-x86_64.pkg.tar.zst` | Arch Linux and Omarchy |
| `plunder-X.Y.Z-1-aarch64.pkg.tar.zst` | Arch Linux ARM and Omarchy |
| `SHA256SUMS` | Checksums for the files above |

## macOS build environment

Release pushes and manual runs on main build on the Apple Silicon Mac mini
(runner labels `self-hosted`, `macOS`, `ARM64`). Keep stable Rust, CMake and
the macOS 26 SDK installed there. The Mac mini also creates and verifies
the DMG. Both jobs
check the runner name (`karims-mac-mini`). Only the disk image job on a real
release receives signing secrets. It signs with Developer ID using a temporary
keychain, submits the DMG to Apple and staples the ticket. Keep `notarytool`
and `stapler` available via `xcrun` on the runner.

The Mac mini mounts the DMG and verifies the installed app before publication.
Its background runner has no screen, so it checks for the Cocoa plugin and
renders a sample mailbox with Qt’s offscreen plugin.
On macOS 27 this checks launch on 27 only. The deployment target scan
checks compatibility metadata for 26. No hosted macOS runner is required.

The build uses [the pinned Qt installer](../packaging/macos/install-qt).
It verifies the SHA-256 hashes of the official Qt 6.12.1 and WebEngine 6.140.1
archives on every run, including cache hits in `~/Library/Caches/Plunder/qt`.
It extracts them into a fresh directory under `RUNNER_TEMP`. When updating
Qt, update the package paths and hashes together and run a manual dry run.

Homebrew on macOS 27 supplies libraries that can require macOS 27 even
when the app targets 26. The v0.3.0 bundle contained a GLib that required
`_pipe2`, preventing launch on macOS 26. The build now checks every staged
binary before upload. A target mismatch stops the release without a rebuild.

Before signing, the disk image job checks the arm64 Mach-O load commands
in the unpacked app, including helpers, plugins and frameworks. A binary
with a newer minimum OS or missing macOS target fails the job. Rebuild
with compatible dependencies if this happens. Keep the launch check on
the signed DMG to catch missing runtime symbols.

Run the fixture tests anywhere with `python3 -B packaging/macos/test_check_target.py`.
On macOS, check a staged app with
`python3 packaging/macos/check_target.py dist/Plunder.app 26.0`.

To reproduce the release build locally, start with a fresh build directory
and the macOS 26 SDK. Use the same Qt installation for testing and staging.

```sh
export PLUNDER_QT_ROOT="$(mktemp -d)/qt"
packaging/macos/install-qt "$PLUNDER_QT_ROOT"
export PATH="$PLUNDER_QT_ROOT/bin:$PATH" CMAKE_PREFIX_PATH="$PLUNDER_QT_ROOT"
export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX26.sdk
export MACOSX_DEPLOYMENT_TARGET=26.0 PLUNDER_REQUIRE_WEBENGINE=1
bin/test
packaging/macos/stage dist
python3 packaging/macos/check_target.py dist/Plunder.app 26.0
```

For local checks, CMake selects the Command Line Tools copy of SDK 26 for the service and core tests when SDK 27 is the default. It respects explicit SDKROOT and CMAKE_OSX_SYSROOT choices. For direct Cargo builds, set
`SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX26.sdk` before
building. The plugin worker uses a named sandbox profile that macOS kills
when built with SDK 27.

## One version

`[workspace.package] version` in `Cargo.toml` is the only copy. The Rust programs inherit it and CMake reads it for the desktop app, the Mac bundle and the Arch package. `plunder`, `plunderd`, `plunder-dev` and `plunder-desktop` print it with `--version`. `plunder status` shows the version of the running service, which can be older until Plunder restarts after an upgrade. Tests compare all of them.

The IPC protocol, plugins and the private `@plunder/sdk` package have their own versions. A plugin's `minimumHost` is the oldest Plunder version it accepts, so a release does not change it.

## Desktop artwork

The [paper ship kit](../packaging/brand/) includes the vector originals, the
Linux hicolor icons and the macOS bundle icon. Linux uses the desktop ID
`plunder` and embeds the 256 px PNG for builds without an installed icon.
macOS uses `Plunder.icns` in the app bundle before signing. The tray keeps
its separate mail and unread indicators.

Linux notifications embed both ship marks so the service and the Qt tray can
choose one for the desktop theme. The square PNGs leave room for rounded
notification masks. To refresh them after an artwork change, run from the
repository root with librsvg installed.

```sh
for mark in ship ship-reverse; do
  rsvg-convert --width 108 --height 102 --page-width 128 --page-height 128 \
    --left 10 --top 13 "packaging/brand/Brand/$mark.svg" \
    -o "packaging/brand/linux/$mark.png"
done
```

## Identifiers

| Identifier | Used for |
| --- | --- |
| `com.iwonderdesigns.plunder.desktop` | Mac app bundle |
| `com.iwonderdesigns.plunder.server` | `plunderd` code signature |
| `com.iwonderdesigns.plunder.cli` | `plunder` code signature inside the app |
| `com.iwonderdesigns.plunder.login` | Start at login entry on macOS and Linux |
| `com.iwonderdesigns.plunder.mailbox`, `.connected-mailbox`, `.account` | Entries in Keychain or the Linux secret service |

Treat these as permanent. Earlier builds used `org.plunder` names. Plunder copies an old credential the first time it needs it and keeps mailbox keys under the old name too, so an earlier build can still open the profile. macOS can ask once per old entry to allow access. Choose **Always Allow**. After **Deny**, Plunder reports that the key is unavailable, changes nothing and asks again next time.

## Mac signing secrets

Create an environment named `release` in the repository settings, limit its deployment branches to `main` and add these secrets to it. Only the disk image job of a real release can read them. Without them that job fails and nothing is published.

| Secret | Value |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | Developer ID Application certificate and private key, exported from Keychain Access as `.p12` and encoded with `base64 -i FILE` |
| `MACOS_CERTIFICATE_PASSWORD` | The password chosen for that export |
| `NOTARY_KEY_P8` | Contents of an App Store Connect team API key (`.p8`) with the Developer role |
| `NOTARY_KEY_ID` | Key ID of that API key |
| `NOTARY_ISSUER_ID` | Issuer ID shown above the list of keys |

Set them without leaving the values in your shell history, for example `base64 -i certificate.p12 | gh secret set MACOS_CERTIFICATE_P12 --env release`. Delete the exported files afterwards.

## Try it without publishing

Start the workflow by hand on `main` from the Actions tab to check all platforms.
The Mac mini uses an ad hoc signature without signing secrets or notarization.
Packaging pull requests and manual runs on other refs check Linux only so
untrusted code stays off the Mac mini. Neither path publishes a release.

## Not covered yet

- Arch packages have checksums and no pacman signature. There is no package repository, so `pacman -Syu` does not update Plunder.
- Automatic updates on macOS, beta and nightly channels and a software bill of materials are still open. See [PLAN.md](../PLAN.md#12-distribution-and-maintenance).
