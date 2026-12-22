<!--
Keep this brief. See AGENTS.md ("Pull requests") and CONTRIBUTING.md.
Use None where a section has nothing to say.
-->

## Summary

## What changed

## Why it changed

## Security baseline

<!--
The report of the gate in AGENTS.md ("Security baseline gate"). Name each
requirement in docs/security/baseline.md that this change affects, with its
status before and after and the evidence. If a standard is not affected, say
why. A pull request without this report is sent back.
-->

```text
Security baseline: PASS | BLOCKED | INCOMPLETE
CASA affected:
DASA affected:
LOCAL affected:
Checks run:
Not verified:
Existing gaps:
```

## Tests

### Updated

### New

## Author's check

- [ ] Before I raised this pull request, I did the security baseline gate on
      the full diff. No PASS becomes FAIL or UNKNOWN, no FAIL gets worse, and
      new functionality meets the requirements that apply. No named evidence
      or CI check is removed or weakened, no "N/A" or "not selected" reason
      becomes wider or untrue, no switch, build feature or environment
      variable turns a control off or loosens it, and no stricter project rule
      is loosened. I updated the row of each affected requirement in
      `docs/security/baseline.md`.
