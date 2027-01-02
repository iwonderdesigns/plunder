# Controlled provider alpha

In **Preferences → Accounts → Add account**, choose Gmail, IMAP or JMAP.
Use a unique short account name (letters, digits and hyphens). For Gmail,
use a desktop test client and complete sign-in in your browser. For IMAP,
confirm the TLS host, port and username. For JMAP use a same-origin server
and dedicated access token. Only use controlled test accounts.

If the local account store can’t be opened at startup, unlock your system
credential store and choose **Retry**. The desktop waits for the account
check before showing the mailbox.

After sign-in, close Preferences to see connected mail. Plunder starts in
**Inbox** for one connection or **Unified inbox** for several, unless it
restores an existing tab. Select an account in the sidebar to see **All mail**
across its cached folders. The first import starts automatically.
Headers appear as each page arrives. Choose an account and press **Sync**
to refresh it at any time. Opening a folder reads the local cache. The list shows
up to 50 messages per page. A preview uses cached plain text when available.
Showing the list never downloads missing bodies or marks a message read.

Press Return to search the current view. Try `from:maya has:attachment` or
`subject:"Winter notes" is:unread`. The scope above the list shows where
Plunder searched. Choose **Search all downloaded mail** to include other
folders and accounts. With Focus on, the wider search stays within Focus.
Escape clears the search and returns to the original mailbox. Search uses
downloaded data, so a missing body or file can still affect the results.

A number beside a message opens its conversation across cached folders in
that account. Choose **Back** to return to the original list. The list keeps
one row per message. Starring, moving or labeling a row affects only that
message unless you explicitly select several. Grouping uses provider thread
IDs or reply headers received during sync. Messages without that information,
including older cached headers, may appear separately.

Select a message or press Return to read it. Plunder downloads the body if it is missing.
Escape cancels a download or returns to the list in narrow windows. A failed
sync leaves downloaded messages available. Automatic checks and manual sync request one notification for new unread arrivals. An unlocked profile shows the sender and subject by default. Turn off **Show sender and subject** in **Preferences → Notifications** for generic alerts. Initial imports
are silent. Under **Preferences → Notifications**, choose all new mail, starred only or off for each account. Quiet hours and the master switch still apply.

