#!/usr/bin/env python3
"""Third-party licence list generator.

Reads `cargo metadata --format-version 1`, and for every package of the dependency graph that is not a
workspace member copies its licence text files (from its source directory under ~/.cargo/registry/src, or, for a
git dependency, from the root of its checkout under ~/.cargo/git/checkouts and nowhere else).

Two layouts:
  md   (default)  writes THIRD-PARTY-LICENSES.md: a table of every package and which licence it is used under,
                  the special notes, and each distinct licence text once, with the packages that carry it.
  dir             writes licenses/crates/<name>-<version>/<file> and licenses/crates/INDEX.md (for the forks, which
                  keep their licence texts as files under licenses/); with --toml FILE it also keeps FILE's
                  generated block of [[document]] entries (source, destination, sha256) up to date.

It fails (exit 1, nothing written) on a package with no licence text file or with a licence expression that has no
option made only of: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, 0BSD, ISC, Zlib, BSL-1.0, Unlicense, CC0-1.0,
Unicode-3.0, CDLA-Permissive-2.0, OFL-1.1, Ubuntu-font-1.0, IJG, MPL-2.0.
For an OR expression it takes the permissive option it prefers (MIT, then Apache-2.0, ...) and says which, in the
"Used under" column. `X WITH LLVM-exception` is taken as X: the exception only adds permission.

Special cases it knows: MPL-2.0 (the text and the source link, unmodified), IJG (jpeg-encoder's header notice),
egui's default fonts (the OFL, Ubuntu font, Hack and emoji icon font texts, from licenses/ or tools/license-extras/),
a package's own `license_file`.

Usage: python3 tools/third_party_licenses.py [--layout md|dir] [--out PATH] [--toml LICENSES.toml]
                                             [--manifest-path Cargo.toml] [--check]
Needs network for crates.io on a first run (cargo fetches the sources). Same script in every repo.
"""
import argparse
import hashlib
import io
import json
import re
import shutil
import subprocess
import sys
import tarfile
import urllib.request
from pathlib import Path

ALLOWED = [
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "Zlib", "BSL-1.0", "Unlicense",
    "CC0-1.0", "Unicode-3.0", "CDLA-Permissive-2.0", "OFL-1.1", "Ubuntu-font-1.0", "IJG", "MPL-2.0",
]
# Which option an OR expression takes: the first of these that the expression offers.
PREFERENCE = ALLOWED

# What a file name says about the licence it holds.
NAME_HINTS = [
    ("MIT", "MIT"), ("APACHE", "Apache-2.0"), ("BSD", "BSD-3-Clause"), ("ISC", "ISC"), ("ZLIB", "Zlib"),
    ("UNLICENSE", "Unlicense"), ("CC0", "CC0-1.0"), ("OFL", "OFL-1.1"), ("UFL", "Ubuntu-font-1.0"),
    ("MPL", "MPL-2.0"), ("BSL", "BSL-1.0"), ("UNICODE", "Unicode-3.0"),
]
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|unlicense|notice|copyright)([-_. ].*)?$", re.I)
EXCLUDED_NAME = re.compile(r"gpl|brand", re.I)
EXCLUDED_TEXT = re.compile(r"GNU (LESSER |LIBRARY )?GENERAL PUBLIC LICENSE", re.I)
LICENSE_DIRS = ("licenses", "license", "licences", "licence", "LICENSES", "LICENSE")

# Notes for licences that ask for more than the text.
CHECKOUT = re.compile(r"^(.*/\.cargo/git/checkouts/[^/]+/[^/]+)(/.*)?$")


# ---------------------------------------------------------------- SPDX expressions

def tokenize(expr):
    expr = expr.replace("/", " OR ")
    return re.findall(r"\(|\)|[^\s()]+", expr)


