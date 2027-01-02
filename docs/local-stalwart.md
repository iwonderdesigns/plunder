# Local Stalwart on macOS and Linux

For isolated SMTP and JMAP sends see the [disposable delivery test](#disposable-delivery-test-on-linux).

Use this guide for a native Stalwart 1.x test server on the same computer as
Plunder. The scripts target macOS launchd and Linux systemd. Run them from
the checkout as your normal user. Only the service operations that need
administrator privileges invoke sudo.

**Already configured?** Run `scripts/start-stalwart.sh` and
`scripts/check-stalwart.py`. After saving a new certificate, run
`scripts/start-stalwart.sh --reload-tls` before checking again.

## 1. Install the tools and server

You need Python 3.9 or newer, OpenSSL, curl and [mkcert](https://github.com/FiloSottile/mkcert).
Choose the command for your machine.

| Platform | Command |
| --- | --- |
| macOS with Homebrew | `brew install mkcert python openssl@3` |
| Arch Linux or Omarchy | `sudo pacman -S --needed mkcert nss python openssl curl ca-certificates` |
| Debian stable | `sudo apt install mkcert libnss3-tools python3 openssl curl ca-certificates` |

Use a development machine with inbound access restricted. The native
installer creates a system service that starts at boot. Its [default
listeners](https://stalw.art/docs/install/security/) may accept connections
from other machines. Restrict them to loopback or block external connections
with your firewall. Keep ports 8080, 443 and 993 free for setup, HTTPS and
IMAP. No public DNS or mail routing is needed for these checks.

Skip installation if Stalwart is already installed. Otherwise download
and review the [official installer](https://stalw.art/docs/install/platform/linux/)
in a temporary directory before running it.

```sh
setup_dir=$(mktemp -d) &&
  curl --proto '=https' --tlsv1.2 -fsS https://get.stalw.art/install.sh -o "$setup_dir/install.sh" &&
  less "$setup_dir/install.sh"
```

```sh
sudo sh "$setup_dir/install.sh"
scripts/start-stalwart.sh
```

Use the command printed by the installer to find the temporary administrator
password locally. Keep the log private. Open the [setup wizard](http://127.0.0.1:8080/admin)
and choose a local hostname and test domain, for example `mail.example.test`
and `example.test`. If using this hostname in the browser, make it resolve
to loopback locally and include it in step 2. Set an administrator password.
Create a separate test mailbox such as `tester@example.test` and populate
it with synthetic mail. Use an app password for IMAP.

## 2. Generate the server certificate

Run `mkcert -install` once as the user who will run the tests. It installs
a local certificate authority into system trust and can prompt for administrator
access. Protect the CA signing key at `$(mkcert -CAROOT)/rootCA-key.pem`.
Never copy that key into Stalwart, Git or chat.

```sh
mkcert -install
scripts/setup-stalwart-tls.sh mail.example.test
```

Replace the example hostname with yours, or omit it for localhost only.
The script always includes `localhost`, `127.0.0.1` and `::1`. It reuses
an existing pair and refuses to overwrite a partial pair. To change names or
renew an expired certificate, move both files to a private backup directory
before generating a replacement.

In the [Stalwart WebUI](https://stalw.art/docs/server/tls/certificates/),
open **Settings → TLS → Certificates**. Add a manual certificate, using
the PEM contents of these two files. Keep the private key on this machine.

| Field | Local file |
| --- | --- |
| Certificate | `~/.plunder/certs/stalwart.pem` |
| Private key | `~/.plunder/certs/stalwart-key.pem` |

Save the certificate for the local hostnames. Reload it and check both ports.

```sh
scripts/start-stalwart.sh --reload-tls
scripts/check-stalwart.py
```

The reload sends SIGHUP through launchd on macOS or runs
`systemctl reload stalwart.service` on Linux. The verifier checks the
mkcert chain, hostname and exact saved certificate on both ports. It
requests IMAP capabilities and probes JMAP discovery without credentials.
HTTP 200 or 401 counts as a reachable session endpoint. The verifier
accepts only a redirect to the local `/jmap/session` path. It exits nonzero
if either check fails. It uses the mkcert root explicitly, so passing this
check alone does not establish OS trust or mailbox access.

## 3. Connect Plunder

Follow the [build instructions](../README.md) and unlock the OS keyring.
Run the build and copy the example only on a new checkout. If the local
profile file already exists, skip the copy.

```sh
bin/build
(umask 077 && cp -n tests/live-profiles.example.json .live-profiles.json)
```

Edit the two Stalwart entries in `.live-profiles.json` and preserve any
other profiles. Replace the example address and server name with yours.
For JMAP use the hostname that Stalwart advertises in its session
`apiUrl`. It must resolve to this server and appear on the certificate.
If Stalwart advertises its LAN name, using localhost instead fails the
same-origin check even when both names are on the certificate.

```json
{
  "stalwart-imap": {"host": "localhost", "user": "tester@example.test", "port": 993},
  "stalwart-jmap": {"host": "mail.example.test", "basic_user": "tester@example.test", "mkcert": true}
}
```

```sh
bin/test-live stalwart-imap probe
bin/test-live stalwart-jmap probe
```

These commands exercise Plunder's own TLS and protocol code without
credentials or a mailbox database. JMAP checks anonymous Stalwart discovery,
follows at most one same-origin redirect and verifies the advertised API origin.
Servers requiring authentication even for discovery may reject that probe.

```sh
bin/test-live stalwart-imap connect
bin/test-live stalwart-jmap connect
bin/test-live stalwart-imap test
bin/test-live stalwart-jmap test
```

Enter the test mailbox app password at each hidden prompt. With
`basic_user`, [Stalwart JMAP](https://stalw.art/docs/http/) uses HTTP Basic
over verified HTTPS. Omit it to use a bearer token instead. The read-only
restriction applies to Plunder. An app password may have broader permissions.

With `"mkcert": true`, only the JMAP test process receives
`PLUNDER_JMAP_CA_FILE` pointing to the public root from `mkcert -CAROOT`.
The JMAP client uses that CA exclusively and connects directly. Omit the
setting for public certificates. IMAP uses the native trust store.

The [live runner](read-only-alpha.md#local-live-test-profiles) checks each
isolated connection and syncs twice with one day of history. Repeat just
the two `test` commands on later runs. Empty mailboxes pass. No message
bodies or attachments are requested.

### IMAP Archive and Restore

A fresh Stalwart 0.15.5 mailbox can advertise MOVE without listing an
Archive folder. With edit access Plunder can create the special-use folder
on the first Archive action when the server advertises CREATE-SPECIAL-USE.
Sync discovers existing roles without creating folders.

For a dedicated local test mailbox, you can also prepare it explicitly
after connecting the localhost IMAP profile above.

```sh
scripts/seed-stalwart.py archive
```

This uses the local test credential directly, independently of the app's
edit grant. It checks MOVE and verifies one selectable `\Archive` role.
If missing, it requests `CREATE "Archive" (USE (\Archive))` and checks
LIST again. It appends and moves no mail. If an ordinary folder named
Archive already exists or roles conflict, assign one Archive role in
Stalwart and retry. Keep your existing mailboxes intact.

Sync the connected desktop account after setup. For the round trip, use
**Preferences → Accounts → Allow edits** on the dedicated test account.
Open a synthetic message in **Unified inbox**, archive it, then open
**Archive** and choose **Move to inbox**. Confirm the result in Unified
inbox and in a second IMAP client. The account-wide list can show both
folders.

For an isolated test on Linux with the binary described under
[disposable delivery](#disposable-delivery-test-on-linux), run

```sh
python3 scripts/test-delivery.py /absolute/path/to/stalwart --archive-only
```

This test starts with no Archive mailbox, appends one synthetic message,
checks both moves, reopens the encrypted profile and checks the body,
star and local label. It uses no external recipient or system keyring.

## 4. Seed and verify synthetic mail

Use a dedicated Stalwart test mailbox. Connect both profiles to that same
mailbox first. The IMAP profile must use `localhost` on port 993, with the
certificate from step 2. Its app password needs permission to append mail.

```sh
scripts/seed-stalwart.py          # preview only, works offline
scripts/seed-stalwart.py apply    # append missing fixtures, then verify both profiles
scripts/seed-stalwart.py verify   # repeat verification without appending
```

Only `apply` writes to the server. It runs a separate Rust example that
reads the saved IMAP credential from the encrypted connected database. macOS may ask for
permission for `seed_stalwart` to use the profile key. The helper connects to
127.0.0.1 over TLS, verifies localhost, and uses IMAP APPEND directly in
INBOX. It does not send mail, delete messages or enable Plunder edit access.

Each UTC day has six Message-IDs. The helper skips those already in INBOX.
Moving or deleting a fixture allows a subsequent run to append it again.
If interrupted, check the mailbox before retrying. Earlier batches stay
in place. Search for `[Plunder-YYYYMMDD]` to find a batch.

Verification syncs each profile twice and checks today's subjects, plain
text, unread and starred flags, an HTML alternative, exact CSV attachment
bytes and cached body search. The three Harbor survey messages have
`In-Reply-To` and `References` headers for manual thread testing. The
automated check does not assert conversation grouping in the desktop UI.
Keep fixture flags unchanged until verification completes.

## Troubleshooting

- **Connection refused** — Check `sudo launchctl print system/stalwart` on
  macOS or `systemctl status stalwart.service` on Linux. Verify both listeners.
- **Self-signed or unexpected certificate** — Check the PEM pair and its
  hostname in the WebUI, save and reload. Starting an already running service
  without `--reload-tls` leaves the loaded certificates unchanged.
- **Verifier passes but IMAP fails** — Check that `mkcert -install` ran under
  the same user as setup, the keyring is unlocked and the login is the full
  mailbox address. Use `reauthorize` for an existing connection.


## Test the scripts offline

Run `python3 tests/stalwart_scripts.py`, `python3 tests/stalwart_seed.py` and
`python3 tests/live_profiles.py`.
These tests simulate service control and provider commands. With mkcert
installed, they also generate a temporary CA and certificate pair without
adding the CA to system trust.

## Disposable delivery test on Linux

For M4.3 you can run a separate server without sudo, system trust changes,
an existing profile or a keyring. This harness uses the TOML configuration
of [Stalwart 0.15.5](https://github.com/stalwartlabs/stalwart/releases/tag/v0.15.5).
Use the verified binary for your architecture only for this isolated test.
Keep the native 1.x service and its configuration separate.

From the repository root with Rust, Python 3.9+, OpenSSL and the
[built service](../README.md) at `build/plunderd`, run

```sh
python3 scripts/test-delivery.py /absolute/path/to/stalwart
```

The script starts three TLS listeners on ephemeral IPv4 loopback ports,
creates a temporary CA and two local accounts, and removes the server data
on exit. Stalwart may attempt to download its web admin bundle at startup.
The test does not need that bundle. All mail goes to the disposable recipient.
For SMTP and JMAP it verifies Undo, invalid recipients, one normal delivery
and one interrupted receipt commit per adapter. It compares all four
Message-IDs and subjects in the recipient inbox. SMTP recovery first checks
an empty Sent folder, then a separate client files the exact message there.
JMAP files its own copy. Only the read-only search is retried.

Stalwart 0.15.5 rejects `.invalid` and `.test` for JMAP Identities even
when mailbox login succeeds. The harness hosts the reserved `example.org`
domain internally. Use only provisioned local addresses. For native
read-only profiles the example `.test` addresses above remain suitable.
For sending, check the actual Identity list before configuring a sender.
The advertised JMAP hostname and port must match discovery. Pass the
advertised hostname to `scripts/setup-stalwart-tls.sh` for a native server.
The script verifies that a reused certificate covers both localhost and
the requested name and leaves a mismatched pair intact.

### Benchmark mailbox sessions

Use the disposable Linux harness above with the same Stalwart 0.15.5
binary. This mode appends four synthetic messages directly to the local
mailbox and sends no SMTP mail.

```sh
python3 scripts/test-delivery.py /absolute/path/to/stalwart --benchmark-pool
```

Each `POOL` row measures 12 batches alternating Archive and Move to inbox.
The test compares fresh sessions with reuse for one and four messages per
batch on IMAP and JMAP. It discovers writable destinations before timing,
as a connected account does. IMAP runs first so its initial archive can
create the special-use folder that JMAP discovers.

After timing each protocol, the harness records and replays a macro on all
four messages. It checks the Studio label locally and verifies the read and
starred flags in Archive from a separate IMAP session. It then clears both
flags and returns the messages to Inbox for the next run. Expect a
`MACRO` line for each protocol with four reviewed, archived and restored.
This uses the existing disposable account and needs no extra server setup.

The timer includes the Rust edit path, mailbox checks, connection logging
and encrypted database writes. It excludes process launch, desktop
rendering, keyring access, profile setup and the independent IMAP check
of the Inbox count after each batch. `logins` counts authenticated session
initializations, including JMAP discovery. Compare `median_us` across
several runs on an idle machine. Server latency and authentication cost
vary outside loopback.

#### Reference run

On the Linux cloud workspace with Stalwart 0.15.5 over loopback TLS, the
Rust test profile produced the following results. Times are the median of
three independent run medians. Login counts are per 12 batches, including
the first cold start. Every run checked Inbox counts after every batch.

| Protocol | Messages per batch | Fresh | Pooled | Fresh logins | Pooled logins |
| --- | ---: | ---: | ---: | ---: | ---: |
| IMAP | 1 | 31.6 ms | 25.6 ms | 12 | 1 |
| IMAP | 4 | 85.2 ms | 77.7 ms | 24 | 2 |
| JMAP | 1 | 41.4 ms | 21.7 ms | 12 | 1 |
| JMAP | 4 | 105.5 ms | 80.2 ms | 12 | 1 |

The four-message IMAP batches still spend most of their time on work
other than login. See the [connection log](read-only-alpha.md#mailbox-connection-log)
to compare authentication and operation times on a connected profile.

### Message-ID indexing for Check Sent

On Stalwart 0.15.5 the default email index can find a subject but miss
an exact Message-ID, even after a successful IMAP APPEND. For the disposable
server, [test-delivery.py](../scripts/test-delivery.py) explicitly includes
`email-headers` in `storage.search-index.email.fields` before creating mail.
An explicit list replaces the implicit defaults, so retain the other fields
you need. On existing test installations, check the version-specific settings
and reindex existing mail after a change or use fresh messages. Allow time
for indexing. A missing match leaves delivery uncertain. Never resend to
diagnose an index problem.
