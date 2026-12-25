#!/usr/bin/env python3
"""Leftovers (CLAUDE.md, "Keep it current, small and consistent"): code nothing uses, docs and comments that name what is gone.

- A function, type or constant whose name is written once in the whole repository, where it is defined, is unused
  (SYSTEM and how it is declared tell what the system calls by name). So is one of the core's that only tests use (SEAMS:
  what they need to stand in for the network, the clock or a menu).
- A call or chart command the core answers must be asked for, by an app or by the core itself.
- A path, script, setting (CHARTIZER_…), function or type a page of the docs names in `backticks` must exist, and so must
  a file or a type a comment names (OUTSIDE: other programs' and the systems' own).

It finds what is certain, not every duplicate or needless line: the review before main does.
"""
import collections
import os
import re
import subprocess
import sys

os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
files = subprocess.check_output(["git", "ls-files", "-co", "--exclude-standard"], text=True).split("\n")
files = [f for f in files if f and os.path.isfile(f) and not f.startswith("docs/core-review/")]
CODE = (".rs", ".swift", ".cs", ".kt")
TEXT = CODE + (".xaml", ".py", ".sh", ".ps1", ".cmd", ".yml", ".yaml", ".toml", ".xml", ".kts", ".csproj", ".plist", ".json", ".txt", ".desktop", ".h", ".modulemap", ".pro", ".properties", ".manifest", ".entitlements", ".svg", ".resw")
hooks = [f for f in files if f.startswith("scripts/hooks/")]
read = lambda f: open(f, encoding="utf-8", errors="ignore").read()
source = {f: read(f) for f in files if (f.endswith(TEXT) or f in hooks) and "/golden/" not in f and f != "scripts/check-leftovers.py"}
docs = {f: read(f) for f in files if f.endswith(".md")}
# (A comment that names something doesn't use it.)
bare = {f: re.sub(r"(?m)(^|[ \t;{}(,])//.*$", r"\1", t) if f.endswith(CODE) else t for f, t in source.items()}
words = collections.Counter(w for t in bare.values() for w in re.findall(r"\w+", t))
out = []

# Called by the system by name, not by the app's own code.
SYSTEM = set("""main body applicationWillFinishLaunching applicationDidFinishLaunching applicationShouldTerminate urlSession
    makeCoordinator readableContentTypes fileWrapper GetEnabled SetEnabled BitmapTransform""".split())
SEAMS = set("""header_value requests sha256 set_public_download set_bases stale_polls poll test_state build_preset""".split())
OTHERS = {"mcpServers"}  # Other programs' names in the docs.
OUTSIDE = set("CloudKit Direct2D InitConnect OpenGL OpenType SharedPreferences TrueType isEqual localizedStandardCompare".split())
DEF = {
    ".rs": r"^[ \t]*(?:pub(?:\([^)]*\))? )?(?:const |unsafe |async |extern \"C\" )*(?:fn|const|static|struct|enum|type|trait|mod) (?:mut )?(\w+)",
    ".swift": r"^[ \t]*(?:@\w+(?:\([^)]*\))? )*(?:(?:private|fileprivate|public|internal|static|final|nonisolated|mutating|class|indirect)(?:\(\w+\))? )*(?:func|struct|class|enum|protocol|typealias|let|var|actor) (\w+)",
    ".cs": r"^[ \t]*(?:(?:public|private|internal|protected|static|sealed|readonly|const|async|unsafe|partial|record|new)\s)+(?:[\w<>\[\]?,.() ]+\s)?(\w+)\s*(?:\(|=|;|\{|$|:)",
    ".kt": r"^[ \t]*(?:@\w+(?:\([^)]*\))? )*(?:(?:private|internal|public|data|enum|sealed|suspend|inline|const|abstract|open|lateinit)\s)*(?:fun|class|object|val|var|interface|typealias) (?:<[^>]*> )?(?:[\w<>?]+\.)?(\w+)",
}
for f, t in bare.items():
    ext = os.path.splitext(f)[1]
    if ext not in DEF:
        continue
    lines = t.split("\n")
    for m in re.finditer(DEF[ext], t, re.M):
        name = m.group(1)
        if words[name] != 1 or name in SYSTEM or name.startswith("_"):
            continue
        n = t[: m.start(1)].count("\n")
        around = " ".join(lines[max(0, n - 3) : n + 1])
        if re.search(r"override |@objc|#\[(no_mangle|test|unsafe\(no_mangle|export_name)|@Test|@main|@NSApplicationMain|DllImport|@Composable @Preview|external fun", around):
            continue
        # (A method of a Rust trait, and a module of tests.)
        block = next((l for l in reversed(lines[:n]) if re.match(r"\S", l) and not l.startswith(("}", "#", "//"))), "")
        if ext == ".rs" and (re.match(r"(unsafe )?impl\b.* for ", block) and lines[n][:1].isspace() or name.endswith("tests")):
            continue
        if re.search(r"/(Tests|UITests|tests)/", f) and re.match(r"test|\w+Tests?$", name):
            continue
        out.append(f"{f}:{n + 1}: nothing uses `{name}`")

