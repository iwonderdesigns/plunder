# Architecture decision records

[Architecture](../../ARCHITECTURE.md) explains how Plunder works today. An architecture decision record (ADR) explains why a consequential engineering choice was made and what would justify changing it. [Product decisions](../../DECISIONS.md) remain the authority for product behavior.

| Record | Status | Scope |
| --- | --- | --- |
| [0001 · Share one sample mailbox between desktop and CLI](0001-local-service.md) | Accepted | Service lifetime, IPC, recovery and background work. Includes historical storage layouts. |
| [0002 · Use one encrypted mail database per profile](0002-profile-database.md) | Accepted | Shared storage, credential ownership, upgrade safety and sample backup isolation. Replaces the split storage layout in 0001. |
| [0003 · Coordinate account changes with each active connection](0003-account-sync.md) | Accepted | Account changes, sync checkpoints and desktop progress. |
| [0004 · Sign macOS plugin workers separately](0004-macos-workers.md) | Accepted | App Sandbox, deployment targets and runtime coverage. |
| [0005 · Keep desktop preferences together per profile](0005-profile-preferences.md) | Accepted | Shared TOML format, migration and notification policy. Updates automatic lock storage in 0001. |

## When to write a record

Add an ADR when a decision changes a durable boundary or contract, such as which process owns a write, what a plugin can access, or how a profile can be recovered. A refactor that preserves those contracts usually needs no ADR. Update the current guide whenever its description changes.

1. Use the next unused four-digit number and a descriptive kebab-case filename. Copy the template below and add a relative link to the index above.
2. Mark open proposals **Proposed**. Use **Accepted** for a confirmed decision. Record a declined proposal as **Rejected** if its rationale remains useful. A proposal alone does not change the current architecture.
3. Preserve accepted rationale. For a reversal, add a new record, link both ways and mark the replaced decision **Superseded**. For a partial change, name the affected section and leave the rest in force. Keep existing numbers and links stable.
4. Link accepted changes from the relevant section of [ARCHITECTURE.md](../../ARCHITECTURE.md). Cite the implementation and a test that demonstrates the contract. Use synthetic examples.

## Template

```markdown
# NNNN · Decision title

**Status** Proposed

**Date** YYYY-MM-DD

**Related records** Links to earlier decisions and the scope of any replacement

## Context

What problem, constraints and failure modes matter?

## Decision

What owns the behavior? Which invariants must hold?

## Alternatives

Which options were considered and why was this one chosen?

## Consequences

What improves, what becomes harder, and how do upgrades, recovery and rollback work?

## Verification

Link implementation entry points, tests and any remaining checks.
```
