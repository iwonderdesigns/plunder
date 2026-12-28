# Plunder · Product discovery review and proposed release roadmap

**28 December 2026 · Planning only.** [DECISIONS.md](DECISIONS.md) records owner choices. [PLAN.md](PLAN.md) describes the architecture and work queue. This review proposes how to release it in smaller steps. The public name is Plunder. The exact permissive license remains open.

## What to build first

Ship an early preview that can handle a real mailbox from sign-in to a confirmed reply. Keep the three initial provider targets. Reduce the number of workflows that must work on each one. Treat stable v1 as a separate milestone so the MVP-first decision (L14) and the explicit v1 commitments (F13, K12) can both stand.

| Stage | User-visible outcome | Evidence to advance |
| --- | --- | --- |
| Internal proof | Launch the same fixture inbox on Mac and Linux. Open the tiled reader, then close and reconnect the UI. | Clean packaged launches, responsive list, no lost selection, no unexpected renderer requests. |
| Early usable preview | Connect Gmail API, IMAP with SMTP or JMAP. Read, search, triage, draft, reply, send attachments and recover offline work. | Run the preview checklist below on all three target architectures and the provider contract suite for each adapter. |
| Stable v1 | Expand to multi-account daily use, the three editor formats, contacts, autocomplete, invitations, local plugins, Follow-ups and the agreed AI features. | Demonstrate the public SDK, plugin containment, recovery, core mail without AI, and the contact and AI checks in section 11 of the plan. |
| Subsequent releases | Add advanced agents, calendar implementation, task integrations, Today, advanced platform integration and additional automation, customization and plugin capabilities. | Ship each feature only after its access controls, migration, failure behavior and end-to-end tests pass. |

Design OpenPGP and S/MIME boundaries now. Schedule implementation after core mail stabilizes. Their exact release is open. Keep mail merge, semantic search and the TUI at the design stage. The full backlog is not a prerequisite for first use.

### Preview checklist

- [ ] Install a signed, notarized Apple Silicon DMG or a native Linux package on x86-64 or ARM64. Confirm launch without an application-specific account, developer tools or a Node runtime.
- [ ] In a clean profile connect a controlled account. Load the latest page first, import 90 days of headers by default and open a message on demand. Test a second account for isolation even if the preview UI starts with one.
- [ ] Read a conversation, find a sender, mark read, archive, undo and retrieve an attachment. Test remote-image denial, link and pixel controls. Use plain text if the HTML renderer fails its safety gate.
- [ ] Write a new message and a reply using basic rich text, attach a file, save a draft offline, restart, reconnect and cancel during the 10-second undo window. Send again to a controlled mailbox. Interrupt delivery and confirm an ambiguous result cannot cause automatic resubmission.
- [ ] Verify encrypted database and file storage, protected credentials, restart recovery, account removal and no automatic analytics. Check that closing the window preserves sync and that locked notifications hide private content.
- [ ] Exercise provider and service outages. Cached mail and drafts remain usable without the plugin directory, AI, settings sync or analytics. Publish tested limitations alongside the artifacts. Keep unreviewed third-party loading disabled.

## Architecture review

| Decision intersection | Recommended resolution and test |
| --- | --- |
| Independent service, profiles and experimental channels | Run one service per OS user per channel, with logical profiles inside it. Keep channel state, credentials, grants and login registration separate. Test concurrent launches and restore. |
| Automatic login, master password and app lock | Distinguish initial storage unlock from locking the interface later. Verify launch while locked, unlock, sync, relock and hidden notification content. Decide explicit Quit behavior before finalizing tray commands. |
| Header-first sync, search and privacy | Use local metadata immediately. Retrieve remote results only in permitted search modes. Keep on-demand content, authorized pins and background processing of already cached files distinct. Report incomplete results. |
| Profiles, TOML and encrypted state | Keep portable preferences in TOML. Store secrets, sensitive rules and account data in protected storage. Keep grants device-local. Test importing a bundle on another machine. |
| AI local-only mode and powerful extensions | Do not grant unrestricted tool access alongside protected data. Verify brokered paths, fallback and policy revocation before enabling a combination. Keep unverified combinations unavailable. |
| Existing SDK versus deployed plugins | The simulator executes trusted Node modules in memory. Use it for fixtures only. Prove the isolated worker, broker, grants and teardown on each target before enabling third-party execution. |
| Broad plugin goals and MVP scope | Keep commands, account scopes and host events in the early architecture. Defer the directory, builder, custom surfaces and external protocol breadth until those contracts are tested. |
| Anonymous metrics and local diagnostics | Require affirmative opt-in for anonymous usage and performance events. Keep optional diagnostics separate. Test the disabled state at first launch, upgrade and withdrawal. |

## Technical risks to retire early

1. **Build matrix.** Compile and package a CXX-Qt list model, WebEngine helper and service on all three targets. Check Linux ARM64 dependency availability and actual Wayland behavior independently from x86-64 Omarchy. Record minimum supported OS and dependency versions from tested builds.
2. **Data recovery.** Select the encrypted SQLite implementation and credential integration through a prototype. Verify FTS, WAL, temporary files, backups, lost access and migration rollback before loading personal data. Decide what recovery is possible without the master password and how to explain that before setup.
3. **Provider differences.** Validate consent and distribution requirements, incremental state, IMAP submission configuration, JMAP submission support and reconciliation of ambiguous sends. Keep unsupported capabilities visible. Avoid claiming feature parity from the fake provider.
4. **Release infrastructure.** Establish signing, direct downloads, package-manager channels, release notes and rollbacks. Test beta and nightly isolation before distributing experimental builds. Never auto-enroll users in an experimental channel.

## Repository and contributor handoff

Use the workspace layout in section 3 of the plan. Add a service executable and shared IPC types before implementing the CLI. Keep provider adapters, UI models and mail-domain tests independent. Preserve the existing SDK fixture and mockups as regression references.

For the first implementation change, create a build guide, contribution guide, public roadmap, proposal template and repository-specific agent instructions. Document fixture-only testing, no use of personal mail or signing credentials in routine tests, exact verified build commands, architectural boundaries, screenshot sizes and when to update decision records. Keep generated artifacts and local profiles outside tracked source.

**Current evidence.** The workspace contains nine static mockups and a simulator with five passing tests. Those tests cover reminder matching, lifecycle order, failed transport, send cancellation and observer errors. They provide no evidence of live provider integration, installed application behavior or worker isolation.

## Decisions still needing the owner

1. **Before publishing source** choose the exact permissive license. MIT is the suggested starting point for a concise project license. Apache-2.0 is the other candidate. Review dependencies and bundled assets independently.
2. **Before lifecycle UX is finalized** decide whether Quit stops everything or closes only the UI. Suggested default is for Quit to stop the service, with ordinary window close keeping it active.
3. **Before real-data beta** choose the recovery model for encrypted backups and master-password loss. Resolve the initial decrypted-message cache policy before OpenPGP or S/MIME ships.
