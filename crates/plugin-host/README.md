# Plugin host · planned

The service will use this crate to check grants, dispatch lifecycle events and validate UI contributions from [isolated workers](../plugin-worker/). The current [TypeScript simulator](../../sdk/) exercises the authoring contract separately. The Rust service currently brokers only the reviewed Follow-ups pilot through apps/server/src/follow_ups.rs.
