#!/usr/bin/env python3
"""A running app, driven through AI control on live data: what only a run shows. The app's windows, tabs, panels, Settings
and pictures, the network as this app reaches it, and undo from the bridge to the window. What the core answers by itself
its own tests check (core/chartizer-ffi/tests).

  scripts/app-check.py <out folder> mac [app, default dist/Chartizer.app]     starts and stops a test copy
  scripts/app-check.py <out folder> <the bridge: chartizer-mcp, or ssh <host> …>     an app that runs already

Prints PASS or FAIL for each check, keeps them in <out folder>/checks.txt and the pictures beside it, to be looked at.
Exit status 1 when one failed. SKIP is a check that failed while a source it needs was down, as the requests the app logged
tell ($CHARTIZER_NET_LOG, the app's own; over ssh a path there): the source refused them (429, 5xx), or there was no
connection and this script gets none either.
"""
import base64, json, os, pathlib, queue, re, subprocess, sys, threading, time
from net_log import outage, unanswered

# A symbol each source serves, and its hosts.
SOURCES = {"Yahoo": ("AAPL", "yahoo.com"), "Coinbase": ("COINBASE:BTCUSD", "coinbase.com"), "Kraken": ("KRAKEN:BTCUSD", "kraken.com"),
           "Binance": ("BINANCE:BTCUSDT", "binance.vision"), "OKX": ("OKX:BTCUSDT", "okx.com"),
           "Hyperliquid": ("HYPERLIQUID:BTCUSD.P", "hyperliquid.xyz"), "CNBC": ("US10Y", "cnbc.com"), "Deribit": ("DVOL", "deribit.com"),
           "FRED": ("FRED:UNRATE", "stlouisfed.org")}


class Bridge:
    """chartizer-mcp as an AI client talks to it."""

    def __init__(self, command):
        self.p = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", bufsize=1)
        self.lines, self.n = queue.Queue(), 0
        threading.Thread(target=lambda: [self.lines.put(line) for line in self.p.stdout], daemon=True).start()
        self.ask("initialize", {"protocolVersion": "2025-06-18"})

    def ask(self, method, params, timeout=120):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()
        end = time.time() + timeout
        while True:
            try:
                m = json.loads(self.lines.get(timeout=max(end - time.time(), 0.01)))
            except queue.Empty:
                raise AssertionError(f"{method}: no answer in {timeout} s")
            if m.get("id") == self.n:
                return m["result"]

    def __call__(self, command, /, **args):
        r = self.ask("tools/call", {"name": command, "arguments": args})
        c = r["content"][0]
        assert not r.get("isError"), f"{command}: {c.get('text')}"
        if c["type"] == "image":
            return base64.b64decode(c["data"])
        try:
            return json.loads(c["text"])
        except ValueError:
            return c["text"]


