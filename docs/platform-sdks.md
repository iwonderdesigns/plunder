# OS SDKs and compatibility

**Plunder ships for Apple Silicon on macOS 26 and 27, and for Arch Linux on x86-64 and ARM64.** Omarchy on Wayland is the reference Linux desktop. See [release artifacts and verification](releasing.md) for the delivery process.

Could we support macOS 15? **It is a candidate for a test build.** The reviewed native entry points show no clear feature that requires macOS 26, and the three Qt frameworks checked below allow 15. The current app targets 26 and the release process enforces that choice. We haven't established that every dependency loads or every integration works on 15. Below 14.4 we hit a known barrier in the pinned Qt binaries. On Linux, the equivalent question is which libraries, kernel features and desktop services the target system supplies.

## Where the OS enters the design

The [Rust core](../crates/core/) implements mailbox behavior. The [Qt Quick desktop](../apps/desktop/) talks to Rust through CXX-Qt and invokes platform adapters for desktop features. The service also uses OS facilities directly for credentials, notifications and worker isolation. A CLI-only build still needs the relevant service facilities.

[Top-level CMake](../CMakeLists.txt) requires Qt 6.8 or newer. The [desktop build](../apps/desktop/CMakeLists.txt) selects native implementations and discovers optional components. Qt WebEngine Quick supplies the [formatted mail renderer](../apps/desktop/platform/mailrenderer.cpp). A source build without it retains text and structured newsletter previews. Removing a framework from an already linked app can prevent launch.

| Feature | macOS integration | Linux integration | Compatibility concern |
| --- | --- | --- | --- |
| Window and desktop | [AppKit window and toolbar](../apps/desktop/platform/mailwindow.mm) through Qt Cocoa | Qt platform plugin for Wayland or X11 via xcb | Test window controls, focus, scaling and the [status tray](../apps/desktop/platform/statustray.cpp) in a real session. |
| Credentials | [Rust keyring](../crates/secrets/Cargo.toml) with Apple Keychain | The same crate with Secret Service over D-Bus | Verify access after restart and while locked. A working desktop alone does not prove persistent secrets are accessible. |
| App lock | [LocalAuthentication and AppKit](../apps/desktop/platform/applock_mac.mm) for owner authentication, sleep and session changes | [PAM](../apps/desktop/platform/applock_linux.cpp) for authentication, [logind and ScreenSaver signals](../apps/desktop/platform/session_linux.cpp) over D-Bus | Test both lock triggers and unlock. Missing session signals can leave a trigger ineffective. |
| Notifications | [UserNotifications](../apps/desktop/platform/notifications_mac.mm) handles presentation and user responses | [Freedesktop notifications](../apps/server/src/notifications/linux.rs) on the session bus | Check permission, delivery, dismissal and opening the right message. |
| Spelling | [AppKit spell checker](../apps/desktop/platform/spelling_mac.mm) | [Enchant 2](../apps/desktop/platform/spelling_linux.cpp) and dictionaries | Linux source builds without Enchant report spelling unavailable. |
| [Start at login](../apps/desktop/platform/login.cpp) | Per-user LaunchAgent plist | XDG autostart desktop entry | Requires a recognized installed location and the default profile. Check that the session honors the entry. |
| [Plugin callbacks](plugin-architecture.md) | [App Sandbox helper](../apps/server/src/plugin_worker/macos.rs) checks its entitlement with Security and CoreFoundation and probes network denial | [Seccomp filter](../apps/server/src/plugin_worker/linux.rs) in a service child | Failed confinement prevents the callback. A required send check then holds mail. |
| Updates | [Sparkle](../apps/desktop/platform/updater.mm) in configured builds, plus Homebrew cask metadata | Signed pacman packages and repository | Check the updater, helpers and distribution metadata against the same minimum as the app. |

## macOS build SDK and deployment target

Three versions answer different questions.