def parse(tokens):
    """Returns a list of options (frozensets of ids) and the ids that carry a WITH exception."""
    pos = 0
    excepted = set()

    def atom():
        nonlocal pos
        t = tokens[pos]
        if t == "(":
            pos += 1
            r = orx()
            if pos >= len(tokens) or tokens[pos] != ")":
                raise ValueError("unbalanced parentheses")
            pos += 1
            return r
        pos += 1
        ident = t
        if pos < len(tokens) and tokens[pos].upper() == "WITH":
            pos += 2
            excepted.add(ident)
        return [frozenset([ident])]

    def andx():
        nonlocal pos
        r = atom()
        while pos < len(tokens) and tokens[pos].upper() == "AND":
            pos += 1
            b = atom()
            r = [x | y for x in r for y in b]
        return r

    def orx():
        nonlocal pos
        r = andx()
        while pos < len(tokens) and tokens[pos].upper() == "OR":
            pos += 1
            r = r + andx()
        return r

    r = orx()
    if pos != len(tokens):
        raise ValueError("cannot parse")
    return r, excepted


def choose(expr):
    """(ids used, all ids offered over the permitted options, is_or) or raises ValueError."""
    options, _ = parse(tokenize(expr))
    ok = [o for o in options if all(i in ALLOWED for i in o)]
    if not ok:
        raise ValueError(f"no option of `{expr}` is on the allowed list")

    def rank(o):
        return (len(o), min(PREFERENCE.index(i) for i in o), sorted(o))

    ok.sort(key=rank)
    offered = set().union(*ok)
    return sorted(ok[0], key=PREFERENCE.index), offered, len(options) > 1


# ---------------------------------------------------------------- finding the texts

def checkout_root(manifest_path):
    m = CHECKOUT.match(manifest_path)
    return m.group(1) if m else None


def hint_of(name):
    up = name.upper()
    for key, ident in NAME_HINTS:
        if key in up:
            return ident
    return None


def read_text(path):
    data = path.read_bytes() if isinstance(path, _Mem) else Path(path).read_bytes()
    return data.decode("utf-8", errors="replace").replace("\r\n", "\n")


def license_files(pkg, offered, root=None):
    """([(file name, path)], fallback?) of the licence texts of a package. A git dependency: the checkout's root only.
    A package whose published source ships none takes the texts in tools/license-fallbacks/<name>/ (see --fetch-missing)."""
    mp = pkg["manifest_path"]
    git = (pkg.get("source") or "").startswith("git+")
    if git:
        co = checkout_root(mp)
        if co is None:
            raise ValueError("git checkout root not found")
        base = Path(co)
    else:
        base = Path(mp).parent
    found = []
    lf = pkg.get("license_file")
    if lf and not git:
        p = Path(mp).parent / lf
        if p.is_file():
            found.append((p.name, p))
    for entry in sorted(base.iterdir(), key=lambda e: e.name):
        if entry.is_file() and LICENSE_FILE.match(entry.name) and (entry.name, entry) not in found:
            found.append((entry.name, entry))
    if not any(not is_notice(n) for n, _ in found) and not git:
        for d in LICENSE_DIRS:
            sub = base / d
            if sub.is_dir():
                for entry in sorted(sub.iterdir(), key=lambda e: e.name):
                    if entry.is_file():
                        found.append((f"{d}/{entry.name}", entry))
    keep = sift(found, offered)
    if any(not is_notice(n) for n, _ in keep):
        return keep, False
    if root is not None:
        fb = root / "tools" / "license-fallbacks" / pkg["name"]
        if fb.is_dir():
            keep = sift([(e.name, e) for e in sorted(fb.iterdir(), key=lambda e: e.name)
                         if e.is_file() and LICENSE_FILE.match(e.name)], offered)
            if any(not is_notice(n) for n, _ in keep):
                return keep, True
    return [], False


def is_notice(name):
    return Path(name).name.upper().startswith(("NOTICE", "COPYRIGHT"))


def sift(found, offered):
    keep = []
    for name, path in found:
        if EXCLUDED_NAME.search(name):
            continue
        h = hint_of(Path(name).name)
        if h and h not in offered and not (h == "BSD-3-Clause" and ({"BSD-2-Clause", "BSD-3-Clause"} & offered)):
            continue
        text = read_text(path)
        if not text.strip() or "\0" in text:
            continue
        if EXCLUDED_TEXT.search(text[:600]):
            continue
        keep.append((name, path))
    return keep


