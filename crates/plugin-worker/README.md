# Plugin worker isolation

The [service](../../apps/server/src/plugin_worker.rs) runs only the reviewed
Follow-ups, Draft Tools, Subject check and Subject placeholders scripts compiled into plunderd. Each event gets
a fresh synchronous child. The parent clears the environment, uses `/` as
the working directory and exchanges one request and reply over private pipes.
The supervised child sends one readiness byte after confinement succeeds.
Only then does the parent write callback data. The same deadline covers
startup, request, response and exit. Standalone checks keep their original
reply format. Safe mode disables execution. The [development CLI](../../apps/dev-cli/)
runs trusted Node tests separately with ordinary user permissions.

| Limit | Budget |
| --- | --- |
| Request | 128 KiB |
| Follow-ups reply | 64 KiB |
| Subject reply | Only `allow` or `cancel` |
| QuickJS heap and stack | 64 MiB and 512 KiB |
| JS interrupt, CPU ceiling, parent timeout | 250 ms, 1 second, 2 seconds |
| Linux worker virtual address space | 256 MiB or the tighter inherited soft limit |

No modules or native callbacks are exposed. The parent requires a successful
exit and validates the reply. A failed required guard holds delivery.
Follow-ups uses its normal bounded retry and pause behavior.

## Linux

The synchronous worker starts before the service initializes Tokio.
After setting resource limits, disabling dumps and setting no_new_privs,
it installs the [seccomp policy](../../apps/server/src/plugin_worker/linux.rs)
across all its threads. Input is read only after installation succeeds.
The service keeps its own privileges and limits. If the kernel or an outer
sandbox denies installation, the callback fails. Keep the filter enabled
when investigating a failed guard.

The policy returns EPERM for unlisted syscalls. It allows reads on fd 0
and writes on fd 1. The parent must supply pipes on those descriptors.
Ordinary memory allocation, synchronization, clock, randomness, signal
return, alternate signal stack and exit operations remain available.
New mappings must be private and anonymous. Mapping and protection changes
cannot request PROT_EXEC. File opens, path operations, socket creation,
process launches and signaling other tasks are outside the allowlist.

## macOS

The [worker](../../apps/server/src/plugin_worker/macos.rs) runs in a separate App Sandbox bundle signed with only the [sandbox entitlement](../../packaging/macos/worker.entitlements). The service looks for `PlunderWorker.app` beside the standalone server or in the desktop bundle’s `Contents/Helpers`. The helper contains a separately signed copy of the service executable and accepts only worker commands. Standalone worker flags use the same helper.

Before readiness, the child verifies its entitlement and checks for a permission error binding a loopback listener. It sets hard limits of zero for new descriptors and processes, then verifies that opening a system file and creating a listener fail. The existing pipes remain available. Missing or incorrectly signed helpers fail closed. See [ADR 0004](../../docs/decisions/0004-macos-workers.md).

## Reproduce the checks

From the repository root on Linux or macOS run

```sh
cargo test --locked -p plunderd plugin_worker
bin/test -R '^(apps|installed|macos_worker)$'
build/plunderd --check-send-guards
```

The Linux native test installs the filter in a subprocess without lowering its
descriptor or task limits. It probes blocked operations and verifies that
the output pipe still works. The process suite compares the parent and
child filter counts before sending synthetic input to each built and staged
worker. This count check skips on kernels without `Seccomp_filters` in
procfs. A pre-existing container filter alone cannot satisfy the check.

The [permission broker](../plugin-host/) covers the reviewed bundles.
These tests do not certify arbitrary code or prevent all side channels.
Record native results separately for each architecture. Cross-compilation
alone cannot establish runtime confinement. Third-party loading stays disabled.
