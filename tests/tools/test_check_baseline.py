"""The security baseline document and its validator (tools/check_baseline.py).
`python tools/dev.py check` runs these tests, so the required checks fail when
the document loses a requirement or names evidence that does not exist."""

import contextlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock

from tools import audit_dependencies, check_baseline


TEXT = check_baseline.BASELINE.read_text(encoding="utf-8")


def without(prefix):
    """The document without the line that starts with `prefix`."""
    lines = TEXT.splitlines(keepends=True)
    kept = [line for line in lines if not line.startswith(prefix)]
    assert len(kept) == len(lines) - 1, prefix
    return "".join(kept)


def changed(old, new):
    assert TEXT.count(old) >= 1, old
    return TEXT.replace(old, new, 1)


class RepositoryBaseline(unittest.TestCase):
    def test_the_baseline_has_no_problem(self):
        """GIVEN docs/security/baseline.md
        WHEN the validator reads it
        THEN it reports no problem."""
        self.assertEqual(check_baseline.problems(TEXT), [])

    def test_the_pinned_specifications_have_89_requirements(self):
        """GIVEN the pinned specifications
        WHEN their requirements are counted
        THEN there are 41 for DASA and 48 for CASA, each different."""
        self.assertEqual(len(set(check_baseline.DASA)), 41)
        self.assertEqual(len(set(check_baseline.CASA)), 48)


class ValidatorRejects(unittest.TestCase):
    def assertProblem(self, text, expected):
        found = check_baseline.problems(text)
        self.assertTrue(any(expected in problem for problem in found), f"{expected!r} not in {found}")

    def test_a_removed_row(self):
        """GIVEN a baseline without one DASA, CASA or LOCAL row
        WHEN it is checked
        THEN the missing ID is reported."""
        for name in ("DASA-1.10.2", "CASA-2.1.1", "CASA-1.3.4", "LOCAL-WEB-3"):
            with self.subTest(name=name):
                self.assertProblem(without(f"| {name} "), f"{name} is there 0 times")

    def test_a_repeated_or_unknown_row(self):
        """GIVEN a baseline with one row twice, or with an ID that does not exist
        WHEN it is checked
        THEN it is reported."""
        row = next(line for line in TEXT.splitlines() if line.startswith("| DASA-4.1.1 "))
        self.assertProblem(changed(row, f"{row}\n{row}"), "DASA-4.1.1 is there 2 times")
        self.assertProblem(changed("| DASA-4.1.1 ", "| DASA-4.1.9 "), "DASA-4.1.9 is not a requirement")

    def test_a_dasa_row_that_is_only_not_selected(self):
        """GIVEN a DASA row moved to the CASA requirements not selected
        WHEN it is checked
        THEN it is reported, because only CASA can be not selected."""
        row = next(line for line in TEXT.splitlines() if line.startswith("| DASA-4.1.1 "))
        text = without("| DASA-4.1.1 ").replace("| CASA-1.1.1 ", f"{row}\n| CASA-1.1.1 ", 1)
        self.assertProblem(text, "DASA-4.1.1 is a DASA or LOCAL row")

    def test_an_invalid_status_or_a_wrong_count(self):
        """GIVEN a row with another status
        WHEN it is checked
        THEN an invalid status and a summary that no longer fits are reported."""
        row = next(line for line in TEXT.splitlines() if line.startswith("| DASA-2.1.4 "))
        status = check_baseline.cells(row)[3]
        other = "PASS" if status == "FAIL" else "FAIL"
        self.assertProblem(changed(row, row.replace(f"| {status} |", "| Met |")), "DASA-2.1.4 has the status 'Met'")
        self.assertProblem(changed(row, row.replace(f"| {status} |", f"| {other} |")), "the summary for DASA")

    def test_an_unknown_status_without_what_is_missing(self):
        """GIVEN an UNKNOWN row that does not say what is missing
        WHEN it is checked
        THEN it is reported."""
        row = next(line for line in TEXT.splitlines() if line.startswith("| DASA-1.2.3 "))
        self.assertProblem(changed(row, row.replace("Missing:", "Later:")), "does not say what is missing")

    def test_evidence_that_does_not_exist(self):
        """GIVEN evidence that names a removed file, test or link
        WHEN it is checked
        THEN it is reported."""
        self.assertProblem(changed("`crates/core/src/links.rs`", "`crates/core/src/gone.rs`"), "no such path")
        self.assertProblem(changed("`given_wrong_entries_then_the_wait_doubles`", "`given_a_removed_test_then_gone`"), "has no given_a_removed_test_then_gone")
        self.assertProblem(changed("'no source uses raw HTML insertion'", "'a removed title'"), "has no test 'a removed title'")
        self.assertProblem(changed("](../evidence/sign-out.md)", "](../evidence/gone.md)"), "broken link")

    def test_known_program_gaps_of_a_requirement_that_does_not_fail(self):
        """GIVEN a known program gap for a requirement whose status is not FAIL
        WHEN it is checked
        THEN it is reported: the list cannot hide a regression."""
        self.assertProblem(changed("| DASA-3.1.2 | no stack canary |", "| DASA-3.1.1 | no stack canary |"), "DASA-3.1.1 has known program gaps")


