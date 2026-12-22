#!/usr/bin/env python3
"""Check the security baseline document, docs/security/baseline.md.

It has all 41 DASA rows, each of the 48 CASA requirements exactly once
(selected or not selected), the LOCAL rows, a valid status in each row, correct
summary counts, and evidence that exists: each repository path named in it, and
each test named after a path. It does not judge whether the evidence is enough.

Exit status: 0 no problem, 1 at least one problem.
"""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass
from itertools import product
from pathlib import Path
import re
import sys


ROOT = Path(__file__).resolve().parents[1]
BASELINE = ROOT / "docs/security/baseline.md"
STATUSES = ("PASS", "FAIL", "UNKNOWN", "N/A")
COLUMNS = 7


def numbered(standard: str, sections: dict[str, int]) -> list[str]:
    return [f"{standard}-{section}.{item}" for section, count in sections.items() for item in range(1, count + 1)]


# The requirements of ASA-WG v2.2.0 (63be51be), as counts for each section.
DASA = numbered("DASA", {
    "1.1": 3, "1.2": 4, "1.3": 3, "1.4": 4, "1.5": 2, "1.6": 3, "1.7": 2, "1.8": 2, "1.9": 1, "1.10": 2,
    "2.1": 4, "2.2": 1, "2.3": 1, "3.1": 2, "3.2": 1, "3.3": 2, "4.1": 3, "4.2": 1,
})
CASA = numbered("CASA", {
    "1.1": 3, "1.2": 1, "1.3": 4, "2.1": 1, "2.2": 3, "2.3": 4, "2.4": 1, "3.1": 6, "3.2": 2, "3.3": 1,
    "4.1": 4, "5.1": 10, "5.2": 1, "6.1": 1, "6.2": 1, "6.3": 1, "6.4": 1, "6.5": 1, "6.6": 1, "6.7": 1,
})
LOCAL = [f"LOCAL-WEB-{item}" for item in range(1, 7)] + [f"LOCAL-CORE-{item}" for item in range(1, 4)]

ID = re.compile(r"(?:DASA|CASA|LOCAL)-[\w.-]+")
CELL = re.compile(r"(?<!\\)\|")
CODE = re.compile(r"`([^`]+)`")
TEST = re.compile(r"[a-z0-9]+(?:_[a-z0-9]+){2,}")
# A frontend test is named by its title: `file.mjs` 'title'.
TITLE = re.compile(r"`([^`]+\.mjs)` '([^']+)'")
PATH = re.compile(r"(?:crates|src-tauri|frontend|tests|tools|docs|site|third_party|\.github)/[\w./-]*")
LINK = re.compile(r"\]\((?!https?://|#)([^)#]+)(?:#[^)]*)?\)")


@dataclass(frozen=True)
class Row:
    """One requirement row of a status table."""

    id: str
    status: str
    cells: tuple[str, ...]


def sections(text: str) -> dict[str, list[str]]:
    """The lines under each second-level heading."""
    found: dict[str, list[str]] = {}
    name = ""
    for line in text.splitlines():
        if line.startswith("## "):
            name = line[3:].strip()
        found.setdefault(name, []).append(line)
    return found


def cells(line: str) -> tuple[str, ...]:
    return tuple(cell.strip() for cell in CELL.split(line.strip())[1:-1])


def read(text: str) -> tuple[list[Row], list[str]]:
    """The requirement rows, and the IDs of the CASA requirements not selected."""
    rows, others = [], []
    for name, lines in sections(text).items():
        for line in lines:
            if not line.startswith("| "):
                continue
            values = cells(line)
            match = ID.match(values[0]) if values else None
            if match is None:
                continue
            if name == "CASA requirements not selected":
                others.append(match.group())
            elif name in ("DASA requirements", "Selected CASA requirements", "Local controls"):
                rows.append(Row(values[0], values[3] if len(values) > 3 else "", values))
    return rows, others


def known_gaps(text: str) -> dict[tuple[str, str], set[tuple[str, str]]]:
    """The programs, each with a build such as "deb arm64", that are known to
    lack each mitigation of a requirement."""
    gaps: dict[tuple[str, str], set[tuple[str, str]]] = {}
    for row in (cells(line) for line in sections(text).get("Known program gaps", [])):
        if len(row) == 4 and ID.fullmatch(row[0]):
            gaps.setdefault((row[0], row[1]), set()).update(product(row[2].split(", "), row[3].split(", ")))
    return gaps


