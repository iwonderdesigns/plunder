# Releasing Plunder

Run `/release patch`, `/release minor` or `/release major` in Claude Code, or `bin/release minor` followed by `bin/release push` in a terminal.

1. `bin/release` changes the version in `Cargo.toml` and `Cargo.lock` and commits `release: vX.Y.Z` on `main`. It refuses to run on uncommitted work, an outdated `main` or a commit that fails CI. If the commit has no passing [CI run](../.github/workflows/preview.yml), it starts one on Arch Linux and macOS and waits for it.
2. `bin/release push` pushes that commit. The [release workflow](../.github/workflows/release.yml) runs only for pushes to `main` whose newest commit has this exact name and matches `Cargo.toml`.
3. The workflow tests and packages each platform, then installs every package in a clean environment and checks its version.
4. When all of them pass, it creates the `vX.Y.Z` tag and GitHub release. Versions below 1.0 are marked as prereleases. If any job fails, nothing is published.

| File | Target |
| --- | --- |
| `Plunder-X.Y.Z-arm64.dmg` | The macOS version of the build runner or later, currently 26, on Apple Silicon, signed and notarized |
| `plunder-X.Y.Z-1-x86_64.pkg.tar.zst` | Arch Linux and Omarchy |
| `plunder-X.Y.Z-1-aarch64.pkg.tar.zst` | Arch Linux ARM and Omarchy |
| `SHA256SUMS` | Checksums for the files above |

The Mac app needs at least the macOS it was built on, because it bundles Homebrew's Qt. The workflow uses `macos-latest`, so the minimum rises when GitHub moves that label to a newer version. The app and the release notes pick it up automatically.

## macOS preview runner

Scheduled and manually dispatched Desktop preview runs on Plunder’s `main`
branch use a runner with all three labels `self-hosted`, `macOS` and `ARM64`.
This includes the preview run started by `bin/release`. Other refs and the
separate release workflow still use GitHub-hosted Macs. If a preview queues,
check [runner availability](https://github.com/iwonderdesigns/plunder/settings/actions/runners)
and the labels. GitHub waits for a matching runner.

Use an isolated runner account with Xcode command line tools, Homebrew in
`/opt/homebrew`, CMake, Rust stable via rustup and Homebrew Qt including
Qt WebEngine. Both Mac builds search Homebrew’s shared prefix first so
CMake finds Qt Quick and QML from `qtdeclarative` alongside `qtbase`.
After changing the prefix, use a fresh CMake build directory to avoid a
cached `Qt6_DIR` pointing into the old formula.

The preview job selects Node 24 and the Command Line Tools SDK at
`/Library/Developer/CommandLineTools/SDKs/MacOSX26.sdk`. The plugin worker
uses a named sandbox profile that macOS kills when built with SDK 27.
For local checks on a Mac with both SDKs, export `SDKROOT` with the same
path before building or pushing.
Keep personal credentials and release signing keys off the runner.
For this public repository, restrict the runner group to the trusted
`iwonderdesigns/plunder/.github/workflows/preview.yml@refs/heads/main`
workflow where available. Labels alone do not restrict access.

## One version

`[workspace.package] version` in `Cargo.toml` is the only copy. The Rust programs inherit it and CMake reads it for the desktop app, the Mac bundle and the Arch package. `plunder`, `plunderd`, `plunder-dev` and `plunder-desktop` print it with `--version`. `plunder status` shows the version of the running service, which can be older until Plunder restarts after an upgrade. Tests compare all of them.

The IPC protocol, plugins and the private `@plunder/sdk` package have their own versions. A plugin's `minimumHost` is the oldest Plunder version it accepts, so a release does not change it.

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

Pull requests that change the packaging run the whole workflow without secrets, using an ad-hoc signature for the DMG. You can also start the workflow by hand from the Actions tab. Neither can publish. The unsigned dry-run DMG is for testing only.

## Not covered yet

- Arch packages have checksums and no pacman signature. There is no package repository, so `pacman -Syu` does not update Plunder.
- Automatic updates on macOS, beta and nightly channels, a software bill of materials and an app icon are still open. See [PLAN.md](../PLAN.md#12-distribution-and-maintenance).
