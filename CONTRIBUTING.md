# Contributing to Persephone

Last updated: 21 December 2026

Persephone is in early development. Its security gates are open, and it is
not ready for high-risk use. This guide tells contributors, human or agent,
how to make a change and how changes are reviewed.

## Before you start

* Report a vulnerability privately, as [SECURITY.md](SECURITY.md) describes.
  Do not report it in an issue, a pull request or a discussion.
* Read [AGENTS.md](AGENTS.md). Its rules apply to every contributor, not only
  to agents: the first-release scope, the architecture and security
  constraints, and the build and verification steps. The nearest child
  `AGENTS.md` adds rules for its area.
* Use [docs/development.md](docs/development.md) for commands and the
  [ADR index](docs/adr/index.md) for decisions. A new architecture decision
  needs an ADR, and a proposed ADR needs the owner's approval.
* Use synthetic accounts and data only. Keep secrets, real chat data and
  unredacted logs out of commits; use the ignored `.local/` folder for them.

## Security baseline

[docs/security/baseline.md](docs/security/baseline.md) sets the security
minimum: the App Defense Alliance's DASA requirements for desktop
applications, the CASA requirements that apply to Persephone, and our own
`LOCAL-*` controls. Its [rules](docs/security/baseline.md#rules-for-every-change)
apply to every change, not only to changes labelled "security". The steps are
the [security baseline gate](AGENTS.md#security-baseline-gate). In short:

1. A change is blocked if a PASS becomes FAIL or UNKNOWN, if a FAIL gets
   worse, or if new functionality does not meet a requirement that applies.
   Severity does not matter.
2. You are responsible for the pull request that you raise, also when an
   agent prepares it for you. Do the gate before you open it, and put its
   report in the pull request.
3. Do not erode the baseline: no lower status, no weaker or removed evidence
   or CI check, no wider or untrue "N/A" or "not selected" reason, no new
   switch, build feature or environment variable that turns a control off or
   loosens it, and no looser project rule. If the work needs one of these, ask
   the owner before you raise the pull request.
4. Record a new gap in the baseline. While G1, G2, G3 or G4 is open, feature
   work waits. The other gaps must not get worse, but do not hold features.

## Make a change

* Start from `main`. Keep unrelated changes out of the branch.
* Do not change dependency versions or features as a side effect. A
  dependency update is a change of its own, with its own gate (DASA-1.5.1 at
  least).
* Add behaviour tests for changed contracts, including rejection and failure
  paths.
* Run the checks that apply to the change, usually `python tools/dev.py check`.
  Report what you actually ran and its result. A crash, a timeout or a check
  that did not run is not a pass.

## Raise a pull request

Use the [pull request template](.github/pull_request_template.md). It has the
headings that [AGENTS.md](AGENTS.md#pull-requests) requires, a "Security
baseline" section for the gate's report, and the author's checkbox. Tick the box
only when you checked the change before you raised it, it erodes nothing, and
you updated the row of each affected requirement in the baseline.

## Review

The author's check comes first. The reviewer's check is a second line of
defence. The reviewer:

* sends back a pull request without the gate's report, or
  whose checkbox is not ticked;
* compares the named requirements with the changed files, using the
  "Affected by" column of the baseline;
* checks that the evidence named for each touched requirement still exists
  and still passes;
* refuses any erosion that the owner has not approved;
* blocks the change on any regression, whatever its severity; and
* holds back feature work while G1, G2, G3 or G4 is open.

The required CI checks must pass before a pull request merges
([ADR-0051](docs/adr/0051-tier-ci-by-event-and-run-the-full-matrix-in-the-merge-queue.md)).
They check that the baseline is complete and that its evidence exists, not
that a change keeps it. `security.yml` scans for secrets and for known
vulnerabilities. CI does not run live homeservers.

## Licence

Persephone is licensed under the GNU General Public License v3.0. See
[LICENSE](LICENSE).
