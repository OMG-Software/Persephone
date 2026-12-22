#!/usr/bin/env python3
"""Check the exploit mitigations of Persephone's release programs (DASA).

Reads the headers of the first-party ELF, PE and Mach-O programs in a folder
and reports, for each DASA requirement, the programs that do not meet it. It
runs nothing from the folder and needs only the standard library.

The baseline (docs/security/baseline.md, "Known program gaps") decides the exit
status. A program that lacks a mitigation and is not listed there for that
mitigation and that build is a regression, and the run fails. A build is a
package type and an architecture, such as "deb arm64"; the architecture comes
from the program itself. A listed program is a known gap: it is printed and does
not fail the run. A listed program that passes is printed too, so that the list
can be made shorter.

Exit status: 0 no regression, 1 regression, 2 the check could not run.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import posixpath
import re
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools import check_baseline  # noqa: E402


# The first-party programs of each bundle. The Windows screen helper
# (ADR-0067) has no counterpart on the other platforms.
PROGRAMS = {
    "linux": ("persephone", "persephone-ui", "persephone-media-worker", "persephone-call-worker"),
    "macos": ("persephone", "persephone-ui", "persephone-media-worker", "persephone-call-worker"),
    "windows": (
        "persephone.exe",
        "persephone-ui.exe",
        "persephone-media-worker.exe",
        "persephone-call-worker.exe",
        "persephone-screen-helper.exe",
    ),
}

# The package types that are checked on each platform. On Windows and macOS the
# programs are checked once, before they are signed and packed.
PACKAGES = {"linux": ("deb", "rpm", "appimage"), "macos": ("app",), "windows": ("exe",)}

# The requirements this tool measures on each platform. Library paths
# (DASA-1.5.2) are one part of that requirement on Linux and macOS.
MEASURED = {
    "linux": ("DASA-1.5.2", "DASA-4.1.1", "DASA-4.1.2", "DASA-4.1.3"),
    "macos": ("DASA-1.5.2", "DASA-3.1.1", "DASA-3.1.2"),
    "windows": ("DASA-2.1.1", "DASA-2.1.2", "DASA-2.1.3", "DASA-2.1.4"),
}


# For each architecture in a program: each requirement and what is missing.
Problems = dict[str, dict[str, list[str]]]


class Malformed(Exception):
    """The file is not a program this tool can read."""


def unpack(form: str, data: bytes, offset: int) -> tuple[int, ...]:
    if offset < 0 or offset + struct.calcsize(form) > len(data):
        raise Malformed("a header points outside the file")
    return struct.unpack_from(form, data, offset)


def c_string(data: bytes, offset: int) -> str:
    end = data.find(b"\0", offset)
    if offset < 0 or offset >= len(data) or end < 0:
        raise Malformed("a string points outside the file")
    return data[offset:end].decode("utf-8", "replace")


def unsafe_library_path(path: str) -> bool:
    """A search path is safe when it is a system folder, or a folder inside
    the bundle named from the program's own place."""
    origin, _, rest = path.partition("/")
    if origin in ("$ORIGIN", "${ORIGIN}", "@executable_path", "@loader_path"):
        # Each program is one folder below its bundle's root (usr/bin,
        # Contents/MacOS), so a path may go up once and no more.
        # "./" keeps a rest that starts with a slash relative: normpath would
        # drop the ".." of an absolute path.
        return posixpath.normpath(f"./{rest}").split("/")[:2] == ["..", ".."]
    return re.match(r"/(usr/)?lib(32|64)?(/|$)|/System/Library(/|$)", posixpath.normpath(path)) is None


