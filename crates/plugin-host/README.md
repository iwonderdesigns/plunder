# Plugin permission broker

[The host](src/lib.rs) grants one operation at a time for reviewed bundles.
The caller supplies the current account and operation independently of the
stored approval. Unknown operations have no entry point. Permissions requested
in callback data do not affect the broker.

| Plugin | Operation | Data and action |
| --- | --- | --- |
| Subject check and Subject placeholders | beforeSend | Subject string and allow or cancel decision |
| Follow-ups | afterSend, afterReceive, manual reminder | Approved sample account headers and its reminder storage |
| Follow-ups | Edit reminder | Work reminder storage without mail |
| Draft Tools | [Connected draft review](../providers/live/src/draft_review.rs) | One saved plain text body, To, subject and optionally one chosen text attachment |

A connected Draft Tools approval is scoped to the bundled artifact and current
account generation. Saving requires a separate body edit approval for the same
proposal. The worker receives no file path, sender grant or transport capability.
The identity broker checks the exact approved address against the enabled aliases
supplied by the host. Selecting a default in Composing does not grant a plugin access.

[Connected sending](../providers/live/src/submission.rs) requires an account
generation and a current approval ID. The service checks the approved bundle
and subject projection before disclosure. The transaction checks the same
approval set again before dispatch. A revoked or changed requirement holds mail.

[Follow-ups](../store/src/follow_ups.rs) has separate Work and Personal grants in the
sample profile. Neither has a connected provider generation. Schema 12 preserves
the original Work journal and gives Personal independent defaults. Each grant records
the approved scope with the encrypted reminder state. The migration pins
old grants to the previously reviewed bundle. A different bundle leaves
the stored reminders and existing queue dormant until explicit reapproval.
New events are excluded during that interval. Removal discards dormant
data. Restoring a backup always requires a new grant.

The [consumer](../../apps/server/src/follow_ups.rs) requests a permit before
projecting mail into the [worker](../plugin-worker/) payload. The store
checks the active scope and queue head before accepting a reply or charging
a failure. Run the regression tests with

```sh
cargo test --locked -p plunder-plugin-host -p plunderd
cargo test --locked -p plunder-store
cargo test --locked -p plunder-live submission::
```

The [permission scenario CLI](../../sdk/README.md#check-plugin-permissions)
uses the [extended policy](src/policy.rs) to test proposed rules and final
envelope checks. Its in-memory approvals are scoped to a single run.
The [simulator](../../sdk/) remains separate. Dynamic installation, external
network and executable grants, and third-party callbacks remain unavailable.
