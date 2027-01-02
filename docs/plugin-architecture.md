# How Plunder plugins work

A Plunder plugin adds behavior to mail operations. For example, Follow-ups can remind you about a message, and Subject check can stop a send if the subject is blank.

You write a plugin in **TypeScript** using the [Plunder SDK](../sdk/index.mts). In `index.mts`, you declare the events you want to hear about, the permissions you need and the functions Plunder should call. Each of those functions is a **hook**. For example, the `beforeSend` hook runs just before a message goes to the mail provider. You can also define actions, views and settings for Plunder to display.

## Where a plugin runs

The desktop and the mail CLI ask Plunder to perform operations. The Rust server, `plunderd`, decides when a reviewed plugin should run. Its **plugin runtime** is QuickJS, a JavaScript engine in a separate, short-lived worker process. For SDK plugins shipped with Plunder, the [build script](../plugins/follow-ups/bundle.mjs) converts TypeScript into JavaScript and the Rust build embeds the reviewed bundle.

```mermaid
flowchart TB
    subgraph App["Using Plunder"]
        direction TB
        CLI["Mail CLI<br/>plunder"] <-->|sample mail| Service["plunderd<br/>local service"]
        Desktop["Desktop<br/>plunder-desktop"] <-->|sample mail| Service
        Desktop <-->|connected mail| Provider["plunderd<br/>provider process"]
        Service <-->|callback and result| Worker["QuickJS worker<br/>reviewed JavaScript"]
        Provider <-->|callback and result| Worker
    end
    subgraph Dev["Developing a plugin"]
        direction TB
        TS["TypeScript plugin<br/>index.mts"] --> DevCLI["Developer CLI<br/>plunder-dev"]
        DevCLI -->|test| Node["Node.js simulator"]
        DevCLI -->|preview --native| Preview["QuickJS preview"]
    end
```

### Follow a reminder through the system

1. In the sample Work mailbox, open **Winter field notes** and choose **Follow up**. You can request the same operation from the [mail CLI](../apps/cli/src/main.rs) with `build/plunder follow-ups remind work:1` if the service is running and Follow-ups is enabled for Work.
2. Both clients reach the same local service over a Unix socket. The service queues the request. Before running the action, it checks the Work account’s grant and gives the worker the selected headers and reminder state. The plugin never opens the mail database.
3. The worker runs the `remind` action and returns its result. The service validates and saves the change. The desktop and `build/plunder follow-ups status work` then show the saved reminder. If the CLI reports pending work, the service is still processing the queue.

