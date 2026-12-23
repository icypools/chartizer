#!/usr/bin/env python3
"""Flags what likely isn't UI in the apps' own code: it belongs in the Rust core (CLAUDE.md, "Everything that isn't UI goes in the core").

  scripts/check-app-logic.py           what is new, and exceptions nothing matches any more; exit 1 if any
  scripts/check-app-logic.py --list    every sign found, exceptions included
  scripts/check-app-logic.py --test    checks the checker on sample lines

It looks for signs, line by line, comments left out; it can't tell what code means. The signs:
  text     words a person reads, written in the app (the core's `words` has them)
  format   numbers or dates turned into text
  network  a request or a web address
  math     calculations beyond layout: powers, logarithms, sums, percentages, days in seconds
  price    arithmetic or a comparison on a price, a volume, a quantity
  date     calendar steps and time zones
  order    sorting, or picking the largest or smallest
  list     three names or more written out in the app (menu items, timeframes, symbols)
  rule     a decision on what a symbol, a study or a timeframe is
  default  a number, a word or "on" used when the core or a file gives none (0, 1 and "" are no values)
  setting  a setting read or written by its name in the app (a row of the core's brings its key, an item of the core's its id)
  file     a file or the system's settings read or written
  keep     data that stays in the app: a list, a table or an answer of the core in a static or a field that outlives a view
A line that is right where it is goes in scripts/app-logic-allowed.txt, under the reason why:
  # why these may stay
  <sign> <file under apps/> <part of the line>       one line; "x3" before the part: exactly three
  <sign> <file under apps/> *                        the whole file, when that is the file's job
What no pattern sees (an unusual calculation, a single value kept) is the reviewer's: the commit's "Logic:" line.
"""
import re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOWED = ROOT / "scripts/app-logic-allowed.txt"
APPS = [("apps/apple/Sources", ".swift"), ("apps/linux/src", ".rs"), ("apps/windows/Chartizer", ".cs"), ("apps/windows/Chartizer", ".xaml"), ("apps/android/app/src/main", ".kt")]
SKIP = {"bin", "obj", "build", "target", "shots"}

