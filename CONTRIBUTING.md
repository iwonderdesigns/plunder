# Contributing to Plunder

Plunder is an early preview under the [MIT license](LICENSE). Use fictional mail for every example, test and screenshot. Report suspected vulnerabilities or exposed private data privately to the maintainer or the person who invited you. Follow [SECURITY.md](SECURITY.md) and keep the report out of GitHub issues.

## Choose a change

- **Reproduce a bug.** Use the [bug report](.github/ISSUE_TEMPLATE/bug_report.md) to describe the exact actions, expected result and observed result. Include the commit and platform. A small failing test is especially useful.
- **Work on planned functionality.** Pick a task from [MILESTONES.md](MILESTONES.md). Check its dependencies and the corresponding checklist in [PLAN.md](PLAN.md#11-delivery-sequence). Reference the task ID in your pull request.
- **Propose a new behavior.** Use the [proposal template](.github/ISSUE_TEMPLATE/proposal.md) for changes to product defaults, architecture, stored data, permissions or the public SDK. Explain what a user could do, what could go wrong and how to test it. Small fixes to agreed behavior can go straight to review.

The maintainer decides product and architecture questions. Record the rationale and any deferred work in the discussion. Once a proposal is accepted, link the work to a milestone. Update [DECISIONS.md](DECISIONS.md) for confirmed product choices and the [ADR index](docs/decisions/README.md) for engineering decisions. Update [the architecture guide](ARCHITECTURE.md) and its diagrams alongside changes to the boundaries they describe. Keep open questions separate.

## Build a fresh checkout

Use the [platform prerequisites](README.md#run-the-desktop-preview), including npm, rustfmt and Clippy for the full checks. Clone with an account that has repository access.

```sh
git clone https://github.com/iwonderdesigns/plunder.git
cd plunder
npm ci --ignore-scripts
bin/setup-hooks
bin/check
```

### Pre-push checks

Run `bin/setup-hooks` once per clone. The hook checks all outgoing commits, including both paths of a rename. It combines the relevant checks across the push.

| Changed paths | Checks |
| --- | --- |
| Root Markdown, `docs/`, GitHub Markdown and issue templates, root `.gitignore` | None |
| `apps/site/` | Site type check and production build |
| Root `package.json`, `package-lock.json` or `tsconfig.json` | Root type check and all npm workspace tests, including the site build |
| `.githooks/pre-push`, `bin/setup-hooks` or `tests/pre-push.sh` | Hook regression tests against a temporary Git remote |
| Anything else, including `design/`, `sdk/` and plugins | Full `bin/check`, which covers all the checks above |

If a connection times out, push again. The hook remembers a clean successful tree for the same set of checks. See `.git/plunder-check.log` for the latest run. `git push --no-verify` skips the hook once.

The Release workflow checks Arch Linux and macOS on release pushes and packaging pull requests. For a full build, test and packaging dry run without publishing, use `gh workflow run release.yml --ref BRANCH`.

Run commands from the repository root. The first build downloads CXX-Qt build support and Rust dependencies. If CMake cannot find Homebrew Qt on macOS, export `CMAKE_PREFIX_PATH="$(brew --prefix qt)"` before building. For Rust-only work, `cargo test --locked` runs the default workspace without Qt.

## Try a change safely

The desktop and CLI share a [local service](docs/decisions/0001-local-service.md). Running from a different checkout can still connect to a service you already have open. Give a manual test its own short, private runtime directory. In a terminal at the repository root, run the following commands.

```sh
runtime="$(mktemp -d /tmp/plunder.XXXXXXXX)" &&
  echo "$runtime" &&
  PLUNDER_RUNTIME_DIR="$runtime" bin/run
```

In another terminal at the repository root, run `export PLUNDER_RUNTIME_DIR=...` with the printed path in place of `...`. Confirm the value before using a command that changes state. For a quick check of both clients, run these commands with the desktop open.

```sh
build/plunder status
build/plunder archive 1
build/plunder undo
```

The first conversation should disappear and return. Close the window and confirm `build/plunder status` still works. Run `build/plunder shutdown` in the same isolated terminal to stop that service and discard its sample changes. Quit in the desktop also stops the service. Automated tests create their own profiles.

## Check the affected behavior

| Change | Starting check | What to look for |
| --- | --- | --- |
| Mailbox or storage | `cargo test --locked` | Message and account identity, recovery and Undo across the full action sequence |
| Service or either CLI | `bin/test -R apps` | A second client sees the change, and a rejected command leaves state intact |
| Desktop or bridge | `bin/test -R desktop` and `bin/test -R qml` | Keyboard and pointer paths, focus, selection, reconnect and teardown |
| Packaging or discovery | [Installed application tests](README.md#verify-an-installation) | Launch outside the checkout, find the adjacent service and verify Quit |
| SDK or bundled plugin | `npm run typecheck` and `npm test` | Allowed and denied operations, cancellation, failure and cleanup |
| Design system | `node design/build.mjs --check` | Generated files agree with their sources |

For a bug fix, add a regression test that fails on the original behavior. Keep shared mail behavior in Rust and Qt types in the desktop adapter. See the [workspace map](README.md#monorepo-layout) for ownership. The [plugin simulator](sdk/README.md) runs with ordinary Node privileges. Review plugin code before running it or adding it to the npm workspace.

For visible changes, read [DESIGN.md](DESIGN.md) sections 12–14 and the relevant [component notes and wireframes](design/README.md). Run `bash .agents/skills/plunder-test/scripts/capture.sh` and inspect the generated comparison at actual size. Check the affected states at 1440 × 1024 and 800 × 1000 where applicable, plus either side of any changed breakpoint. Report the actual OS, theme, focus behavior and any remaining differences. A Mac palette on Linux only verifies that palette on Linux.

For interactive changes, review [what stays usable while work is pending](DESIGN.md#while-work-is-pending). Slow down a synthetic dependency, perform the next action before the first finishes and check recovery after a failure. Compare idle use with active sync. Report remaining waits and use the [performance guidance](PLAN.md#responsiveness-during-background-work) for timing claims.

## Send and review a pull request

Use a focused branch. Run `bin/check` before submitting an integrated change and record the checks that actually ran. Include relevant lockfile updates. Exclude local profiles, generated builds, credentials and private logs. Use the [pull request template](.github/pull_request_template.md) to explain the outcome, evidence and remaining risks.

Reviewers should reproduce the affected workflow, check the failure path and look for unintended changes to privacy, data recovery or other clients. Identify blocking issues separately from suggestions. The maintainer resolves open tradeoffs and decides when to merge. Follow the [code of conduct](CODE_OF_CONDUCT.md) throughout.
