---
name: plunder-make-plugin
description: Create, extend or test a Plunder TypeScript mail plugin using definePlugin, lifecycle hooks, message actions, sidebar views, preferences and the local simulator. Omarchy shell extensions use a separate API.
---

# Author a Plunder plugin

Read `sdk/index.mts` for the supported API, `sdk/simulator.mts` for behavior and `sdk/README.md` for a send check example. For stateful contributions see `plugins/follow-ups/index.mts` and `plugins/follow-ups/test.mjs`. Sections 7–8 of `PLAN.md` describe the intended host. Identify gaps if a requested capability is still planned.

## Start from the requested behavior

For an existing plugin, preserve its ID and settings. For a new plugin, choose a lowercase hyphenated directory name and a unique namespaced ID. From the repository root, the optional scaffold creates an entry point with no permissions and a lifecycle smoke test. For example,

```sh
node .agents/skills/plunder-make-plugin/scripts/new-plugin.mjs subject-check example.subject-check
```

After `bin/build`, the equivalent command is `build/plunder-dev plugin create example.subject-check`. Run `build/plunder-dev plugin test plugins/subject-check` to execute the generated test.
For a live summary of declared contributions, run `build/plunder-dev plugin preview plugins/subject-check --watch`. Use the simulator tests for callback behavior. For the bundled Draft Tools worker, follow the fictional fixture exercise in `sdk/README.md`. Its native preview reloads fixture data only.
For trusted SDK entries, use `build/plunder-dev plugin preview --native plugins/subject-check --fixture FILE.json --watch` for actual callback results. Add `--capture build/shots` before `--watch` to inspect Qt images for each active surface. Follow the executable archive walkthrough in `sdk/README.md` to compare the installed preview with source. Keep installation in the developer library.


Replace the empty contribution with the requested behavior and add behavioral tests. Keep the generated plugin self-contained using SDK imports. Use fake headers, a fixed clock and an injected fake transport. Keep real mail, arbitrary file access, network calls and secrets out of this simulator workflow.

## Map behavior to the contract

| Behavior | Implementation and checks |
| --- | --- |
| Observe startup or shutdown | Declare the exact event in `events` and `hooks`. These hooks receive null. Use the trace to check ordering around service closure. |
| Inspect outgoing mail | Send hooks require `mail.headers`. Only `beforeSend` can return `{ cancel: reason }`. Request `send.cancel` for cancellation and give an actionable reason. Verify the blocked path never reaches transport and test successful delivery and transport failure. |
| Observe incoming mail | Receive hooks require `mail.headers`. Check duplicate delivery within an account and the same ID in another account. Observe before or after storage without rejecting incoming mail. |
| Add a message action | Declare `mail.headers`, a label, icon, popover and `run` handler. Pass time and checkbox state through the SDK. |
| Show a sidebar view | Return host-rendered rows with stable IDs, account and thread identity. Test row actions against the appropriate account. |
| Save plugin data or expose preferences | Request `storage` only for SDK storage. It lasts for a simulator instance. Use the supported toggle and time fields, including defaults and override tests. |

## Verify and hand off

Run trusted code only. The simulator imports plugins with normal Node privileges and checks declarations. It offers no containment. Start the simulated host before mail operations, inspect `app.errors` and shut it down. Use the actual directory in these commands.

```sh
node --test plugins/subject-check/test.mjs
node --test sdk/plugin.test.mjs
```

Run `npm run typecheck` from the root with the locked npm tools installed. It includes plugin TypeScript sources automatically. Keep individual experiments outside the explicit npm workspace list. Follow `sdk/README.md` when adding a reviewed bundled plugin. Report declared permissions and why each is needed, meaningful test results and any missing host integration. The current simulator runs separately from the Qt preview.
