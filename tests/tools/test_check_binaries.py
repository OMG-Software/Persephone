"""The program checker (tools/check_binaries.py), on small made-up headers."""

from pathlib import Path
import struct
import tempfile
import unittest

from tools import check_baseline, check_binaries


def elf(pie=True, stack=6, relro=True, now=True, names=("__stack_chk_fail", "__memcpy_chk"), runpath=None, machine=62):
    """A 64-bit ELF header with program headers, a dynamic table and strings."""
    strings = b"\0" + b"".join(name.encode() + b"\0" for name in names)
    path_at = len(strings)
    if runpath is not None:
        strings += runpath.encode() + b"\0"
    dynamic = [(5, 0x400), (10, len(strings))]
    dynamic += [(30, 8)] if now else []
    dynamic += [(29, path_at)] if runpath is not None else []
    table = b"".join(struct.pack("<qQ", *entry) for entry in [*dynamic, (0, 0)])
    size = 0x400 + len(strings)
    segments = [(1, 5, 0, 0, 0, size, size, 1), (2, 6, 0x300, 0x300, 0, len(table), len(table), 8), (0x6474E551, stack, 0, 0, 0, 0, 0, 1)]
    segments += [(3, 4, 0, 0, 0, 0, 0, 1)] if pie else []
    segments += [(0x6474E552, 4, 0, 0, 0, 0, 0, 1)] if relro else []
    header = b"\x7fELF\x02\x01" + bytes(10) + struct.pack("<HHIQQQIHHHHHH", 3 if pie else 2, machine, 1, 0, 64, 0, 0, 64, 56, len(segments), 0, 0, 0)
    body = header + b"".join(struct.pack("<IIQQQQQQ", *segment) for segment in segments)
    return body.ljust(0x300, b"\0") + table.ljust(0x100, b"\0") + strings


def pe(flags=0x40 | 0x20 | 0x100 | 0x4000, guard=0x500, machine=0x8664, magic=0x20B):
    """A PE header with one section that holds the load configuration."""
    optional = bytearray(240)
    struct.pack_into("<H", optional, 0, magic)
    struct.pack_into("<H", optional, 70, flags)
    struct.pack_into("<I", optional, 108, 16)
    struct.pack_into("<II", optional, 112 + 80, 0x1000, 320)
    config = bytearray(320)
    struct.pack_into("<I", config, 0, 320)
    struct.pack_into("<I", config, 144, guard)
    section = b".rdata\0\0" + struct.pack("<IIII", 320, 0x1000, 320, 0x200) + bytes(16)
    head = b"MZ" + bytes(58) + struct.pack("<I", 64) + b"PE\0\0" + struct.pack("<HHIIIHH", machine, 1, 0, 0, 0, 240, 2)
    return (head + bytes(optional) + section).ljust(0x200, b"\0") + bytes(config)


def macho(pie=True, names=("___stack_chk_fail",), rpath=None, cpu=0x0100000C):
    strings = b"\0" + b"".join(name.encode() + b"\0" for name in names)
    commands = [struct.pack("<IIIIII", 2, 24, 0, 0, 0x200, len(strings))]
    if rpath is not None:
        text = (rpath.encode() + b"\0").ljust(52, b"\0")
        commands.append(struct.pack("<III", 0x8000001C, 64, 12) + text)
    body = b"".join(commands)
    header = struct.pack("<IiiIIIII", 0xFEEDFACF, cpu, 0, 2, len(commands), len(body), 0x200000 if pie else 0, 0)
    return (header + body).ljust(0x200, b"\0") + strings


def universal(*slices):
    """A universal file: for each slice its CPU type, CPU subtype and program."""
    head, body = struct.pack(">II", 0xCAFEBABE, len(slices)), b""
    for cpu, subtype, data in slices:
        head += struct.pack(">IIIII", cpu, subtype, 0x200 + len(body), len(data), 0)
        body += data
    return head.ljust(0x200, b"\0") + body


def failing(problems):
    return {name for build in problems.values() for name, texts in build.items() if texts}


