# Plunder implementation milestones

**Next change · M0.2 and M0.4** — Record native Apple Silicon and Linux ARM64 results from the [preview workflow](.github/workflows/preview.yml). Use the [installation check](README.md#verify-an-installation) to reproduce the automated part. Contributor setup can proceed independently.

The order below is proposed. The IDs refer to the [engineering checklists](PLAN.md#11-delivery-sequence). The [product decisions](DECISIONS.md) define scope and the [release review](REVIEW.md#preview-checklist) defines the first usable preview. Record the commit, platform and test or artifact for completed work. Leave partial items open.

## Starting point

Commit `e239531` runs a fictional mailbox shared by the desktop and CLI. The service keeps it in memory until shutdown. The developer CLI scaffolds plugins and runs trusted Node tests. Live accounts, durable mail and isolated plugin execution remain open.

| Evidence at the checkpoint | Coverage |
| --- | --- |
| [CI configuration](.github/workflows/preview.yml) and [local checks](bin/check) | `bin/check` passed on Omarchy x86-64 with Rust 1.100.1, Qt 6.12.1, CMake 4.5.1 and Node 26.13.1. Apple Silicon and Linux ARM64 still need recorded runs. |
| [Application tests](tests/apps.test.mjs) and [window tests](tests/ui.cpp) | Local install and launch, shared mailbox, service recovery, draft protection, selection, keyboard navigation and right-to-left layout. |
| [Design comparisons](.agents/skills/plunder-test/SKILL.md#inspect-native-rendering) | Five Linux captures covered the desktop inbox in three palettes and the tiled list and reader. Native macOS behavior and the remaining reference states are open. |

## M0 · Reproducible builds — in progress

- [x] **M0.2 / M0.4 · Automate the installation check.** The [installed application suite](tests/installed.mjs) landed in `acfb94d`. The local Omarchy x86-64 run verified all four installed programs from an empty directory, an offscreen capture and early exit on Quit. The [native shortcut test](tests/ui.cpp) checks service shutdown before fixture cleanup.
- [ ] **M0.2 / M0.4 · Record the platform matrix.** Test Apple Silicon macOS, Arch-family Linux x86-64 and ARM64. Check Omarchy under Wayland separately. Record toolchain versions, Qt resources, native launch, missing dependencies and teardown results. Keep a clean-machine launch without development tools separate from developer CLI tests that use Node.
- [ ] **M0.1 · Finish contributor setup.** Verify the build guide from a fresh clone. Add contribution and review guidance, issue and proposal templates and private security reporting instructions.
- [ ] **M0.5 · Prepare provider and distribution requirements in parallel.** Document controlled accounts, Gmail consent, IMAP with SMTP, JMAP submission capabilities, package identifiers and signing prerequisites. Keep provider and signing credentials out of fixture jobs.

**Exit** — A contributor can reproduce the fixture build, launch and tests on both desktops. Record outstanding package limitations by architecture before claiming support.

### Platform evidence · 28 December 2026

| Target | Observed result | Still needed |
| --- | --- | --- |
| Omarchy 4.6.3 x86-64, Hyprland 0.57.2, Qt 6.12.1 | The native launcher opened a tiled 939 × 970 inbox. Setting the desktop ID before Qt startup resolved the duplicate portal registration. The [Wayland check](tests/wayland.sh) verifies registration and capture. The 1440 × 1024 headless Sway capture still matched the earlier Tokyo Night reference. | Verify the eventual native package, upgrades and removal. |
| Arch Linux x86-64 | A fresh Arch base container with Qt 6.12.1 and fonts ran the staged release binaries without Node, Rust, CMake or a C++ compiler. The desktop started the service, the CLI listed the sample inbox, shutdown succeeded and an offscreen capture rendered. | Clean graphical machine with the native package. |
| Arch Linux ARM64 | The pinned Omarchy builder started under QEMU and resolved the CI dependency list including Qt 6.12.1. | Record the native `aarch64` CI build and installed tests, then verify a clean native installation. |
| Apple Silicon macOS | The CI job checks for `arm64` before building and testing the app bundle. | Record a native CI run and verify the bundled frameworks on a clean Mac. |

## M1 · Internal mailbox demonstration — in progress

Use the existing shell and [local service](docs/decisions/0001-local-service.md). The first two changes below establish the model used by M2.

- [ ] **M1.1 · Scope message identity to the account.** Carry account and message identity through the fake provider, commands, IPC, CLI and Qt selection. Give two accounts the same remote ID. Archive, Undo and draft edits in one must leave the other untouched.
- [ ] **M1.1 · Page the inbox.** Replace whole-mailbox transfers with bounded header pages, explicit detail requests and revisioned updates. Add a predictable clock and delayed responses to the fake provider. Change selection during a fetch and verify that the old result cannot replace the new reader.
- [ ] **M1.2 / M1.5 · Complete the shell review.** Share command availability across menus, shortcuts and toolbar actions. Exercise Accounts, Appearance and Shortcuts. Compare desktop and tiled navigation with the [design system](design/README.md) and capture the remaining reference states as their screens land.
- [ ] **M1.3 · Prove safe reading.** Exercise plain text, sanitized HTML and attachment fixtures. Record network requests with remote images blocked. Keep plain text available if HTML fails the isolation checks.
- [ ] **M1.6 · Verify background operation.** Cover login opt-out, tray or menu bar counts, missing tray, locked notifications, close and reconnect, and explicit Quit. Inject mail while the window is closed and check for duplicate events.

**Internal proof** — Launch an installed fixture build, open a message, switch to tiled mode, close the window and reconnect to the same mailbox. Verify that reading the fixture made no unexpected network requests. Complete the M1.4 Follow-ups demonstration with the M5 worker below. It can proceed alongside mail development.

## M2 through M4 · First usable mail preview

Each row describes the subset needed for the preview. Keep the remaining [engineering tasks](PLAN.md#11-delivery-sequence) open even after the preview ships.

| Milestone and prerequisite | Changes in order | Evidence to advance |
| --- | --- | --- |
| **M2 · Durable offline mail** after M0 and the M1 models | Prototype encrypted SQLite and OS credential access. Add per-account migrations, protected files, draft autosave, a durable outbox, backup and restore. Add local search and on-demand content caching. | Interrupt saves, migrations and submission. Recover confirmed drafts and attachments after restart. Check database side files, indexes and backups for plaintext. Measure paging and search with 100,000 headers. |
| **M3 · Read-only provider alpha** after M2 recovery and M1 reader checks | Run one provider contract suite against the fake adapter, Gmail API, IMAP and JMAP. Add sign-in, newest-page-first sync, a configurable 90-day default header import, on-demand bodies and attachments, and revocation. Keep live writes disabled. | Test each adapter and a mixed two-account profile. Read cached mail offline, recover an invalid cursor and remove one account without disturbing the other. A local-only search issues no provider request. |
| **M4 · Read, organize and send** after M3 | Enable scoped writes, archive and Undo, rich-text compose and reply, attachments, offline drafts and a 10-second Undo Send default. Connect Gmail submission, SMTP and supported JMAP submission. | Send to a controlled mailbox once. Cancel before submission and observe no delivery. Interrupt after submission and verify that an uncertain result requires reconciliation before retry. |
| **Preview release · applicable M6 checks** after the M4 subset | Prepare a signed, notarized Apple Silicon DMG and native Arch-family packages for x86-64 and ARM64. Test clean install, upgrade, rollback and removal. | Complete the [preview checklist](REVIEW.md#preview-checklist) across the target matrix. Mail works without AI, third-party plugins or a Plunder account. Document limitations by provider and platform. |

## M5 and M6 · Plugins and stable v1

- [ ] **M5 · Plugin beta.** Begin the broker and worker alongside M2–M4 once service events are defined. Specify grants, event ordering and timeouts. Use Follow-ups for M1.4 to exercise a message action, sidebar view, preferences and a matching reply through the public SDK. Verify denied access, revocation, worker crashes and shutdown on every target before enabling third-party loading.
- [ ] **M4 completion and v1 requirements.** Finish multi-account workflows, all three editor formats and core preferences. Verify system contacts with fallback, autocomplete, invitations and SDK support (K12). Verify summaries, assisted composition and custom prompts (F13), including operation with no AI configured.
- [ ] **M6 · Release candidate.** Run the seven-day soak and the [release checks](PLAN.md#11-delivery-sequence) on the advertised packages. Require evidence for account isolation, recovery, plugin containment, accessibility, privacy and rollback. Publish compatibility and known limitations with the release.

## Decisions that affect scheduling

| Needed by | Decision |
| --- | --- |
| Before publishing source | Choose the exact permissive license and review bundled dependencies and assets. |
| Before real-data beta | Decide what encrypted backup and master-password recovery can restore. |
| After core mail stabilizes | Schedule OpenPGP and S/MIME implementation and decide how decrypted content may be cached. |

Keep advanced agents and full calendar implementation for later releases. Semantic search, mail merge and the TUI remain design-only under the current decisions.
