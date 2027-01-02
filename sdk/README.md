# Plunder plugin authoring guide

This is an experimental TypeScript contract and a single-plugin simulator. Use Node 24+ with trusted code and fictional headers only. The simulator imports modules with normal Node privileges. Permission checks here catch author mistakes. They cannot contain untrusted code.

Start with [plugin architecture and hooks](../docs/plugin-architecture.md) for a tested send guard example and the boundary between the simulator, installed commands and live callbacks.

## Scaffold and test a plugin

After `bin/build`, run these commands from the repository root. The final segment of the plugin ID supplies the directory name. Creation refuses to overwrite an existing directory.

```sh
build/plunder-dev plugin create example.subject-check
build/plunder-dev plugin test plugins/subject-check
```

The generated test checks startup and shutdown. Add tests for each contribution. The test command runs the selected directory's `test.mjs` with Node. The service supports four reviewed bundles, Follow-ups for sample and connected accounts, Draft Tools for saved sample and [connected plain text drafts](../docs/read-only-alpha.md#review-a-connected-draft) and two [independently approved send guards](../docs/read-only-alpha.md#multiple-required-send-guards) for controlled sending. Trusted local scaffolds also run in the native developer preview described below.

## Preview changes while editing

Run the first command in a separate terminal and save a change to your
scaffold. Each successful save prints a fresh JSON summary with a source
digest and declared contributions. The preview checks the manifest, entry
point and test file without executing them. Use the test command above for
behavior. Stop the watcher with Ctrl+C.

```sh
build/plunder-dev plugin preview plugins/subject-check --watch
```

For a working example of a native callback, try the bundled Draft Tools
worker. Keep `plunderd` next to `plunder-dev`. No running service is needed.

```sh
build/plunder-dev plugin preview draft-tools --example
cp plugins/draft-tools/fixture.json /tmp/plunder-draft.json
build/plunder-dev plugin preview draft-tools --fixture /tmp/plunder-draft.json --watch
```

