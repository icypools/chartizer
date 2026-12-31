#!/usr/bin/env python3
"""The Mac app under a mouse and its keys: real events in a test copy (scripts/mac-gestures.m), what they do read from the
app's state (CHARTIZER_UITEST), and how often the chart is drawn meanwhile. Run it before every install. The display is
woken and kept on: macOS passes no hover on while it sleeps. A step that needs the hover and fails while someone uses the
Mac says so and is done again once the Mac has been left alone; a second failure counts.

  scripts/mac-gestures.py [app, default dist/Chartizer.app]

A two-finger pinch can't be made on a Mac: scripts/ios-ui-tests.sh pinches the same chart code on the iPhone.
"""
import ctypes, importlib, json, os, pathlib, re, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
COPY = "gestures"
# A key's code, character and what is held (NSEvent).
BACKSPACE, DELETE, ESCAPE, UNDO = "key 51 127 0", "key 117 63272 0", "key 53 27 0", "key 6 122 1048576"

CG = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
CG.CGEventSourceSecondsSinceLastEventType.restype = ctypes.c_double
CG.CGEventSourceSecondsSinceLastEventType.argtypes = [ctypes.c_int32, ctypes.c_uint32]


def unused():
    """Seconds since somebody last used the mouse or the keys (the test's own events don't count)."""
    return CG.CGEventSourceSecondsSinceLastEventType(1, 0xFFFFFFFF)


