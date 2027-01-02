# 0002 · Use one encrypted mail database per profile

**Status** Accepted

**Date** 2027-01-02

**Related records** Replaces the split account layout in [0001](0001-local-service.md#encrypted-profile-upgrades). Service ownership and IPC remain in force. Implements [P02 and S04](../../DECISIONS.md).

## Context

Earlier profiles stored a registry, two fictional account databases and a connected mailbox in separate files. Connected workers also looked up account credentials and optional SMTP passwords in the OS credential store. On macOS, a new development build or a one-time approval could prompt for each item. Sample tests, recovery and plugin demonstrations still depend on fictional mail. A sample backup must never acquire real mail or sign-ins simply because storage changes.

## Decision

Use one SQLCipher file, `mail.sqlite`, per persistent profile. Ordinary profiles keep one database key in macOS Keychain or Linux Secret Service. Account credentials and SMTP secrets live in encrypted tables. Password profiles retain their separate unlock flow. Disposable samples stay in memory.

The service owns sample changes and recovery. Provider helpers use their own connections to the same file and scope operations to connected accounts. Account generation and draft revision checks remain necessary across connections. Separate sample tables and explicit backup selection preserve the boundary between fictional and connected mail.

## Alternatives

Sharing one key across several files reduced credential lookups but retained multi-file upgrades and backup coordination. Removing the fictional mailbox would have removed coverage for shared clients, draft recovery, the outbox and plugins. Copying the entire consolidated file for sample backups would include connected data.

## Consequences

- Schema 14 imports the old Work and Personal files. The first connected open imports the legacy connected file. Cleanup follows commit and checks source identity before unlinking. A changed source requires investigation.
- A single key simplifies credential management. Independent processes still request it, and upgrades may prompt for legacy items. Losing the key affects all mail in that profile.
- SQLite serializes writes. Keep network waits outside write transactions. A provider opening the current schema must leave active editor checkpoints alone.
- Sample backups build a clean database from permitted tables. Restore accepts both archive generations. A sample archive cannot recover connected mail. Earlier builds cannot open the upgraded profile. There is no automatic downgrade.

## Verification

- [Profile keys](../../crates/secrets/src/lib.rs) and [credential migration](../../crates/providers/live/src/credentials.rs) cover legacy access, denied reads and cleanup retries.
- [Account upgrades](../../crates/store/src/database/tests/upgrades.rs) cover swapped files, interruption and concurrent access. [Connected import](../../crates/providers/live/src/consolidation.rs) checks preserved identities, sign-ins, drafts and replacement-file protection.
- [Backup tests](../../crates/store/src/database/tests/backups.rs) verify that connected tables stay out of sample archives and that older archives restore into a single database.