Click a new mail alert to open the message or see a list of the matching arrivals. Plunder checks each message against the original account and connection. Removing or reconnecting an account prevents a saved alert from opening mail in its replacement. You can use the list while sync continues. If Plunder is locked or you are editing, navigation waits for you to unlock or finish the edit. See [notification restarts and history](decisions/0001-local-service.md#notification-restarts-and-history).

**Preferences → Accounts → View sample mail** switches to the sample
workspace for this session. Choose **Return to connected mail** to switch back.
In **More → Sync settings**, choose manual or scheduled checks and the history window. The default is a check every five minutes with 90 days of history. **All time** explicitly requests full history. Changing these settings preserves label rules. Real time currently falls back to polling.

Hover over the rotating icon after the mailbox title to see download progress or the account and number of headers checked. When Gmail provides a usable estimate, the tooltip shows the approximate total. After another full page, it can also show estimated minutes remaining.

The first page appears as soon as it is saved. You can open messages,
switch accounts or folders, search and page through saved mail while sync
continues. The starting view receives new batches as they arrive. Other
views load from the cache and refresh when sync ends. An open message stays
readable while it remains on that page. Choose **Keep offline (days)** in Sync settings to set how long new inbox messages stay available offline. Enter 0 for on-demand reading. Attachments download on request. With edit access, you can archive, restore, trash, star or change read status during sync, including for a selection. Local labels work with either permission. Local draft saves can use the writer during sync.

You can open Preferences and manage accounts during sync. A change to the active account may wait for a page or another in-flight operation to finish. The next scheduled or manual sync picks up from the saved page. Changing the history range starts a fresh scan.

Displaying the message body marks the message as read. Selecting a row or
canceling the download before the body appears leaves it unread. Plunder
saves this change locally, including during sync. For accounts with edit
access, the desktop writer groups pending reads for the same connection.
A manual mark-unread takes priority over an unsent read. If the account is
offline or rate limited, the read flag stays local until delivery resumes.
Sync checks uncertain changes before sending up to 16 pending reads per
account. Read-only connections keep these changes local. No read receipt
is sent.

**Stop sync** ends the current run, including any remaining
accounts in a scheduled run. Committed pages stay on disk. The next sync
resumes from the saved cursor. Stopping a run leaves the schedule unchanged
and lets an active download finish. Canceling a download leaves sync running.

In Preferences, open the account’s More menu to disconnect, sign in again or remove it. Disconnect keeps downloaded mail. Removal requires confirmation and only deletes local data for that connection. Use service commands for attachments. With the
ordinary desktop profile, run
`PLUNDER_RUNTIME_DIR="$HOME/.plunder/preview" build/plunderd provider status`
to see the same account list. For other profiles use their absolute private
directory. Sync and automatic read updates take turns while one desktop
reader can continue browsing. An interactive edit can run while sync downloads headers.
If an edit overlaps a page fetch, sync discards the stale response and resumes
from committed progress. Desktop setup and account changes can overlap sync on upgraded profiles. Older helpers and migrations can still require exclusive access. Provider commands can run alongside the desktop mailbox service.

The desktop reuses an encrypted database connection for listing, filtering and
opening messages. It releases the operation lock after each request. The reader
closes after a minute of inactivity, when the window hides or locks, or when
the local service disconnects. Canceling a read ends that worker. The next
request opens a fresh connection. This adds no separate on-disk body cache.

The desktop passes the selected message ID and connection generation over standard input. The service rejects a stale selection even if a new account reuses both the alias and message ID. The CLI form of `read` still takes a message ID on the command line.

Connected and sample mail use separate tables in the same encrypted profile database. Only the profile key lives in the OS keyring.
Provider mail stays out of sample IPC and backups. The optional [Subject
check](#required-subject-check) receives only the subject at dispatch.
Password profiles
and disposable mode do not support provider sign-in.

Pipe one JSON object from a secret manager into `connect ALIAS`. Use a short
opaque alphanumeric alias. Never place secrets in arguments, files in Git or logs.
The following settings assume read-only access. For initial CLI setup with
edit access, include `"access": "edit"` and use the permissions described
under [Editing a connected mailbox](#editing-a-connected-mailbox).

* Gmail takes provider "gmail", client_id and client_secret from a dedicated
  desktop test registration. Authorize gmail.readonly in the system browser.
  The loopback session uses PKCE and expires after three minutes.
* IMAP takes provider "imap", host, user, secret (app password) and optional
  implicit TLS port (default 993). Plunder opens INBOX with EXAMINE.
* JMAP takes provider "jmap", host and secret (dedicated bearer token by default).
  Include `basic_user` for HTTP Basic with an app password over verified HTTPS.
  Use a same-origin HTTPS session and API. Discovery allows one same-origin redirect.

Use `status`, `disconnect ALIAS` (drop local credential, preserve cache),
`reauthorize ALIAS` (same input and identity) or `remove ALIAS` (delete
credential and account data). Revoke the grant separately at the provider.
OS keyring failure cancels setup. Live sign-in and revocation require controlled
accounts per [provider readiness](provider-and-release-readiness.md).

## Local live test profiles

Run `bin/build` and use Python 3 from the repository root. On a new checkout,
copy [the example](../tests/live-profiles.example.json) to
`.live-profiles.json` with `cp -n tests/live-profiles.example.json .live-profiles.json`.
Replace only the entries you plan to use. Keep this ignored file local and
free of secrets. Use controlled accounts with synthetic mail.

* **gmail** takes the expected primary email. Enable the Gmail API for a
  desktop OAuth client and add the account as a test user if required.
  Enter the client ID and client secret when prompted, then consent in the
  browser. Plunder requests `gmail.readonly` and checks the returned email
  before saving the connection.
* **stalwart-imap** takes a TLS hostname, username and implicit TLS port
  (normally 993). Supply an app password for a dedicated mailbox.
* **stalwart-jmap** takes a hostname without a scheme, path or port.
  Supply a bearer token or set `basic_user` to the mailbox login and supply
  an app password. Plunder uses the primary mail account. Discovery at `https://HOST/.well-known/jmap`
  and the API must share an origin. Both Stalwart profiles require a
  running server and a trusted certificate matching the host. See
  [Stalwart listeners](https://stalw.art/docs/install/security/).

See [local Stalwart on macOS and Linux](local-stalwart.md) for installation,
certificate setup, anonymous probes and the opt-in JMAP mkcert setting.

Substitute `stalwart-imap` or `stalwart-jmap` for `gmail` to exercise the local adapters.

```sh
bin/test-live gmail connect
bin/test-live gmail test
```

For noninteractive credential input, pipe a JSON object from a secret
manager into `connect` or `reauthorize`. Supply only `client_id` and
`client_secret` for Gmail or only `secret` for Stalwart. Gmail still needs
browser consent. The encrypted connected database holds saved credentials.

`test` verifies one read-only connection, sets manual sync with one day of
history, then runs two syncs and checks the connection after each. Empty
mailboxes pass. This checks authentication and sync completion, not message
contents or delivery. The provider may scan older metadata. Imported
headers persist in an encrypted database under `~/.plunder/live/`. The
runner suppresses provider output and exits nonzero on failure. It never
runs in routine checks.

To point another read-only check at the same cache, use the profile name
as the account alias and scope the environment to that command.

```sh
profile=$(bin/test-live gmail path) && PLUNDER_RUNTIME_DIR="$profile" your-test-command
```

Use `bin/test-live gmail status` to check the saved connection locally.
Use `disconnect` to drop credentials while keeping the cache, then
`reauthorize` to reconnect. Disconnect before changing profile fields.
Changing them selects a separate directory and leaves the old data intact.

## Synchronization

Run `sync ALIAS` to import recent headers, then repeat to refresh. Interrupt
and rerun to recover committed pages. Gmail groups up to ten header reads
per HTTP request, charges each read against a shared budget, and replays
history after listing. JMAP can request matching IDs and headers together,
then replay Email/changes from the state captured before the scan. IMAP
tracks Inbox and Archive separately. It uses CONDSTORE or QRESYNC when
available and falls back to UID searches. A change to the read flag or star
alone needs no new header. Older cached messages outside the date window
get rotating membership checks in groups of up to 250 before removal.

Invalid history starts a fresh scan. After a history gap, Gmail and JMAP
recheck previously cached IDs missing from the fresh scan. A message
falling outside a date range alone never authorizes deletion. While the profile is unlocked, `plunderd` checks for due mail at startup and
keeps checking after the last desktop window closes. **Quit Plunder** stops
the service. Manual accounts only sync on request. Without a running service,
use `poll` for a single check or `tick` to include scheduled sending.

If Gmail limits requests, Plunder keeps your edit permission and downloaded
mail. It waits for Gmail’s retry interval (one minute by default) before
allowing more requests. Automatic sync resumes from the last saved page
at the next eligible check. If an access token expires during sync, the
next connection uses the saved sign-in to request another token.

If an older build already shows **Sign in needed**, choose
**Preferences → Accounts → More → Allow mailbox edits** to reconnect
with edit access. **Sign in again** reconnects in read-only mode.

Use `read ALIAS ID` for plain text or `attachment ALIAS ID NUMBER` for a
one-based part (base64url). Transfer byte counts and cache completion are reported on stderr.
The part limit is 16 MiB. Gmail full responses can include inline data.
MIME coverage is partial.

Sync queues newly discovered inbox messages within the retention window,
including recent mail on first import. After header sync it requests up to
12 bodies per account, newest first. It stops starting requests after three
seconds and resumes the queue on subsequent syncs. Downloads leave mail
unread and remote images blocked. The encrypted profile holds up to 128 MiB
of automatic bodies and their reader data, evicting older messages first.

The per-account `bodyDays` setting accepts 0–365 and defaults to 7. Time
starts at receipt. Archive, deletion and expiry clear the automatic copy.
Shortening the window applies immediately. Increasing it does not backfill
existing headers. Opening other mail on demand uses the separate manual
cache. Removing cached content frees SQLite pages for reuse. The database
file may stay the same size.

## Editing a connected mailbox

Desktop setup offers **Read and edit** (initial selection) and **Read-only**.
The CLI defaults to read-only when access is omitted. Existing accounts keep
their permissions. For an approved read-only account, choose
**Preferences → Accounts → Allow edits**.
Sign in again with the same identity. Gmail needs a desktop OAuth client
and [gmail.modify](https://developers.google.com/workspace/gmail/api/auth/scopes).
That scope also permits sending. Granting edits alone does not enable sending.
IMAP needs a writable inbox and JMAP needs a token with write access.
**Make read-only** stops edits locally and invalidates open selections.
Revoke credentials at the provider to withdraw its grant. Normal sign-in
without the explicit edit request restores read-only mode.

Hover over a message or focus its row to reveal the checkbox and star.
Click the star or press **S** to change it without opening the message.
Right-click a row or press **Shift+F10** for read status, **Move to…** and
**Local label…**. Moves sync to the account where supported. A local label
stays on this device and also works with read-only accounts.

Gmail supports archive, return to Inbox, trash
and restore. The account view lists cached mail across labels, so a moved
message can remain visible. JMAP moves require writable inbox and destination
roles and a matching Email state. Standard IMAP moves require MOVE and an unambiguous
special-use destination. Gmail over IMAP uses the Inbox label for Archive
and Restore.

When a connected, writable IMAP account has no saved archive destination,
Plunder checks the server’s folders automatically after opening cached mail.
This check runs once per connection in each window and does not download
messages or create folders. Accounts set to manual sync discover folders
when you choose **Sync mail**. Regular sync caches folder roles for up to
15 minutes. Moves check current destinations before writing.

In **Inbox** or **Unified inbox**, click **Archive** or press **E**.
The message leaves Inbox. In **All mail**, the same action removes the
Inbox marker and leaves the message visible. Pressing **E** again in that
view leaves it archived. To restore it, choose **Move to inbox** or open
**Archive** and press **E** there. Moving back is a separate operation. IMAP bulk Undo and
restoring from Trash remain unavailable.

### Gmail over IMAP

For `imap.gmail.com`, check **Preferences → Accounts** for **Edits allowed**.
After upgrading, fully quit and reopen Plunder. If Gmail still hides All Mail,
using **Archive** shows a dismissible toast. Open Gmail on the web and check **Settings →
See all settings → Labels → All Mail → Show in IMAP** if available. Sync
after changing the setting. Plunder recognizes All Mail by its server role in any language.

Open an Inbox message and press **E**, or select several Inbox messages
and click **Archive**. Plunder removes the Inbox label and checks the
result. Other labels stay in place. Open a message in **Archive** and
press **E** to add Inbox back. Archive sync excludes messages in Inbox,
Drafts, Sent, Spam and Trash. You can keep using the same IMAP account.

### Standard IMAP folders

When the server advertises CREATE-SPECIAL-USE and has neither an Archive
role nor a conflicting folder name, the first explicit Archive action
creates the special-use mailbox. Sync alone never creates it. See the
[Stalwart setup guide](local-stalwart.md#imap-archive-and-restore) for
role checks. If the server supplies a matching COPYUID receipt, Plunder
shows the destination immediately and carries over the local label.
Otherwise sync to discover the new ID. Open the message again to download
the body or attachments on demand.

In the message list, use Space or Command-click (Ctrl-click on Linux) to
toggle a message and Shift with an arrow or click to select a range.
Command+A (Ctrl+A on Linux) selects the current page. Choose **Select all**
followed by the matching count to include every result, up to 5,000 messages.
For a larger set, narrow the search. New arrivals cannot join a selection in
progress. Press E to archive the selection or Escape to clear it. You can also
apply a local label, mark read or unread, star or trash as permissions allow.

You can open another message while changes are being saved. In split
view, rapid navigation skips downloads for briefly selected messages. The
first edit starts immediately. While it runs, Plunder groups waiting edits
to different messages on the same account and connection. A group can mix
moves, stars and read changes. Local labels are saved separately in the
profile database. Steps within a macro run in order.

For groups of two or more messages, Plunder can use two workers. IMAP
workers each reuse a login across groups. If the server refuses a second
connection, the first worker can finish the group. Gmail API and JMAP
workers share an HTTP connection pool. JMAP checks the account version and
writes one change at a time, so confirmation reads can overlap without
invalidating the next change. The reader and sync can use additional
connections. The foreground reader also reuses its own authenticated
session for uncached messages.

Desktop workers retire after 60 seconds of inactivity. Each worker can
reuse a session for the same account and authorization for up to five
minutes. Locking Plunder retires both pipes after any dispatched write
finishes. Plunder checks access and retry deadlines before reuse. It can
replace a dead IMAP connection before starting a request. It never replays
an uncertain write to recover a connection.

Plunder processes accounts separately in groups of up to 100. On an
unconfirmed change, the current group stops assigning work. An edit already
in flight can still finish. **Stop after batch** skips groups that have not started.
Earlier changes can already be saved. Sync before retrying.

After a bulk edit, the confirmation offers **Undo** for 4.5 seconds.
Later, use **Edit → Undo** on Mac or open the **F10** menu on Linux.
Check the action, count and accounts before reversing a batch. With the
message list focused, **Command+Z** on Mac or **Ctrl+Z** on Linux reverses
the last reversible batch, even after reopening Plunder. In the search
field the shortcut undoes typing. Use Unified inbox for a
batch that spans accounts. Read status and stars are reversible. Gmail
archive and JMAP archive with an unambiguous original membership can also
be reversed. Trash, local labels and IMAP moves are excluded.

The encrypted record survives restart. Plunder rechecks access, flags and
folder membership before each reversal. An unexpected change stops the
batch. Completed changes stay in place and an unconfirmed reversal requires
sync before review. The service never automatically repeats it.

For the service CLI, use `provider headers ALIAS 0` to review the generation
and message IDs. Pipe a JSON object like the following into
`build/plunderd provider edit ALIAS` in the same runtime directory.
This command changes provider mail when authorized.

```json
{"generation":"fixture-generation","action":"star","ids":["fixture-id"]}
```

Use one account and 1–100 distinct cached IDs. Actions are `read`, `unread`,
`star`, `unstar`, `archive`, `inbox`, `trash` and `untrash` where supported.
Gmail also accepts `label` and `unlabel` with an existing user label ID in
`label`. Each CLI invocation starts fresh sessions. Independent edits can overlap.
A failure stops new work in that group. Earlier
changes can already be committed. Sync the individual account to reconcile
a lost reply before reviewing the remaining rows. Sync reads back uncertain
changes without reissuing them.

### Mailbox connection log

Each profile writes newline-delimited JSON to `connections.log` beside
`mail.sqlite`. Follow the default profile on disk with

```sh
tail -F "${PLUNDER_RUNTIME_DIR:-$HOME/.plunder/preview}/connections.log"
```

The active file and four numbered backups each hold up to 1 MiB.
`connections.log.1` is the newest backup. Rotation is coordinated across
processes. A logging failure does not roll back or repeat an edit.

Entries include UTC time, process ID, protocol, event, elapsed microseconds
and result. Look for `login` and `reuse` to distinguish authenticated session
setup from reuse, then `edit`, `edit-worker`, `download`, `folders` or `sync`
for the operation outcome. HTTP clients can open additional TCP connections
within a session. The log omits credentials, hosts, account names, message
IDs, mail content and raw server replies. It is a local diagnostic file
outside the encrypted database.

Choose **More → Snooze locally…** on an Inbox message to snooze it for an hour, a day or a week.
**Snoozed** lets you bring it back early. Snoozing hides the message locally
from Inbox and the unfiltered account list. Search can still find it.
Plunder checks wake times every 30 seconds while the mailbox is visible and idle.

## Connected edit history

Use the existing controlled profile’s `PLUNDER_RUNTIME_DIR`. Pipe a JSON
filter to `provider activity` with an account alias or a quoted `'*'` for
all accounts. This reads the encrypted local profile without contacting a
provider. For example, to review a batch with a lost acknowledgement, run

```sh
printf '%s\n' '{"outcome":"uncertain"}' | build/plunderd provider activity lab
printf '%s\n' '{"batch":"fixtureBatch"}' | build/plunderd provider activity '*'
```

Use `{}` for the newest entries. Each page returns up to 50 entries in
descending sequence order. Pass a non-null `next` as `before` with the same
filters to read the next page. Use `since` (inclusive) and `until` (exclusive)
for Unix seconds. Exact filters are `source` (user or core), `action`,
`outcome`, `batch` and `reversal`. Use `{"batch":"fixtureBatch","reversal":false}`
for original edits only, or set `reversal` to `true` to see Undo attempts.
The `query` field matches literal text in the source,
action, outcome or the word “undo” for a reversal. For example, use
`{"query":"undo","source":"user"}` to review user reversals.

An entry starts when an edit is claimed for transport. Readback records
`confirmed` or `conflict`. An interrupted request stays `uncertain` even
if later sync observes the desired state. Check current mail before
deciding what to do. A recorded reversal shares its original batch token.
Use opaque batch identifiers and keep personal information out of them.
The history command cannot replay a change. Existing Undo checks current
provider state and the saved receipt.

The profile retains up to 10,000 edit attempts in total. Removing an
account also removes its entries. Automatic read changes use source
`core`. No-op edits, preflight failures, local-only operations, drafts
and sending are outside this history. It stores no message text, provider
error details, label names or search terms.

## Drafts and downloads

You can compose, reply to an open message, forward and save a local draft
while mail syncs. Sending and adding attachments wait for sync to finish.

Choose **Minimize draft** (the down arrow) to consult other mail. Plunder
keeps the editor open and continues saving recovery copies. If a save fails,
the bottom bar shows **Couldn’t save**. Choose **Resume draft** or use the
Compose shortcut to return to the same text and cursor. Save or close that
draft before starting another in the same window.

With multiple accounts, choose **From** before typing a new draft. Compose
starts with the account in view, the selected message’s account in a combined
view, or the first account when the list is empty. Once you start typing,
the draft and its recovery copy stay with that account. Replies and forwards
stay with the account that received the message.

Choose **Drafts** in the sidebar to see saved and recovered local drafts across
connections. Each opens in its original account. In an individual account,
choose **More → New message** or **More → Local drafts**. Explicit deletion retires
the draft ID in that account so a delayed save cannot recreate it. Clearing
an unsaved recovery checkpoint leaves the open editor usable.
Reply and forward from an open message. Reply all uses the recipient headers
available after the updated sync fetches a message. Replies exclude the
account login and its configured sending addresses. If exactly one sending
address matches the original To or Cc headers, the desktop suggests it in
From. Otherwise it uses the account default. Review From and the recipients
before saving or sending.

Forwarding quotes the plain text. If the message has attachments, choose
**Include files** to copy them into the draft or **Leave out** to omit them.
You can type while Plunder fetches missing files. If the download fails,
retry or leave the files out. The 32-file and 16 MiB limits apply to the
whole draft. If the original file list is unknown, check for attachments
in the reader before starting a new forward. You can save a draft while
undecided. Sending, scheduling and copying to the provider require a choice.

Plain, rich source and Markdown drafts, Cc and Bcc and recovery copies stay in the
profile’s encrypted database, scoped to the account. Local saves and recovery never upload
a message or appear in sample Drafts. Keep a separate copy before deleting a local
draft. Account removal is blocked until the local drafts are deleted.

If a save conflicts, use **Save a copy**. A changed connection generation
also blocks copying to the new account. Keep the editor open and copy your
text before closing it. Escape cancels an active message download. In the
wide layout selecting a different message supersedes the old request.
Byte counts appear for streamed content when available.

**Preferences → Composing** sets the format, attachment reminder and Undo
delay by account. Save a template here and choose **Insert template** in the editor. The values of `{{recipient}}`, `{{subject}}` and `{{account}}` are copied once at insertion. Review them again if recipients change. **Signatures** adds one plain-text signature to new messages.
Use the paperclip to attach up to 32 files totaling 16 MiB. Plunder copies them
into encrypted storage. Moving the original does not affect a saved draft.

With Qt WebEngine Quick, new downloads can show [formatted HTML](reader-review.md#connected-mail)
on a white reading sheet. Choose **Show plain text** to read the alternative.
When no formatted version is available, **Check for HTML…** below the sender checks the provider for an HTML part without replacing the saved text.
The shield beside the image notice opens **Privacy and security**. Use **Show once** to request
remote images for this message. Reopening it uses the encrypted
[image cache](reader-review.md#remote-images-in-connected-mail) while those images remain available. For older cached HTML, this also retrieves the
HTML part again to find the image references. Turning off **Block remote images** permits
automatic image requests across the profile. Loading images can disclose your IP and
reading time. **Block tracking pixels** stays on independently and cannot detect every tracker.
Links remain inert. Use **Save as…** on
an attachment to export to a new file outside encrypted storage. Plunder
will not overwrite a file. For older cached messages, check for attachments
to retrieve the file list. Sidebar labels are local to Plunder. Sent depends
on cached provider folders. IMAP imports Inbox and the special-use Archive on MOVE-capable servers.

### Attachment previews and WebDAV

Open **Attachments** to search filenames, subjects or senders from known
file lists. **Images** selects messages with a PNG, JPEG, GIF or WebP file.
**Cached** selects messages with at least one local attachment. A message
can also contain files that still need downloading. Choose **Preview** in
the reader to fetch one image and see a static thumbnail. Images over
3 MiB or six megapixels require **Save as…** and an external viewer.

**Upload…** takes an existing HTTPS WebDAV folder on the default port.
Choose **Review** and check the host, folder and filename. Use the username
and app password for that WebDAV service. **Upload once** downloads the
file if necessary and sends it to that destination using HTTP Basic over
TLS. Plunder does not save the credentials or follow redirects. The server
must support conditional PUT with `If-None-Match: *` and return 201 on
creation. If confirmation fails, check the destination before trying again.

### External body editor

Set `PLUNDER_DRAFT_EDITOR` to an absolute path to a trusted executable
before launch. Choose **Edit body externally** after recovery finishes.
Plunder passes the UTF-8 source body, including quoted text, on standard
input. The adapter must wait for editing to finish and write only the
replacement UTF-8 body to standard output. No arguments or shell are used.
The adapter runs with your user permissions and can store or transmit
anything it reads. Plunder creates no plaintext exchange file.

Invalid text, embedded NUL characters and input over 2 MiB prevent launch.
Stop, nonzero exit, empty output, invalid UTF-8 or more than 2 MiB leaves the
original unchanged. Successful output enters the normal revision-checked
recovery flow. If another window changed the draft, use **Save a copy**.

## Controlled draft copies

Only a debug service with `PLUNDER_TEST_DRAFTS=1` accepts explicit draft
copies from writable Gmail and JMAP test accounts. JMAP also requires a
configured test sender and the provider’s upload and submission capabilities.
The standard release keeps this disabled. A copy requires a saved revision,
a To address, a subject and a body. It includes Cc, Bcc and saved attachments.
The account’s provider receives a separate draft. Later edits, deletion or
sending of the local draft leave the provider copy in place.

To test the desktop flow, save a local draft and reopen it from **Drafts**.
Choose **Provider copy** beside From. Review the account and choose **Create
copy**. The dialog initially focuses **Close**. If the response is lost,
**Check copy** looks up the previous attempt without uploading again.

The service accepts `publish-copy` and `check-copy` through `provider draft`.
Supply the generation, ID and revision on standard input. Publishing also
requires the sender and, for another version, the previous copy revision.
After a lost response the service only looks up the original Message-ID.
A missing or changed match stops creation. Reopening the draft keeps
**Check copy** available, even after a newer local edit. Only an exact
match clears the conflict. A reply that arrives after a local edit cannot
confirm the new revision. Reopen the draft and check Drafts and Sent
before taking further action. There is no automatic two-way sync.

## Controlled sending

The standard `bin/run` preset builds Release. In **Preferences → Accounts**,
choose a writable account, open **More → Set up sending**, confirm the
address and choose **Enable sending**. Read-only accounts can save local
drafts. Choose **Allow edits** and complete authorization before setting up
sending. You can turn sending off again under **More → Disable sending**.

IMAP needs a separate SMTP login with implicit TLS on port 465.
Gmail uses the connected identity and JMAP accepts up to ten comma-separated submission identities. Each address must match a provider identity. The first is the default. Choosing another address in From saves it with the draft.

On the first upgrade to a Release build with sending, Plunder holds any
queued or scheduled development messages for review in **Pending**. Choose
**Edit draft** to review and send or schedule them again. New schedules
survive restarts. Debug services still require `PLUNDER_TEST_SEND=1` at launch.

**Send contacts the provider after the countdown.** Undo returns to editing.
**Send now** skips the remaining delay. Closing the editor during the countdown
leaves the message in **Pending** for manual review. Opening it does not restart
the countdown.

**Not sent** means Plunder could not start submission, for example
because it could not connect or sign in. **Rejected** means the server
explicitly refused the transaction. In either case, open the message in
**Pending** and choose **Edit draft** to keep the text and attachments.
Check the sending account or correct the message before choosing Send
again. A failed schedule also waits for review. JMAP imports a draft
before requesting submission. Check provider Drafts for a leftover copy
after a failed import or rejected submission.

If delivery is uncertain, check Sent before taking further action.
**Check Sent** requires one exact Message-ID match in Sent. Multiple
matches, an incomplete result page or a message still marked as a draft
cannot confirm acceptance. When JMAP returns broad search results, Plunder
checks metadata for up to 16 candidates on one complete page. Larger or
inconsistent results stay uncertain. For IMAP
it examines one unambiguous Sent folder read-only. Some SMTP servers do
not store a copy, so a missing result leaves delivery uncertain.
Plunder never automatically repeats the submission. SMTP acceptance
keeps an encrypted local copy including the private recipient envelope until
account removal. Newly accepted SMTP messages appear in Sent even offline. The local copy
supports search, replies and attachment export. It cannot be moved or edited
on the server. [Optional IMAP Sent copies](#optional-imap-sent-copies) apply
only to new SMTP acceptances. Messages sent from other IMAP clients are not imported.

**Schedule send** beside Send saves an encrypted local submission. Choose
tomorrow, next Monday or a local date and time within the next year. Closing
the editor leaves the schedule active. Open **Pending** and choose **Cancel
schedule** to edit again before dispatch. This differs from the ordinary Undo
countdown, which never resumes automatically.

For **Repeat daily or weekly…**, set the first local date and time and
choose two to four sends in total. Check every listed time before choosing
**Schedule all**. The dates are fixed at approval. Changing time zones later
does not shift them. Each copy has its own Pending entry and delivery checks.
**Cancel schedule** can return one copy or all remaining scheduled copies
to Drafts. Already claimed sends still require their usual delivery checks.

With sending enabled, a provider tick checks for due schedules even on
accounts with manual mail sync. The service checks about once a minute while
the profile is unlocked, even without an open window. Keep the computer
awake and online and leave the service running. Missed times run on the next eligible check.
Changed account permissions require canceling and scheduling again.
An interrupted submission requires review in **Pending** and is never retried
automatically after the transport starts.

### After sending

Choose a default under **Preferences → Composing** for each account, or
override it beside Send for an immediate or scheduled message. Choose a
local Studio, Travel or Receipts label, a reminder in one day or one week,
or no action. Undo cancels the action. Plunder waits for confirmed acceptance
and a matching Sent copy. If your provider saves that copy later, sync the
account. Retrying the local action never sends another message.

### Connected acceptance journal

When the provider confirms a send directly or **Check Sent** finds an exact
match, Plunder records one `afterSend` event in the encrypted profile. The
receipt, event and draft removal commit together. The event links to the
receipt and records the original connection generation and draft revision.
It adds no copy of the message body, recipients or attachments.

Uncertain and rejected sends produce no event. Filing a Sent copy and
upgrading a profile with existing receipts produce no additional events.
Plunder does not deliver these events to plugins yet.

### Optional IMAP Sent copies

Leave this off when the provider saves outgoing mail. With SMTP configured, open **Preferences → Accounts → More →
Save IMAP Sent copies**. Review the sending address and account, then
choose **Save copies**. The setting allows Plunder to upload the sent
message and attachments to that account's IMAP server. It excludes the
private SMTP envelope and Bcc header. It never backfills older mail.

After SMTP acceptance, Plunder saves the local copy first. At the end of
each successful Inbox sync, it checks at most one due copy. Manual sync
accounts need explicit syncs. Two empty searches at least a minute apart
in the same uniquely identified Sent folder allow one upload. A provider
that files after both searches can still create a duplicate. A matching
Message-ID already in Sent completes the work without uploading.

**Manage IMAP Sent copies** shows the total pending and how many of those
are unconfirmed. If the folder changes, the result is ambiguous, or the
server refuses the upload or drops its reply, Plunder only checks for a match on later syncs.
It never retries that upload or resends the message. Check the server's
Sent folder before taking further action. **Stop saving copies** clears
pending work without deleting any messages. Disabling sending or
reauthorizing the account also clears the opt-in and its pending work.

Run `cargo test --locked -p plunder-live --lib smtp_tests` for the scripted
search cases and local TCP IMAP exchange. These tests use fictional mail.
The server reads the exact MIME literal before acknowledging or dropping
the connection. Reopening the encrypted profile verifies recovery.

### M4.3 verification

**Offline verification.** From the repository root, use the trusted local
service binary built from the same checkout. These tests use fictional
mailboxes, a loopback HTTP server and a local TLS SMTP listener. Python 3
and OpenSSL are required. No mailbox credentials are needed.

```sh
build/plunderd --check-send-guards
PLUNDER_TEST_GUARD_BIN="$PWD/build/plunderd" cargo test --locked -p plunder-live --lib -- --ignored --exact submission::tests::independent_guards_built_workers submission::web_tests::guarded_web_delivery submission::smtp_tests::guarded_smtp_delivery
```

The self-test verifies the supervised callback in the service. The transport
tests invoke both workers directly and check cancellation before
provider contact, successful acceptance, rejection and lost replies. IMAP
matching uses a simulated Sent folder. Third-party plugin loading remains
outside this exercise.

**Controlled accounts.** Use [dedicated test accounts and an approved
recipient](provider-and-release-readiness.md#prepare-a-controlled-test).
Keep the private profile and its OS keyring together on the test machine.
Set up sending and [require the subject check](#required-subject-check) in
the test desktop. Quit the desktop before inspecting the profile. From the
same checkout, build the debug service and substitute your existing profile
directory and one synthetic alias below. Repeat for each available adapter.

```sh
cargo build --locked -p plunderd
PLUNDER_RUNTIME_DIR="/absolute/path/to/test-profile" PLUNDER_TEST_SEND=1 \\
  target/debug/plunderd provider check-send-setup gmail-lab
```

This checks the local account record and the guard with fixed synthetic
inputs. It can apply ordinary profile migrations. It never sends, syncs,
prints addresses or checks remote credentials. A missing mailbox fails
without creating a database. Inspect `readyForControlledTest` in the JSON.
A false value means to review the other fields, including outstanding
Pending mail. A true value means the local prerequisites passed. It gives
no permission to send and makes no claim about delivery.

With explicit permission, use only synthetic content and the agreed
recipient. Record results separately for Gmail, SMTP with IMAP and JMAP.

1. Cancel during the countdown. Verify the draft remains editable and
   nothing arrives. Confirm a malformed recipient cannot be submitted.
2. Send one approved message with a unique synthetic marker. Check exactly
   one arrival at the controlled recipient and one accepted submission
   after restart. For SMTP distinguish the local Sent copy from a
   provider-maintained IMAP copy.
3. Test interruption only with a separately approved fault setup and send
   budget. For an uncertain result, reopen Pending and choose Check Sent.
   Confirm a single exact Sent match resolves the receipt without another
   submission. If the server stores no Sent copy or the evidence is
   ambiguous, record it as unresolved and never retry automatically.

Share only the provider type, platform, commit, guard result, cancellation
result, arrival count and reconciliation outcome. Keep incomplete cases open.
Never share the database, keyring, message contents, addresses or tokens.

### Loopback SMTP verification

Run the following test with Python 3 and the OpenSSL command available.
It uses a temporary encrypted profile, a short-lived test certificate and
a loopback port. It does not require a mailbox, system keyring entry or
the test sending flag.

```sh
cargo test --locked -p plunder-live --lib submission::smtp_tests::implicit_tls_delivery_and_restart -- --ignored --exact
```

The [SMTP fixture](../crates/providers/live/src/submission/loopback_smtp.py)
checks the envelope, Bcc privacy, Unicode text, dot-prefixed lines, stable
Message-ID and binary attachment bytes. The [restart tests](../crates/providers/live/src/submission/smtp_tests.rs)
cover acceptance, authentication failure, rejection of one recipient,
temporary rejection of scheduled mail after DATA, and a lost final reply.
The last case uses simulated IMAP responses to distinguish a different
Message-ID from the expected one. Repeating a confirmed receipt cannot
create another local Sent message. This exercise does not test real
provider delivery or server-side Sent synchronization.

### Gmail and JMAP submission verification

Run the [loopback HTTP tests](../crates/providers/live/src/submission/web_tests.rs)
with the standard Rust test suite or select them directly.

```sh
cargo test --locked -p plunder-live --lib submission::web_tests
```

The tests queue synthetic mail in a temporary encrypted profile, remove
the attachment source and reopen the profile before dispatch. They inspect
the Gmail encoded MIME and the JMAP upload, imported draft, submission
identity, recipient envelope and requested move to Sent. The Gmail request
includes Bcc for addressing. JMAP carries the blind recipient in its
envelope and omits the Bcc header from the uploaded message.

After a lost reply, the tests restart again and exercise **Check Sent**.
They verify that a different Message-ID, a draft flag, a paginated Gmail
result and ambiguous JMAP responses cannot create a receipt. One exact
match removes the pending entry. A second check cannot create a duplicate.
The tests also cover a missing JMAP identity, an interrupted draft import,
explicit rejection, HTTP 503 and malformed success replies.

The fixtures replace login and provider endpoints only in Rust tests.
They do not exercise OAuth, discovery, real account permissions, external
delivery, provider-side handling of Bcc or live Sent synchronization.

### Required subject check

Run `build/plunderd --check-send-guard` to test the supervised worker with two
fixed synthetic subjects. This opens no profile, sends no mail and fails in
safe mode. It verifies worker availability independently of account consent.

Open **Preferences → Accounts → More →
Require a subject check** on a writable account. The bundled plugin requests
`mail.headers` to read only the saved subject and `send.cancel` to block a
blank one. It receives no addresses, body or attachments. The editor already
requires a subject. The service checks again when dispatching queued or
scheduled mail, including **Send now**.

A cancellation shows **Subject required**. If the service exits during the
check or the worker fails, times out,
or is disabled by `PLUNDER_SAFE_MODE`, the message stays **Held for review**.
Signing in again, upgrading from an unversioned approval or changing the bundled guard requires fresh approval under **Review subject check**.
Disabling the check holds outstanding queued and scheduled mail for that
account. Neither restoring approval nor restarting will send held mail.
Open **Pending**, choose the message, select **Edit draft**, then review
and explicitly send or schedule a new revision.

The encrypted profile retains the last 100 Subject check transitions per account.
Each records a sequence, account alias, revision, time and outcome. It omits
message content and addresses. An allow decision does not prove delivery.

The service reports `subjectCheck` as `off`, `required` or `review` in
`provider status`. For synthetic tests, `provider manage ALIAS` takes
`{"action":"subject-check","generation":"CURRENT","required":true,"permissions":["mail.headers","send.cancel"]}`
on stdin. Supply the account's current generation. Echo the status row’s `subjectApproval` as `expectedApproval` (null on first use).
To revoke, set `required` to false, include the current approval and omit
`permissions`. An obsolete confirmation cannot disable a replacement check.

### Multiple required send guards

For controlled sending, **Subject placeholders** stops subjects containing
an unfilled pair such as `Meeting {{date}}`. It can run alone or alongside
Subject check. Each guard receives only the saved subject, with its own
approval for the account, connection and bundled code. Neither can edit mail.

Run `build/plunderd --check-send-guards` for an offline probe. To manage
guards in a development profile, read `provider status`.
The account’s `sendGuards` entries give the plugin ID, requested permissions,
status, approval and last decision. Choose the relevant entry and pass a
JSON object like this to `provider manage ALIAS` on stdin. Replace
`CURRENT` with the account generation. For a first approval use JSON null.

```json
{
  "action": "send-guard",
  "plugin": "plunder.subject-placeholders",
  "generation": "CURRENT",
  "expectedApproval": null,
  "required": true,
  "permissions": ["mail.headers", "send.cancel"]
}
```

To change an approval, echo that plugin’s current `approval` value as
`expectedApproval`. To revoke it, set `required` to false and omit
`permissions`. Use `plunder.blank-subject` for the original guard. The
desktop preference controls only that guard. Manage placeholders via the
provider CLI. No approval transfers between guards.

Subject check runs first when required. A cancellation skips subsequent
checks. A blank subject yields **Subject required**. Placeholder cancellation
or a missing worker yields **Held for review**. Check `lastDecision` for the
revision and outcome under each approval. An allow result applies only to
that check. Replacing or revoking a requirement holds pending submissions
until explicit editing and resubmission. The controlled-test readiness
report still requires Subject check and probes every additional requirement.

## Reading offline

`status` reports per-account health, oldest header, counts and unified totals.
`list` emits JSON lines with account and ID. `search --local TEXT` matches a
literal in sender, subject or cached plain text. `notifications ALIAS` lists new
unread IDs since initial sync, without message contents. These are persistent
CLI events. Desktop alerts use a separate progress stream.

## Snippets and external edits

In a connected draft, select text and choose **Snippets** in the formatting
toolbar, or press **Ctrl+Space** in the message body. Choose **New snippet**,
give it a short name using lowercase letters, digits or hyphens and save.
Each account can keep 32 snippets of up to 4 KiB each in its encrypted profile.

Try naming a snippet `review` and saving `Please review {{subject}}.` Fill in
the subject, type `/review` in the body and press **Ctrl+Space**. The expanded
text stays editable. The picker can also insert a saved snippet or remove it.
Other fields are `{{recipient}}` and `{{account}}`. Fill required fields before
inserting. Snippets use the current draft source format.

After a configured external editor changes a connected draft, choose
**Review edit** to compare the original and current text. Choose **Restore
original** to replace the changed body or **Keep changes** to return to the
draft. Comparison is available for the most recent external edit while the
body still matches its result. It is temporary and closes with the draft.

## Review a connected draft

Save a plain text draft locally. In **Drafts**, highlight the row using the arrow keys, then
choose **More → Review with Draft Tools**. The bundled tool can expand
`{{subject}}`, `{{recipient}}` and `{{file}}`. For example, try
`Notes for {{recipient}} about {{subject}}`.

**Allow and preview** shares the subject, To field, body and optionally one saved
UTF-8 text attachment up to 32 KiB with the local worker for this review.
Cc and Bcc stay private. **Save changes** reruns the review and replaces only
the body if the saved revision and proposal still match. Close to leave the draft
alone. Draft Tools cannot send mail. Pending messages, recovery copies and safe
mode are excluded. To check with synthetic mail after building, run

```sh
PLUNDER_TEST_GUARD_BIN="$PWD/build/plunderd" cargo test --locked -p plunder-live draft_review:: -- --include-ignored
```

## Connected identities and privacy

In **Preferences → Composing**, select an account with multiple authorized senders,
choose the default From address and save. New drafts use this choice. A matching
reply identity or an explicit saved selection takes priority. Removing an alias or
replacing the connection makes that default unavailable. This preference grants
no additional sending privileges.

In **Preferences → Privacy and security**, turn on **Privacy report** for an account.
The counts cover locally cached reader documents. A message containing several
remote images counts once, and a likely tracking pixel also includes that message
in the tracking count. These figures describe the contents of messages, regardless
of whether images loaded. Turning reporting off leaves blocking settings intact.

## Focus and private notes

In **Preferences → Notifications → Focus**, choose one connected account.
Unified mail, search within unified views, badges and desktop mail alerts
follow that account. Other accounts keep syncing and can still be opened
directly. Drafts and Pending remain accessible. Choose **All accounts** to
end Focus. Previously configured alert filters still apply. Due reminders
from other accounts can notify after Focus ends.

Open a connected message and choose **More → Private note**. Write plain
Markdown and save it locally. Clear the text and choose **Remove note** to
delete it. Another window can edit the same note. If saving fails, copy
your text before discarding and reopening the note.

Notes live separately from message content in the encrypted mailbox.
They stay out of search, replies, forwards and provider updates. A note
belongs to the local message. Supported IMAP archive and restore moves
carry the note across to the new ID. Deleting the cached header, including
when removing the account, removes the note too.

## Record and run a mailbox macro

Open a connected message and choose **More → Macros → Record**. Give the
macro a name. Pick an action and choose **Record action** for each step.
Remove a step to change the sequence. **Save macro** stores the actions in
that account’s encrypted profile. Recording and preview leave mail unchanged.
Use **Edit** to change the name or steps and **Remove** to delete a recording.

For example, record **Label · Travel**, **Mark read** and **Archive**, then
save the sequence. Open the message you want to file and choose **More →
Macros**. Review the account, subject, order and destination of every step.
Choose **Apply server changes** to run that example. For a local sequence,
choose **Run macro**.

To run a saved or installed macro on several messages, select rows from
one account and choose **Macros…** in the selection toolbar. Check the
account and total, then use the subject list to inspect messages on the
current page. Choosing a subject only changes the preview. If you selected
all matches, the count includes messages outside the page. The same steps
apply to the entire selection.

Plunder works in groups of up to 16. Each action runs across the group
before the next action starts. **Stop after batch** finishes the current
group and skips the rest. Progress counts messages that reached the final
step. If replay stops with an error, also check for earlier actions that
succeeded on other messages. A macro with one supported server action
can offer **Undo** for confirmed changes. Multi-step macros have no
combined undo.

- Local labels and snoozes work without server edit access. A snooze lasts
  24 hours or one week from replay and needs an inbox message.
- Read state, stars and archive require account edit access. Archive must
  come last and cannot be combined with snooze.
- A failed step stops replay. Earlier changes can remain. Sync and check the
  message before retrying. Plunder does not retry the sequence automatically.
- Installed plugin commands show the plugin ID. Reopen Macros after updating
  or removing a package to reload the list.

## Connected Follow-ups

Open a message and choose **More → Follow up**. Set a reminder for one hour, 24 hours or one week from now. This gives the bundled plugin one use of the sender, subject and date. No body, attachments or other reminders enter that action. This does not turn on automatic processing of sent mail or replies.

The local encrypted mailbox saves the deadline with the downloaded header. The message stays in its folder and no provider write permission is required. Removing the local header or account removes the reminder. Check **Follow-ups → Active** in the sidebar for the full list. Open a message there and use **More → Change follow-up** to reschedule or **Mark complete** to remove its reminder.

### Tracking commands

In **Preferences → Follow-ups**, pick a connected account and enable
**Tracking commands**. Open a message and choose **More → Follow up**.
Choose **Track · Studio**, **Track · Travel** or **Track · Receipts** and
pick a reminder delay. Review the local label change and Waiting for entry.
**Apply and remind** saves them together with the reminder. **Cancel**
leaves the message unchanged. The command never writes to the mail server.

Turning off Tracking commands removes these options for the account and
keeps existing labels and reminders. Ordinary reminders remain available.

### Automatic reminders for connected accounts

In **Preferences → Follow-ups**, pick the account and turn on **Remind me after sending**. Review the access request. The default deadline is 9 AM local time on the day after acceptance. Pick another time in half-hour increments. **Cancel when recipients reply** is on by default. Both choices apply to future sends.

- Only confirmed Plunder submissions create reminders. Sending requires edit access and a configured sender. A scheduled draft starts tracking when accepted. A send confirmed through Check Sent also qualifies. Importing Sent mail from another client does not start tracking.
- Plunder tracks To and Cc separately, excluding configured sending identities. The plugin gets one recipient at a time, the sent subject and timing information. It never receives Bcc or the body. The list groups outstanding recipients under one message. SMTP uses the local Sent copy. Gmail and JMAP need their Sent header downloaded and included by sync policy.
- A new reply must come from a tracked address in the same account, arrive after acceptance and reference the original Message-ID in In-Reply-To or References. A message already read on another device can qualify. The first import is ignored. A missing or rewritten Message-ID can prevent matching.
- A manual reschedule replaces automatic tracking for that message. Marking complete closes it for all recipients. Turning off automation or changing the connection generation clears automatic tracking for the account. Manual reminders remain separate.
- The encrypted mailbox records work before calling the plugin. Later sends and sync checks can retry pending work. The service checks for local deadlines independently of provider polling.

For a synthetic check with the built service, run the following from the repository root.

```sh
PLUNDER_TEST_GUARD_BIN="$PWD/build/plunderd" cargo test --locked -p plunder-live smtp_connected_follow_ups_built_worker -- --ignored
```

### Reminder alerts and history

With the default persistent profile and the local service running, you can close the last window. The service checks deadlines about once a minute, even on accounts set to manual sync. It groups newly overdue reminders into one generic desktop alert. Click it to review the current **Follow-ups** list. Sender, subject and account stay private regardless of your mail preview setting. The master switch under **Preferences → Notifications** applies to both reminders and new mail. Per-account new mail filters only affect mail.

The next eligible check catches up after quiet hours, unlocking or service restart. A stopped service cannot send alerts. Isolated profiles using `PLUNDER_RUNTIME_DIR` stay silent. Plunder records the alert before submitting it to the desktop, so an OS rejection or interruption can lose a notification. Active reminders remain available until completed or removed.

**Follow-ups → Waiting for** lists outstanding automatic requests and
manual reminders marked **Show in Waiting for**. Use **More → Follow up**
in the reader to set or complete one. Recipients on the same message share
one row. Automatic tracking can clear after the last matching reply when
reply cancellation is enabled. A manual reminder stays until completed.
Setting a manual deadline replaces automatic tracking for that message.

**Follow-ups → Completed** lists messages in order of latest completion. Search uses the same local mailbox filters as Active. The preview shows whether you marked the reminder complete or the final recipient replied. Repeated completions show a count. Open the message and choose **More → Follow up** to see the previous deadline and set another reminder. A new reminder can appear in Active while the earlier completion stays in Completed.

History starts with this version. Rescheduling and disabling automation do not count as completions. Removing the downloaded header or account removes the associated history. For Gmail and JMAP, a reply can complete a reminder before its Sent copy downloads. The history becomes visible once the matching header syncs.

## Privacy review

Provider access requires an explicit profile directory. Disposable fixtures
are rejected before opening a keyring. Gmail starts with gmail.readonly.
JMAP methods are allowlisted and token-bearing URLs stay on the session
origin. IMAP reads use EXAMINE and PEEK. Authorized edits use SELECT. The connected reader displays plain text. SQLCipher holds headers, selected parts, cursors and account
configuration. Credentials stay in the encrypted connected database between invocations.
Errors use fixed categories and progress reports counts and aliases.
Treat stdout, terminal scrollback and command-line search terms as sensitive.
The app password or externally issued token may itself allow broader access.

## Sync settings

New accounts and existing accounts without saved settings default to five-minute
polling with an initial 90-day range. Existing manual and custom schedules
are preserved. To change the schedule and filter, supply a complete configuration.

```sh
build/plunderd provider configure lab '{"days":90,"bodyDays":7,"mode":"poll","minutes":15,"exclude":["quiet"]}'
build/plunderd provider tick
```

Set `days` to JSON null for all header history. Set `bodyDays` separately for
[offline reading](#synchronization). Narrowing the header range or changing
inclusion does not purge existing headers. Use provider label or mailbox IDs in
`include` and `exclude`. A message qualifies through any included membership
that is not excluded. These policies are applied locally during import.
For IMAP use `INBOX` and the actual server name of the Archive mailbox.
An Inbox-only inclusion filter prevents archived headers from appearing.

The desktop checks saved deadlines after wake. Polling skips manual accounts,
paused grants and accounts in backoff. A small random delay spreads out checks.
Reauthorizing an automatic account makes it due again.
`realtime` currently uses the polling fallback. Explicit `sync` works
independently of the schedule.

## Progressive search

Run `search TEXT` for local results followed by provider IDs. This transmits
the query to connected providers. Use `search --local TEXT` to stay offline.
The command reports how many bodies are missing locally, then reports partial
coverage for failed or truncated searches. A separate result channel per
invocation isolates late responses. Matches deduplicate on account and remote
ID. Remote search uses native text matching, with up to 200 hits per account.
Remote IMAP search covers Inbox using ASCII terms. Local search includes cached Archive mail. Remote-only IDs require importing
the corresponding header before `read` can fetch the body.

## Controlled acceptance run

1. Use a fresh private directory on each target OS. Connect two dedicated
   accounts with synthetic fixtures as described in the readiness checklist.
   Try refusal first. Verify no credential or account survives canceled setup.
2. Import newest mail and interrupt midway. Restart the sync, compare
   unread counts, then select a body and an attachment. Disconnect the
   network and verify local reads and local search. An uncached part must
   stay unavailable. Check the provider logs for zero local-search requests.
3. Change a flag remotely, add a message, remove one and invalidate a change
   cursor. Verify recovery and a single arrival without backfill alerts.
   Compare manual and scheduled accounts after wake.
4. Revoke one grant, verify independent reads and sync on the other, then
   reauthorize the first account. Remove it and verify that the other
   account retains its cache, status and credential.
5. Repeat across Gmail, IMAP and JMAP on both platforms. Record only
   synthetic aliases, OS, capabilities and outcomes.

`cargo test --locked -p plunder-live` uses scripted protocol responses and
isolated in-memory and temporary SQLCipher databases. Live registration, provider interoperability,
OS credential lifecycle and Linux acceptance still require this run.

### Synthetic verification

The provider suite exercises the same progressive search channel with a delayed worker. It releases that worker only after the other account reports completion, checks duplicate IDs against local results and runs a second query with a fresh result set. The local-only path stops before credential lookup. These checks leave controlled-account and cross-platform acceptance open.

## Muting a sender

In **Preferences → Notifications**, find the connected account, enter one address
under **Mute sender** and press Save or Enter. Clear the address and save to
receive alerts again. The rule matches a complete sender address, including when
the From header has a display name. It applies to starred messages too.

Muted arrivals still appear in mail and unread counts. Sync chooses the newest
eligible arrival for previews. Reminders, quiet hours and other accounts keep
their own settings. Reconnecting with a new authorization generation clears the
effective mute.

## Switching profiles

Choose **Preferences → Profiles** to create a named profile and choose **Switch** to open it. The original window and pending drafts stay in their own profile. New profiles start with separate accounts and settings. Switch back to **Default** for the original directory. Profile names are visible in directory names under the private runtime directory, so avoid personal information. Use a short runtime path to leave room for local socket names.

With at least two profiles, **Daily switch** can open another profile in a
separate window once each day. Pick the destination and a local time in
24-hour format, then choose **Save schedule**. The first launch is tomorrow
if the selected time has already passed. Choose **Remove** to stop it.

Each profile owns one schedule. Keep its desktop window visible, unlocked
and out of privacy mode. The check runs every 30 seconds and pauses during
draft editing and Preferences. When you return later the same day, Plunder
can still open the scheduled window. It skips earlier days and records each
attempt before opening, so another window cannot repeat the launch. If a
launch fails, use **Switch** to open the profile manually. Safe mode suspends
scheduled launches.

## Smart folders

Choose **Preferences → Notifications → Smart folders only** for a connected
account to limit alerts to new unread mail matching a saved folder. The
arrival check uses the sender and subject already in the header. It does
not download content for matching. An unread-only folder matches every
new unread message. No saved folders means no new mail alerts in this mode.
Overlapping folders produce one match per message. Focus, sender mutes and
quiet hours still apply.

Open an individual connected mailbox and choose **More → Smart folders…**.
Give the search a name and enter literal text, enable **Unread only**, or use both.
Choose **Preview** to count matches before saving. A plain search includes
sender, subject, downloaded body, known filenames and indexed text. Combine
up to 16 conditions. Each must match. Supported fields include `from:alex`,
`subject:budget`, `body:agenda`, `file:invoice`, `type:pdf`, `content:Winter garden`,
`has:attachment`, `is:read`, `is:unread` and `is:starred`. Use double quotes
to keep a phrase together. Saved searches appear under **Smart folders**
in the sidebar. Sender and subject matches can
alert immediately. For up to 24 hours after arrival, unlocked background
checks can also alert when a cached body, filename or indexed attachment
matches a folder that existed at arrival. Marking the message read or
removing the folder cancels that match. The account can hold
up to 32 named searches in encrypted storage. Opening a folder runs the search
again against the current cache. Removing it leaves messages unchanged.

### Search inside downloaded attachments

In **Preferences → Privacy and security**, enable indexing separately for each
account. It starts off. Text includes TXT, Markdown, CSV and log files. PDF
adds the first 25 pages using Poppler's `pdftotext`. Image OCR also requires
Tesseract with English language data. Plunder looks for these tools in
`/usr/bin`, `/opt/homebrew/bin` and `/usr/local/bin`.

Each unlocked background check processes one eligible cached file. Search
never downloads attachments to index them. Files over 16 MiB are excluded,
with tighter limits for images. Text extraction uses a 128 KiB budget.
Review progress in Privacy and security and retry failures there after
fixing a missing dependency. Removing a cached file removes its indexed text.
Switching indexing off clears that account's extracted text.