| Question | Current answer | Enforced by |
| --- | --- | --- |
| Which headers and libraries compile Plunder? | The stable macOS 27 SDK selected by `xcrun` | [Current major](../packaging/macos/current-major), [toolchain setup](../packaging/macos/toolchain) and CMake |
| Which OS can load the release? | Plunder executables target 26.0. Every embedded arm64 binary must declare a minimum at or below 26.0. | [Mach-O checks](../packaging/macos/check_target.py) on the staged app and packaged contents |
| Which OS versions exercise the artifact? | The release workflow requires the same DMG on 27 and 26, including sample rendering and sandboxed send guards. | [Release jobs](../.github/workflows/release.yml) and [runner requirements](releasing.md#macos-build-environment) |

The build exports `SDKROOT` and `MACOSX_DEPLOYMENT_TARGET` for Rust and sets the CMake deployment target for native code. The checker requires the selected SDK major and exact deployment target on the desktop, mail CLI, service and worker. Third-party binaries can have their own SDK versions. In Mach-O output, read `minos` for the runtime minimum and `sdk` for the build SDK.

### What would break on an older Mac?

- **The current distribution stops at 26.** The build and checker derive the minimum by subtracting one from the selected major. The [update catalog](../packaging/updates/catalog.py) also maps the minimum to Homebrew's `tahoe`. Supporting 15 alongside 26 and 27 would require an explicit minimum independent of that arithmetic. Changing the current major to 16 would select the wrong SDK.
- **Some UI differences already have fallbacks.** The window adapter guards unified toolbar styling at macOS 11. The notification delegate falls back to alert presentation before 11. Neither guard explains the 26 floor. The Qt 6.9 checks in [desktop startup](../apps/desktop/platform/main.cpp) are compile-time Qt checks. Use [Apple availability checks](https://developer.apple.com/documentation/xcode/running-code-on-a-specific-version) when adopting newer system APIs.
- **The pinned Qt stack has a lower bound.** The arm64 slices of QtCore, QtQuick and QtWebEngineCore from the [pinned archives](../packaging/macos/install-qt) each reported `minos 14.4` and `sdk 26.0` during this review. This agrees with [Qt 6.12's macOS support table](https://doc.qt.io/qt-6.12/macos.html). A target below 14.4 would require a different compatible Qt build or version, including the required Core and Quick frameworks. Dropping WebEngine alone would leave that limit in place.
- **Dependencies can raise the minimum.** A previous Homebrew-based bundle referenced GLib's `_pipe2` on a system without that symbol and failed at launch. See the [release incident and checks](releasing.md#macos-build-environment). Inspect every framework, Qt plugin, helper and updater, then launch the installed app.
- **The build SDK can change behavior on the same OS.** On macOS 27 an SDK 27 build using the old named sandbox was terminated. [ADR 0004](decisions/0004-macos-workers.md) explains the separately signed worker. Any older target must still pass the entitlement, network denial and worker startup tests. A bare Cargo build lacks the helper staged by `bin/build`.

### How to evaluate an earlier deployment target

1. Keep the current build SDK. In an experimental build, set the candidate minimum consistently in CMake, the Rust environment, bundle metadata and packaging checks. Audit unguarded API availability warnings. Check the [catalog generator](../packaging/updates/catalog.py) and release runner selection separately.
2. Use the [pinned release build](releasing.md#macos-build-environment). Inspect the resulting binaries. For example, with `PLUNDER_QT_ROOT` pointing at the extracted Qt installation, reproduce the three measurements above.

   ```sh
   xcrun --sdk macosx --show-sdk-version
   for name in QtCore QtQuick QtWebEngineCore; do
     echo "$name"
     otool -arch arm64 -l "$PLUNDER_QT_ROOT/lib/$name.framework/Versions/A/$name" |
       grep -A5 LC_BUILD_VERSION
   done
   ```

3. Run `python3 -B packaging/macos/test_check_target.py` and the full bundle checker. For the current release the command is `python3 packaging/macos/check_target.py dist/Plunder.app 26.0`. The unmodified checker deliberately rejects a proposed 15.0 minimum.
4. Mount the same signed DMG on the candidate and existing supported systems. Run the [worker checks](../packaging/macos/test_worker.py) against the build tree with the helper beside `plunderd`. In the installed app, exercise both subject guards, render synthetic messages with and without formatted content, then exercise the table above in a desktop session. Include denial paths and an update from an earlier build. Record what launched, which features degraded and which failures blocked use before expanding support.

## Linux compatibility

The [Arch package](../packaging/arch/PKGBUILD) uses system libraries. Its dependencies include glibc, GCC runtime libraries, OpenSSL, Qt Base, Declarative, SVG and WebEngine, D-Bus, PAM, Enchant and the icon theme. Node is optional for developer tooling. The package requires WebEngine and Enchant even though the source tree supports builds without them.

An older distribution can fail at three different points.

1. **Build** — Qt older than 6.8 fails configuration. Check Qt modules, development headers, Rust and CMake against the [build requirements](../README.md#monorepo-layout).
2. **Load** — missing shared libraries or newer symbol requirements in a prebuilt executable can prevent startup. Build against the target distribution's libraries and run [installed package verification](../packaging/arch/verify) on each intended architecture. A successful Arch build establishes no general minimum glibc version for other distributions.
3. **Use** — test the actual session's Wayland or xcb plugin, notification daemon, Secret Service, PAM policy, lock signals, dictionaries and kernel seccomp support. Exercise a required send guard and a failing worker with fictional mail. A passing offscreen render cannot establish desktop integration or confinement.

The repository defines no single oldest Linux kernel or distribution release. Record the tested package versions, architecture, kernel and session when proposing another target.