class Programs(unittest.TestCase):
    def test_elf_mitigations(self):
        """GIVEN ELF programs that each lack one mitigation
        WHEN they are checked
        THEN only the requirement for that mitigation fails."""
        self.assertEqual(failing(check_binaries.elf(elf())), set())
        for change, requirement in (
            ({"pie": False}, "DASA-4.1.1"),
            ({"stack": 7}, "DASA-4.1.1"),
            ({"relro": False}, "DASA-4.1.2"),
            ({"now": False}, "DASA-4.1.2"),
            ({"names": ("__memcpy_chk",)}, "DASA-4.1.2"),
            ({"names": ("__stack_chk_fail",)}, "DASA-4.1.3"),
            ({"runpath": "/tmp/lib"}, "DASA-1.5.2"),
            ({"runpath": "$ORIGIN/../lib:"}, "DASA-1.5.2"),
        ):
            with self.subTest(change=change):
                self.assertEqual(failing(check_binaries.elf(elf(**change))), {requirement})

    def test_only_library_folders_of_the_bundle_or_the_system_are_allowed(self):
        """GIVEN search paths inside and outside the bundle
        WHEN they are checked
        THEN a path that leaves the bundle or only looks like a system folder
        is a problem."""
        for path in ("$ORIGIN", "$ORIGIN/../lib", "${ORIGIN}/lib/../../lib", "@executable_path/../Frameworks", "@loader_path/", "$ORIGIN//../lib", "$ORIGIN/../..cache", "/usr/lib/persephone", "/lib64"):
            with self.subTest(path=path):
                self.assertFalse(check_binaries.unsafe_library_path(path))
        for path in ("", "lib", "$ORIGIN/../../tmp", "$ORIGIN/../lib/../../tmp", "$ORIGIN//../../tmp", "@executable_path//../../tmp", "$ORIGIN/.//..//../tmp", "@executable_path/../../..", "$ORIGINAL/lib", "/usr/lib/../../tmp", "/usr/library", "/tmp"):
            with self.subTest(path=path):
                self.assertTrue(check_binaries.unsafe_library_path(path))
        self.assertEqual(failing(check_binaries.elf(elf(runpath="$ORIGIN/../lib"))), set())
        for path in ("$ORIGIN/../../tmp", "$ORIGIN//../../tmp"):
            self.assertEqual(failing(check_binaries.elf(elf(runpath=path))), {"DASA-1.5.2"})
        self.assertEqual(failing(check_binaries.macho(macho(rpath="@executable_path//../../tmp"))), {"DASA-1.5.2"})

    def test_pe_mitigations(self):
        """GIVEN PE programs that each lack one mitigation
        WHEN they are checked
        THEN only the requirement for that mitigation fails. The guard flag
        without a guard table is not enough."""
        self.assertEqual(failing(check_binaries.pe(pe())), set())
        full = 0x40 | 0x20 | 0x100 | 0x4000
        for change, requirement in (
            ({"flags": full & ~0x40}, "DASA-2.1.1"),
            ({"flags": full & ~0x100}, "DASA-2.1.1"),
            ({"flags": full & ~0x20}, "DASA-2.1.3"),
            ({"flags": full & ~0x4000}, "DASA-2.1.2"),
            ({"guard": 0x100}, "DASA-2.1.2"),
            ({"machine": 0x14C, "magic": 0x10B}, "DASA-2.1.4"),
        ):
            with self.subTest(change=change):
                self.assertEqual(failing(check_binaries.pe(pe(**change))), {requirement})

    def test_macho_mitigations(self):
        """GIVEN Mach-O programs that each lack one mitigation
        WHEN they are checked
        THEN only the requirement for that mitigation fails."""
        self.assertEqual(failing(check_binaries.macho(macho(rpath="@executable_path/../Frameworks"))), set())
        for change, requirement in (
            ({"pie": False}, "DASA-3.1.1"),
            ({"names": ()}, "DASA-3.1.2"),
            ({"rpath": "/Users/build/lib"}, "DASA-1.5.2"),
        ):
            with self.subTest(change=change):
                self.assertEqual(failing(check_binaries.macho(macho(**change))), {requirement})

    def test_each_architecture_of_a_universal_file_is_reported(self):
        """GIVEN a universal file
        WHEN it has two architectures, or two programs for one
        THEN each architecture keeps its own problems, and the second file is
        refused: its good program could hide the bad one."""
        both = check_binaries.macho(universal((0x01000007, 3, macho(cpu=0x01000007)), (0x0100000C, 0, macho(names=()))))
        self.assertEqual({arch: failing({arch: problems}) for arch, problems in both.items()}, {"x64": set(), "arm64": {"DASA-3.1.2"}})
        with self.assertRaises(check_binaries.Malformed):
            check_binaries.macho(universal((0x0100000C, 0, macho(pie=False)), (0x0100000C, 2, macho())))

    def test_a_file_that_is_no_program_is_refused(self):
        """GIVEN empty, cut and foreign files
        WHEN they are read
        THEN each reader refuses them instead of passing them."""
        for reader, good in ((check_binaries.elf, elf()), (check_binaries.pe, pe()), (check_binaries.macho, macho())):
            for data in (b"", good[:40], b"#!/bin/sh\n" + bytes(100)):
                with self.subTest(reader=reader.__name__, size=len(data)), self.assertRaises(check_binaries.Malformed):
                    reader(data)


