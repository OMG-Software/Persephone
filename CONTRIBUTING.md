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

## Security minimum

[docs/casa-requirements.md](docs/casa-requirements.md) sets the security
minimum: the App Defense Alliance CASA specification 2.1.1, on OWASP ASVS
4.0.3. Its [rules for every change](docs/casa-requirements.md#rules-for-every-change)
apply to every change, not only to changes labelled "security". In short:

1. All work meets or exceeds CASA: a change adds no gap and erodes nothing.
   Features, refactors, dependency updates, build and CI changes and
   documentation can all weaken a control.
2. You are responsible for the pull request that you raise, also when an
   agent prepares it for you. Before you open it, check the change against
   the CASA document. In the pull request, name each requirement that the
   change touches by its CASA ID, and say how it still holds, or say why it
   touches none.
3. Do not erode the minimum: no lower status, no weaker or removed evidence,
   no wider or untrue "Not applicable" reason, no new switch, build feature or
   environment variable that turns a control off or loosens it, and no looser
   project rule beyond CASA. If the work needs one of these, ask the owner
   before you raise the pull request.
4. A failure against CASA blocks the change, whatever its severity. Record a
   new gap in the CASA document. While any gap is open, feature work waits;
   a change that closes a gap, and any other change that is not feature work
   and erodes nothing, can go ahead.

## Make a change

* Start from `main`. Keep unrelated changes out of the branch.
* Do not change dependency versions or features as a side effect. A
  dependency update is a change of its own, with its own CASA check (6.1.1 at
  least).
* Add behaviour tests for changed contracts, including rejection and failure
  paths.
* Run the checks that apply to the change, usually `python tools/dev.py check`.
  Report what you actually ran and its result. A crash, a timeout or a check
  that did not run is not a pass.

## Raise a pull request

Use the [pull request template](.github/pull_request_template.md). It has the
headings that [AGENTS.md](AGENTS.md#pull-requests) requires, a "CASA
requirements this touches" section, and the author's checkbox. Tick the box
only when you checked the change before you raised it, it erodes nothing, and
you updated the entry of each affected requirement in the CASA document.

## Review

The author's check comes first. The reviewer's check is a second line of
defence. The reviewer:

* sends back a pull request that does not name its CASA requirements, or
  whose checkbox is not ticked;
* compares the named requirements with the changed files, using the
  [code-area map](docs/casa-requirements.md#code-areas-and-the-requirements-they-touch);
* checks that the evidence named for each touched requirement still exists
  and still passes;
* refuses any erosion that the owner has not approved;
* blocks the change on any failure against CASA, whatever its severity; and
* holds back feature work while a gap in the CASA document is open.

The required CI checks must pass before a pull request merges
([ADR-0051](docs/adr/0051-tier-ci-by-event-and-run-the-full-matrix-in-the-merge-queue.md)).
CI does not run the CASA check, the dependency audit or live homeservers.

## Licence

Persephone is licensed under the GNU General Public License v3.0. See
[LICENSE](LICENSE).
