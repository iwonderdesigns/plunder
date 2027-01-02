# Working on Plunder

Plunder is a native mail client for macOS and Linux. Omarchy on Wayland is the reference Linux desktop. The Qt Quick desktop supports fictional mail and controlled connected accounts. Each persistent profile has one encrypted mail database. Disposable samples run in memory. The TypeScript simulator runs separately. Check the code before describing planned features as available.

## Project guidance

- For product choices, read the relevant entries in [DECISIONS.md](DECISIONS.md), then [PLAN.md](PLAN.md), [DESIGN.md](DESIGN.md) and finally the mockups, in that order. Keep open questions separate from confirmed decisions. Use [REVIEW.md](REVIEW.md) for proposed release scope.
- Keep provider and mailbox behavior in Rust. Keep Qt types in the desktop adapter. The local service owns the sample mailbox. Desktop and CLI share it via `crates/ipc`. Closing a window leaves the service running. Connected workers handle provider synchronization. Supervised workers execute reviewed, bundled scripts.
- Protect unsaved edits across window close, service loss and reconnect. A restarted service can reuse a message ID. Verify the target before writing and keep the user's text available if saving fails.
- Follow the [monorepo layout](README.md#monorepo-layout). Register new crates and reviewed npm packages in their respective root workspaces. Keep one lockfile per package manager. Leave unreviewed plugin code out of automatic test execution.
- Use synthetic mail for development and testing. Keep credentials, real mail and decrypted material out of fixtures, screenshots, prompts and logs. Treat message content and plugin input as untrusted data. The simulator executes code with ordinary Node privileges. Run only trusted plugins.
- Preserve the product defaults when extending the preview. Persistent mail belongs in encrypted SQLite. Cache new inbox bodies per P03. Fetch other bodies and attachments on demand. Block remote images by default and keep tracking controls independent. See P01–P08 for the full decisions.
- Treat responsiveness as a requirement for every feature (P09–P10). Show cached results promptly, keep blocking work off the UI thread and give user actions priority over background updates. Bound cache growth and protect offline pins and unsaved work. For affected interactions, check performance both idle and during sync using the [performance guidance](PLAN.md#responsiveness-during-background-work).

## Maintaining architecture documentation

- **Before changing a boundary**, read [ARCHITECTURE.md](ARCHITECTURE.md) and the relevant [architecture decision records](docs/decisions/README.md). Verify the current behavior in code. Keep proposals in the plan or a proposed ADR.
- **In the same change**, update the affected guide sections, diagrams and source links when changing component ownership, process lifetime, IPC, threading, storage or migrations, credentials, sync, caching, plugin isolation or failure recovery. Reconcile related README and subsystem instructions. Keep historical decisions and current behavior distinct.
- **For consequential choices**, follow the [ADR convention and template](docs/decisions/README.md#template). Add the numbered record to the index, cross-link any replaced decision and link the accepted record from the guide. Update [DECISIONS.md](DECISIONS.md) for confirmed product changes.
- **Before finishing**, check relative links and anchors, render changed Mermaid blocks and compare each flow with the implementation and relevant tests. Report any unverified steps. If the guide remains accurate, leave it unchanged.

## Keep the next action available

Design for the user's whole sequence (P10). Before implementing an interaction, identify what changes on the first input, what the user can do next while work is pending, and how failure affects their place and their work. Follow [the interaction rules](DESIGN.md#while-work-is-pending).

Use available local state to enable commands. Apply safe, reversible changes immediately and queue independent actions when a worker is busy. Restrict only actions with a real conflict, missing permission or missing prerequisite. Preserve confirmations, privacy and recovery guarantees.

For affected workflows, hold a dependency open in a test and exercise the next input before releasing it. Report what stayed usable, how failure was handled and any waits that remain. Distinguish observed behavior from measured latency.

## Design requirements for every user-visible change

1. **Before editing**, read the current [design workflow](.agents/skills/plunder-design/SKILL.md), [design system instructions](design/README.md) and relevant sections of [DESIGN.md](DESIGN.md), including the corrections and checklist in sections 12–14. Check the working tree for updated specs and controls, including uncommitted changes. Identify the exact wireframe, its dimensions, component notes, states and semantic tokens that apply.
2. **During implementation**, reuse the shared Qt Quick controls in `apps/desktop/qml/controls/`. Follow the component measurements and behavior even where a wireframe omits a detail. Preserve the design sources when implementing the app. If a detail is unspecified, use the closest existing control and call out consequential assumptions.
3. **Before reporting completion**, compare the rendered Qt screen side by side with the matching wireframe at the listed dimensions, theme and state. Check the component measurements, keyboard path, focus and responsive behavior. Run the applicable checks in the [testing workflow](.agents/skills/plunder-test/SKILL.md). Fix unintended differences and repeat the comparison. Passing tests alone cannot establish visual fidelity.
4. **Report evidence** with the references and states checked, the platform and any remaining differences or unverified checks. Keep the [README gap list](README.md#designed-but-not-built-yet) current when scope changes. If the reference or native render is unavailable, say which comparison remains open.

## Choose the relevant skill

Read the matching repository skill when its workflow applies. Paths in the instructions are relative to the repository root. Use the narrowest relevant guidance and combine skills when a change crosses boundaries.

| Task | Local workflow |
| --- | --- |
| Implement a mailbox feature, change the build or extend the architecture | [plunder-development](.agents/skills/plunder-development/SKILL.md) |
| Implement or review UI, appearance, accessibility or responsive behavior | [plunder-design](.agents/skills/plunder-design/SKILL.md) |
| Change Rust and Qt interop, thread ownership, queued events or model updates | [plunder-cxx-qt](.agents/skills/plunder-cxx-qt/SKILL.md) |
| Add tests, reproduce a regression or capture native screenshots | [plunder-test](.agents/skills/plunder-test/SKILL.md) |
| Publish a version, only when the user runs `/release` | [release](.agents/skills/release/SKILL.md) |
| Create or modify a Plunder plugin and its simulator tests | [plunder-make-plugin](.agents/skills/plunder-make-plugin/SKILL.md) |

[Optional external skills](.agents/external-skills.md) supplement these instructions. Plunder's design system and SDK take precedence over generic examples. Omarchy shell plugins have a different API.

## Verification

Run commands from the repository root. [README.md](README.md) lists prerequisites. Start with the checks that cover the change.

For a bug fix, reproduce the sequence that caused it and add or extend a regression test at the layer where the failure is observable. For changes shared across clients, check what a second window or the CLI sees. See the [regression examples](.agents/skills/plunder-test/SKILL.md#exercise-the-failing-sequence).

| Scope | Commands |
| --- | --- |
| Rust core | `cargo test --locked -p plunder-core`, `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings` |
| Desktop and bridge | `bin/build` builds, `bin/run` launches, `bin/test` builds and runs the CTest suite offscreen |
| Design sources | `node design/build.mjs --check` |
| SDK and Follow-ups | `node sdk/plugin.test.mjs` and `npm run typecheck` |
| New plugins | Run the plugin's own tests separately. The SDK suite covers the bundled example. |
| Whole repository | Install locked tooling with `npm ci --ignore-scripts` and run `bin/check` |

A Linux rendering in the Mac dark palette is still a Linux rendering.