SIGNS = {
    "format": r'String\(format:|NumberFormatter|DateFormatter|ISO8601DateFormatter|\.formatted\(|specifier:|\.ToString\("[^"]|String\.Format|\.format\(|SimpleDateFormat|DateTimeFormatter|\{[\w.]*:[+.<>]?[\d.]*\.\d|\{[^{}"]*:(?:[NFPC]\d|0\.[0#]+|[HhMdy]{1,4}[:/ -])|format_(?:local|utc)|strftime',
    "network": r'URLSession|URLRequest|HttpClient|HttpURLConnection|openConnection|OkHttp|WebSocket|TcpStream|ureq|reqwest|NWConnection|"(?:https?|wss?)://',
    "math": r'\b(?:pow|powf|powi|log|log10|log2|ln|exp|sqrt|Pow|Log|Log10|Exp|Sqrt|stddev|average|Average|sumOf|Sum|sum)(?:::<\w+>)?\s*[({]|\.(?:reduce|fold)\s*[({]|[*/] ?100(?:\.0)?\b|\b(?:86_?400|3_?600|604_?800|31_?536_?000)\b',
    "price": r'\b(?:open|high|low|close|last|volume|bid|ask|previousClose|prevClose|strike|quantity|qty|cost|pnl|price)\b\)? (?:[-+*/]|[<>]=?) \(?[\w.]',
    "date": r'\bCalendar[.(]|\.Add(?:Days|Months|Years|Hours|Minutes)\(|\.(?:plus|minus)(?:Days|Months|Years|Weeks)\(|date\(byAdding|DayOfWeek|add_(?:days|months|years)|\bTimeZone(?:Info)?[.(]|ZoneId\.',
    "list": r'(?:\[|\{|(?:Of|Set|List)\()\s*"[^"]+"\s*,\s*"[^"]+"\s*,\s*"[^"]+"',
    "rule": r'(?:[=!]= ?|case )"(?:vwap|volume|sma|ema|rsi|macd|earnings|dividend|crypto|futures?|option|stock|etf|fund|index|forex|perp|\d+ ?[a-zA-Z]+|[DWMHY])"',
    "order": r'\.sorted\b|\.sort\w*\s*[({]|\.sort\(\)|\bOrderBy\w*\(|\.ThenBy|sortedBy|sortedWith|compareBy|\.(?:max|min)(?:By|_by|By\w+|_by_key)\s*[({]|\.(?:max|min)\(by:|\.(?:Max|Min)By\(',
    # (A stand-in that only means "nothing" is none: null, [], {}, a dash, the neutral grey.)
    "default": r'(?:\?\?|\?:|unwrap_or\(|opt(?:Int|Double|Long|String)\("[^"]*",) ?(?:-?(?!(?:0|1)(?:\.0)?[fL]?(?![\d.]))\d[\d._]*|"(?!null"|\[\]"|\{\}"|—"|…"|\?"|#(?:888888|787B86|000000)")[^"]+")|\?\? true|unwrap_or\(true\)|\?: true|optBoolean\("[^"]*", ?true',
    "setting": r'(?:[sS]etPrefs?|set_prefs|\b[pP]ref)\((?:\[|json!\(\{|new\(\) \{ \[)?\s*"\w',
    "file": r'UserDefaults|AppStorage|SceneStorage|[sS]haredPreferences|LocalSettings|DataStore|rememberSaveable|\bFile\.(?:Read|Write|Append|Open|Create)|StorageFile|\.(?:write|read)(?:Text|Bytes)\(|\.write\(to|(?:Data|String|Image)\(contentsOf(?:File)?:|\bfs::(?:read|write|File)|File::(?:open|create)|openFile(?:Out|In)put|open(?:Out|In)putStream|gio::Settings|(?:replace|load)_contents',
}
SIGNS = {k: re.compile(v) for k, v in SIGNS.items()}
# Data kept in an app, by language: fields and statics (never a local) whose type holds data, not controls or places on screen.
VIEWS = r"(?!.*(?:CGRect|CGFloat|Rect\b|Point\b|gtk::|adw::|glib::|Window\b|Ui>|Button|NSObjectProtocol|URLSession|Weak\b|StateVar|\bremember\b))"
KEEP = {
    ".swift": r"^ {0,4}(?!let )(?:@\w+ |nonisolated\(unsafe\) |private(?:\(set\))? |static |lazy )*(?:var|let) \w+(?:: ?(?:\[|Set<|\((?!.*->))[^{=]*(?:=|$|\?$)| = (?:Set<|\[)|.*NSCache)|^(?: {0,4}(?:private )?static |(?:private |fileprivate )?)(?:var|let) \w+.*= .*(?:[cC]all|answer|command)\(",
    ".kt": r"^ {0,4}(?:private |internal )?va[lr] \w+.*(?:mutable(?:State)?(?:Map|List|Set)Of|HashMap|LruCache|by lazy|mutableStateOf(?:<(?:JSON|List|Map|Set)|\((?:JSON|core|empty|listOf|mapOf)))|^private var \w+: JSON",
    ".cs": r"^ {0,8}(?:private |internal |public |static |readonly )+(?:(?:Concurrent)?Dictionary<|HashSet<|List<|Queue<|Json(?:Node|Object|Array)\b)[^(]*(?:;|=(?!>))",
    ".rs": r"^ {0,4}(?:pub(?:\(crate\))? )?(?:static )?\w+: (?!Rc<dyn)(?:.*(?:RefCell|Lock|Mutex)<.*(?:HashMap|HashSet|Vec|Value|String)\b.*)[,;(]|thread_local!\(static",
}
KEEP = {k: re.compile(VIEWS + "(?:" + v + ")") for k, v in KEEP.items()}
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"')
# Lines only a developer sees.
DEBUG = re.compile(r'\b(?:NSLog|print|println!|eprintln!|os_log|fatalError|precondition|assert\w*!?|panic!|expect|Log\.\w|Debug\.\w+|Console\.\w+|Trace\.\w+|Obsolete|Suppress\w*|DllImport|unreachable!|#\[)\s*\(?')
# Debug hooks (docs/dev.md) are no part of what the app does.
ENV = re.compile(r'\benvironment\[|\benv\["|CHARTIZER_[A-Z]|crate::env\(|Platform\.debug\(')
XAML_TEXT = re.compile(r'\b(?:Text|Content|Header|PlaceholderText|Title|Label|ToolTipService\.ToolTip|AutomationProperties\.Name)="(?!\{)([^"]*[A-Za-z]{2}[^"]*)"')