def run(out, app, requests):
    out.mkdir(parents=True, exist_ok=True)
    results = []

    def down(source):
        """What is wrong with a source, or None while it answers (or was never asked)."""
        asked = [r for r in requests() if r.split()[2].split("/")[0].endswith(SOURCES[source][1])][-10:]
        status = outage(asked)
        if status is None:
            return None
        if status > 0:
            return f"{source} is down (it answers {status})"
        url = "https://" + asked[-1].split()[2]
        try:
            code = subprocess.run(["curl", "-s", "-o", os.devnull, "-m", "15", "-w", "%{http_code}", url], capture_output=True, text=True).stdout
        except OSError:
            return None  # (No curl: nothing but the app says so.)
        return f"{source} is down (no connection)" if unanswered(int(code or 0)) else None

    def check(f, *args, tries=1, needs=None):
        name = " ".join([f.__name__.replace("_", " "), *filter(lambda a: isinstance(a, str), args)])
        for left in reversed(range(tries)):
            try:
                said = f(*args)
                results.append(f"PASS {name}{f': {said}' if said else ''}")
                break
            except Exception as e:
                if left:
                    time.sleep(10)
                else:
                    why = needs and down(needs)
                    results.append(f"SKIP {name}: {why}" if why else f"FAIL {name}: {type(e).__name__} {e}"[:600])
        print(results[-1], flush=True)

    def picture(name, wait=3):
        time.sleep(wait)
        png = app("screenshot")
        assert len(png) > 10_000, "an empty picture"
        (out / f"{name}.png").write_bytes(png)

    def chart(symbol, timeframe="D"):
        app("set_symbol", symbol=symbol)
        app("set_timeframe", timeframe=timeframe)
        for _ in range(40):
            s = app("get_state")
            if not s.get("loading") and s.get("last_bar"):
                return s
            time.sleep(0.5)
        raise AssertionError(f"{symbol} still loading after 20 s")

    def shorts():
        return [s["short"] for s in app("get_state")["indicators"]]

    def windows():
        return [w["window"] for w in app("list_windows")]

    def shown():
        """The windows of the first tab group and the one in front."""
        g = next(g for g in app("list_tabs") if any(t["window"] == 1 for t in g["tabs"]))
        return [t["window"] for t in g["tabs"]], g["showing"]

    def undo_and_redo():
        chart("AAPL")
        app("add_indicator", name="RSI")
        assert "RSI" in shorts()
        app("undo_edit")
        assert "RSI" not in shorts(), "undo left it"
        app("redo_edit")
        assert "RSI" in shorts(), "redo didn't bring it back"

    def chart_with_everything():
        for n in ("MACD", "VPVR", "VWAP"):
            app("add_indicator", name=n)
        app("add_compare", symbol="QQQ")
        b = app("get_bars", count=30)
        app("add_drawing", tool="Trend line", points=[{"time": b["t"][2], "price": b["l"][2]}, {"time": b["t"][-3], "price": b["h"][-3]}])
        picture("chart")
        app("set_appearance", mode="dark", dark_theme="midnight")
        picture("chart-dark")
        app("open_settings", section="appearance")
        picture("settings-dark")
        app("open_settings", close=True)
        app("set_appearance", mode="system", dark_theme="paper-dark")

    def grid():
        app("set_grid", rows=2, cols=2)
        g = app("set_pane_interval", chart=2, timeframe="1h")
        assert [c["own_timeframe"] for c in g["charts"]] == [False, True, False, False], g
        picture("grid", 6)
        app("set_grid", rows=1, cols=1)

    def windows_open_and_close():
        assert app("new_window")["window"] == 2 and windows() == [1, 2]
        picture("window-2", 4)
        app("close_window", window=2)
        assert windows() == [1]
        app("undo")
        assert windows() == [1, 2], "undo didn't open it again"
        # (Closed again before the app has shown it: it stays closed.)
        app("close_window", window=2)
        time.sleep(3)
        assert windows() == [1], "a window closed at once came back"

    def tabs_open_and_close():
        new = app("new_tab", symbol="MSFT")["window"]
        assert shown() == ([1, new], new), shown()
        app("select_tab", window=1)
        assert shown()[1] == 1, shown()
        app("close_tab", window=new)
        assert shown() == ([1], 1), shown()

    def event_card():
        chart("AAPL")
        try:
            app("show_event_card", type="dividend", date="1990-01-02")
        except AssertionError as e:
            kind, date = re.search(r"in view: (earnings|dividend) (\d{4}-\d\d-\d\d)", str(e)).groups()
        app("show_event_card", type=kind, date=date)
        picture("event-card")
        app("show_event_card", hide=True)

    def panel(name, args):
        app("open_panel", panel=name, **args)
        picture(f"panel-{name}", 6)
        app("open_panel", panel="none")

    def futures_curve():
        chart("CL1!")
        panel("curve", {})

    def settings(section):
        app("open_settings", section=section)
        picture(f"settings-{section}")
        app("open_settings", close=True)

    def strategy():
        app("build_strategy", symbol="SPY", preset="Iron Condor")
        assert app("get_payoff")
        picture("strategy")
        app("open_panel", panel="none")

    def watchlist_hides():
        assert app("show_watchlist", shown=False)["watchlist_shown"] is False
        picture("no-watchlist", 1)
        app("show_watchlist", shown=True)

    def source(name):
        try:
            bars = app("get_bars", symbol=SOURCES[name][0], timeframe="D", count=3)
        except AssertionError as e:
            assert name == "FRED" and "FRED key" in str(e), e  # off the Mac it needs the person's own
            return "asks for its key"
        assert bars["c"], bars
        return bars["c"][-1]

    def live_price():
        def last():
            return app("get_state")["last_bar"]
        first = chart("COINBASE:BTCUSD", "1m")["last_bar"]
        for _ in range(60):
            if last() != first:
                return
            time.sleep(0.5)
        raise AssertionError("bitcoin's price stood still for 30 s")

    def search(query):
        assert app("search", query=query)

    def portfolio():
        app("create_portfolio", name="CHECK", start="2025-01-02", chart=True, base_currency="USD", holdings=[
            {"symbol": "SPY", "weight": 60}, {"symbol": "TLT", "weight": 20, "side": "short"}, {"symbol": "7203.T", "weight": 40}])
        picture("portfolio-chart", 6)
        app("delete_portfolio", name="CHECK")

    check(undo_and_redo, needs="Yahoo")
    check(chart_with_everything, needs="Yahoo")
    check(grid)
    check(windows_open_and_close)
    check(tabs_open_and_close)
    check(event_card, needs="Yahoo")
    for name, args in {"financials": {"symbol": "MSFT", "tab": "Overview"}, "options": {}, "portfolio": {}, "screener": {}, "search": {"query": "toyota"}, "settings": {}}.items():
        check(panel, name, args)
    check(futures_curve, needs="Yahoo")
    for section in app("get_settings"):
        check(settings, section)
    check(strategy, needs="Yahoo")
    check(watchlist_hides)
    for name in SOURCES:
        check(source, name, tries=3, needs=name)
    check(live_price, needs="Coinbase")
    for query in ("unemployment rate", "eurusd", "7203"):
        check(search, query, tries=3, needs="Yahoo")
    check(portfolio, tries=2, needs="Yahoo")
    if not any(re.match(r"PASS source \w+: [\d.]", r) for r in results):
        results.append("SKIP live data: no source answered, so none of it was checked")
        print(results[-1])
    (out / "checks.txt").write_text("\n".join(results) + "\n", encoding="utf-8")
    passed, skipped = (sum(r.startswith(w) for r in results) for w in ("PASS", "SKIP"))
    print(f"App check: {passed} of {len(results)} passed{f', {skipped} skipped' if skipped else ''} ({out})")
    return passed + skipped < len(results)