# The core's own: what only tests use, and what it answers that nobody asks for.
own = {f: re.sub(r"(?ms)^#\[cfg\(test\)\]\s*mod \w+ \{.*?^\}", "", t) for f, t in bare.items() if f.endswith((".rs", ".swift", ".cs", ".kt")) and not re.search(r"/(tests|Tests|UITests|examples|benches)/", f)}
used = collections.Counter(w for t in own.values() for w in re.findall(r"\w+", t))
for f, t in own.items():
    if not f.startswith("core/"):
        continue
    for m in re.finditer(r"^\s*pub(?:\([a-z]+\))? (?:unsafe )?(?:fn|const|static|struct|enum|type) (\w+)", t, re.M):
        if used[m[1]] == 1 and words[m[1]] > 1 and m[1] not in SEAMS:
            out.append(f"{f}:{t[:m.start(1)].count(chr(10)) + 1}: only tests use `{m[1]}`")
asked = collections.Counter(w for t in own.values() for w in re.findall(r'"(\w+)"', t))
for f, t in own.items():
    if f.startswith("core/chartizer-ffi/") or os.path.basename(f) in ("session.rs", "pointer.rs"):
        for m in re.finditer(r'^\s*(?:\w+ @ \(?)?((?:"\w+"(?: \| )?)+)\)?(?: if [^=]*)? =>', t, re.M):
            for n in re.findall(r'"(\w+)"', m[1]):
                if asked[n] == 1 and words[n] < 3:
                    out.append(f"{f}:{t[:m.start(1)].count(chr(10)) + 1}: nobody asks for `{n}`")

# What the docs name.
made = lambda q: subprocess.run(["git", "check-ignore", q, q.rstrip("/") + "/"], stdout=subprocess.DEVNULL).returncode == 0  # What a build makes.
quoted = "\n".join(own.values())
base = collections.defaultdict(list)
for f in files:
    base[os.path.basename(f)].append(f)
dirs = {d for f in files for d in [os.path.dirname(f)[:i] for i in [m.start() for m in re.finditer("/", os.path.dirname(f) + "/")]]}
known = set(words) | OTHERS | {re.sub(r".*/|\.\w+$", "", f) for f in files} | {"CHARTIZER_" + v for t in own.values() for v in re.findall(r'(?:\w*ebug|hook|env)\(.?"([A-Z_]+)"', t)}
for f, t in docs.items():
    for i, line in enumerate(t.split("\n"), 1):
        for q in re.findall(r"`([^`]+)`", line):
            for v in re.findall(r"\bCHARTIZER_[A-Z_0-9]+[A-Z0-9]\b", q):
                if v not in known:
                    out.append(f"{f}:{i}: no code reads {v}")
            p = re.match(r"(?:\./)?((?:[\w.-]+/)*[\w-]+\.(?:rs|swift|cs|kt|py|sh|ps1|yml|toml|json|txt|md))$", q)
            if p and not (os.path.isfile(p.group(1)) or os.path.basename(q) in base):
                if not re.search(re.escape(os.path.basename(q)), "\n".join(source.values())):
                    out.append(f"{f}:{i}: there is no {q}")
            if re.match(r"(core|apps|scripts|docs)/[\w./-]*$", q) and not os.path.exists(q.rstrip("/")) and not made(q):
                out.append(f"{f}:{i}: there is no {q}")
            for w in re.findall(r"^(?:\w+(?:::|\.))*(\w*[a-z][A-Z_]\w*)(?:\(.*\))?$", q) if f'"{q}"' not in quoted else []:
                if w not in known:
                    out.append(f"{f}:{i}: no code has `{q}`")

# What the comments name.
known |= OUTSIDE | set(base)
for f, t in source.items():
    for m in re.finditer(r"(?m)(?:^|[ \t;{}(,])//(.*)$", t) if f.endswith(CODE) else ():
        for w in re.findall(r"(?<![\w./-])[A-Z][a-z0-9]+(?:[A-Z][a-z0-9]*)+\b|(?<![\w./-])[\w.-]+\.(?:rs|swift|cs|kt|py|sh)\b|(?<=`)\w*[a-z](?:_|[A-Z])\w+(?=`)", m[1]):
            if w not in known:
                out.append(f"{f}:{t[:m.start(1)].count(chr(10)) + 1}: there is no {w}")
out = sorted(set(out))
if out:
    print("Leftovers (CLAUDE.md, \"Keep it current, small and consistent\"): delete them, or correct what the page says:")
    print("\n".join("  " + o for o in out))
sys.exit(1 if out else 0)