def words(text, ext):
    """Whether a line has text for a person: two words or more with a letter-only word, or a capitalised control label."""
    if ext == ".xaml":
        return bool(XAML_TEXT.search(text))
    if DEBUG.search(text):
        return False
    for m in STRING.finditer(text):
        s = re.sub(r'\\\([^)]*\)|\$\{[^}]*\}|\{[^}]*\}|\$\w+|\\.', " ", m.group(1)).strip()
        if re.search(r"(?:^|\s)[A-Z][a-z]+(?:[ ,.…!?]+[A-Za-z']+)+", s) or re.search(r"\b[a-z]{2,} [a-z]{2,} [a-z]{2,}\b", s):
            return True
    return bool(re.search(r'\b(?:Text|Button|Label|Toggle|Section|Menu|Picker|TextField|help|navigationTitle|accessibilityLabel|set_tooltip_text|set_title|with_label|set_label)\(\s*(?:Some\()?"[A-Z][a-z]+', text))


def strip(text, ext):
    """The lines without comments."""
    if ext == ".xaml":
        text = re.sub(r"<!--.*?-->", lambda m: "\n" * m.group().count("\n"), text, flags=re.S)
        return text.split("\n")
    text = re.sub(r'("(?:[^"\\\n]|\\.)*")|/\*.*?\*/|//[^\n]*', lambda m: m.group(1) or "\n" * m.group().count("\n"), text, flags=re.S)
    text = re.sub(r"css_classes\((?:\[[^\]]*\]|[^;\n]*?\])\)", "css()", text)
    return text.split("\n")


def signs(line, ext):
    if ENV.search(line):
        return []
    out = [k for k, r in SIGNS.items() if ext != ".xaml" and r.search(line)]
    keep = ["keep"] if ext in KEEP and KEEP[ext].search(line) else []
    return (["text"] if words(line, ext) else []) + out + keep


def scan():
    for folder, ext in APPS:
        for p in sorted((ROOT / folder).rglob("*" + ext)):
            if SKIP & set(p.relative_to(ROOT / folder).parts):
                continue
            for n, line in enumerate(strip(p.read_text(encoding="utf-8-sig"), ext), 1):
                code = " ".join(line.split())
                for k in signs(line, ext):
                    yield k, p.relative_to(ROOT / "apps").as_posix(), n, code


def allowed():
    """[(sign, file, part or "*", how many lines)], and what is wrong with the list itself."""
    out, bad, why = [], [], False
    for n, l in enumerate(ALLOWED.read_text(encoding="utf-8").split("\n"), 1):
        l = l.strip()
        if not l or l.startswith("#"):
            why = l.startswith("#") and len(l) > 20 or (why and bool(l))
            continue
        m = re.match(r"(\w+) (\S+) (?:x(\d+) )?(.+)$", l)
        if not m or m[1] not in ("text", "keep", *SIGNS):
            bad.append(f"line {n} isn't '<sign> <file> <part of the line>': {l}")
        elif not why:
            bad.append(f"line {n} has no reason above it: {l}")
        else:
            out.append((m[1], m[2], m[4], int(m[3] or 1)))
    return out, bad


def check(found, allow):
    """What no exception covers, and the exceptions that don't fit what is there."""
    left, bad = list(found), []
    for sign, file, part, many in allow:
        hit = [f for f in left if f[0] == sign and f[1] == file and (part == "*" or part in f[3])]
        if not hit or part != "*" and len(hit) != many:
            bad.append(f"{sign} {file} {part}: {len(hit)} lines, not {many}" if hit else f"{sign} {file} {part}: no such line any more")
        if part == "*" or len(hit) <= many:
            left = [f for f in left if f not in hit]
    return left, bad