def elf(data: bytes) -> Problems:
    """The problems of one 64-bit little-endian ELF program."""
    if data[:6] != b"\x7fELF\x02\x01":
        raise Malformed("not a 64-bit little-endian ELF file")
    kind, machine = unpack("<HH", data, 16)
    table, = unpack("<Q", data, 32)
    size, count = unpack("<HH", data, 54)
    segments = [unpack("<IIQQQQQQ", data, table + index * size) for index in range(count)]

    def file_offset(address: int) -> int:
        for segment, _, offset, start, _, in_file, _, _ in segments:
            if segment == 1 and start <= address < start + in_file:
                return offset + address - start
        raise Malformed("an address is in no loaded segment")

    dynamic: list[tuple[int, int]] = []
    for segment, _, offset, _, _, in_file, _, _ in segments:
        if segment == 2:
            for at in range(offset, offset + in_file, 16):
                tag, value = unpack("<qQ", data, at)
                if tag == 0:
                    break
                dynamic.append((tag, value))
    entries = dict(dynamic)
    strings, names = 0, set()
    if 5 in entries and 10 in entries:
        strings = file_offset(entries[5])
        names = set(data[strings : strings + entries[10]].split(b"\0"))

    problems: dict[str, list[str]] = {name: [] for name in MEASURED["linux"]}
    if kind != 3 or not any(segment[0] == 3 for segment in segments):
        problems["DASA-4.1.1"].append("not a position-independent executable")
    stack = [segment for segment in segments if segment[0] == 0x6474E551]
    if not stack or stack[0][1] & 1:
        problems["DASA-4.1.1"].append("executable stack")
    if not any(segment[0] == 0x6474E552 for segment in segments):
        problems["DASA-4.1.2"].append("no RELRO")
    # DT_BIND_NOW, DF_BIND_NOW or DF_1_NOW.
    if not (24 in entries or entries.get(30, 0) & 8 or entries.get(0x6FFFFFFB, 0) & 1):
        problems["DASA-4.1.2"].append("no BIND_NOW, so RELRO is partial")
    if b"__stack_chk_fail" not in names:
        problems["DASA-4.1.2"].append("no stack canary")
    if not any(name.startswith(b"__") and name.endswith(b"_chk") for name in names):
        problems["DASA-4.1.3"].append("no fortified function")
    for tag, value in dynamic:
        if tag in (15, 29):  # DT_RPATH, DT_RUNPATH
            for path in c_string(data, strings + value).split(":"):
                if unsafe_library_path(path):
                    problems["DASA-1.5.2"].append(f"library search path {path!r}")
    return {{62: "x64", 183: "arm64"}.get(machine, hex(machine)): problems}


def pe(data: bytes) -> Problems:
    """The problems of one PE program."""
    header, = unpack("<I", data, 60)
    if data[:2] != b"MZ" or data[header : header + 4] != b"PE\0\0":
        raise Malformed("not a PE file")
    machine, sections = unpack("<HH", data, header + 4)
    optional_size, = unpack("<H", data, header + 20)
    optional = header + 24
    magic, = unpack("<H", data, optional)
    flags, = unpack("<H", data, optional + 70)
    arch = {0x8664: "x64", 0xAA64: "arm64"}.get(machine, hex(machine))
    problems: dict[str, list[str]] = {name: [] for name in MEASURED["windows"]}
    if magic != 0x20B or machine not in (0x8664, 0xAA64):
        problems["DASA-2.1.4"].append("not a 64-bit program")
        return {arch: problems}
    if not flags & 0x40:
        problems["DASA-2.1.1"].append("no DYNAMICBASE (ASLR)")
    if not flags & 0x100:
        problems["DASA-2.1.1"].append("no NXCOMPAT (DEP)")
    if not flags & 0x20:
        problems["DASA-2.1.3"].append("no HIGHENTROPYVA")

    # Control Flow Guard needs the header flag and an instrumented image with
    # a function table: the load configuration's GuardFlags has both bits.
    guard = 0
    directories, = unpack("<I", data, optional + 108)
    if directories > 10:
        address, _ = unpack("<II", data, optional + 112 + 10 * 8)
        for index in range(sections if address else 0):
            at = optional + optional_size + index * 40
            virtual_size, virtual, raw_size, raw = unpack("<IIII", data, at + 8)
            if virtual <= address < virtual + max(virtual_size, raw_size):
                config = raw + address - virtual
                if unpack("<I", data, config)[0] >= 148:
                    guard, = unpack("<I", data, config + 144)
    if not flags & 0x4000 or guard & 0x500 != 0x500:
        problems["DASA-2.1.2"].append("no Control Flow Guard")
    return {arch: problems}


