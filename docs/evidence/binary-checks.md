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

`gitleaks dir` found nothing in the extracted `.deb` files, MSI, AppImage
programs and macOS app. `gitleaks git` over the history of `4f74c07` found four
values. All are synthetic test data (a made-up `syt_` token and sender keys in
`crates/core/src/diagnostics.rs` and `crates/core/tests/account.rs`), and
`.gitleaksignore` lists them by commit.

That first history scan had no patch for merge commits. A rerun on 22 December 2026
with `--remerge-diff`, which adds them, found the same four values and no others,
both at `4f74c07` and at `bf93ce8`. With `.gitleaksignore`, the scan of
`bf93ce8` found nothing.

## Commands

Each mitigation run exited with 0, and `sha256sum` reported each file as OK. The
rows of the history scans give their own exit status. The exit status of the
other steps was not recorded; their output was read. The files were in a temporary folder, called `$A` here. Neither the
folder nor the raw output is kept. `$f` is each program.

| Step | Command |
| --- | --- |
| Files | `gh release download latest`, then `sha256sum --ignore-missing -c SHA256SUMS` |
| Unpack `.deb` | `ar x`, then `tar -xf data.tar.* -C r`, to `$A/deb-amd64/r` and `$A/deb-arm64/r` |
| Unpack the others | `7z x` for the MSI (`$A/msi`) and AppImage (`$A/appimg`); `unzip` for the app (`$A/mac`) |
| Linux programs | `readelf -hW`, `-lW`, `-dW`, `-SW` and `--dyn-syms -W` on `$f` |
| Windows programs | `llvm-readobj --file-headers --coff-load-config $f` (also the certificate table) and `--coff-imports` on the core and the UI |
| macOS programs | `llvm-otool -arch <arch> -hv $f`, `-l $f`, and `llvm-nm --arch=<arch> -u $f` |
| macOS signature and entitlements | `python3 -I macsig.py $A/mac/Persephone.app/Contents/MacOS/*`. The script is [below](#macos-signature-script), with the command that writes it to a file. `codesign` needs macOS and was not run. |
| Mitigations | `python3 tools/check_binaries.py --platform linux` on `deb-amd64/r` and `deb-arm64/r` (last run: with `--package deb`) and `appimg/usr/bin` (`--package appimage`); `--platform macos` on `mac`; `--platform windows` on a copy of the MSI programs with their installed names |
| Secrets in the files | `gitleaks dir --no-banner --redact` on each unpacked folder |
| Secrets in the history, first scan | `gitleaks git --no-banner --redact --log-opts=HEAD .` (no merge patches). Exit status 1 with four findings when no `.gitleaksignore` applies, and 0 with it. |
| Secrets in the history, rerun | `gitleaks git --no-banner --redact --log-opts="--remerge-diff <commit>" <bare clone>`, run in an empty folder so that no `.gitleaksignore` applies: exit status 1, four findings. The command of `security.yml`, `gitleaks git --no-banner --redact --log-opts="--remerge-diff HEAD" .`, in the checkout: exit status 0. |

The programs come from commit `4f74c07` and its `Cargo.lock`. The mitigation
check ran four times on 22 December 2026, each time over the same five folders
and each time with exit status 0. Each run used a working copy just before its
commit:

| Run | Checker and baseline committed in | Change |
| --- | --- | --- |
| First | `f977a15` | |
| Rerun | `912e5a8` | Compares each missing mitigation, not each requirement; refuses library paths outside the bundle |
| Rerun | `56c9b95` (checker), `912e5a8` (baseline) | Refuses such paths also after a doubled slash |
| Rerun | the commit that added `--package` | Compares each package type and architecture on its own |

## macOS signature script

The script finds the code directory (`fade0c02`), entitlements (`fade7171`, or
`fade7172` in DER form) and CMS (`fade0b01`) blobs and prints the flags. The
first version did not count the DER form. It is not a file of the repository. To write it to `macsig.py`, run this
from the repository root:

```bash
sed -n '/^```python$/,/^```$/p' docs/evidence/binary-checks.md | sed '1d;$d' > macsig.py
```

A rerun on 22 December 2026 with the script extracted this way gave the same
result for the four programs, and no entitlements in DER form.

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