SAMPLES = [
    (".swift", 'Text("No results found")', "text"), (".kt", 'Button("Save") {}', "text"), (".xaml", '<TextBlock Text="Watchlist"/>', "text"),
    (".cs", 'var t = price.ToString("N2");', "format"), (".rs", 'format!("{:.2}", v)', "format"), (".kt", '"%.2f".format(v)', "format"), (".swift", 'String(format: "%.2f", v)', "format"),
    (".kt", 'val c = URL(u).openConnection()', "network"), (".rs", 'let u = "https://example.com/q";', "network"),
    (".swift", "let pct = change / base * 100", "math"), (".kt", "val s = xs.sumOf { it.v }", "math"), (".cs", "var r = Math.Log(a / b);", "math"),
    (".swift", "let up = q.close > q.open", "price"), (".kt", "val worth = quantity * price", "price"),
    (".swift", "Calendar.current.isDateInToday(d)", "date"), (".cs", "d.AddDays(-7)", "date"), (".kt", "ZoneId.of(z)", "date"),
    (".rs", "rows.sort_by(|a, b| a.v.total_cmp(&b.v));", "order"), (".kt", "rows.sortedBy { it.name }", "order"), (".cs", "rows.OrderBy(r => r.Name)", "order"),
    (".kt", 'val tf = listOf("1m", "5m", "1h")', "list"), (".swift", 'for t in ["Copy", "Rename", "Delete"] {', "list"),
    (".kt", 'if (kind == "crypto") show()', "rule"), (".swift", 'case "volume": break', "rule"),
    (".swift", 'let n = p["length"] as? Int ?? 14', "default"), (".rs", 'v["w"].as_f64().unwrap_or(1.5)', "default"), (".kt", 'p.optBoolean("on", true)', "default"), (".cs", 'var s = (string?)p["k"] ?? "system";', "default"),
    (".cs", 'if (On(Pref("draw.magnet"))) return;', "setting"), (".swift", 'Core.shared.setPrefs(["chart.eth": true])', "setting"), (".kt", 'model.setPref(r.text("key"), v)', None),
    (".swift", 'let s = UserDefaults.standard.string(forKey: k)', "file"), (".rs", 'let t = std::fs::read_to_string(p);', "file"),
    (".swift", '    private var quotes: [String: Quote] = [:]', "keep"), (".kt", 'private val seen = HashMap<String, JSONObject>()', "keep"),
    (".cs", '    private static readonly Dictionary<string, JsonNode> rows = new();', "keep"), (".rs", '    static ROWS: RefCell<HashMap<String, Value>> = RefCell::default();', "keep"),
    (".swift", '    @StateVar private var frames: [String: CGRect] = [:]', ""), (".rs", '    bars: RefCell<Vec<gtk::Box>>,', ""), (".swift", '    let rows: [String]', ""),
    (".swift", 'Text(W("noResults")).padding(12)', ""), (".kt", 'val t = r.optString("text", "")', ""), (".rs", 'let x = (w - 2.0 * GAP) / 2.0;', ""), (".cs", 'var ops = (string?)r["ops"] ?? "[]"; // sorted, 14%', ""),
]


def test():
    bad = [f"{ext} {line!r}: {got or 'nothing'}, not {want or 'nothing'}" for ext, line, want in SAMPLES
           for got in [signs(strip(line, ext)[0], ext)] if (want not in got if want else got)]
    found = [("math", "a.kt", 1, "x * 100"), ("math", "a.kt", 2, "y * 100")]
    if [len(check(found, [("math", "a.kt", p, n)])[k]) for p, n, k in (("x", 1, 0), ("*", 1, 0), ("* 100", 1, 1), ("* 100", 1, 0), ("z", 1, 1))] != [1, 0, 1, 2, 1]:
        bad.append("exceptions")
    print("\n".join(bad) or f"check-app-logic: {len(SAMPLES)} samples OK")
    return bool(bad)


def main():
    if sys.argv[1:] == ["--test"]:
        return test()
    found = list(scan())
    if sys.argv[1:] == ["--list"]:
        for k, f, n, code in found:
            print(f"{k:8}{f}:{n}: {code[:230]}")
        return 0
    allow, bad = allowed()
    left, stale = check(found, allow)
    if left:
        print("Looks like logic or kept data in an app. Everything that isn't UI goes in the Rust core (CLAUDE.md): move it there and call it, or, when it is")
        print("only this system's look or its own services, add the line to scripts/app-logic-allowed.txt with the reason:")
        for k, f, n, code in left:
            print(f"  {k:8}apps/{f}:{n}: {code[:160]}")
    for b in bad + stale:
        print(f"scripts/app-logic-allowed.txt: {b}")
    return int(bool(left or bad or stale))


if __name__ == "__main__":
    sys.exit(main())
