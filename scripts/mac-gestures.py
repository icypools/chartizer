#!/usr/bin/env python3
"""The Mac app under a mouse: real events in a test copy (scripts/mac-gestures.m), what they do read from the app's state
(CHARTIZER_UITEST), and how often the chart is drawn meanwhile. Run it before every install. Up to three tries: someone
switching apps on the Mac meanwhile can take the hover away.

  scripts/mac-gestures.py [app, default dist/Chartizer.app]

A two-finger pinch can't be made on a Mac: scripts/ios-ui-tests.sh pinches the same chart code on the iPhone.
"""
import json, os, pathlib, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
COPY = "gestures"


def main(app):
    if b'"CGSSessionScreenIsLocked"=Yes' in subprocess.run(["ioreg", "-n", "Root", "-d1"], capture_output=True).stdout:
        sys.exit("Mac gestures: not run, the screen is locked (the system then sends no app a hover or a scroll)")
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

    def step(name, line, ok, draws=0, wait=4):
        """Does `line`; `ok(before, after)` has to hold soon, the chart drawn at least `draws` times on the way."""
        was, end = now(), time.time() + wait
        if line:
            with mouse.open("a") as f:
                f.write(line + "\n")
        while True:
            time.sleep(0.1)
            s = now()
            good = bool(s) and ok(was, s) and s["paints"] - was.get("paints", 0) >= draws
            if good or time.time() > end:
                break
        print("PASS" if good else "FAIL", name, "" if good else f"(drawn {s.get('paints', 0) - was.get('paints', 0)} times; {({k: (was.get(k), s.get(k)) for k in s if was.get(k) != s.get(k)})})")
        failed.extend([] if good else [name])
        time.sleep(0.5)

    tc = str(ROOT / "scripts/test-copy.sh")
    try:
        subprocess.run([tc, "start", COPY, app, "--", f"DYLD_INSERT_LIBRARIES={lib}", f"CHARTIZER_MOUSE={mouse}", f"CHARTIZER_UITEST={state}",
                        "CHARTIZER_SYMBOL=AAPL", "CHARTIZER_INTERVAL=D"], check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["osascript", "-e", f'tell application id "local.chartizer.tc-{COPY}" to reopen'], check=True)
        step("the chart opens", None, lambda a, b: b["bars"] > 100 and b["spot"], wait=40)
        time.sleep(2)
        w, h = now()["size"]
        x, y = w * 0.5, h * 0.6  # from the bottom left, where the chart's corner is the window's
        axis = w - 30
        step("the crosshair follows the mouse", f"move {x} {y}", lambda a, b: b["crosshair"] is not None and b["crosshair"] != a["crosshair"], 5)
        step("a scroll zooms, drawn step by step", f"scroll {x} {y} 0 4 60", lambda a, b: b["view"][0] < a["view"][0] * 0.8, 30)
        step("the crosshair is still there", None, lambda a, b: b["crosshair"] is not None)
        step("a sideways scroll moves through time", f"scroll {x} {y} 6 0 40", lambda a, b: b["view"][1] > a["view"][1] + 1, 20)
        step("a drag moves the chart, drawn step by step", f"drag {x} {y} {x + 240} {y}", lambda a, b: b["view"][1] > a["view"][1] + 1, 10)
        step("a drag on the price axis stretches it", f"drag {axis} {y} {axis} {y - 80}", lambda a, b: a["auto"] and not b["auto"], 10)
        step("a double click there fits it again", f"double {axis} {y}", lambda a, b: b["auto"])
        step("a double click on the chart goes to the newest candle", f"double {x} {y}", lambda a, b: a["view"][1] > 0 > b["view"][1])
        step("a scroll the other way zooms out", f"scroll {x} {y} 0 -4 60", lambda a, b: b["view"][0] > a["view"][0] * 1.2 and b["spot"], 30)
        time.sleep(1)
        ex, ey = now()["spot"] or (0, 0)
        step("a click on an event bubble opens its card", f"click {ex} {h - ey}", lambda a, b: b["card"])
        step("a click beside it closes it", f"click {x} {y}", lambda a, b: not b["card"])
    finally:
        subprocess.run([tc, "stop", COPY], stdout=subprocess.DEVNULL)
        subprocess.run(["rm", "-rf", str(tmp)])
    print("Mac gestures:", "FAILED" if failed else "OK")
    return not failed


if __name__ == "__main__":
    os.chdir(ROOT)
    sys.exit(not any(main(sys.argv[1] if len(sys.argv) > 1 else "dist/Chartizer.app") for _ in range(3)))