def main(app):
    tmp = pathlib.Path(tempfile.mkdtemp())
    lib, mouse, state = tmp / "mouse.dylib", tmp / "mouse.txt", tmp / "state.json"
    subprocess.run(["clang", "-dynamiclib", "-fobjc-arc", "-framework", "AppKit", ROOT / "scripts/mac-gestures.m", "-o", lib], check=True)
    mouse.write_text("")
    failed = []

    def now():
        try:
            return json.loads(state.read_text())
        except (OSError, ValueError):
            return {}

    def do(line):
        with mouse.open("a") as f:
            f.write(line + "\n")

    def step(name, line, ok, draws=0, wait=4, hover=None):
        """Does `line`; `ok(before, after)` has to hold soon, the chart drawn at least `draws` times on the way. `hover`:
        the point the mouse has to be over."""
        was, began, end = now(), time.time(), time.time() + wait
        if line:
            do(line)
        while True:
            time.sleep(0.1)
            s = now()
            good = bool(s) and ok(was, s) and s["paints"] - was.get("paints", 0) >= draws
            if good or time.time() > end:
                break
        if not good and hover and unused() < time.time() - began + 5:
            print("AGAIN", name, "(someone used the Mac meanwhile)", flush=True)
            until = time.time() + 300
            while unused() < 10 and time.time() < until:
                time.sleep(1)
            for dx in (-60, 0):  # (the first step's own move ends where the second would)
                if dx or not (line or "").startswith("move"):
                    do(f"move {hover[0] + dx} {hover[1]}")
                    time.sleep(1)
            return step(name, line, ok, draws, wait)
        print("PASS" if good else "FAIL", name, "" if good else f"(drawn {s.get('paints', 0) - was.get('paints', 0)} times; {({k: (was.get(k), s.get(k)) for k in s if was.get(k) != s.get(k)})})", flush=True)
        failed.extend([] if good else [name])
        time.sleep(0.5)

    tc = str(ROOT / "scripts/test-copy.sh")
    awake = subprocess.Popen(["caffeinate", "-d", "-u", "-t", "1200"])
    try:
        said = subprocess.run([tc, "start", COPY, app, "--", f"DYLD_INSERT_LIBRARIES={lib}", f"CHARTIZER_MOUSE={mouse}", f"CHARTIZER_UITEST={state}",
                               "CHARTIZER_SYMBOL=AAPL", "CHARTIZER_INTERVAL=D"], check=True, capture_output=True, text=True).stdout
        subprocess.run(["osascript", "-e", f'tell application id "local.chartizer.tc-{COPY}" to reopen'], check=True)
        step("the chart opens", None, lambda a, b: b["bars"] > 100 and b["spot"], wait=40)
        time.sleep(2)
        w, h = now()["size"]
        x, y = w * 0.5, h * 0.6  # from the bottom left, where the chart's corner is the window's
        axis = w - 30
        step("the crosshair follows the mouse", f"move {x} {y}", lambda a, b: b["crosshair"] is not None and b["crosshair"] != a["crosshair"], 5, hover=(x, y))
        step("a scroll zooms, drawn step by step", f"scroll {x} {y} 0 4 60", lambda a, b: b["view"][0] < a["view"][0] * 0.8, 30, hover=(x, y))
        step("the crosshair is still there", None, lambda a, b: b["crosshair"] is not None, hover=(x, y))
        step("a sideways scroll moves through time", f"scroll {x} {y} 6 0 40", lambda a, b: b["view"][1] > a["view"][1] + 1, 20, hover=(x, y))
        step("a drag moves the chart, drawn step by step", f"drag {x} {y} {x + 240} {y}", lambda a, b: b["view"][1] > a["view"][1] + 1, 10)
        step("a drag on the price axis stretches it", f"drag {axis} {y} {axis} {y - 80}", lambda a, b: a["auto"] and not b["auto"], 10)
        step("a double click there fits it again", f"double {axis} {y}", lambda a, b: b["auto"])
        step("a double click on the chart goes to the newest candle", f"double {x} {y}", lambda a, b: a["view"][1] > 0 > b["view"][1])
        step("a scroll the other way zooms out", f"scroll {x} {y} 0 -4 60", lambda a, b: b["view"][0] > a["view"][0] * 1.2 and b["spot"], 30, hover=(x, y))
        time.sleep(1)
        ex, ey = now()["spot"] or (0, 0)
        step("a click on an event bubble opens its card", f"click {ex} {h - ey}", lambda a, b: b["card"])
        step("a click beside it closes it", f"click {x} {y}", lambda a, b: not b["card"])

        # What is selected goes with Backspace or Delete, whatever had the keys before.
        os.environ["CHARTIZER_SOCKET"] = re.search(r"^socket\S*\s+(\S+)", said, re.M)[1]
        ask = importlib.import_module("app-check").Bridge([str(ROOT / app / "Contents/MacOS/chartizer-mcp")])
        ask("add_indicator", name="VWAP", anchor="month")
        step("an anchored VWAP is on the chart", None, lambda a, b: "VWAP" in str(b["studies"]).upper() and b["line"])
        study = lambda s: (s["selected"] or "").startswith("st:")

        def by_line(name):
            lx, ly = now()["line"] or (0, 0)
            step(f"{name}: a click on its line selects it", f"click {lx} {h - ly}", lambda a, b: study(b))

        def by_legend(name):
            for ly in range(100, 20, -8):
                if not study(now()):
                    do(f"click 90 {h - ly}")
                    time.sleep(1)
            step(f"{name}: a click on its legend line selects it", None, lambda a, b: study(b))

        def gone(name, key):
            step(f"{name}: the key removes it", key, lambda a, b: a["studies"] and not b["studies"] and not b["selected"])
            step(f"{name}: undo brings it back", UNDO, lambda a, b: not a["studies"] and b["studies"] and b["line"])

        for name, before, symbol in (("after the chart", f"click {x} {y}", "AAPL"), ("after the watchlist", f"click {w + 90} {h - 150}", "SPY")):
            for select, key in ((by_line, BACKSPACE), (by_legend, BACKSPACE), (by_line, DELETE)):
                step(f"{name}: a click there", before, lambda a, b: b["symbol"] == symbol and b["bars"] > 100 and b["line"], wait=20)
                select(name)
                gone(name, key)
            step(f"{name}: a click there", before, lambda a, b: b["symbol"] == symbol and b["bars"] > 100 and b["line"], wait=20)
            by_line(name)
            step(f"{name}: Escape deselects it", ESCAPE, lambda a, b: a["selected"] and not b["selected"] and b["studies"])
    finally:
        subprocess.run([tc, "stop", COPY], stdout=subprocess.DEVNULL)
        subprocess.run(["rm", "-rf", str(tmp)])
        awake.terminate()
    print("Mac gestures:", "FAILED" if failed else "OK")
    return not failed


if __name__ == "__main__":
    os.chdir(ROOT)
    sys.exit(not main(sys.argv[1] if len(sys.argv) > 1 else "dist/Chartizer.app"))
