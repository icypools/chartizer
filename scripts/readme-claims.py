#!/usr/bin/env python3
"""README "Features" claims read back through AI control, for CI evidence on the Mac, Linux and Windows.

Drives a running app through its chartizer-mcp bridge (one process, one request at a time) and, for each claim, records
what the app answered and a screenshot where one shows it. Claim ids are the README validation's rows (C1 13 chart
types … T3 sync, W3 search); captures are named <claim>-<what>.png so the evidence table can be filled from them.

  scripts/readme-claims.py --mcp <chartizer-mcp> --out <dir> [--platform mac|linux|windows]

The bridge finds the app as it always does (CHARTIZER_SOCKET, else the platform's default socket or pipe). Writes
<dir>/claims.txt (one line per check: claim, check, PASS / FAIL / SKIP, what was read) and <dir>/claims.json (the full
answers). A failed check is reported, never fatal: the exit status is 0 unless the bridge can't be reached, so the
workflow step keeps the evidence of what works and what doesn't (a "::warning::" line per FAIL in CI's log).
Run it against an app started with live data (not CHARTIZER_DEMO) and, for S5, CHARTIZER_FAKE_FRESH=etrade.
"""
import argparse
import base64
import json
import os
import queue
import subprocess
import sys
import threading
import time


class Fail(Exception):
    pass