Remove the optional `file` field and save. The preview leaves `{{file}}`
in the body and reports a missing selection. Restore the field with fictional
text and change `subject` or `recipient` to see the expanded body. All three
required fields (`body`, `subject`, `recipient`) are strings. The worker
uses the compiled bundle, so rebuild after editing its JavaScript. To try
brokered edits and simulated queueing, follow the
[sample draft walkthrough](../README.md#review-a-sample-draft-with-draft-tools).

## Check plugin permissions

Use the native broker to test what a proposed grant would allow. The CLI
reads fictional requests from JSON. It does not load the plugin, contact
servers, run the proposed commands, open your mailbox or send messages.

```sh
build/plunder-dev plugin permissions --example > scenario.json
build/plunder-dev plugin permissions scenario.json
```

The [example](permission-checks.json) tests 11 decisions. To see a failed
expectation, change the first check's `expect` to `false` and run it again.
The JSON report includes the check name, `allowed` and `expected`. The command
exits successfully only when the grant is approved and all checks match.
This makes the same command suitable for a CI step.

- Set `owner` to the synthetic plugin, artifact, account and connection generation.
  An individual check can override the entire `caller` to test another scope.
- Put the requested rules in `declared` and the reviewed rules in `approved`.
  Order is immaterial. Missing, extra or duplicate rules invalidate approval.
- For `draft.write`, specify the approved action. Reading drafts needs
  `draft.read`. Reading decrypted attachments needs both `attachments.read`
  and a separate `{"kind":"decrypted"}` rule.
- For `network`, specify each lowercase DNS domain separately and supply
  an initial HTTPS URL followed by any redirect hops.
- For `command.run`, match an absolute path and a literal argument array.
- For `mail.send`, list one rule per recipient. Use `to`, `cc`, `bcc` and
  `generatedBy` arrays in `envelope`. Supply `final_envelope` to test changes
  between review and dispatch.

Scenario rules are separate from the installable manifest format. They do
not grant new capabilities to the built-in plugins or persist consent.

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

## Bundled workers

The [service demo](../README.md#follow-ups-while-locked) invokes the real `remind` action and `afterReceive` hook with the default settings. It supports synchronous results and the `items` storage key. The service supplies a scoped header and storage snapshot. Each invocation uses a fresh QuickJS context. The simulator remains the place to exercise the full experimental API.

The [Subject check](../docs/read-only-alpha.md#required-subject-check) pilot invokes the bundled synchronous `beforeSend` hook in a separate child. Its header snapshot contains only `subject`. The service checks the account grant and treats a missing or invalid decision as unavailable. An explicit cancellation never crosses the transport boundary.

After changing the reviewed SDK or examples, run `node plugins/follow-ups/bundle.mjs` with no arguments, then with `--subject` and `--placeholders` using the locked TypeScript compiler installed. Review the generated `bundle.js` diff, then run `npm run typecheck`, `npm test` and `bin/test -R '^(apps|installed|desktop)$'`. The workspace tests verify the checked-in SDK bundles are current. Cargo embeds them at build time. The installed service does not require Node or a plugin directory.

## Desktop integration roadmap

1. Discover versioned manifests without executing code. Review access per account before activation. Require renewed consent for expanded grants. Use isolated workers with OS restrictions and a broker for scoped mail, storage and network access. Never pass provider credentials to plugins.
2. Dispatch multiple plugins in stable order with deadlines. Surface failed send checks for review, keep receiving on observer failure and bound shutdown cleanup. Allow disabling a faulty plugin without starting it.
3. Render contributions with native themed controls on macOS and Omarchy. Support keyboard navigation, localization, shortcut conflicts and compact layouts. Remove UI and subscriptions on disable. Extend the view model with detail panes, forms, compose tools and commands.
4. Extend the development CLI with manifest validation, fixture replay, UI previews and reload on save. Publish schema versions, examples and compatibility tests alongside the SDK.

## Migrating a prototype to the v1 manifest

Use [Follow-ups](../plugins/follow-ups/manifest.json) as the static JSON example.
Keep the existing namespaced ID and preference keys so the plugin can identify its
existing data. Copy the API major, display name, version, requested permissions,
events and preference definitions from the source. Add the author, minimum host
version, relative JavaScript bundle path, message action and sidebar view IDs,
localized string tables and resource paths. Include all fields, even empty lists
and maps. The current preview accepts numeric major.minor.patch releases.
A request for a permission does not grant it on any account.

Read manifest.json as text and call `parseManifest(text, hostVersion)` from
`@plunder/sdk/manifest` before importing a trusted module. This lets tools inspect
a declaration without executing the entry point. For a reviewed local example
use `simulate(bindManifest(manifest, plugin))`. The adapter rejects mismatched
metadata before activation and checks the resulting UI IDs before exposing them.
A preference may hide a declared action or view. Existing source-only tests can
keep calling `simulate(plugin)`. The adapter does not verify archive contents,
enforce account grants or isolate code. Third-party loading remains disabled.

### Simulator event contract

Lifecycle hooks receive null. Start runs beforeStartup then afterStartup.
Each mail operation snapshots headers at entry and gives each hook a private
copy. Only beforeSend can cancel, with send.cancel and a nonblank reason.
A thrown check holds the operation. Only successful transport triggers afterSend.
Observer errors appear in app.errors and never retry transport or reject delivery.
Incoming messages pass through beforeReceive, storage and afterReceive once per
account and message ID per simulator instance. Shutdown stops admitting new
operations, runs beforeShutdown, closes services, then calls afterShutdown.
Await each operation before shutdown. The simulator has no durable event journal.

In the simulator, `afterReceive` and `afterSend` take an optional second
argument of type `CommittedEvent`. Existing one-argument hooks keep working.
The frozen record contains `apiVersion`, `kind`, `account` and an opaque `id`.
Use that ID to deduplicate side effects. Incoming IDs track the account and
message. Each successful send has its own ID, shared across broker observers.
To simulate replay across restarts, pass the same synthetic receipt ID to
`app.accepted(headers, receiptId)` each time. Use a different receipt ID for
each new acceptance. The returned boolean is true only when the registered
observer completes under an active grant. A false result never authorizes
another transport attempt. The bundled sample worker also supplies this metadata. For an
accepted sample send it reuses the original operation ID across retries.
Connected provider events remain in the encrypted journal.

[Shared conformance cases](conformance.json) contain invalid overrides for the
Follow-ups manifest, synthetic headers and expected event traces. Run
`node --test sdk/plugin.test.mjs` to exercise them.

Use the [v1 JSON Schema](manifest.schema.json) for editor completion. The validator additionally checks compatibility and relationships between fields. Breaking field or event changes require a new API major.

## Run an authored plugin in native QuickJS

Use trusted local code and fictional fixtures. These commands execute the
plugin in a fresh developer runtime without a mailbox or transport. The
result is JSON for inspecting behavior and view data. No Qt window opens.

```sh
dev=build/plunder-dev
printf '%s\n' '{"action":"remind","message":{"subject":"Review plan"}}' > remind.json
$dev plugin preview --native plugins/follow-ups --fixture remind.json --watch
```

Look for “Review plan” in the Due today rows. Edit the subject and save to
see a new result. Ctrl+C stops the watcher. Without a fixture the preview
reports active contributions and settings after startup. Each run starts
with empty storage. The fixture accepts a single message action (`action`
and optional `input`) or mail hook (`event`), partial `message` headers,
`settings` overrides and a numeric `now` in milliseconds. Try
`{"event":"beforeSend","message":{"subject":""}}` with
`plugins/blank-subject` to see the cancellation decision.

### Capture the Qt surfaces

Run this from the repository root after `bin/build` with the trusted fixture
from the example above. Use a separate output directory for each plugin.

```sh
$dev plugin preview --native plugins/follow-ups --fixture remind.json --capture build/shots --watch
```

Use `--installed plunder.follow-ups` in place of `--native plugins/follow-ups`
to inspect the installed copy. Omit `--watch` for one run. The JSON
`captures` list identifies the current PNGs. Another save replaces matching
files and leaves older files for removed contributions in the directory.

The desktop executable draws stills offscreen in Tokyo Night. Review
`access-1` for the declared permissions, `preferences-1` for active settings,
and one-based `view-N` and `action-N` for each active contribution in report
order. Each pair has a desktop image at its reference size and an 800 × 1000
tiled image. These are isolated component previews using synthetic headers.
No permission is granted. A control drawn in a PNG is inert. Change
`settings`, `action`, `event` or `input` in the fixture to exercise another state.

### New contributor exercise

Start with this guide, a built checkout and two new plugin IDs. Use only the
public SDK, simulator and developer CLI. Record any missing public API or
instruction. Keep each manifest in sync with the entry point.

1. Create a guard with a preference to allow blank subjects. Verify the
   default blocks a whitespace subject before transport and the override
   allows it. Also check a nonempty subject.
2. Create a sidebar showing the latest arrival. Declare a view ID in
   `manifest.json` under `views`. In `activate`, retain the most recent
   `afterReceive` header and return a matching `sidebar.views` entry with
   `title`, `rows(now)` and `actions`. Use `app.receive(headers)` and
   `app.ui.sidebar.views.latest.rows(now)` to check empty, updated and
   disabled states. Keep row data in memory so only `mail.headers` is needed.
3. For each plugin, run the tests, review the access image, change the toggle
   with the watcher running, then package and install. Compare the installed
   result with the source preview. Record the commands, output and any help
   you needed before consulting the reference solutions.

Maintainers can replay both reference solutions with
`node tests/authoring.mjs`. The command prints the temporary workspace paths
for reviewing the generated sources and images. Record a new contributor’s
independent result separately in the milestone tracker.

### Package and install for local testing

Use the scaffold's SDK import and default export. Only single-file entries
with erasable TypeScript and no resources or additional runtime imports are
supported. Run the plugin tests and type check first. Copy the source
`sha256` from check into the package command, then review the permissions
and use the **archive** `sha256` from package for inspection and installation.

```sh
$dev plugin check plugins/follow-ups
$dev plugin package plugins/follow-ups --executable --sha256 SOURCE_DIGEST
pkg=plunder.follow-ups-1.0.0.plunder-plugin
$dev plugin inspect "$pkg" --sha256 ARCHIVE_DIGEST
$dev plugin install "$pkg" --sha256 ARCHIVE_DIGEST
$dev plugin list
$dev plugin preview --installed plunder.follow-ups --fixture remind.json
$dev plugin remove plunder.follow-ups
```

Packaging writes an exclusive file in the current directory. Installation
copies it into `~/.plunder-dev/plugins`. The desktop reads static macro declarations when you open Macros.
Removal preserves the
original archive and source. Checksums identify bytes and do not authenticate
the author. Omit `--executable` for a source-only archive.

### Register a mailbox command

A v1 manifest can include a `macros` object. This example shows the relevant
fields for a plugin that files travel mail. Merge them with the rest of the
manifest and keep any other permissions and actions the plugin needs.

```json
{
  "permissions": ["mail.headers"],
  "messageActions": ["sortTrip"],
  "macros": {"sortTrip": ["travel", "read", "archive"]}
}
```

Declare up to 16 commands per package. Each key must be a declared message
action ID of at most 60 characters. Choose at most one step from each row.

| Destination | Steps |
| --- | --- |
| Local label | `studio`, `travel`, `receipts`, `clearLabel` |
| Local snooze | `snoozeDay`, `snoozeWeek` |
| Server read state | `read`, `unread` |
| Server star | `star`, `unstar` |
| Server filing | `archive` as the final step, incompatible with snooze |

Package and install as above. In connected mail, open **More → Macros**.
The host reads the declarations from installed executable packages without
evaluating their JavaScript. It shows the steps for approval and rechecks the
package digest and account access on replay. The plugin receives no message
data from this path. Uninstalling the package invalidates pending approvals.
See the [replay guide](../docs/read-only-alpha.md#record-and-run-a-mailbox-macro)
for failure handling.

For trusted SDK fixtures, `Commands.review(id, account, providerActions, ids)`
returns a plan with the selected IDs, route, ordered actions and exact script
executable and arguments. Inspect the plan before calling
`simulate(true, fixtureCallback, abortSignal)`. Each approved review can run
once. The callback receives a step and synthetic target ID separately, in
step order. Cancellation returns the number of targets that finished the
last step. A thrown error or removed grant stops delivery to the callback.
This simulator launches no process. Desktop packages still use only the
declarative steps above.

### Review an installed plugin upgrade

Use a package with the same ID and a higher version. The first command
reports the installed and proposed digests, permission and event changes,
and whether the update requires approval. It leaves the installation alone.

```sh
build/plunder-dev plugin upgrade NEW.plunder-plugin
build/plunder-dev plugin upgrade NEW.plunder-plugin --sha256 NEW_DIGEST --from INSTALLED_DIGEST
```

Use `sha256` for the new package and `fromSha256` for the installed copy.
When `requiresApproval` is true, inspect the new access before appending
`--approve-access` to the second command. A successful replacement reports
`upgraded: true`. The next installed preview runs with the new declarations.
The developer library grants no live mailbox access.

## Local source review

From the repository root run `build/plunder-dev plugin check plugins/follow-ups`
for static manifest validation and syntax checks of the entry and test modules. Run
`npm run typecheck` separately for type checking. Replace `check` with `preview`
to list declared contributions or `package` to write a deterministic source
archive in the current directory. Run `build/plunder-dev plugin inspect FILE`
to verify its content checksum and list requested permissions. Compare
`fileSha256` entries with SHA-256 digests of the original UTF-8 files to
identify which sources need review. The separate `sha256` field covers the
whole source set and is the value to use for pinning. These commands
never import the submitted module. The checksum detects changes and cannot
authenticate an author. To check a separately reviewed content digest, run
`build/plunder-dev plugin inspect FILE --sha256 DIGEST` with the 64 lowercase
hex characters from a trusted review. The digest covers the serialized source
files. Changing the envelope checksum alongside edited files cannot bypass
this check.

To verify a directory against an earlier review, run
`build/plunder-dev plugin check plugins/follow-ups --sha256 DIGEST` or
`build/plunder-dev plugin preview plugins/follow-ups --sha256 DIGEST`.
Both commands stop before reporting metadata if the files changed.

To package exactly the files you reviewed, record `sha256` from `plugin check`
and run `build/plunder-dev plugin package plugins/follow-ups --sha256 DIGEST`.
A mismatch stops packaging before it creates an archive.

To preview a packaged plugin without extracting it, run
`build/plunder-dev plugin inspect FILE --preview --sha256 DIGEST`.
The result includes declared message actions, views and preferences.
Both directory and archive previews list sorted translation keys by locale
in `translationKeys` without printing translated text. Treat
labels and defaults as untrusted text. The command never runs the plugin.

To compare local edits with an existing archive before packaging, run
`build/plunder-dev plugin preview plugins/follow-ups --compare-to OLD --baseline-sha256 DIGEST`.
Use `check` in place of `preview` to omit the UI declarations from the summary.

Before reviewing an update, run
`build/plunder-dev plugin inspect NEW --compare-to OLD`. Both paths must
contain valid source archives for the same plugin ID. Append `--baseline-sha256 DIGEST`
to verify OLD against a previously reviewed digest before printing the
comparison. This catches a substituted baseline even if its own checksum
is valid. To pin both archives in one check, run
`build/plunder-dev plugin inspect NEW --sha256 NEW_DIGEST --compare-to OLD --baseline-sha256 OLD_DIGEST`.
Either mismatch stops the command before it prints a comparison. The JSON shows the
baseline version and digest alongside added and removed permissions,
events, message actions, views and preferences. The `changes.reordered` list
flags changes in the relative order of retained permissions, events,
messageActions or views. Adding or removing an item alone does not count.
Check `changes.preferences.changed`
for existing settings whose type, label or default changed.
`changes.preferenceFields` identifies those fields by name for each changed
setting without printing their values. The `changes.files` list names every changed source file, including
same-version replacements. Check `changes.version` for `upgrade`, `downgrade`
or `same` based on the numeric version components. The `changes.metadata`
list names changed author, entry, minimumHost, name and strings fields
without printing their values. Check `changes.locales` for added, removed
and edited translations by locale code. For each affected locale,
`changes.translationKeys` lists added, removed and changed keys.
An author label is self-reported. Review
the contents separately. This command
grants no access.

This single-file prototype accepts manifest.json, index.mts and test.mjs.
It omits other files and rejects declared resources. Review those three files
before sharing them. A source archive cannot be installed in the service.

### Retrying an observer in the synthetic broker

When transport succeeds and an observer fails, `Broker.send` returns
`sent: true` and a `pending` list. Each entry identifies one plugin and
account. Call its `retry()` method to deliver the frozen header snapshot
with the original receipt again. Successful peers and transport are never
called by this method. These handles belong to the trusted test host, last
only for the session and cannot be serialized. Retain pending entries in
acceptance order for each plugin and account. A later receipt waits until
earlier ones are acknowledged. Retrying out of order returns false. Revoking
a grant invalidates all its handles, even after re-enabling the same plugin.

### Callback deadlines

The trusted SDK broker waits up to two seconds per asynchronous callback
operation, with a five-second total for send checks. Tests can shorten the
per-operation limit with `new Broker(milliseconds)`. An expired send check
holds transport. If an observer times out after acceptance, the message stays
sent. Check `broker.timedOut(pluginId, account)` before retrying. A timed-out
session loses storage and shortcuts. Its old handles cannot resume delivery.
Revoke it and enable a new session to process future events.

These timers require a responsive JavaScript event loop. A synchronous loop
can block the simulator. Only run trusted fixtures. The reviewed service pilot
uses a QuickJS interrupt and a separate process with a host deadline.
