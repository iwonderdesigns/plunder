# Plunder plugin authoring guide

This is an experimental TypeScript contract and a single-plugin simulator. Use Node 24+ with trusted code and fictional headers only. The simulator imports modules with normal Node privileges. Permission checks here catch author mistakes. They cannot contain untrusted code.

## Scaffold and test a plugin

After `bin/build`, run these commands from the repository root. The final segment of the plugin ID supplies the directory name. Creation refuses to overwrite an existing directory.

```sh
build/plunder-dev plugin create example.subject-check
build/plunder-dev plugin test plugins/subject-check
```

The generated test checks startup and shutdown. Add tests for each contribution. The test command runs the selected directory's `test.mjs` with Node. The service runs only the reviewed Follow-ups bundle when enabled for Work. Local scaffolds stay in the simulator.

## Create a plugin with an AI assistant

Give your coding assistant this prompt, replacing the example behavior.

> Read sdk/index.mts and plugins/follow-ups/index.mts. Create plugins/subject-check/index.mts with a default definePlugin export. Block sending a message with a blank subject. Add a toggle in Preferences. Request only the events and permissions needed. Add a sibling test.mjs using sdk/simulator.mts, node:test and fake mail. Test enabled and disabled behavior and confirm blocked mail never reaches transport. Use no dependencies, network or filesystem calls. Run the tests and report any missing SDK features.

A complete entry point for that example follows.

```ts
import { definePlugin } from '../../sdk/index.mts'

export default definePlugin({
  apiVersion: 1, id: 'example.subject-check', name: 'Subject check', version: '1.0.0',
  permissions: ['mail.headers', 'send.cancel'],
  events: ['beforeSend'],
  preferences: {
    enabled: { type: 'toggle', label: 'Require a subject', default: true }
  },
  activate({ settings }) {
    return {
      hooks: {
        beforeSend(mail) {
          if (settings.enabled && !mail.subject.trim()) return { cancel: 'Add a subject before sending.' }
        }
      }
    }
  }
})
```

Run the included examples with `node --test sdk/plugin.test.mjs`. For feedback while editing use `node --test --watch sdk/plugin.test.mjs`. No build or package installation is required.

## Workspace checks

The simulator tests live in [simulator.test.mjs](simulator.test.mjs). The [Follow-ups tests](../plugins/follow-ups/test.mjs) live beside the plugin. The existing `sdk/plugin.test.mjs` entry point runs both suites for CTest and standalone users. Relative imports keep that path usable without npm.

From the repository root, run `npm ci --ignore-scripts` and `npm run typecheck` to check the SDK and plugin TypeScript sources. Run a trusted local experiment directly with `node --test plugins/<name>/test.mjs`. To include a reviewed bundled plugin in the shared test run, add a private package manifest with a test script following [Follow-ups](../plugins/follow-ups/package.json), list it in the root workspaces, then run `npm install --package-lock-only --ignore-scripts` and `npm test`. Include the updated root lockfile.

## Lifecycle

| Events | Boundary |
| --- | --- |
| beforeStartup / afterStartup | Activation has registered hooks. Mail operations become available between callbacks. |
| beforeSend / afterSend | Inspect a header snapshot and optionally cancel before transport. A thrown error stops the attempt. Only successful transport fires afterSend. |
| beforeReceive / afterReceive | Observe new incoming mail before and after simulated local storage. Duplicates by account and message ID are ignored. Incoming observers cannot discard mail. |
| beforeShutdown / afterShutdown | Stop accepting mail, run cleanup, close services and run a final callback before runtime exit. A crash cannot guarantee either callback. |

Observer errors appear in app.errors. Calls are sequential in the demo. Await each operation. The simulator keeps storage in memory for one session and accepts settings overrides at construction.

## UI contributions

- [Message tools](../mockups/plugins/action.png) declare a label, icon and popover. Invoke run with the selected headers and a timestamp in milliseconds.
- [Sidebar and main views](../mockups/plugins/workspace.png) supply named views, sorted rows and actions. The host can use row counts as badges and account plus thread to open conversations.
- [Preferences](../mockups/plugins/pane.png) are generated from typed settings. The host owns enablement and permission controls.

Follow the [design guide](../DESIGN.md#10-plugins) for plugin interface rules. These are data models and design references. The simulator has no window renderer, background timer, persistent store or live mailbox.

## Bundled worker

The [service demo](../README.md#follow-ups-while-locked) invokes the real `remind` action and `afterReceive` hook with the default settings. It supports synchronous results and the `items` storage key. The service supplies a scoped header and storage snapshot. Each invocation uses a fresh QuickJS context. The simulator remains the place to exercise the full experimental API.

After changing the reviewed SDK or example, run `node plugins/follow-ups/bundle.mjs` with the locked TypeScript compiler installed. Review the generated `bundle.js` diff, then run `npm run typecheck`, `npm test` and `bin/test -R '^(apps|installed|desktop)$'`. The workspace tests verify the checked-in bundle is current. Cargo embeds it at build time. The installed service does not require Node or a plugin directory.

## Desktop integration roadmap

1. Discover versioned manifests without executing code. Review access per account before activation. Require renewed consent for expanded grants. Use isolated workers with OS restrictions and a broker for scoped mail, storage and network access. Never pass provider credentials to plugins.
2. Dispatch multiple plugins in stable order with deadlines. Surface failed send checks for review, keep receiving on observer failure and bound shutdown cleanup. Allow disabling a faulty plugin without starting it.
3. Render contributions with native themed controls on macOS and Omarchy. Support keyboard navigation, localization, shortcut conflicts and compact layouts. Remove UI and subscriptions on disable. Extend the view model with detail panes, forms, compose tools and commands.
4. Extend the development CLI with manifest validation, fixture replay, UI previews and reload on save. Publish schema versions, examples and compatibility tests alongside the SDK.
