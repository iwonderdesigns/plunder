# 0003 · Coordinate account changes with each active connection

**Status** Accepted

**Date** 2027-01-02

**Related records** [Local service](0001-local-service.md) and [profile database](0002-profile-database.md)

## Context

A Gmail history import can occupy the sync slot for minutes. Holding the whole profile exclusively for account settings made every account unavailable during that time. Changing permissions or clearing a cursor while a page is in flight could also allow stale results to overwrite a change.

## Decision

On current profiles the desktop account helper shares the profile with sync and takes the reader and writer slots. For changes that affect provider work it announces intent with an exclusive file lock keyed by the random connection generation. The helper waits off the UI thread for the active shared connection lock, then rechecks the generation before applying the change. No SQLite transaction spans the wait.

The sync worker skips connections under change and checks for intent between pages and reconciliation batches. It finishes the current page, saves the cursor and moves on to other accounts. A scheduled pass checks each deadline again under the connection lock. Scheduled sends and archive discovery also hold the active lock through their operation.

Progress events may include the opaque connection generation, per-account count, approximate Gmail total and minutes remaining. Windows resolve the alias from their own account list. The service keeps the aggregate count for older clients.

## Alternatives

Stopping the entire poll would interrupt unrelated accounts and could terminate a scheduled send. Allowing unrestricted concurrent changes could invalidate active credentials, drafts or delivery settings.

## Consequences

A change may wait for an in-flight operation. The next eligible poll or manual sync continues from saved progress unless the history range changed. The OS releases locks on exit. Older sync helpers take the original slot exclusively, so new helpers retain a shared lock on that slot and refuse unsafe overlap. Profiles awaiting migration retain exclusive access.

## Verification

See [connection coordination](../../crates/providers/live/src/account_work.rs), [sync and checkpoint tests](../../crates/providers/live/src/sync.rs), [background events](../../apps/server/src/background.rs) and the [native account and progress tests](../../tests/ui.cpp).