def header_comment(path):
    """The leading comment block of a Rust source file, comment marks kept."""
    lines = []
    for line in Path(path).read_text(errors="replace").splitlines():
        s = line.strip()
        if s.startswith(("/*", "*", "//")) or (lines and s.endswith("*/")):
            lines.append(line.rstrip())
            if s.endswith("*/") and not s.startswith("//"):
                break
        elif s == "" and not lines:
            continue
        else:
            break
    return "\n".join(lines) + "\n"


def extras_dirs(root):
    return [root / "tools" / "license-extras", root / "licenses"]


def find_extra(root, name):
    for d in extras_dirs(root):
        p = d / name
        if p.is_file():
            return p
    return None


EGUI_FONT_TEXTS = [
    ("egui-OFL.txt", "SIL Open Font License 1.1 (egui's default fonts: the emoji font and others under it)"),
    ("egui-UFL.txt", "Ubuntu Font Licence 1.0 (egui's Ubuntu-Light font)"),
    ("egui-Hack-Regular.txt", "Hack: MIT, DejaVu public domain, Bitstream Vera (egui's Hack font)"),
    ("egui-emoji-icon-font-mit-license.txt", "emoji-icon-font: MIT (egui's icon font)"),
]


def special_files(root, pkg, used):
    """Extra [(label, name, text)] a package needs beyond its own licence files."""
    extra = []
    name = pkg["name"]
    if name == "epaint_default_fonts":
        for fname, label in EGUI_FONT_TEXTS:
            p = find_extra(root, fname)
            if p is None:
                raise ValueError(f"egui font licence text {fname} not found in tools/license-extras/ or licenses/")
            extra.append((label, fname, read_text(p)))
    if "IJG" in used and not (pkg.get("source") or "").startswith("git+"):
        base = Path(pkg["manifest_path"]).parent
        for rel, fname, label in [("src/fdct.rs", "IJG-NOTICE.txt", "Independent JPEG Group notice, as the crate's src/fdct.rs carries it"),
                                  ("src/avx2/fdct.rs", "SIMD-NOTICE.txt", "SIMD notice, as the crate's src/avx2/fdct.rs carries it")]:
            p = base / rel
            if p.is_file():
                extra.append((label, fname, header_comment(p)))
        if not extra:
            raise ValueError("IJG package without its header notice")
    return extra


# ---------------------------------------------------------------- packages whose crate ships no licence file

def norm_repo(url):
    return re.sub(r"(\.git)?/?$", "", (url or "").lower().replace("http://", "https://").split("/tree/")[0])


def http_get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "third-party-licenses-generator"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()


def save_fallback(root, pkg, files, source):
    d = root / "tools" / "license-fallbacks" / pkg["name"]
    d.mkdir(parents=True, exist_ok=True)
    for name, data in files:
        (d / name).write_bytes(data)
    (d / "SOURCE.txt").write_text(source + "\n", encoding="utf-8")


MIT_TEXT = """MIT License

Copyright (c) {holder}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""

BSD2_TEXT = """BSD 2-Clause License

