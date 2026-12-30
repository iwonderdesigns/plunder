# Plugin worker · planned

This directory reserves the isolated script runtime. Workers will request capabilities through the [host](../plugin-host/) instead of receiving mailbox handles. The [development CLI](../../apps/dev-cli/) runs trusted Node tests with ordinary user permissions.

The reviewed Follow-ups and Subject check pilots run in a fresh plunderd child per event
with an empty environment, private stdin/stdout, 128 KiB input, 64 KiB output,
64 MiB QuickJS heap, 512 KiB JS stack, a 250 ms interrupt and a two-second
parent timeout. No modules or native callbacks are provided. This has no OS
sandbox for arbitrary code. Third-party modules remain disabled.
