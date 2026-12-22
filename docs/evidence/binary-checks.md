# Checks of the published programs

Checked 22 December 2026 on Fedora 45 x64 with Python 3.15.3, GNU `readelf`
2.47, LLVM 23.1.8 (`llvm-readobj`, `llvm-otool`, `llvm-nm`), 7-Zip 26.06 and
gitleaks 8.30.1. The programs are release builds.
This is a static inspection for the [security baseline](../security/baseline.md).
**Nothing was installed or started, so it shows nothing about behaviour at run
time.**

## Files

The unsigned `latest` pre-release of version 0.4.1, built by `release.yml` run
50858396703 from commit `4f74c07b0f8843b8fa4b2aac2167fa40e58afd3b`. These five
files matched its `SHA256SUMS`, which is itself unsigned:

| File | SHA-256 |
| --- | --- |
| `Persephone_0.4.1_amd64-unsigned.AppImage` | `dc2f3f4a4e7211e787a6b35738f7a05fe283f443388960fa71a380548f1a7a88` |
| `Persephone_0.4.1_amd64-unsigned.deb` | `5c2f0b47dad7f06d4816985603d894584004ffa7d6268f23846b52f6fd245b06` |
| `Persephone_0.4.1_arm64-unsigned.deb` | `41af78f069c0979fad42ed7401b932e75181f19e023c59ce45093f59ad511522` |
| `Persephone_0.4.1_universal-unsigned.app.zip` | `40271b4e157724c73412df72a9216fb0f2f001d3375e01d1de452693f88365f9` |
| `Persephone_0.4.1_x64_en-US-unsigned.msi` | `dddeb8fa2a37b614f33049ac9a990e1e149c805300ba75465c27a47dc8e70dbd` |

Not inspected: the arm64 AppImage, both `.rpm` files, the `.pkg.tar.zst`, the
`.dmg` and the NSIS installer. The same jobs make them from the same programs,
but that was not checked here.

## Results