def main(out, *how):
    log = os.environ.get("CHARTIZER_NET_LOG", "")

    def requests():
        if how[0] == "ssh":
            return subprocess.run([*how[:2], "cat", log], capture_output=True, text=True).stdout.splitlines()
        return pathlib.Path(log).read_text().splitlines() if os.path.exists(log) else []

    if how[0] != "mac":
        return run(pathlib.Path(out), Bridge(how), requests)
    log = str(pathlib.Path(out).resolve() / "requests.log")
    pathlib.Path(out).mkdir(parents=True, exist_ok=True)
    pathlib.Path(log).write_text("")
    built = pathlib.Path(how[1] if len(how) > 1 else "dist/Chartizer.app")
    copy = str(pathlib.Path(__file__).with_name("test-copy.sh"))
    try:
        said = subprocess.run([copy, "start", "check", built, "--", "CHARTIZER_WINDOW_STATE=shown", "CHARTIZER_WINDOW_AFTER=1", f"CHARTIZER_NET_LOG={log}"], check=True, capture_output=True, text=True).stdout
        subprocess.run(["osascript", "-e", 'tell application id "local.chartizer.tc-check" to reopen'], check=True)
        os.environ["CHARTIZER_SOCKET"] = re.search(r"^socket\S*\s+(\S+)", said, re.M)[1]
        time.sleep(8)
        return run(pathlib.Path(out), Bridge([built / "Contents/MacOS/chartizer-mcp"]), requests)
    finally:
        subprocess.run([copy, "stop", "check"], stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    sys.exit(main(*sys.argv[1:]))