Copyright (c) {holder}

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
"""


def standard_text(ident, pkg, have):
    """The standard text of a licence for a crate that ships none: MIT and BSD-2-Clause with the holders from the
    crate's Cargo.toml authors (names only), Apache-2.0 as the graph's own copy of the unchanged standard text."""
    authors = [re.sub(r"\s*<[^>]*>", "", a).strip() for a in (pkg.get("authors") or [])]
    holder = ", ".join(a for a in authors if a) or f"the {pkg['name']} authors"
    if ident == "MIT":
        return "LICENSE-MIT", MIT_TEXT.format(holder=holder), "MIT standard text"
    if ident == "BSD-2-Clause":
        return "LICENSE", BSD2_TEXT.format(holder=holder), "BSD-2-Clause standard text"
    if ident == "Apache-2.0":
        for other, files in have:
            for n, p in files:
                t = read_text(p)
                if Path(n).name.upper().startswith("LICENSE") and t.lstrip().startswith("Apache License") and "APPENDIX" in t:
                    return "LICENSE-APACHE", t, "Apache-2.0 standard text"
    return None


def fetch_missing(root, missing, have):
    """For a package whose published crate has no licence file: the files of a package of the same repository that
    does ship them, else those of another published version of the same crate. Keeps them in tools/license-fallbacks/."""
    unresolved = []
    for pkg, offered in missing:
        print(f"  looking for a licence text of {pkg['name']} {pkg['version']}", file=sys.stderr, flush=True)
        repo = norm_repo(pkg.get("repository"))
        done = False
        best = None
        for other, files in have:
            if repo and other["name"] != pkg["name"] and norm_repo(other.get("repository")) == repo:
                keep = sift(files, offered)
                if any(not is_notice(n) for n, _ in keep):
                    # prefer a package that ships its own files, and texts that name a holder
                    own = "license-fallbacks" not in str(keep[0][1])
                    holder = all("copyright" in read_text(p).lower() for n, p in keep if not is_notice(n))
                    score = (own, holder)
                    if best is None or score > best[0]:
                        best = (score, other, keep)
        if best:
            _, other, keep = best
            save_fallback(root, pkg, [(Path(n).name, Path(p).read_bytes()) for n, p in keep],
                          f"{other['name']} {other['version']} ({other.get('repository')}), which has the same repository's licence files")
            continue
        try:
            meta = json.loads(http_get(f"https://crates.io/api/v1/crates/{pkg['name']}"))
            versions = [v["num"] for v in meta["versions"] if not v.get("yanked")]
        except Exception as e:  # noqa: BLE001
            unresolved.append(f"{pkg['name']} {pkg['version']}: crates.io lookup failed ({e})")
            continue
        for ver in versions[:40]:
            if ver == pkg["version"]:
                continue
            try:
                blob = http_get(f"https://static.crates.io/crates/{pkg['name']}/{pkg['name']}-{ver}.crate")
                tf = tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz")
            except Exception:  # noqa: BLE001
                continue
            got = []
            for m in tf.getmembers():
                parts = m.name.split("/")
                if m.isfile() and len(parts) == 2 and LICENSE_FILE.match(parts[1]):
                    got.append((parts[1], tf.extractfile(m).read()))
            tmp = [(n, _Mem(d)) for n, d in got]
            keep = [(n, d) for (n, p), (_, d) in zip(tmp, got) if sift([(n, p)], offered)]
            if any(not is_notice(n) for n, _ in keep):
                save_fallback(root, pkg, keep, f"{pkg['name']} {ver} as published on crates.io (version {pkg['version']} ships no licence file)")
                done = True
                break
        if not done:
            std = None
            for ident in sorted(offered, key=PREFERENCE.index):
                std = standard_text(ident, pkg, have)
                if std:
                    break
            if std:
                name, text, what = std
                save_fallback(root, pkg, [(name, text.encode("utf-8"))],
                              f"the {what}; no published version of {pkg['name']} ships a licence file, so the holders are those of its "
                              f"Cargo.toml authors (repository {pkg.get('repository') or 'unknown'})")
            else:
                unresolved.append(f"{pkg['name']} {pkg['version']}: no published version of the crate ships a licence file")
    return unresolved


class _Mem:
    """A path-like holding bytes, so sift() can read candidate texts before they are saved."""

    def __init__(self, data):
        self.data = data

    def read_bytes(self):
        return self.data


# ---------------------------------------------------------------- main

def source_of(pkg):
    src = pkg.get("source") or ""
    if src.startswith("registry+"):
        return f"https://crates.io/crates/{pkg['name']}/{pkg['version']}"
    if src.startswith("git+"):
        return src[4:].split("?")[0].split("#")[0]
    return "path"


def collect(root, manifest):
    cmd = ["cargo", "metadata", "--format-version", "1", "--locked"]
    if manifest:
        cmd += ["--manifest-path", str(manifest)]
    r = subprocess.run(cmd, capture_output=True, text=True, cwd=root)
    if r.returncode != 0:
        sys.exit("cargo metadata failed:\n" + r.stderr[-2000:])
    meta = json.loads(r.stdout)
    ws = set(meta["workspace_members"])
    out, problems, missing = [], [], []
    have = []
    for pkg in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if pkg["id"] in ws:
            continue
        label = f"{pkg['name']} {pkg['version']}"
        expr = pkg.get("license")
        if not expr:
            problems.append(f"{label}: no licence expression (license_file only: {pkg.get('license_file')})")
            continue
        try:
            used, offered, is_or = choose(expr)
        except ValueError as e:
            problems.append(f"{label}: {e}")
            continue
        try:
            files, fallback = license_files(pkg, offered, root)
            special = special_files(root, pkg, used)
        except (ValueError, OSError) as e:
            problems.append(f"{label}: {e}")
            continue
        if not files and not special:
            problems.append(f"{label}: no licence text found ({expr})")
            missing.append((pkg, offered))
            continue
        _, exc = parse(tokenize(expr))
        notes = []
        if is_or:
            notes.append(f"takes {' + '.join(used)}")
        if exc:
            notes.append(f"{', '.join(sorted(exc))} with its exception, taken as {', '.join(sorted(exc))}")
        if fallback:
            src = root / "tools" / "license-fallbacks" / pkg["name"] / "SOURCE.txt"
            why = src.read_text().strip().splitlines()[0] if src.is_file() else "tools/license-fallbacks"
            notes.append(f"the published crate ships no licence file; text taken from {why}")
        if "MPL-2.0" in used:
            repo = pkg.get("repository") or source_of(pkg)
            notes.append(f"its MPL-2.0 text is included, and it is used unmodified; source: {repo} and {source_of(pkg)}")
        if files:
            have.append((pkg, files))
        out.append({
            "name": pkg["name"], "version": pkg["version"], "expr": expr, "used": used, "notes": notes,
            "source": source_of(pkg), "files": files, "special": special, "repository": pkg.get("repository"),
            "authors": pkg.get("authors") or [],
        })
    return out, problems, (missing, have)


def sanitize(s):
    return re.sub(r"[^A-Za-z0-9._-]", "_", s)


def norm(text):
    return re.sub(r"\s+", " ", text).strip()


def write_md(root, pkgs, out_path):
    texts = {}  # key -> (name, text, [pkg labels])
    for p in pkgs:
        label = f"{p['name']} {p['version']}"
        items = [(n, read_text(path)) for n, path in p["files"]] + [(n, t) for _, n, t in p["special"]]
        for n, t in items:
            k = hashlib.sha256(norm(t).encode()).hexdigest()
            e = texts.setdefault(k, [Path(n).name, t, []])
            if label not in e[2]:
                e[2].append(label)
    lines = ["# Third-party licenses", "",
             "Every package this program is built from that is not part of this repository, and the licence texts that",
             "come with it. Generated by `python3 tools/third_party_licenses.py` from `cargo metadata`; do not edit by hand.",
             "Where a package offers a choice (`OR`), the option taken is in the \"Used under\" column.", "",
             f"{len(pkgs)} packages.", "",
             "| Package | Version | Licence as published | Used under | Source |", "|---|---|---|---|---|"]
    for p in pkgs:
        used = " + ".join(p["used"])
        lines.append(f"| {p['name']} | {p['version']} | {p['expr']} | {used} | {p['source']} |")
    notes = [p for p in pkgs if p["notes"] and any(not n.startswith("takes ") for n in p["notes"])]
    if notes:
        lines += ["", "## Notes", ""]
        for p in notes:
            lines.append(f"- **{p['name']} {p['version']}**: " + "; ".join(n for n in p["notes"] if not n.startswith("takes ")) + ".")
    specials = [p for p in pkgs if p["special"]]
    if specials:
        lines += ["", "## Texts for bundled material", ""]
        for p in specials:
            for label, n, _ in p["special"]:
                lines.append(f"- {p['name']} {p['version']}: {label} (`{n}`)")
    lines += ["", "## Licence texts", "",
              "Each distinct text appears once, with the packages that carry it.", ""]
    for i, (k, (name, text, who)) in enumerate(sorted(texts.items(), key=lambda kv: (kv[1][0].lower(), kv[1][2][0])), 1):
        lines += [f"### {i}. {name}", "", "Used by: " + ", ".join(who), "", "``````text", text.rstrip("\n"), "``````", ""]
    Path(out_path).write_text("\n".join(lines) + "\n", encoding="utf-8")


def write_dir(root, pkgs, out_dir, toml_path):
    out_dir = Path(out_dir)
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)
    docs = []
    dirs = set()
    index = ["# Third-party crate licences", "",
             "Generated by `python3 tools/third_party_licenses.py --layout dir`; do not edit by hand. One folder per",
             "package, holding the licence texts it ships. Where a package offers a choice (`OR`) the option taken is",
             "in the \"Used under\" column.", "",
             f"{len(pkgs)} packages.", "",
             "| Package | Version | Licence as published | Used under | Source | Notes |", "|---|---|---|---|---|---|"]
    for p in pkgs:
        dname = sanitize(f"{p['name']}-{p['version']}")
        n = 2
        while dname.lower() in dirs:  # the same name and version from two sources
            dname = sanitize(f"{p['name']}-{p['version']}-{n}")
            n += 1
        dirs.add(dname.lower())
        d = out_dir / dname
        d.mkdir(parents=True, exist_ok=True)
        names = set()
        items = [(n, read_text(path)) for n, path in p["files"]] + [(n, t) for _, n, t in p["special"]]
        for n, t in items:
            fname = sanitize(n.replace("/", "_"))
            while fname.lower() in names:
                fname = "_" + fname
            names.add(fname.lower())
            (d / fname).write_text(t, encoding="utf-8")
            rel = (d / fname).relative_to(root).as_posix()
            docs.append((rel, hashlib.sha256(t.encode("utf-8")).hexdigest()))
        index.append(f"| {p['name']} | {p['version']} | {p['expr']} | {' + '.join(p['used'])} | {p['source']} | {'; '.join(p['notes'])} |")
    (out_dir / "INDEX.md").write_text("\n".join(index) + "\n", encoding="utf-8")
    if toml_path:
        tp = Path(toml_path)
        begin = "# BEGIN generated by tools/third_party_licenses.py (crate licence texts)"
        end = "# END generated by tools/third_party_licenses.py"
        text = tp.read_text(encoding="utf-8")
        text = re.sub(re.escape(begin) + r".*?" + re.escape(end) + r"\n?", "", text, flags=re.S).rstrip("\n") + "\n"
        block = [begin]
        for rel, sha in docs:
            block += ["", "[[document]]", f'source = "{rel}"', f'destination = "{rel}"', f'sha256 = "{sha}"']
        block += ["", end, ""]
        tp.write_text(text + "\n" + "\n".join(block), encoding="utf-8")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--layout", choices=["md", "dir"], default="md")
    ap.add_argument("--out", help="md: the file (default THIRD-PARTY-LICENSES.md); dir: the folder (default licenses/crates)")
    ap.add_argument("--toml", help="dir layout: a LICENSES.toml to keep a generated block of [[document]] entries in")
    ap.add_argument("--manifest-path")
    ap.add_argument("--check", action="store_true", help="only check every package; write nothing")
    ap.add_argument("--fetch-missing", action="store_true",
                    help="for packages whose crate ships no licence file, fetch one into tools/license-fallbacks/ (see its SOURCE.txt)")
    a = ap.parse_args()
    root = Path(__file__).resolve().parent.parent
    pkgs, problems, (missing, have) = collect(root, a.manifest_path)
    if problems and a.fetch_missing and missing:
        left = fetch_missing(root, missing, have)
        for l in left:
            print("  unresolved: " + l, file=sys.stderr)
        pkgs, problems, _ = collect(root, a.manifest_path)
    if problems:
        print("third-party licences: FAILED", file=sys.stderr)
        for p in problems:
            print("  " + p, file=sys.stderr)
        sys.exit(1)
    if a.check:
        print(f"third-party licences: {len(pkgs)} packages ok")
        return
    if a.layout == "md":
        write_md(root, pkgs, root / (a.out or "THIRD-PARTY-LICENSES.md"))
    else:
        write_dir(root, pkgs, root / (a.out or "licenses/crates"), root / a.toml if a.toml else None)
    fb = root / "tools" / "license-fallbacks"
    if fb.is_dir():  # keep only the fallbacks a package of this graph uses
        used = {p["name"] for p in pkgs if any("license-fallbacks" in str(path) for _, path in p["files"])}
        for d in fb.iterdir():
            if d.is_dir() and d.name not in used:
                shutil.rmtree(d)
    print(f"third-party licences: {len(pkgs)} packages written")


if __name__ == "__main__":
    main()