`tools/check_binaries.py` ran on each extracted folder and exited with 0 (see
[Commands](#commands)). The results agree with `readelf` and LLVM.

| Check | Windows x64 | macOS (x64 and arm64) | Linux x64 and arm64 |
| --- | --- | --- | --- |
| Position-independent, ASLR | all 5 programs | all 4 | all 4 |
| Non-executable stack, DEP | all 5 | not checked | all 4 |
| High-entropy ASLR | all 5 | does not apply | does not apply |
| Control Flow Guard | **none** | does not apply | does not apply |
| Full RELRO | does not apply | does not apply | all 4 |
| Stack canary symbol | not checked | missing in `persephone-media-worker` | missing in `persephone-ui` and `persephone-media-worker` |
| Fortified functions | does not apply | does not apply | missing in `persephone-ui` and `persephone-media-worker` |
| Library search paths | see below | none | none in the `.deb` files; `$ORIGIN/../lib` in the AppImage |
| Signature | none (empty certificate table) | ad-hoc linker signature on arm64 only, flags `0x20002`, no Hardened Runtime | none |
| Entitlements | does not apply | none | does not apply |

- A canary or fortify symbol shows that at least one part of the program uses
  the mitigation. It does not show that every function does. In the core and
  the call worker the symbols come from C and C++ libraries.
- `persephone.exe` imports `VCRUNTIME140.dll`, `credui.dll`, `wintrust.dll`,
  `userenv.dll` and others when it loads, before its own hardening starts.
- `persephone-ui.exe` asks for `asInvoker`. The other four Windows programs
  carry no execution level.
- No program contains `PERSEPHONE_DEV_` or `DEVELOPMENT BUILD`. The Linux
  programs have a symbol table and no debug sections.

## Secret scan

**Correction.** The first version of this report said that `gitleaks dir` found
nothing in the unpacked files. That result has no value: `gitleaks dir` skips
program files. A made-up token added to a copy of an ELF and of a PE program was
not found, and the log showed 0 bytes scanned.

The scan was repeated on the readable text of every file, ASCII and UTF-16. The
same two copies with the made-up token were then both reported.

| Unpacked file | Files | Findings | `gitleaks` exit status |
| --- | --- | --- | --- |
| `.deb` x64 | 11 | none | 0 |
| `.deb` arm64 | 11 | none | 0 |
| MSI | 7 | none | 0 |
| macOS app | 8 | none | 0 |
| AppImage x64, all of it | 376 | 10 private keys in `usr/lib/libgnutls.so.30` | 1 |
| Control: ELF with a token | 1 | the token | 1 |
| Control: PE with a token | 1 | the token | 1 |

The ten keys are in one block of GnuTLS, a library that the AppImage bundles, and
the library names its source `crypto-selftests-pk.c`. Eight are identical to keys
in Fedora's `gnutls` 3.8.14 package. The other two are EC keys that this package
does not have. That all ten are GnuTLS's public self-test keys is an inference
for those two. None comes from Persephone.

The scan does not see text that is compressed inside a program, such as the UI's
embedded page. The page's source is in the repository, which the history scan
covers.

`gitleaks git` over the history of `4f74c07` found four values. All are synthetic
test data (a made-up `syt_` token and sender keys in
`crates/core/src/diagnostics.rs` and `crates/core/tests/account.rs`), and
`.gitleaksignore` lists them by commit. That scan had no patch for merge commits.
A rerun with `--remerge-diff`, which adds them, found the same four values and no
others, both at `4f74c07` and at `bf93ce8`. With `.gitleaksignore`, the scan of
`bf93ce8` found nothing.

## Commands

This is one complete rerun on 22 December 2026, over the five files above, each
unpacked again into an empty folder. The programs come from commit `4f74c07` and
its `Cargo.lock`. The checker and the baseline are those of commit
`49ec5d22a61991f30530329cdd28857cedb9d4da`. The results are the same as in the
first run, apart from the secret scan. `$A` is the ignored folder
`.local/runs/binary-checks-49ec5d2`, `$D` the folder with the five files, and
`$f` each program. The raw output stayed in `$A/log` and is not published.

| Step | Command | Exit status |
| --- | --- | --- |
| Checksums | `sha256sum --strict -c five.sha256`, with only the lines of the five files from `SHA256SUMS`. A missing file fails it. | 0, five files OK |
| Unpack each `.deb` | `ar x`, then `tar -xf data.tar.* -C r`, in `$A/deb-amd64` and `$A/deb-arm64` | 0, 0 |
| Unpack the MSI | `7z x -y -o$A/msi`; then its five programs were copied to `$A/win` with their installed names | 0 |
| Unpack the AppImage | `7z x -y -o$A/appimg` | 0 |
| Unpack the app | `unzip -q <file> -d $A/mac` | 0 |
| Linux programs | `readelf -hW`, `-lW`, `-dW`, `-SW` and `--dyn-syms -W` on each `$f` | 0 for all |
| Windows programs | `llvm-readobj --file-headers --coff-load-config $f` and `--coff-imports $f` | 0 for all |
| macOS programs | for `x86_64` and `arm64`: `llvm-otool -arch <arch> -hv $f`, `llvm-otool -arch <arch> -l $f`, `llvm-nm --arch=<arch> -u $f` | 0 for all |
| macOS signature and entitlements | `python3 -I macsig.py $A/mac/Persephone.app/Contents/MacOS/*`. `codesign` needs macOS and was not run. | 0 |
| Mitigations, `.deb` x64 | `python3 tools/check_binaries.py --platform linux --package deb $A/deb-amd64/r` | 0, known gaps only |
| Mitigations, `.deb` arm64 | `python3 tools/check_binaries.py --platform linux --package deb $A/deb-arm64/r` | 0, known gaps only |
| Mitigations, AppImage x64 | `python3 tools/check_binaries.py --platform linux --package appimage $A/appimg/usr/bin` | 0, known gaps only |
| Mitigations, macOS | `python3 tools/check_binaries.py --platform macos $A/mac` | 0, known gaps only |
| Mitigations, Windows | `python3 tools/check_binaries.py --platform windows $A/win` | 0, known gaps only |
| Text of the files | `python3 -I texts.py <unpacked folder> $A/text/<name>` | 0 for all |
| Secrets in the files | `gitleaks dir --no-banner --redact $A/text/<name>`, run in an empty folder | see [Secret scan](#secret-scan) |
| Secrets in the history, first scan | `gitleaks git --no-banner --redact --log-opts=HEAD .` | 1 without a `.gitleaksignore`, 0 with it |
| Secrets in the history, rerun | `gitleaks git --no-banner --redact --log-opts="--remerge-diff <commit>" <bare clone>`, run in an empty folder so that no `.gitleaksignore` applies | 1, four findings |
| Secrets in the history, as in `security.yml` | `gitleaks git --no-banner --redact --log-opts="--remerge-diff HEAD" .` in the checkout | 0 |

The checker ran on the same files three times before, each time with exit status
0: with the code of `f977a15`, of `912e5a8` and of `56c9b95`.

`macsig.py` and `texts.py` are not files of the repository. To write them from
the listings below, run this from the repository root:

```bash
sed -n '/^## macOS signature script$/,/^```$/p' docs/evidence/binary-checks.md | sed '1,/^```python$/d;$d' > macsig.py
sed -n '/^## Text extraction script$/,/^```$/p' docs/evidence/binary-checks.md | sed '1,/^```python$/d;$d' > texts.py
```

## macOS signature script

It finds the code directory (`fade0c02`), entitlements (`fade7171`, or `fade7172`
in DER form) and CMS (`fade0b01`) blobs and prints the flags. The first version
did not count the DER form.

```python
import struct,sys
for p in sys.argv[1:]:
    d=open(p,'rb').read(); i=0; out=[]
    while (i:=d.find(b'\xfa\xde\x0c\x02',i))>=0:
        ln,ver,fl=struct.unpack('>III',d[i+4:i+16]);
        if ver>>16==2: out.append((hex(fl)))
        i+=4
    print(p.rsplit('/',1)[1],'codedirectory flags',out,'entitlement blobs',d.count(b'\xfa\xde\x71\x71'),'DER entitlement blobs',d.count(b'\xfa\xde\x71\x72'),'cms',d.count(b'\xfa\xde\x0b\x01'))
```

## Text extraction script

```python
"""Write the readable text (ASCII and UTF-16LE, 6 characters or more) of every
file under a folder to one text file for each, for a secret scan."""
import pathlib, re, sys
source, target = map(pathlib.Path, sys.argv[1:])
target.mkdir(parents=True)
count = size = 0
for path in sorted(source.rglob("*")):
    if path.is_symlink() or not path.is_file():
        continue
    data = path.read_bytes(); count += 1; size += len(data)
    found = re.findall(rb"[\t\x20-\x7e]{6,}", data)
    found += [text[::2] for text in re.findall(rb"(?:[\t\x20-\x7e]\0){6,}", data)]
    (target / f"{count:05}.txt").write_bytes(str(path.relative_to(source)).encode() + b"\n" + b"\n".join(found) + b"\n")
print(count, "files", size, "bytes")
```
