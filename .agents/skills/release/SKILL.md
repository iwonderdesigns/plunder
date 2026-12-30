---
name: release
description: Release a new Plunder version. Bumps the shared version, commits "release: vX.Y.Z" on main and pushes it, which starts the GitHub release workflow.
argument-hint: patch|minor|major
disable-model-invocation: true
---

# Release Plunder

Only the user starts a release. The requested bump is `$ARGUMENTS`. If it is not `patch`, `minor` or `major`, ask which one and stop.

1. Run `bin/release $ARGUMENTS` from the repository root. It needs a clean `main` that matches `origin/main`. If this commit has not passed CI, it starts a run and waits 15 to 25 minutes, so run it in the background. It then updates `Cargo.toml` and `Cargo.lock` and makes one local commit.
2. If it refuses, report the reason and stop. Do not stash, commit, pull or reset the user's work to get past it. Use `--skip-ci-check` only when the user asks for it after hearing the CI state.
3. Show the old and new version and the changes since the last `v*` tag. Say that pushing publishes packages publicly, and ask for confirmation.
4. Once confirmed, run `bin/release push`. If the user declines, offer `git reset --keep HEAD^` to drop the local commit and run it only if they agree.
5. Give the workflow run link from `gh run list --workflow release.yml --limit 1`. Report success only after the run finishes and `gh release view vX.Y.Z` shows the DMG, both Arch packages and `SHA256SUMS`.

If the workflow fails, nothing has been published. Report the failing job. Rerun a transient failure with `gh run rerun RUN --failed`. A code fix needs a new patch release. See [docs/releasing.md](../../../docs/releasing.md).
