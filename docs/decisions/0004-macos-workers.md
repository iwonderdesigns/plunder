# 0004 · Sign macOS plugin workers separately

**Status** Accepted

**Date** 2027-01-02

**Related records** [Local service](0001-local-service.md) retains ownership of plugin state and supervision.

## Context

Plunder supports the current and previous stable macOS majors on Apple Silicon. macOS 27 terminates a process built with SDK 27 when it installs the deprecated named sandbox. Pinning SDK 26 left us unable to test a current SDK build.

## Decision

Build with the current stable SDK and set the deployment target to the previous major. Run the reviewed scripts in a separately signed [App Sandbox](https://developer.apple.com/documentation/security/app-sandbox) helper. The build copies the same service binary into a background-only helper bundle with its own identity and [entitlements](../../packaging/macos/worker.entitlements). The helper rejects service commands. Only the service owns credentials and persistence.

The supervisor executes the helper directly. Standalone worker flags replace the service process with the helper before reading stdin. The child checks its signed entitlement with [SecTaskCopyValueForEntitlement](https://developer.apple.com/documentation/security/sectaskcopyvalueforentitlement(_:_:_:)), requires a denied loopback bind, sets hard descriptor and process limits to zero and probes file and socket creation. Only then can it signal readiness. The existing request, time, memory and reply budgets still apply.

## Alternatives

Keeping an older SDK postpones the failure. Resource limits alone would leave the process without an OS sandbox. Sandboxing the entire mail service would require file and network permissions inappropriate for these callbacks.

## Consequences

Ship both binaries together. A missing or incorrectly signed helper prevents callbacks and holds required sends. Revert the service and its matching helper together. App Sandbox permits some system and container operations. These workers still run only reviewed scripts with no native or module APIs. This decision does not enable third-party code.

## Verification

The [worker tests](../../packaging/macos/test_worker.py) exercise startup and failure before readiness. The [release workflow](../../.github/workflows/release.yml) scans the staged bundle, then tests the same DMG on both macOS versions. A metadata scan alone cannot establish runtime coverage.
