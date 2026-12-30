# Plugin host · planned

The service will use this crate to check grants, dispatch lifecycle events and validate UI contributions from [isolated workers](../plugin-worker/). The current [TypeScript simulator](../../sdk/) exercises the authoring contract separately. The Rust service currently brokers the reviewed Follow-ups and Subject check pilots through [Follow-ups](../../apps/server/src/follow_ups.rs) and [Subject check](../../apps/server/src/subject_check.rs).
