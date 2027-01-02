# 0005 · Keep desktop preferences together per profile

**Status** Accepted

**Date** 2027-01-02

**Related records** Updates the file location in [0001, Automatic locking](0001-local-service.md#automatic-locking). [0002](0002-profile-database.md) still governs mail, credentials and account data. See [U01–U04 and U15](../../DECISIONS.md#round-9--configuration-themes-and-customization).

## Context

Appearance choices disappeared when the window closed. Other desktop preferences used an INI file and four JSON files. The service needs notification policy after every window closes, and the desktop needs lock policy before opening mail.

## Decision

The desktop owns one owner-readable and owner-writable `settings.toml` in each profile directory. Use typed TOML values for appearance, tabs, shortcuts, updates, remote image controls, notifications, automatic locking and scheduled profile openings. Persist only built-in routes and pane positions for tabs. Keep sensitive account preferences, user text, credentials and grants in encrypted storage. The OS login entry remains authoritative so removing it outside Plunder still works.

The [desktop adapter](../../apps/desktop/platform/profilesettings.cpp) takes a nonblocking writer lock, reads the latest document, patches changed keys with the [shared TOML code](../../crates/ipc/src/settings.rs) and atomically replaces the file. A schedule also serializes the decision to advance a deadline before launching another profile. The [service](../../apps/server/src/background.rs) checks the same file before delivering an alert.

## Alternatives

Separate files made it easy for settings to acquire different defaults and persistence behavior. Requiring an unlocked mailbox connection for all preferences would delay startup policy and appearance until the service became available.

## Consequences

While the new document is absent, the desktop reads the old files and the service honors the old notification policy. The first successful save imports all sections. Legacy files remain untouched for rollback. Old versions cannot see newer changes. New windows read the latest file. Open windows keep their current controls. A busy writer or invalid document can prevent a save. A malformed document suppresses alerts, enables automatic lock defaults and leaves remote content blocked.

## Verification

[Desktop tests](../../tests/ui.cpp) cover migration, lock contention, malformed data, independent profiles and reopening in another process. The [service tests](../../apps/server/src/background.rs) cover notification policy before and after migration. The TOML tests check comment preservation and typed round trips.
