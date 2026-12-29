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