class Folder(unittest.TestCase):
    def test_a_missing_or_repeated_program_stops_the_check(self):
        """GIVEN a folder without one program, or with one twice
        WHEN it is checked
        THEN the check does not run, so it cannot pass."""
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            for program in check_binaries.PROGRAMS["linux"][1:]:
                (folder / program).write_bytes(elf())
            with self.assertRaises(check_binaries.Malformed):
                check_binaries.check(folder, "linux", "deb")
            (folder / "persephone").write_bytes(elf())
            self.assertEqual(failing(check_binaries.check(folder, "linux", "deb")), set())
            (folder / "copy").mkdir()
            (folder / "copy/persephone").write_bytes(elf())
            with self.assertRaises(check_binaries.Malformed):
                check_binaries.check(folder, "linux", "deb")

    def test_a_program_for_other_architectures_stops_the_check(self):
        """GIVEN a folder where one program is for another architecture
        WHEN it is checked
        THEN the check does not run: a build cannot be left out unseen."""
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            for program in check_binaries.PROGRAMS["linux"]:
                (folder / program).write_bytes(elf())
            self.assertEqual(set(check_binaries.check(folder, "linux", "rpm")), {"rpm x64"})
            (folder / "persephone-ui").write_bytes(elf(machine=183))
            with self.assertRaises(check_binaries.Malformed):
                check_binaries.check(folder, "linux", "rpm")

    def test_only_a_listed_program_is_a_known_gap(self):
        """GIVEN one listed and one unlisted program without a mitigation
        WHEN they are compared with the known gaps
        THEN only the unlisted one is a regression."""
        result = {"exe x64": {"DASA-2.1.2": ["persephone.exe: no guard", "persephone-ui.exe: no guard"]}}
        known = {("DASA-2.1.2", "no guard"): {("persephone", "exe x64"), ("persephone-gone", "exe x64")}}
        lines, regressions = check_binaries.verdict(result, known)
        self.assertEqual(regressions, ["DASA-2.1.2 (exe x64, persephone-ui: no guard)"])
        self.assertEqual([line for line in lines if line.startswith("note") and "persephone-gone" in line], lines[-1:])

    def test_a_known_gap_covers_only_its_own_build(self):
        """GIVEN a program that is listed for one package and architecture
        WHEN it lacks the mitigation in another package or architecture
        THEN that is a regression: a build that was fixed cannot lose it."""
        known = {("DASA-4.1.2", "no stack canary"): {("persephone-ui", "deb x64")}}
        for build, expected in (("deb x64", 0), ("deb arm64", 1), ("rpm x64", 1)):
            with self.subTest(build=build):
                _, regressions = check_binaries.verdict({build: {"DASA-4.1.2": ["persephone-ui: no stack canary"]}}, known)
                self.assertEqual(len(regressions), expected)

    def test_a_known_gap_does_not_hide_another_missing_mitigation(self):
        """GIVEN the repository's baseline, where the UI lacks only canaries
        WHEN the UI also loses RELRO, or a macOS program lacks its canary in
        one architecture
        THEN the lost RELRO is a regression and the known canary gap is not."""
        known = check_baseline.known_gaps(check_baseline.BASELINE.read_text(encoding="utf-8"))
        result = {
            "deb x64": {"DASA-4.1.2": ["persephone-ui: no stack canary", "persephone-ui: no RELRO"]},
            "app arm64": {"DASA-3.1.2": ["persephone-media-worker: no stack canary"]},
        }
        _, regressions = check_binaries.verdict(result, known)
        self.assertEqual(regressions, ["DASA-4.1.2 (deb x64, persephone-ui: no RELRO)"])

    def test_the_baseline_names_only_builds_that_exist(self):
        """GIVEN the repository's known program gaps
        WHEN their builds are read
        THEN each is a package type and an architecture that this tool knows."""
        builds = {f"{package} {arch}" for packages in check_binaries.PACKAGES.values() for package in packages for arch in ("x64", "arm64")}
        known = check_baseline.known_gaps(check_baseline.BASELINE.read_text(encoding="utf-8"))
        self.assertEqual(len(known), 4)
        self.assertLessEqual({build for programs in known.values() for _, build in programs}, builds)


if __name__ == "__main__":
    unittest.main()
