# Reporting a security issue

**Contact the Plunder maintainer privately or contact the person who invited you to the repository.** Use an existing private conversation. If the person who invited you needs to introduce you to the maintainer, ask for that introduction before sharing sensitive details.

Keep the report out of repository issues, pull requests, discussions and CI logs. This applies while the repository is private too.

## What to include

- The affected commit or build, operating system and architecture.
- What you expected to stay protected, what happened, and which account, permission or setting was involved.
- The smallest reproduction you can provide using fictional data and a test profile you control.
- Whether the behavior persists after restart and any safe workaround you have found.

Omit real mail, addresses, secrets, private keys, tokens, unredacted logs and database files. If a problem involves private data, describe the kind of data and who could see it. Stop testing if reproducing the problem would affect another person or account.

## Maintainer response

Confirm receipt privately, limit access to the people working on the report and agree on a private follow-up channel. Reproduce with synthetic fixtures, assess affected builds and verify the fix before sharing a redacted summary. Coordinate disclosure with the reporter.

Use the [bug report template](.github/ISSUE_TEMPLATE/bug_report.md) for ordinary defects that have no security implications.
