# Controlled read-only alpha

Run `build/plunderd provider COMMAND` with a dedicated absolute private
`PLUNDER_RUNTIME_DIR` while the desktop service is stopped. Only use synthetic
accounts under your control. The alpha has an independent SQLCipher database
and OS keyring entries. It does not enter the sample IPC, plugins, backups or
desktop. Password profiles and disposable mode do not supply provider credentials.

Pipe one JSON object from a secret manager into `connect ALIAS`. Use a short
opaque alphanumeric alias. Never place secrets in arguments, files in Git or logs.

* Gmail takes provider "gmail", client_id and client_secret from a dedicated
  desktop test registration. Authorize gmail.readonly in the system browser.
  The loopback session uses PKCE and expires after three minutes.
* IMAP takes provider "imap", host, user, secret (app password) and optional
  implicit TLS port (default 993). Plunder opens INBOX with EXAMINE.
* JMAP takes provider "jmap", host and secret (dedicated bearer token).
  Use a read-only token and a same-origin HTTPS session and API.

Use `status`, `disconnect ALIAS` (drop local credential, preserve cache),
`reauthorize ALIAS` (same input and identity) or `remove ALIAS` (delete
credential and account data). Revoke the grant separately at the provider.
OS keyring failure cancels setup. Live sign-in and revocation require controlled
accounts per [provider readiness](provider-and-release-readiness.md).

## Synchronization

Run `sync ALIAS` to import recent headers, then repeat to refresh. Interrupt
and rerun to recover committed pages. Gmail replays history after listing,
JMAP uses Email/changes, and IMAP compares INBOX UID membership and unread
flags. Invalid history starts a fresh scan. Only explicit tombstones or
authoritative IMAP removal delete cached mail. A missed deletion during an
expired Gmail/JMAP history gap may remain cached. There is no background
refresh unless a scheduler invokes the alpha.

Use `read ALIAS ID` for plain text or `attachment ALIAS ID NUMBER` for a
one-based part (base64url). Fetch and cache completion are reported on stderr.
The part limit is 16 MiB. Gmail full responses can include inline data.
Only explicitly requested parts are cached. MIME coverage is partial.

## Reading offline

`status` reports per-account health, oldest header, counts and unified totals.
`list` emits JSON lines with account and ID. `search --local TEXT` matches a
literal in sender, subject or cached plain text. `notifications ALIAS` lists new
unread IDs since initial sync, without message contents. These are persistent
CLI events. The desktop notification service remains sample-only.

## Privacy review

Provider access requires an explicit profile directory. Disposable fixtures
are rejected before opening a keyring. Gmail requests only gmail.readonly.
JMAP methods are allowlisted and token-bearing URLs stay on the session
origin. IMAP uses EXAMINE and PEEK. No messages go to HTML or image
renderers. SQLCipher holds headers, selected parts, cursors and account
configuration. Credentials stay in the OS keyring between invocations.
Errors use fixed categories and progress reports counts and aliases.
Treat stdout, terminal scrollback and command-line search terms as sensitive.
The app password or externally issued token may itself allow broader access.

## Sync settings

The default is manual with an initial 90-day range. Before the first sync,
or to restart a scan, supply a complete configuration, for example

```sh
build/plunderd provider configure lab '{"days":90,"mode":"poll","minutes":15,"exclude":["quiet"]}'
build/plunderd provider tick
```

Use JSON null for all history. Narrowing the range or changing inclusion
does not purge existing mail. Use provider label or mailbox IDs in
`include` and `exclude`. A message qualifies through any included membership
that is not excluded. These policies are applied locally during import.
The IMAP adapter supports INBOX only.

Run `tick` from a scheduler at login, wake and regular intervals. It skips
manual accounts, paused grants, backoff and polls that are not due.
`realtime` currently uses the polling fallback. Explicit `sync` works
independently of the schedule.
