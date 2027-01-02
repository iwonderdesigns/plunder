# Provider and release readiness

This checklist prepares [M0.5](../MILESTONES.md) for controlled-account testing and distribution. The preview uses the [fake provider](../crates/providers/fake/). The [isolated service alpha](read-only-alpha.md) provides three adapters for controlled testing. Live verification, provider approvals, release identifiers and signing remain open. Keep routine builds and pull requests on fictional fixtures.

## Prepare a controlled test

1. Use dedicated accounts and a recipient mailbox the team controls. Record a synthetic alias, provider type, supported capabilities and who can revoke access. Keep credentials and provider payloads out of Git, CI, screenshots and reports.
2. Prepare synthetic conversations with read and unread messages, multiple folders or labels, an attachment and messages on both sides of the 90-day boundary. Include a second account for isolation checks. In the fake adapter, make the two accounts return an identical remote message ID.
3. Before live testing, verify encrypted storage, recovery, account isolation and safe reading as described in [M2 and M3](../PLAN.md#11-delivery-sequence). Store the profile key through the OS and sign-in credentials in the encrypted database. Where unavailable, offer session-only access or cancellation. Keep provider grants independent of plugin grants.
4. Start with read-only operations. Load the newest headers first and fetch bodies and attachments only on demand. Check offline coverage, reconnect, invalid sync state and access revocation. Remove one account and verify that the other still works.
5. Exercise writes and delivery only in M4 with approved permissions. Test a canceled 10-second countdown, a single confirmed delivery and an interrupted submission. Preserve the draft and reconcile an uncertain outcome before any retry.

## Provider prerequisites

### Gmail API

- Prepare separate test and release registrations. Enable the Gmail API, configure the consent audience and add controlled test users. Use a desktop OAuth client, system browser, loopback callback, one-time state and PKCE. Keep token handling in the service. See Google's [desktop authorization flow](https://developers.google.com/identity/protocols/oauth2/native-app).
- Evaluate `gmail.readonly` for M3, including on-demand body reads. For M4, evaluate `gmail.modify` for mailbox changes and submission. Document why each requested scope is needed, test refusal and require consent for expanded access. Exclude immediate permanent deletion. See [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes) and [submission permissions](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/send).
- Before public rollout, confirm the application owner, verified domains, privacy notice, scope justifications and consent demonstration. Review Google's [restricted scope verification requirements](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) against the actual data flow, especially before adding hosted processing. Track submission and approval separately.

### IMAP and SMTP

- Record the incoming and outgoing host, port, TLS mode, authentication method and permitted sending identities separately. Test discovery and manual configuration, certificate errors and authentication expiry. Require protected connections. See [RFC 8314](https://www.rfc-editor.org/rfc/rfc8314.html).
- For retrieval, test mailbox selection, UID validity changes and polling when push updates are unavailable. For delivery, verify SMTP submission and whether the provider saves a Sent copy. Reconcile before appending another copy. See [IMAP](https://www.rfc-editor.org/rfc/rfc9051.html) and [message submission](https://www.rfc-editor.org/rfc/rfc6409.html).

### JMAP

- Record the session endpoint, account IDs, authorization method and per-account capabilities. Verify mailbox membership, incremental changes, invalid states and on-demand blob access. See [JMAP Core](https://www.rfc-editor.org/rfc/rfc8620.html).
- Check for `urn:ietf:params:jmap:submission` and usable identities before enabling Send. Test a read-only account and explain when submission is unavailable. Verify delivery and Sent membership independently. See [JMAP Mail](https://www.rfc-editor.org/rfc/rfc8621.html).

## Distribution prerequisites

| Area | Current state | Evidence needed before release |
| --- | --- | --- |
| Identity and channels | Plunder is the approved name. The preview uses `plunder.desktop`, `plunder-desktop`, `plunderd`, `plunder` and `plunder-dev`. | Check package and executable collisions, the macOS bundle ID, mailto handler, SDK namespace and domain ownership. Record approved IDs. Test stable, beta and nightly side by side with distinct stores, service sockets, credential namespaces and login entries. |
| Arch Linux and Omarchy | The [release workflow](releasing.md) builds x86-64 and ARM64 packages and checks install and removal on a clean system. | Verify the launcher, icons and update on a real desktop. Choose a maintainer signing key, document trust and rotation and verify the [package signature](https://man.archlinux.org/man/makepkg.8.en) before installation. |
| Apple Silicon | The [release workflow](releasing.md) bundles Qt, builds a DMG and runs its app without Homebrew. Signing and [notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) are written and untested until the secrets are added. | The app signs as `com.iwonderdesigns.plunder.desktop` and the service as `com.iwonderdesigns.plunder.server`. Confirm the signing team. Test first launch and upgrade on a clean Mac. |
| Publication | The repository is public under the [MIT license](../LICENSE). The recovery policy is open. | Review third-party notices and establish a public-facing private reporting route. Resolve backup and password recovery before real-data beta. Keep signing credentials in a separate release workflow. |

For each completed check record the commit, target OS and CPU, relevant tool versions, sanitized result, remaining limitations and a link to the run or artifact. Use [MILESTONES.md](../MILESTONES.md) for progress and [PLAN.md](../PLAN.md#12-distribution-and-maintenance) for the full distribution requirements.