def macho(data: bytes) -> Problems:
    """The problems of every architecture in one Mach-O program."""
    result: Problems = {}
    if data[:4] == b"\xca\xfe\xba\xbe":
        count, = unpack(">I", data, 4)
        slices = []
        for index in range(count):
            _, _, offset, size, _ = unpack(">IIIII", data, 8 + index * 20)
            slices.append(data[offset : offset + size])
        if not slices:
            raise Malformed("a universal file without programs")
    else:
        slices = [data]
    for part in slices:
        magic, cpu, _, kind, commands, _, flags, _ = unpack("<IiiIIIII", part, 0)
        if magic != 0xFEEDFACF:
            raise Malformed("not a 64-bit Mach-O program")
        problems: dict[str, list[str]] = {name: [] for name in MEASURED["macos"]}
        arch = {0x01000007: "x64", 0x0100000C: "arm64"}.get(cpu, hex(cpu))
        if arch in result:
            # Two subtypes of one architecture: the second would hide the first.
            raise Malformed(f"more than one {arch} program in a universal file")
        result[arch] = problems
        if kind != 2 or not flags & 0x200000:
            problems["DASA-3.1.1"].append("not a position-independent executable")
        names: set[bytes] = set()
        at = 32
        for _ in range(commands):
            command, size = unpack("<II", part, at)
            if size < 8:
                raise Malformed("a load command is too short")
            if command == 2:  # LC_SYMTAB
                _, _, offset, length = unpack("<IIII", part, at + 8)
                names = set(part[offset : offset + length].split(b"\0"))
            elif command == 0x8000001C:  # LC_RPATH
                path = c_string(part, at + unpack("<I", part, at + 8)[0])
                if unsafe_library_path(path):
                    problems["DASA-1.5.2"].append(f"library search path {path!r}")
            at += size
        if b"___stack_chk_fail" not in names:
            problems["DASA-3.1.2"].append("no stack canary")
    return result


READERS = {"linux": elf, "macos": macho, "windows": pe}


def check(folder: Path, platform: str, package: str) -> Problems:
    """For each build, each measured requirement and the problems of the
    programs under `folder`. Every first-party program must be there exactly
    once, with the same architectures as the others."""
    result: Problems = {}
    for program in PROGRAMS[platform]:
        found = [path for path in folder.rglob(program) if path.is_file() and not path.is_symlink()]
        if len(found) != 1:
            raise Malformed(f"{program} found {len(found)} times under {folder}")
        try:
            measured = READERS[platform](found[0].read_bytes())
        except Malformed as error:
            raise Malformed(f"{program}: {error}") from error
        builds = {f"{package} {arch}": problems for arch, problems in measured.items()}
        if not result:
            result = {build: {name: [] for name in MEASURED[platform]} for build in builds}
        if set(builds) != set(result):
            raise Malformed(f"{program} is for {sorted(builds)}, not {sorted(result)}")
        for build, problems in builds.items():
            for requirement, texts in problems.items():
                result[build][requirement] += [f"{program}: {text}" for text in texts]
    return result


def verdict(result: Problems, known: dict[tuple[str, str], set[tuple[str, str]]]) -> tuple[list[str], list[str]]:
    """The report lines, and the regressions: problems of programs that the
    baseline does not list for that requirement, mitigation and build."""
    lines, regressions = [], []
    for build, requirements in result.items():
        for requirement, problems in requirements.items():
            failing = set()
            for problem in problems:
                name, _, missing = problem.partition(": ")
                program = name.removesuffix(".exe")
                failing.add((program, missing))
                accepted = (program, build) in known.get((requirement, missing), set())
                lines.append(f"{'known' if accepted else 'ERROR'} {requirement} {build}: {problem}")
                if not accepted:
                    regressions.append(f"{requirement} ({build}, {program}: {missing})")
            if not problems:
                lines.append(f"ok    {requirement} {build}")
            for (listed, missing), programs in known.items():
                for program, listed_build in sorted(programs):
                    if (listed, listed_build) == (requirement, build) and (program, missing) not in failing:
                        lines.append(f"note  {requirement} {build}: {program} no longer has '{missing}'; remove this known gap")
    return lines, regressions


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--platform", choices=sorted(PROGRAMS), required=True)
    parser.add_argument("--package", choices=[package for packages in PACKAGES.values() for package in packages], help="package type the programs come from; needed on Linux")
    parser.add_argument("folder", type=Path, help="folder that holds the first-party programs")
    args = parser.parse_args()
    packages = PACKAGES[args.platform]
    package = args.package or (packages[0] if len(packages) == 1 else None)
    if package not in packages:
        parser.error(f"--platform {args.platform} needs --package {' or '.join(packages)}")
    try:
        known = check_baseline.known_gaps(check_baseline.BASELINE.read_text(encoding="utf-8"))
        result = check(args.folder, args.platform, package)
    except (OSError, Malformed) as error:
        print(f"The binary check could not run: {error}", file=sys.stderr)
        return 2
    lines, regressions = verdict(result, known)
    print("\n".join(lines))
    if regressions:
        print(f"Security baseline regression: {', '.join(regressions)}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