class Mcp:
    def __init__(self, exe):
        self.p = subprocess.Popen([exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", bufsize=1)
        self.q = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()
        self.n = 1
        r = self.request("initialize", {"protocolVersion": "2025-06-18"}, 30)
        if r.get("result", {}).get("serverInfo", {}).get("name") != "chartizer":
            raise SystemExit(f"readme-claims: no chartizer server: {r}")

    def _read(self):
        for line in self.p.stdout:
            line = line.strip()
            if line:
                try:
                    self.q.put(json.loads(line))
                except ValueError:
                    pass
        self.q.put(None)

    def request(self, method, params, timeout=90):
        self.n += 1
        me = self.n
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": me, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()
        end = time.time() + timeout
        while True:
            left = end - time.time()
            if left <= 0:
                raise Fail(f"{method}: no answer in {timeout} s")
            try:
                m = self.q.get(timeout=left)
            except queue.Empty:
                raise Fail(f"{method}: no answer in {timeout} s")
            if m is None:
                raise SystemExit("readme-claims: the bridge closed")
            if m.get("id") == me:
                return m

    def call(self, name, args=None, timeout=90):
        """The tool's answer: its first content item (text parsed as JSON when it is JSON). Fail on an error."""
        m = self.request("tools/call", {"name": name, "arguments": args or {}}, timeout)
        res = m.get("result")
        if res is None:
            raise Fail(f"{name}: {m.get('error')}")
        c = (res.get("content") or [{}])[0]
        if res.get("isError"):
            raise Fail(f"{name}: {c.get('text', res)}")
        if c.get("type") == "image":
            return c
        t = c.get("text", "")
        try:
            return json.loads(t)
        except ValueError:
            return t


def short(v, n=400):
    s = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)
    return s if len(s) <= n else s[: n - 1] + "…"


def main():
    # Windows consoles default to a code page that can't print every answer (an arrow in the sync status).
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except (AttributeError, ValueError):
            pass
    ap = argparse.ArgumentParser()
    ap.add_argument("--mcp", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--platform", default=sys.platform)
    ap.add_argument("--scenario", default="all", help="all (every claim), or one capture for a copy started with its own "
                    "debug hooks: signin-ended (CHARTIZER_FAKE_ENDED), fill-cache, offline-financials (CHARTIZER_OFFLINE), "
                    "theme-editor (a custom theme made; start the next copy with CHARTIZER_THEME_EDIT=<its id>), "
                    "select (CHARTIZER_SELECT=line)")
    o = ap.parse_args()
    os.makedirs(o.out, exist_ok=True)
    m = Mcp(o.mcp)
    lines, full = [], []

    def note(cid, what, status, detail):
        lines.append(f"{cid} {what} {status} {short(detail)}")
        full.append({"claim": cid, "check": what, "status": status, "detail": detail})
        print(lines[-1], flush=True)
        if status == "FAIL" and os.environ.get("GITHUB_ACTIONS"):
            print(f"::warning::README claim {cid} ({what}) not shown on {o.platform}: {short(detail, 200)}", flush=True)

    def check(cid, what, fn):
        try:
            note(cid, what, "PASS", fn())
        except Fail as e:
            note(cid, what, "FAIL", str(e))
        except Exception as e:  # a shape this script didn't expect: still evidence, not a crash
            note(cid, what, "FAIL", f"{type(e).__name__}: {e}")

    def need(cond, why):
        if not cond:
            raise Fail(why)

    def shot(cid, name, wait=2.5):
        """A screenshot of the app as it is now: <out>/<cid>-<name>.png."""
        time.sleep(wait)
        img = m.call("screenshot", {}, 60)
        need(isinstance(img, dict) and img.get("data"), f"no image: {short(img)}")
        path = os.path.join(o.out, f"{cid.lower()}-{name}.png")
        with open(path, "wb") as f:
            f.write(base64.b64decode(img["data"]))
        return os.path.basename(path)

    def chart(symbol, tf=None, wait=4):
        m.call("set_symbol", {"symbol": symbol})
        if tf:
            m.call("set_timeframe", {"timeframe": tf})
        time.sleep(wait)

    def both(cid, name, fn):
        """A check whose evidence is a read-back plus a screenshot."""
        def run():
            r = fn()
            return {"read": r, "shot": shot(cid, name)}
        check(cid, name, run)

    def finish():
        write_results(o.out, lines, full, o.scenario)

    if o.scenario != "all":
        sc = o.scenario
        if sc == "signin-ended":
            # S5: a broker's sign-in the broker ended (dummy credential): read back as needs_reconnect, the prompt shown.
            def ended():
                s = m.call("list_data_sources", {"symbol": "AAPL"}).get("sources", [])
                st = {x.get("broker"): x.get("sign_in") for x in s}
                need(st.get("etrade") == "needs_reconnect", st)
                return st
            both("S5", "signin-ended", ended)
        elif sc == "fill-cache":
            # S6: charts and AAPL's financials loaded with the network on (the cache filled for the next copy).
            for sym in ("AAPL", "MSFT", "COINBASE:BTCUSD"):
                chart(sym, "D", 4)
            check("S6", "financials-online", lambda: (m.call("open_panel", {"panel": "financials", "symbol": "AAPL"}), time.sleep(8), shot("S6", "cache-online-financials"))[2])
        elif sc == "offline-financials":
            # S6: with no network (CHARTIZER_OFFLINE), the financials show the copy kept from the last run at once.
            check("S6", "financials-offline", lambda: (m.call("open_panel", {"panel": "financials", "symbol": "AAPL"}), time.sleep(5), shot("S6", "cache-offline-financials"))[2])
        elif sc == "theme-editor":
            # C13: the custom theme editor (open in the copy's style settings by CHARTIZER_THEME_EDIT).
            check("C13", "theme-editor", lambda: shot("C13", "theme-editor", 4))
        elif sc == "select":
            # C12: a line selected as a click would (a copy started with CHARTIZER_SELECT=line, Mac).
            check("C12", "select-line", lambda: shot("C12", "select-line", 3))
        elif sc == "make-theme":
            def made():
                t = m.call("create_theme", {"name": "CI editor theme", "from": "solar"})
                tid = t.get("id") if isinstance(t, dict) else None
                need(tid, short(t))
                print(f"THEME_ID={tid}", flush=True)
                return tid
            check("C13", "theme-made", made)
        else:
            raise SystemExit(f"readme-claims: unknown scenario {sc}")
        finish()
        m.p.stdin.close()
        return

    m.call("set_grid", {"rows": 1, "cols": 1})
    chart("SPY", "D")

    # C1: 13 chart types, each drawn.
    def c1():
        t = m.call("list_chart_types")
        need(len(t["chart_types"]) == 13, f"{len(t['chart_types'])} types: {t['chart_types']}")
        return t["chart_types"]
    check("C1", "list-chart-types", c1)
    types = []
    try:
        types = m.call("list_chart_types")["chart_types"]
    except Exception:
        pass
    for t in types:
        slug = "".join(ch if ch.isalnum() else "-" for ch in t.lower()).strip("-")
        check("C1", f"type-{slug}", lambda t=t, slug=slug: {"set": m.call("set_chart_type", {"type": t}), "shot": shot("C1", f"type-{slug}", 1.5)})
    try:
        m.call("set_chart_type", {"type": "Candles"})
    except Fail:
        pass

    # C2: 24 timeframes in five groups, starred favorites; a 1-minute chart.
    def c2():
        tf = m.call("get_timeframes")
        n = sum(len(g["intervals"]) for g in tf["groups"])
        need(n == 24 and tf.get("favorites"), f"{n} timeframes, favorites {tf.get('favorites')}")
        return {"count": n, "favorites": tf["favorites"]}
    check("C2", "timeframes-24", c2)
    both("C2", "tf-1m", lambda: m.call("set_timeframe", {"timeframe": "1m"}))
    m.call("set_timeframe", {"timeframe": "D"})

    # C3: log, percent, inverted, auto; the price axis stretched.
    for k in ("log", "percent", "invert"):
        both("C3", f"scale-{k}", lambda k=k: m.call("set_toggles", {"log": k == "log", "percent": k == "percent", "invert": k == "invert"}))
    m.call("set_toggles", {"log": False, "percent": False, "invert": False})

    def c3():
        ps = m.call("set_price_scale", {"stretch": 1.5})
        need(ps.get("auto") is False and abs(ps.get("stretch", 0) - 1.5) < 1e-6, ps)
        return ps
    both("C3", "stretch-auto-off", c3)
    m.call("set_toggles", {"auto": True})

    # C4: pan, zoom, zoom kept per chart (the candle width across timeframes).
    def c4():
        z = m.call("set_zoom", {"width": 12})
        p = m.call("pan_chart", {"bars": 80})
        return {"zoom": z, "pan": p}
    both("C4", "panned-zoomed", c4)

    def c4b():
        m.call("pan_chart", {"latest": True})
        m.call("set_timeframe", {"timeframe": "W"})
        time.sleep(3)
        z = m.call("get_zoom")
        need(abs(z.get("candle_width", 0) - 12) < 1.5, z)
        return z
    both("C4", "zoom-kept-weekly", c4b)
    m.call("set_timeframe", {"timeframe": "D"})

    # C5: a 2x2 grid with one chart on its own timeframe; a saved layout.
    def c5():
        m.call("set_grid", {"rows": 2, "cols": 2})
        g = m.call("set_pane_interval", {"chart": 2, "timeframe": "1h"})
        need(g["charts"][1]["own_timeframe"], g)
        return g
    both("C5", "grid-own-timeframe", c5)
    m.call("set_grid", {"rows": 1, "cols": 1})

    def c5b():
        m.call("save_layout", {"name": "CI layout"})
        ls = m.call("list_layouts")
        need("CI layout" in json.dumps(ls), ls)
        return ls
    check("C5", "layout-saved", c5b)

    # C7: the exchange's zone, another zone, and the own zone as a second time row (intraday).
    def c7():
        chart("AAPL", "15m", 3)
        r = m.call("set_time_zone", {"zone": "Asia/Tokyo", "show_local": True})
        return r
    both("C7", "tz-tokyo-own-zone-row", c7)
    m.call("set_time_zone", {"zone": "exchange"})

    # C10: the source label on a formula chart, and on the price pane (not an indicator pane).
    def c10a():
        chart("(NVDA+AMD)/2", "D")
        return m.call("list_data_sources", {"symbol": "(NVDA+AMD)/2"}).get("source_label")
    both("C10", "formula-label", c10a)

    def c10b():
        chart("AAPL", "D", 3)
        m.call("add_indicator", {"name": "RSI"})
        return m.call("list_data_sources", {"symbol": "AAPL"}).get("source_label")
    both("C10", "label-price-pane-with-rsi", c10b)
    try:
        m.call("remove_indicator", {"id": "RSI"})
    except Fail:
        pass

    # C11: earnings and dividend markers on real AAPL daily bars, and a marker's details.
    def c11():
        ev = m.call("get_events", {"symbol": "AAPL"})
        s = json.dumps(ev).lower()
        need("earn" in s and "dividend" in s, short(ev))
        return short(ev, 300)
    check("C11", "events-aapl", c11)

    def c11b():
        try:
            m.call("show_event_card", {"type": "dividend", "date": "1990-01-02"})
            raise Fail("a date far from any bubble opened a card")
        except Fail as e:
            import re
            hit = re.search(r"in view: (earnings|dividend) (\d{4}-\d\d-\d\d)", str(e))
            need(hit, f"no bubbles in view: {e}")
            return m.call("show_event_card", {"type": hit.group(1), "date": hit.group(2)})
    both("C11", "event-card", c11b)
    try:
        m.call("show_event_card", {"hide": True})
    except Fail:
        pass

    # C12: visual order (volume brought to the front, read back, reset).
    def c12():
        before = m.call("get_visual_order")
        m.call("set_visual_order", {"item": "volume", "move": "front"})
        after = m.call("get_visual_order")
        need(before != after, f"order unchanged: {short(after)}")
        return {"before": before, "after": after}
    both("C12", "visual-order-volume-front", c12)
    try:
        m.call("set_visual_order", {"reset": True})
    except Fail:
        pass

    # C13: light and dark, following the system; a custom theme made, exported and imported.
    both("C13", "dark-midnight", lambda: m.call("set_appearance", {"mode": "dark", "dark_theme": "midnight"}))
    both("C13", "light-solar", lambda: m.call("set_appearance", {"mode": "light", "light_theme": "solar"}))

    def c13():
        made = m.call("create_theme", {"name": "CI theme", "from": "paper", "light": {"background": "#FFF8E1"}, "dark": {"background": "#1A1A2E"}})
        text = m.call("export_theme", {"theme": "CI theme"})
        t = json.loads(text) if isinstance(text, str) else text
        t["name"] = "CI imported"
        imp = m.call("import_theme", {"json": json.dumps(t)})
        need("CI imported" in json.dumps(m.call("list_themes")) or "CI imported" in json.dumps(imp), short(imp))
        return {"created": short(made, 120), "exported": short(t, 160), "imported": short(imp, 120)}
    both("C13", "custom-theme-export-import", c13)
    check("C13", "follow-system", lambda: {"set": m.call("set_appearance", {"mode": "system"}), "now": m.call("get_appearance")})

    # I1: an indicator's inputs and guide levels changed.
    def i1():
        chart("SPY", "D", 2)
        m.call("add_indicator", {"name": "RSI", "params": {"Length": 9}})
        return m.call("update_indicator", {"id": "RSI", "levels": [25, 50, 75], "show_levels": True, "level_fill": True})
    both("I1", "rsi-levels-edited", i1)

    # I6: an indicator's settings saved as the default for new ones.
    def i6():
        m.call("update_indicator", {"id": "RSI", "params": {"Length": 9}, "save_as_default": True})
        m.call("remove_indicator", {"id": "RSI"})
        m.call("add_indicator", {"name": "RSI"})
        st = m.call("get_state")
        rsi = [s for s in st["indicators"] if s.get("short") == "RSI"]
        need(rsi and "9" in json.dumps(rsi[0]), short(rsi))
        return rsi
    both("I6", "rsi-default-saved", i6)
    try:
        m.call("update_indicator", {"id": "RSI", "reset": "shipped"})
        m.call("remove_indicator", {"id": "RSI"})
    except Fail:
        pass

    # I2: the eight moving-average types; the volume hidden and shown again.
    kinds = ["SMA", "EMA", "WMA", "HMA", "VWMA", "SMMA", "DEMA", "TEMA"]
    colors = ["#2962FF", "#FF9800", "#E91E63", "#00897B", "#7E57C2", "#795548", "#43A047", "#F44336"]
    both("I2", "ma-8-types", lambda: m.call("set_moving_averages", {"averages": [{"kind": k, "length": 10 + 10 * i, "color": c} for i, (k, c) in enumerate(zip(kinds, colors))]}))
    both("I2", "volume-hidden", lambda: m.call("set_visibility", {"key": "volume", "visible": False}))
    both("I2", "volume-back", lambda: m.call("set_visibility", {"key": "volume", "visible": True}))
    try:
        m.call("set_moving_averages", {"reset": "shipped"})
    except Fail:
        pass

    # I4: volume profiles, visible range and fixed period.
    def i4():
        a = m.call("add_indicator", {"name": "VPVR"})
        b = m.call("add_indicator", {"name": "VP"})
        time.sleep(3)
        return {"vpvr": short(a, 80), "vp": short(b, 80), "profile": short(m.call("get_volume_profile", {"id": "VP", "rows": False}), 200)}
    both("I4", "profiles", i4)
    for n in ("VPVR", "VP"):
        try:
            m.call("remove_indicator", {"id": n})
        except Fail:
            pass

    # I5: net dollar volume across crypto exchanges with the wash-trading filter.
    def i5():
        nv = m.call("get_net_volume", {"symbol": "COINBASE:BTCUSD", "timeframe": "D", "count": 3, "all_venues": True, "filter_outliers": True}, 120)
        s = json.dumps(nv).lower()
        need("venue" in s, short(nv))
        return short(nv, 400)
    check("I5", "net-volume-venues", i5)

    def i5b():
        chart("COINBASE:BTCUSD", "D", 3)
        return m.call("add_indicator", {"name": "Net $ Vol"})
    both("I5", "net-volume-pane", lambda: (i5b(), time.sleep(8))[0])
    try:
        m.call("remove_indicator", {"id": "Net $ Vol"})
    except Fail:
        pass

    # D1: 11 drawing tools; magnet mode on and a line drawn with it.
    def d1():
        t = m.call("list_chart_types")["drawing_tools"]
        need(len(t) == 11, f"{len(t)} tools: {t}")
        return t
    check("D1", "drawing-tools-11", d1)

    def d1b():
        chart("SPY", "D", 3)
        m.call("set_magnet_mode", {"on": True})
        b = m.call("get_bars", {"count": 30})
        t, h, lo = b["t"], b["h"], b["l"]
        d = m.call("add_drawing", {"tool": "Trend line", "points": [{"time": t[2], "price": lo[2] * 0.999}, {"time": t[-3], "price": h[-3] * 1.001}]})
        return {"drawn": d, "drawings": m.call("list_drawings")}
    both("D1", "magnet-trend-line", d1b)
    try:
        m.call("set_magnet_mode", {"on": False})
    except Fail:
        pass

    # S1: the free sources each answering.
    src = {"Yahoo": "AAPL", "Coinbase": "COINBASE:BTCUSD", "Kraken": "KRAKEN:BTCUSD", "Binance": "BINANCE:BTCUSDT", "OKX": "OKX:BTCUSDT",
           "Hyperliquid": "HYPERLIQUID:BTCUSD.P", "CNBC": "US10Y", "Deribit": "DVOL", "FRED": "FRED:UNRATE"}
    for name, sym in src.items():
        def s1(sym=sym):
            if sym.startswith("FRED:") and o.platform != "darwin" and o.platform != "mac":
                # Linux and Windows have no public FRED download: without a key the answer asks for one (fred.rs NEED_KEY).
                try:
                    b = m.call("get_bars", {"symbol": sym, "timeframe": "D", "count": 3}, 120)
                except Fail as e:
                    need("FRED key" in str(e), str(e))
                    return {"symbol": sym, "needs key": str(e)}
                need(b.get("c"), short(b))
                return {"symbol": sym, "close": b["c"][-1]}
            b = m.call("get_bars", {"symbol": sym, "timeframe": "D", "count": 3}, 120)
            need(b.get("c"), short(b))
            return {"symbol": sym, "close": b["c"][-1]}
        check("S1", f"source-{name.lower()}", s1)

    # S2: a coin's markets on each exchange (spot and perpetual), funding and open interest.
    check("S2", "crypto-feeds", lambda: short(m.call("list_crypto_feeds", {"symbol": "COINBASE:BTCUSD"}), 300))
    check("S2", "perp-funding-oi", lambda: m.call("get_perp_stats", {"symbol": "HYPERLIQUID:BTCUSD.P"}))

    # S3 / S8: index names and their markets.
    for cid, sym in (("S3", "US100"), ("S3", "US500"), ("S3", "US30"), ("S3", "US2000"), ("S8", "JP225"), ("S8", "KR200")):
        def ix(sym=sym):
            r = m.call("list_index_feeds", {"symbol": sym})
            return {"index": r.get("index"), "feeds": [f.get("feed") for f in r.get("feeds", [])]}
        check(cid, f"feeds-{sym.lower()}", ix)
    for cid, sym in (("S3", "US30"), ("S3", "US2000"), ("S8", "JP225"), ("S8", "KR200")):
        both(cid, f"chart-{sym.lower()}", lambda sym=sym: (chart(sym, "1h", 5), m.call("list_data_sources", {"symbol": sym}).get("source_label"))[1])

    # S5: the freshest quote wins between a broker and Yahoo (CHARTIZER_FAKE_FRESH: a made-up broker quote, newer).
    def s5():
        chart("AAPL", "D", 3)
        for _ in range(12):
            lab = m.call("list_data_sources", {"symbol": "AAPL"}).get("source_label") or ""
            if "Yahoo history" in lab:
                break
            time.sleep(5)
        need(os.environ.get("CHARTIZER_FAKE_FRESH") is None or "Yahoo history" in lab, f"label {lab!r}")
        return lab
    both("S5", "freshest-broker-label", s5)
    check("S5", "sign-in-states", lambda: [(x.get("broker"), x.get("sign_in")) for x in m.call("list_data_sources", {"symbol": "AAPL"}).get("sources", [])])

    # F3: 35 strategy presets; a strategy built and saved.
    def f3():
        p = m.call("list_strategy_presets")
        n = sum(len(g.get("presets", [])) for g in p) if isinstance(p, list) else 0
        need(n == 35, f"{n} presets")
        return n
    check("F3", "presets-35", f3)

    def f3b():
        m.call("build_strategy", {"symbol": "SPY", "preset": "Iron Condor"}, 120)
        time.sleep(3)
        m.call("save_strategy", {"name": "CI condor"})
        ls = m.call("list_strategies")
        need("CI condor" in json.dumps(ls), ls)
        return ls
    check("F3", "strategy-saved", f3b)

    # P1 / P2: a portfolio with a short and a holding in another currency, charted as PF:NAME; each holding's P&L.
    def p1():
        r = m.call("create_portfolio", {"name": "CIMIX", "start": "2025-01-02", "base_currency": "USD", "rebalance": "quarterly", "dividends": True, "chart": True,
                                        "holdings": [{"symbol": "SPY", "weight": 60, "side": "long"}, {"symbol": "TLT", "weight": 20, "side": "short"},
                                                     {"symbol": "7203.T", "weight": 40, "side": "long"}]}, 120)
        time.sleep(6)
        return r
    both("P1", "pf-chart", p1)
    check("P2", "holdings-pnl", lambda: short(m.call("get_portfolio_series", {"name": "CIMIX", "count": 2}, 120), 500))
    # (Windows shows panels as dialogs, one at a time: the strategy builder's is still open.)
    try:
        m.call("open_panel", {"panel": "none"})
    except Fail:
        pass
    both("P2", "portfolio-list", lambda: m.call("open_panel", {"panel": "portfolio"}))
    try:
        m.call("open_panel", {"panel": "none"})
    except Fail:
        pass

    # T2: undo and redo of a change.
    def t2():
        chart("SPY", "D", 2)
        m.call("add_indicator", {"name": "MACD"})
        m.call("undo_edit")
        a = [s.get("short") for s in m.call("get_state")["indicators"]]
        m.call("redo_edit")
        b = [s.get("short") for s in m.call("get_state")["indicators"]]
        need("MACD" not in a and "MACD" in b, {"after undo": a, "after redo": b})
        return {"after undo": a, "after redo": b}
    both("T2", "undo-redo", t2)

    # T3: sync status; T1: reset to defaults.
    check("T3", "sync-status", lambda: m.call("sync_status"))
    check("T1", "reset-to-defaults", lambda: (m.call("reset_to_defaults"), short(m.call("get_state"), 200))[1])

    # W3: symbol search across classes, economic data (FRED series) included.
    for q in ("unrate", "FRED:UNRATE", "unemployment rate", "eurusd", "us10y", "toyota"):
        def w3(q=q):
            hits = m.call("search", {"query": q}, 60)
            need(isinstance(hits, list) and hits, f"no results for {q!r}")
            return [h.get("symbol") for h in hits[:6]]
        check("W3", "search-" + "".join(ch if ch.isalnum() else "-" for ch in q.lower()), w3)

    finish()
    m.p.stdin.close()


def write_results(out, lines, full, scenario):
    """claims.txt / claims.json (all claims), or claims-<scenario>.txt / .json (one per scenario)."""
    name = "claims" if scenario == "all" else f"claims-{scenario}"
    with open(os.path.join(out, name + ".txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    with open(os.path.join(out, name + ".json"), "w", encoding="utf-8") as f:
        json.dump(full, f, ensure_ascii=False, indent=1)
    fails = sum(1 for x in full if x["status"] == "FAIL")
    print(f"readme-claims ({scenario}): {len(full) - fails} shown, {fails} not", flush=True)


if __name__ == "__main__":
    main()