def known_advisories(text: str) -> set[tuple[str, str, str]]:
    """The advisory, component and version of each assessment. An assessment
    says nothing about another version."""
    found = set()
    for row in (cells(line) for line in sections(text).get("Known advisories", [])):
        component = re.fullmatch(r"`([^`]+)` (\S+)", row[1]) if len(row) == 3 and row[2] else None
        if component and re.fullmatch(r"(?:RUSTSEC|GHSA|CVE)-[\w-]+", row[0]):
            found.add((row[0], component[1], component[2]))
    return found


def id_problems(rows: list[Row], others: list[str]) -> list[str]:
    problems = []
    found = Counter([row.id for row in rows] + others)
    expected = set(DASA + CASA + LOCAL)
    for name in DASA + CASA + LOCAL:
        if found[name] != 1:
            problems.append(f"{name} is there {found[name]} times, not once")
    problems += [f"{name} is not a requirement of the baseline" for name in found if name not in expected]
    problems += [f"{name} is a DASA or LOCAL row and cannot be 'not selected'" for name in others if not name.startswith("CASA-")]
    return problems


def row_problems(rows: list[Row]) -> list[str]:
    problems = []
    for row in rows:
        if len(row.cells) != COLUMNS or not all(row.cells):
            problems.append(f"{row.id} does not have {COLUMNS} filled columns")
        if row.status not in STATUSES:
            problems.append(f"{row.id} has the status {row.status!r}, not one of {', '.join(STATUSES)}")
        if row.status == "UNKNOWN" and len(row.cells) > 4 and "Missing:" not in row.cells[4]:
            problems.append(f"{row.id} is UNKNOWN but does not say what is missing")
    return problems


def known_gap_problems(text: str, rows: list[Row]) -> list[str]:
    status = {row.id: row.status for row in rows}
    return [
        f"{name} has known program gaps but the status {status.get(name)}, not FAIL"
        for name, _ in known_gaps(text)
        if status.get(name) != "FAIL"
    ]


def summary_problems(text: str, rows: list[Row]) -> list[str]:
    problems = []
    table = {values[0]: values[1:] for line in sections(text).get("Summary", []) if (values := cells(line))}
    for label, prefix in (("DASA", "DASA-"), ("CASA (selected)", "CASA-"), ("LOCAL", "LOCAL-")):
        counts = Counter(row.status for row in rows if row.id.startswith(prefix))
        expected = tuple(str(counts[status]) for status in STATUSES) + (str(sum(counts.values())),)
        if table.get(label) != expected:
            problems.append(f"the summary for {label} is {table.get(label)}, but the rows give {expected}")
    return problems


def evidence_problems(text: str, root: Path) -> list[str]:
    """Paths that do not exist, and tests that are not in the file named
    before them in the same table cell or paragraph."""
    problems = []
    for block in (part for line in text.splitlines() for part in CELL.split(line)):
        source = None
        for code in CODE.findall(block):
            if PATH.fullmatch(code):
                source = root / code
                if not source.exists():
                    problems.append(f"no such path: {code}")
                    source = None
            elif TEST.fullmatch(code) and source is not None and source.is_file():
                if re.search(rf"\b{re.escape(code)}\b", source.read_text(encoding="utf-8")) is None:
                    problems.append(f"{source.relative_to(root).as_posix()} has no {code}")
        for path, title in TITLE.findall(block):
            if (root / path).is_file() and title not in (root / path).read_text(encoding="utf-8"):
                problems.append(f"{path} has no test {title!r}")
    folder = root / "docs/security"
    problems += [f"broken link: {link}" for link in LINK.findall(text) if not (folder / link).exists()]
    return problems


def problems(text: str, root: Path = ROOT) -> list[str]:
    rows, others = read(text)
    return [
        *id_problems(rows, others),
        *row_problems(rows),
        *known_gap_problems(text, rows),
        *summary_problems(text, rows),
        *evidence_problems(text, root),
    ]


def main() -> int:
    text = BASELINE.read_text(encoding="utf-8")
    found = problems(text)
    for problem in found:
        print(f"error: {problem}", file=sys.stderr)
    rows, others = read(text)
    counts = Counter(row.status for row in rows)
    print(f"Security baseline: {len(rows)} rows ({', '.join(f'{counts[s]} {s}' for s in STATUSES)}), "
          f"{len(others)} CASA requirements not selected, {len(found)} problems")
    return 1 if found else 0


if __name__ == "__main__":
    raise SystemExit(main())
