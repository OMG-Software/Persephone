# Security policy

Last updated: 22 December 2026

Persephone is in early development. Its security gates are still open, and it
is not ready for high-risk use. We still want to hear about every security
problem you find.

## Report a vulnerability privately

Use GitHub's private vulnerability reporting:

1. Open the repository's [Security](https://github.com/OMG-Software/Persephone/security)
   tab.
2. Select **Report a vulnerability**, or go directly to
   <https://github.com/OMG-Software/Persephone/security/advisories/new>.
3. Describe the problem. Only you and the project's maintainers can see the
   report.

Do not report a vulnerability in a public issue, pull request or discussion.

The app's **Report abuse** action sends a message report to your own Matrix
homeserver. It does not report a Persephone vulnerability to this project.
For app vulnerabilities, use the private GitHub route above. Draft isolation,
local-search disclosure, ignored-user filtering, room preferences, and the
navigation and inspection tools are part of the app's security scope. See
[Room tools](docs/room-tools.md) for their data boundaries and current
verification status. These features do not close the production security gates.

## Security baseline

Every change to Persephone must keep the [security baseline](docs/security/baseline.md).
It lists each requirement of the App Defense Alliance's DASA specification for
desktop applications, the CASA requirements that apply, their status and
evidence, and the open gaps. It is not a certification, and it does not close
the production security gates.

## What to include

* What is affected: the app, a release download, the release workflow, or the
  website. Give the version, commit or release tag, and the operating system.
* What an attacker can do, and what they need first (for example, a
  malicious homeserver, a malicious contact, a compromised web view, or local
  access).
* Steps to reproduce, or a proof of concept.

Use synthetic accounts and test data only. Do not send real messages, real
keys, passwords, recovery keys or access tokens, yours or anyone else's.

## What is in scope

* The Persephone desktop app: the core, the UI process, the media worker and
  the WebAssembly decoder.
* The release workflow and the published release files, including their
  signatures and checksums.
* The project website.

Report problems in the Matrix Rust SDK, Tauri, a homeserver or another
dependency to that project as well. Tell us if Persephone is affected.

## What happens next

The maintainers reply in the private advisory, work on a fix there, and agree
a disclosure date with you. The fix and the advisory are then published.
Persephone has no bug bounty.

## Supported versions

There is no stable release yet. Fixes go to the `main` branch and to the next
pre-release. Older pre-releases are not fixed.
