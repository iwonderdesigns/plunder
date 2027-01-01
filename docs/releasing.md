# Releasing Plunder

Run `/release patch`, `/release minor` or `/release major` in Claude Code, or `bin/release minor` followed by `bin/release push` in a terminal.

1. `bin/release` changes the version in `Cargo.toml` and `Cargo.lock` and commits `release: vX.Y.Z` on `main`. It requires a clean working tree and a local `main` that matches `origin/main`.
2. `bin/release push` pushes that commit. The [release workflow](../.github/workflows/release.yml) runs only for pushes to `main` whose newest commit has this exact name and matches `Cargo.toml`.
3. The workflow tests and packages each platform, then installs every package in a clean environment and checks its version.
4. When all of them pass, it creates the `vX.Y.Z` tag and GitHub release. Versions below 1.0 are marked as prereleases. A failed build or verification prevents publication. When configured, the update catalog is promoted after the release is available.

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

Create an environment named `release` in the repository settings, limit its deployment branches to `main` and add these secrets to it. Only the disk image signing step consumes these values. Without them that job fails and nothing is published.

| Secret | Value |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | Developer ID Application certificate and private key, exported from Keychain Access as `.p12` and encoded with `base64 -i FILE` |
| `MACOS_CERTIFICATE_PASSWORD` | The password chosen for that export |
| `NOTARY_KEY_P8` | Contents of an App Store Connect team API key (`.p8`) with the Developer role |
| `NOTARY_KEY_ID` | Key ID of that API key |
| `NOTARY_ISSUER_ID` | Issuer ID shown above the list of keys |

Set them without leaving the values in your shell history, for example `base64 -i certificate.p12 | gh secret set MACOS_CERTIFICATE_P12 --env release`. Delete the exported files afterwards.

## Try it without publishing

Start the workflow by hand on `main` with `recover_run` blank to check all platforms.
The Mac mini uses an ad hoc signature without signing secrets or notarization.
Packaging pull requests and manual runs on other refs check Linux only so
untrusted code stays off the Mac mini. Neither path publishes a release.

## Update distribution

The Release workflow can also publish a Homebrew cask, signed Sparkle appcasts, advisory JSON feeds and signed pacman repositories. Direct downloads continue to work before setup. The CLI and non-Sparkle desktops fall back to the latest 30 GitHub releases if the channel feed returns 404. They skip drafts and compare versions numerically. Signed installers never use this fallback.

### Signing configuration

The Plunder deploy key and signing keys were provisioned on 1 January 2027. Preserve the existing keys when updating the workflow. The steps below describe initial provisioning for a new environment.

### One-time setup

1. Use the existing [iwonderdesigns/homebrew-tap](https://github.com/iwonderdesigns/homebrew-tap) on `main`. Add a Plunder-specific write-enabled deploy key to the tap and store its private half as `HOMEBREW_TAP_DEPLOY_KEY` in Plunder’s protected `release` environment. Sensei uses the same secret name in its own workflow. Restrict the environment to trusted main builds.
2. Install the pinned SDK with `packaging/macos/install-sparkle build/sparkle`. Run `build/sparkle/bin/generate_keys --account plunder` on a trusted Mac. Back up the private key securely. Export it with `--account plunder -x FILE` to a private temporary directory. Set the release environment secret `SPARKLE_PRIVATE_KEY` from the file (base64 seed with no trailing newline). Remove the temporary export. Keep the same pair for future releases.
3. Provision a dedicated unattended OpenPGP signing key. Store its ASCII-armored secret export in the release environment secret `ARCH_SIGNING_KEY`. Set the repository variable `ARCH_FINGERPRINT` to its full 40-character uppercase primary fingerprint. Publish the fingerprint independently so users can authenticate the key. Keep a protected backup and revocation certificate.
4. Enable distribution last by setting the **repository variable** `SPARKLE_PUBLIC_KEY` to the matching base64 public key. The Mac signing job embeds it and checks the signing seed against it. A missing secret now blocks promotion. Never remove this variable during normal releases, since doing so would leave existing feeds stale.
5. Run a manual workflow on main. It exercises synthetic signatures and verifies an ad hoc bundle. Before rollout, use two disposable signed builds to verify update, deferred installation with a draft open, interruption, relaunch and service recovery on a clean Mac. Verify the repository on both supported Linux architectures.

### What gets published

The Mac job checks the pinned SDK digest, embeds Sparkle before code signing and signs the stapled DMG and appcast. The app requires signed feeds bound to its bundle identifier and verifies the archive before extraction. The generated cask pins the same DMG by SHA-256. The release job signs the Arch packages and repository databases using a temporary GnuPG home. It publishes the GitHub release first, then pushes the feeds, public key and pacman repositories to a dedicated `updates` branch of Plunder using the workflow token. The first promotion creates that branch. Only `Casks/plunder.rb` goes into the shared tap. Check the size of Arch packages against GitHub's per-file limit before adding large bundled dependencies.

Plunder’s `updates` branch serves `preview.json` and `preview.xml` for 0.x releases, then `stable.json` and `stable.xml` for stable releases. The cask and Arch repositories track the promoted version. Before 1.0, decide how to invite existing preview users to stable. The desktop does not silently change feed channels. An older promotion is rejected. Retrying the same version can finish a failed cask push without republishing the catalog. GitHub signs the catalog commit through its Git database API. The job checks verification before advancing the branch. If promotion fails after the GitHub release is visible, run `gh workflow run release.yml --ref main -f recover_run=RUN_ID` with the original release run ID while the workspace version still matches. This checks the run against the published tag and verifies the artifacts against public checksums before signing the repositories and retrying promotion. Do not recreate the tag. For a bad release, publish a corrected higher version. Never downgrade a live mail database.

### Installing after the first promotion

For Homebrew, run `brew install --cask iwonderdesigns/tap/plunder`. The cask declares `auto_updates true`. Sparkle manages updates in the same way as the direct DMG.

For Arch and Omarchy, obtain [plunder.asc](https://raw.githubusercontent.com/iwonderdesigns/plunder/updates/plunder.asc) from Plunder’s updates branch. Check the full primary fingerprint with `gpg --show-keys --fingerprint plunder.asc` before importing and locally signing it with `pacman-key`. The expected fingerprint is `1407 530D 8BAE 64AB 0B07  CD1B 6C10 1448 6589 E81A`. Stop if it differs. Add this entry to `/etc/pacman.conf` once the key is trusted.

```ini
[plunder]
SigLevel = Required
Server = https://raw.githubusercontent.com/iwonderdesigns/plunder/updates/arch/$arch
```

Install with `sudo pacman -Syu plunder`. Future full upgrades include Plunder. The application never runs privileged installation commands.

### Local verification

Run `packaging/updates/test-promote` to exercise the two repositories with local remotes, including a retry and a rejected downgrade. Run `packaging/updates/test-repository` inside a disposable Arch container. It builds a synthetic package, signs it with a temporary key, verifies download through pacman and checks rejection of a damaged signature. On macOS, set `PLUNDER_SPARKLE_ROOT` to the absolute SDK directory before running `bin/build` and `packaging/updates/test-catalog`. The latter signs both channels with a disposable key. These checks publish nothing externally.

Beta and nightly builds, isolated experimental profiles and a software bill of materials remain open. See [PLAN.md](../PLAN.md#12-distribution-and-maintenance).