Connected mail takes a separate path. The desktop talks to a provider process over private pipes. The service can also start provider work in the background. For example, a reply discovered during sync can trigger a Follow-ups check with the window closed. Both server roles use the same [worker supervisor](../apps/server/src/plugin_worker.rs). See the [process map](../ARCHITECTURE.md#processes-and-ownership) for storage and network connections.

### What the developer CLI does

The [developer CLI](../apps/dev-cli/src/main.rs), `plunder-dev`, lets you create a plugin, test it in Node.js and [preview it in QuickJS](../apps/dev-cli/src/native.rs) with fictional data. These commands work without a running mail server. The preview has its own runtime and starts with empty storage.

**Installing a package does not register its JavaScript for live mail events.** The desktop can read installed mailbox command declarations and run approved steps itself. Adding a live JavaScript hook currently requires a reviewed bundle and a server operation wired to invoke it. The [execution paths](#execution-paths) below describe what each environment can do.

## Try a plugin

Use Node 24 or later and a [native build](../README.md#monorepo-layout) from the repository root. Use trusted source and fictional mail. The simulator imports modules with your normal Node privileges, including access to files and the network.

1. Run `bin/build` if you haven't built the developer CLI and service. Create a plugin and run its startup and shutdown test.

   ```sh
   build/plunder-dev plugin create example.subject-check
   build/plunder-dev plugin test plugins/subject-check
   ```

2. Open the generated `plugins/subject-check/index.mts`. To make it a send guard, replace the empty permissions, events, preferences and activation fields inside `definePlugin({ … })` with the following fields.

   ```ts
   permissions: ['mail.headers', 'send.cancel'],
   events: ['beforeSend'],
   preferences: {},
   activate() {
     return { hooks: {
       beforeSend(mail) {
         if (!mail.subject.trim()) return { cancel: 'Add a subject first.' }
       }
     } }
   }
   ```

3. In the generated `manifest.json`, set `"permissions": ["mail.headers", "send.cancel"]` and `"events": ["beforeSend"]`. Append this test to the generated `test.mjs` and rerun `build/plunder-dev plugin test plugins/subject-check`. The transport counter verifies that cancellation happened before any send attempt.

   ```js
   test('only a message with a subject reaches transport', async () => {
     const app = simulate(plugin)
     const mail = { account: 'demo', thread: 't', id: 'm', from: 'a@example.test',
       to: ['b@example.test'], subject: ' ', timestamp: 1000 }
     let attempts = 0
     const transport = async () => { attempts++ }
     await app.start()
     assert.equal((await app.send(mail, transport)).sent, false)
     assert.equal(attempts, 0)
     assert.equal((await app.send({ ...mail, subject: 'Plan' }, transport)).sent, true)
     assert.equal(attempts, 1)
     await app.shutdown()
     assert.deepEqual(app.errors, [])
   })
   ```

4. For a native example, run the [Follow-ups action](../plugins/follow-ups/index.mts) in a fresh QuickJS preview. Look for “Review plan” in the returned rows. No mailbox, transport or running service is needed.

   ```sh
   fixture=$(mktemp)
   printf '%s\n' '{"action":"remind","message":{"subject":"Review plan"}}' > "$fixture"
   build/plunder-dev plugin preview --native plugins/follow-ups --fixture "$fixture"
   rm "$fixture"
   ```

The scaffold test imports the module directly. Keep [manifest declarations](../sdk/README.md#migrating-a-prototype-to-the-v1-manifest) in sync when packaging. Compare the [reviewed guard](../plugins/blank-subject/index.mts), its [manifest](../plugins/blank-subject/manifest.json) and its [manifest-bound test](../plugins/blank-subject/test.mjs). The [authoring guide](../sdk/README.md) covers watch mode, UI captures, permission checks and installation.

## Execution paths

| Path | What triggers it | What it can affect |
| --- | --- | --- |
| [TypeScript simulator](../sdk/simulator.mts) | A test starts a plugin and drives operations explicitly | In-memory settings, storage, synthetic mail and test callbacks. Permission checks help detect mistakes in trusted code. |
| [Native developer preview](../sdk/README.md#run-an-authored-plugin-in-native-quickjs) | An author supplies local source or an installed copy and optional fixture | A disposable runtime returns JSON and can drive a Qt capture. Storage starts empty on each run. |
| [Installed mailbox commands](../crates/providers/live/src/macros.rs) | A user selects an installed declaration under **More → Macros** and approves the steps | The host executes supported actions after rechecking the package digest and account access. It reads declarations without evaluating plugin JavaScript or giving it message data. |
| [Reviewed bundles](../apps/server/src/plugin_worker.rs) | A specific service or connected provider operation requests a callback | A supervised worker processes only the data supplied for that operation. Cargo embeds reviewed scripts. Users need no Node installation for these callbacks. |

## Hook reference

The [v1 API](../sdk/index.mts) pairs an `events` subscription with a handler returned by `activate({ settings, storage })`. The table describes the **simulator contract**. Live callbacks are limited to the operations in the next section.

| Hook | Input and timing | Effect |
| --- | --- | --- |
| `beforeStartup`, `afterStartup` | `null`, after activation, on either side of enabling mail operations | Initialize state. |
| `beforeSend` | Header snapshot before transport | Return nothing to allow or `{ cancel: reason }` with a nonblank reason to stop. A thrown check holds the send. |
| `afterSend` | Headers and optional committed event after successful transport | Observe acceptance. An observer error never triggers another send. |
| `beforeReceive`, `afterReceive` | Headers before and after simulated storage. The latter also gets a committed event. | Observe delivery. Neither can discard mail. The simulator skips duplicate account and message ID pairs. |
| `beforeShutdown`, `afterShutdown` | `null`, after admission stops, on either side of closing services | Clean up. A crash can skip both callbacks. |

Mail hooks and message actions require `mail.headers`. Each hook gets a private copy of account, thread, message ID, sender, recipients, subject and timestamp. Cancellation also needs `send.cancel`. Use `storage` for key/value access. Await simulator operations in order and check `app.errors` for observer failures. Use the committed event ID to deduplicate repeated work, since two successful sends can share the same headers. See [replay semantics](../sdk/README.md#simulator-event-contract).

Other contributions are host-rendered data. A message action declares a popover and receives the selected headers, time and optional checkbox value. Sidebar views supply rows with account and thread references plus actions keyed by row ID. Typed toggle and time preferences supply settings. The simulator has no window or background timer.

## How a live operation crosses the boundary

1. The service handles sample mail. Connected provider commands run separately in `plunderd`. The caller selects a known operation and account. The [permission broker](../crates/plugin-host/README.md) checks the applicable approval and scope. A request inside the callback cannot expand access.
2. The parent prepares the smallest input needed. The [supervisor](../apps/server/src/plugin_worker.rs) waits for worker readiness before writing input and allows two seconds for the supervised exchange. [Linux seccomp](../apps/server/src/plugin_worker/linux.rs) or a [signed macOS App Sandbox helper](decisions/0004-macos-workers.md) restricts the process. Safe mode or failed confinement prevents execution.
3. A fresh QuickJS context runs the bundled script with a 64 MiB memory limit and a 250 ms execution deadline. The supervisor caps input at 128 KiB and output at 64 KiB, with tighter limits for guards. The parent validates the reply before acting on it.
4. The operation determines what failure means. A required guard can hold a send. An observer can leave pending work for retry. A draft proposal can be discarded without changing the saved draft.

| Live integration | Data and commit point |
| --- | --- |
| [Subject check and Subject placeholders](../crates/providers/live/src/submission.rs) | Each required guard gets only the subject. Missing, malformed or cancelling decisions hold mail. The send transaction rechecks the approved set before dispatch. |
| [Sample Follow-ups](../apps/server/src/follow_ups.rs) | Manual reminders and send/receive observers use account-scoped state. Work and Personal have separate grants. The [journal](../crates/store/src/follow_ups.rs) retains pending work across restarts. A changed bundle needs reapproval. |
| [Connected Follow-ups](../crates/providers/live/src/automation.rs) | The host records eligible events in encrypted storage, invokes the worker outside the transaction and validates the result before updating reminders. Retrying a reminder never repeats transport. |
| [Draft Tools](../crates/providers/live/src/draft_review.rs) | Review a saved draft. Connected review exposes a plain text body, To, subject and optionally one selected text attachment. Saving a proposed body edit requires separate approval. The worker cannot send. |

For a new live hook, trace one of these operations end to end. Define the grant, projection, failure behavior and retry identity, then test revocation while the worker is pending. Follow the [bundle regeneration and verification steps](../sdk/README.md#bundled-workers) when changing reviewed scripts.
