# Tesseract for Windows

AlmostTakeoff reads sheets whose text no font names (scans, text drawn as strokes) with Tesseract, run as its own
program beside AlmostTakeoff (`tesseract\tesseract.exe` with `tesseract\tessdata`). `build.ps1` builds that program
from tagged release sources, each checked by SHA-256:

    powershell -NoProfile -ExecutionPolicy Bypass -File tools\tesseract-win\build.ps1

It leaves `dist\tesseract\`:

- `tesseract.exe`: Tesseract's command-line program, with Leptonica and zlib linked in statically and the static C
  runtime (MSVC `/MT`). It needs only Windows' own DLLs, which the script checks with `dumpbin`.
- `tessdata\eng.traineddata`: the English model from tessdata_fast, and `tessdata\configs` (the `tsv` output that
  AlmostTakeoff reads is one of these configs).
- `licences\`: the licence texts and `SOURCES.txt`.

The build has no training tools, no curl, no libarchive, no TIFF and no other image libraries. AlmostTakeoff hands
Tesseract PGM pictures, which Leptonica reads without any library. Downloads and build files stay in `target\tw`
(`ALMOSTTAKEOFF_TESS_WORK` names another folder); a second run reuses what is there.

## Sources

| What | Version | Licence | Where | SHA-256 |
|---|---|---|---|---|
| Tesseract | 5.5.4 (commit 7e548e6eff172f38f97664afe7f7ce40db36c8d6) | Apache-2.0 | GitHub's zip of tag 5.5.4 | tree digest 6107e8fa272e13962927fbbe0cba3e36f57016d8a97a5c7df71000395d7abcee |
| Leptonica | 1.87.0 | BSD 2-clause | release file leptonica-1.87.0.tar.gz | c73363397f96eb1295602bf44d708a994ad42046c791bf03ea0505d829bdb6a7 |
| zlib | 1.3.2 | zlib | release file zlib-1.3.2.tar.gz | bb329a0a2cd0274d05519d61c667c062e06990d72e125ee2dfa8de64f0119d16 |
| eng.traineddata | tessdata_fast 4.1.0 | Apache-2.0 | raw file at tag 4.1.0 | 7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2 |
| tessdata_fast LICENSE | 4.1.0 | (the licence text) | raw file at tag 4.1.0 | cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30 |

Tesseract publishes no release file, and GitHub does not promise that its zip's bytes stay the same, so the zip's files
are checked instead. The tree digest is the SHA-256 of the lines `<path>\t<sha256 of the file>\n`, one line for each
file and sorted by path (ordinal, `/` separated). To compute it from a clone:

    git archive --format=tar --prefix=tesseract-5.5.4/ 5.5.4 | tar -x -C out
    cd out/tesseract-5.5.4 && find . -type f | sed 's#^\./##' | LC_ALL=C sort |
      while IFS= read -r f; do printf '%s\t%s\n' "$f" "$(sha256sum "$f" | cut -d' ' -f1)"; done | sha256sum

The build tools are used only when they are not already on the machine, and nothing from them is shipped:

| Tool | Version | Licence | SHA-256 |
|---|---|---|---|
| CMake | cmake-4.1.1-windows-x86_64.zip | BSD 3-clause | 6f531bd4ba31a7aa0c3511082b544d306df50e7aecfbeef8bdbc1dd770736993 |
| Ninja | v1.13.1 ninja-win.zip | Apache-2.0 | 26a40fa8595694dec2fad4911e62d29e10525d2133c9a4230b66397774ae25bf |

The Visual Studio C++ build tools must be installed; the script finds them with `vswhere`.

## Trying it

    set ALMOSTTAKEOFF_TESSERACT=%CD%\dist\tesseract\tesseract.exe
    cargo test -p almosttakeoff-pipeline --test ocr

AlmostTakeoff looks for `tesseract\tesseract.exe` beside its own program first, then the program that
`ALMOSTTAKEOFF_TESSERACT` names (with the `tessdata` folder beside it), then `tesseract` on the PATH.