class AdvisoryAssessment(unittest.TestCase):
    REPORT = {"packages": [{"name": "a", "version": "1.0.0", "advisories": [
        {"id": "RUSTSEC-2026-0001"},
        {"id": "RUSTSEC-2026-0002", "withdrawn": None},
        {"id": "RUSTSEC-2026-0003", "withdrawn": "2026-01-01T00:00:00Z"},
    ]}]}

    def test_only_a_new_advisory_is_reported(self):
        """GIVEN an assessed, a new and a withdrawn advisory
        WHEN the audit compares them with the baseline
        THEN only the new one is reported."""
        self.assertEqual(
            audit_dependencies.unassessed(self.REPORT, {("RUSTSEC-2026-0001", "a", "1.0.0")}),
            ["RUSTSEC-2026-0002 (a 1.0.0)"],
        )

    def test_an_assessment_does_not_cover_another_version(self):
        """GIVEN an assessment of another version of the package
        WHEN the audit compares the report with the baseline
        THEN the advisory is reported."""
        known = {("RUSTSEC-2026-0001", "a", "0.9.0"), ("RUSTSEC-2026-0002", "a", "1.0.0")}
        self.assertEqual(audit_dependencies.unassessed(self.REPORT, known), ["RUSTSEC-2026-0001 (a 1.0.0)"])

    def test_the_audited_root_supplies_the_assessments(self):
        """GIVEN another checkout with one assessment, all of them, or no
        baseline
        WHEN the audit of that checkout requires assessments
        THEN that checkout's baseline decides, and a missing one is an error."""
        report = {**self.REPORT, "status": "complete", "queried_package_versions": 1, "advisory_count": 3,
                  "query_batches": 1, "scope": {"registry_package_versions": 1}}
        first, second = (f"| RUSTSEC-2026-000{number} | `a` 1.0.0 | Assessed. |\n" for number in (1, 2))
        for rows, expected in ((first, 1), (first + second, 0), (None, 2)):
            with self.subTest(expected=expected), tempfile.TemporaryDirectory() as name:
                root = Path(name)
                if rows is not None:
                    (root / "docs/security").mkdir(parents=True)
                    (root / "docs/security/baseline.md").write_text(f"## Known advisories\n\n{rows}", encoding="utf-8")
                arguments = ["audit", "--root", name, "--output", str(root / "out.json"), "--require-assessed"]
                with (
                    mock.patch("sys.argv", arguments),
                    mock.patch.object(audit_dependencies, "run", return_value=report),
                    contextlib.redirect_stdout(io.StringIO()),
                    contextlib.redirect_stderr(io.StringIO()),
                ):
                    self.assertEqual(audit_dependencies.main(), expected)

    def test_an_advisory_without_an_assessment_is_not_known(self):
        """GIVEN an advisory row with an empty assessment
        WHEN the known advisories are read
        THEN it is not one of them."""
        known = check_baseline.known_advisories(TEXT)
        row = ("RUSTSEC-2024-0388", "derivative", "2.2.0")
        self.assertIn(row, known)
        text = changed("| RUSTSEC-2024-0388 | `derivative` 2.2.0 | Unmaintained; no known fault. |", "| RUSTSEC-2024-0388 | `derivative` 2.2.0 | |")
        self.assertEqual(known - check_baseline.known_advisories(text), {row})


if __name__ == "__main__":
    unittest.main()
