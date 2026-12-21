#!/usr/bin/env python3
"""Drives test copies of the Mac app over their control sockets with the same script of AI-control calls (every
command: valid calls, bad and missing arguments, errors) and compares the answers.

  scripts/control-compare.py record <socket> <out.json>          run the script on one copy, write its answers
  scripts/control-compare.py compare <a.json> <b.json>            compare two recordings (exit 1 on a difference)
  scripts/control-compare.py both <socket a> <socket b> <dir>     run both copies at the same time, call by call

Start the copies with scripts/test-copy.sh (one per app). Live data drifts between runs: numbers are compared within
2 % (prices, volumes) and times / ids that change on every run are masked (see `mask`).
"""
import json, os, re, socket, sys, time

SCRATCH = os.environ.get("CONTROL_COMPARE_DIR", "/tmp")

# (command, args). Order matters: later calls read what earlier ones changed.
def script():
    exp = os.path.join(SCRATCH, "control-compare-export-{copy}.json")
    c = []
    add = lambda n, a=None: c.append((n, a or {}))
    # Unknown commands, bad requests, unknown and missing parameters, wrong types, bad choices.
    add("no_such_command")
    for n in ["get_state", "set_symbol", "add_indicator", "new_window", "open_settings", "set_setting", "close_window"]:
        add(n, {"zzz": 1})
    for n in ["set_symbol", "set_timeframe", "add_compare", "add_drawing", "add_indicator", "add_section", "close_tab", "collapse_section",
              "create_watchlist", "delete_layout", "describe_symbol", "get_greeks", "get_quotes", "get_theme", "get_volume_profile",
              "import_theme", "move_watchlist", "open_panel", "rename_layout", "search", "select_chart", "set_chart_type",
              "set_crypto_feed", "set_index_feed", "set_magnet_mode", "set_pane_interval", "set_pane_symbol", "set_setting",
              "set_shared_timeframe", "set_sync_enabled", "set_visibility", "show_watchlist", "watchlist_add", "watchlist_remove",
              "update_indicator", "update_portfolio", "update_theme", "delete_theme", "export_theme", "load_strategy", "save_strategy",
              "delete_strategy", "add_option_leg", "apply_preset", "get_portfolio_series", "export_settings", "import_settings"]:
        add(n)
    add("open_settings", {"section": "keys"})
    add("set_chart_type", {"type": "nope"})
    add("set_timeframe", {"timeframe": "7q"})
    add("close_window", {"window": 1})
    add("close_window", {"window": 0})
    add("set_pane_symbol", {"chart": 9, "symbol": "AAPL"})
    add("show_event_card", {})
    add("show_event_card", {"date": "13/12/2026"})
    add("set_setting", {"section": "ai", "key": "aiControl", "value": "false"})
    add("set_setting", {"section": "data", "key": "fredKey", "value": "x"})
    add("disconnect_broker", {"broker": "nope"})
    # Reads on the first-run state.
    for n in ["get_state", "list_chart_types", "list_indicator_types", "list_layouts", "list_watchlists", "list_themes", "get_appearance",
              "get_time_zone", "get_zoom", "get_price_scale", "list_panes", "get_visual_order", "list_drawings", "list_portfolios",
              "list_strategies", "list_strategy_presets", "list_windows", "list_tabs", "get_settings", "sync_status", "list_data_sources",
              "get_payoff", "undo_edit", "redo_edit"]:
        add(n)
    for s in ["general", "appearance", "chart", "data", "sync", "ai"]:
        add("get_settings", {"section": s})
    # Symbols and data (live: numbers drift).
    add("set_symbol", {"symbol": "AAPL"})
    add("set_timeframe", {"timeframe": "daily"})
    add("describe_symbol", {"symbol": "ESZ2026"})
    add("describe_symbol", {"symbol": "BTCUSD"})
    add("describe_symbol", {"symbol": "NAS100"})
    add("search", {"query": "apple"})
    add("get_bars", {"count": 5})
    add("get_bars", {"symbol": "MSFT", "timeframe": "W", "count": 3})
    add("get_quotes", {"symbols": ["AAPL", "MSFT"]})
    add("get_quotes", {"symbols": ["BTC-USD", "AAPL/MSFT"]})
    add("get_bars", {"timeframe": "7q"})
    add("get_bars", {"symbol": "BTC-USD", "timeframe": "1h", "count": 2})
    add("get_net_volume", {"symbol": "BTC-USD", "timeframe": "D", "count": 3})
    add("get_net_volume", {"symbol": "ETH-USD", "timeframe": "D", "count": 2, "all_venues": True, "exclude_venues": ["Kraken"]})
    add("get_net_volume", {"mode": "bogus"})
    add("get_net_volume", {"exclude_venues": ["Nowhere"]})
    add("get_events", {})
    add("list_crypto_feeds", {"symbol": "BTCUSD"})
    add("list_index_feeds", {"symbol": "NAS100"})
    add("list_contracts", {"symbol": "GC1!"})
    add("list_contracts", {"symbol": "USOIL"})
    add("list_contracts", {"symbol": "AAPL"})
    add("get_greeks", {"type": "call", "strike": 100, "spot": 100, "days": 30, "iv": 0.2, "rate": 0.04})
    add("get_greeks", {"type": "put", "strike": 95, "spot": 100, "days": 60, "iv": 0.3, "rate": 0.03, "model": "black76"})
    add("get_greeks", {"type": "swap", "strike": 95, "spot": 100})
    # Chart changes and their read-backs.
    add("set_chart_type", {"type": "line"})
    add("set_chart_type", {"type": "candles"})
    add("set_toggles", {"log": True})
    add("set_toggles", {"log": False, "percent": True})
    add("set_toggles", {"percent": False})
    add("set_chart_style", {"style": {"upBody": "#00FF00"}})
    add("set_chart_style", {"reset": True})
    add("add_indicator", {"name": "RSI"})
    add("add_indicator", {"name": "Bollinger Bands", "params": {"Length": 30}})
    add("add_indicator", {"name": "VWAP", "anchor": "week", "bands": [1, 2]})
    add("add_indicator", {"name": "nope"})
    add("add_indicator", {"name": "VP"})
    add("add_indicator", {"name": "VPVR"})
    add("get_volume_profile", {"id": "VP", "count": 2, "rows": False})
    add("get_volume_profile", {"id": "VP"})
    add("get_volume_profile", {"id": "VPVR", "rows": False})
    add("get_volume_profile", {"id": "VPVR", "from": "2026-10-01", "to": "2026-11-01", "rows": False})
    add("get_volume_profile", {"id": "RSI"})
    add("get_volume_profile", {"id": "nope"})
    add("remove_indicator", {"id": "VP"})
    add("remove_indicator", {"id": "VPVR"})
    add("update_indicator", {"id": "RSI", "params": {"Length": 10}, "color": "#FF0000"})
    add("update_indicator", {"id": "RSI", "precision": "2"})
    add("update_indicator", {"id": "nope"})
    add("list_panes")
    add("move_pane", {"id": "price", "index": 1})
    add("move_indicator_pane", {"id": "RSI", "height": 5000})
    add("get_visual_order")
    add("set_visual_order", {"item": "volume", "move": "front"})
    add("set_visual_order", {"reset": True})
    add("set_visibility", {"key": "volume", "visible": False})
    add("set_visibility", {"key": "volume", "visible": True})
    add("set_moving_averages", {"averages": [{"kind": "EMA", "length": 21}, {"kind": "SMA", "length": 200}]})
    add("set_moving_averages", {"reset": "shipped"})
    add("add_compare", {"symbol": "MSFT"})
    add("remove_compare", {"symbol": "MSFT"})
    add("remove_compare", {"symbol": "ZZZ"})
    add("add_drawing", {"tool": "horizontal", "points": [{"time": "2026-11-02", "price": 200}]})
    add("add_drawing", {"tool": "nope", "points": []})
    add("list_drawings")
    add("remove_drawing", {"all": True})
    add("set_magnet_mode", {"on": True})
    add("set_magnet_mode", {"on": False})
    add("set_zoom", {"width": 8})
    add("get_zoom")
    add("set_zoom", {"reset": True})
    add("set_price_scale", {"stretch": 2, "shift": 0.1})
    add("get_price_scale")
    add("set_price_scale", {"auto": True})
    add("pan_chart", {"bars": 10})
    add("pan_chart", {"latest": True})
    add("set_time_zone", {"zone": "utc"})
    add("get_time_zone")
    add("set_time_zone", {"zone": "Mars/Base"})
    add("set_time_zone", {"zone": "exchange"})
    add("set_appearance", {"mode": "dark"})
    add("get_appearance")
    add("set_appearance", {"mode": "system"})
    add("set_theme", {"theme": "ocean"})
    add("set_theme", {"theme": "paper"})
    add("set_preferences", {"flash_ticks": False})
    add("set_preferences", {"flash_ticks": True})
    add("get_state")
    add("undo")
    add("undo_edit")
    add("redo_edit")
    add("get_state")
    # Watchlists, sections, layouts.
    add("create_watchlist", {"name": "CC Test", "symbols": ["AAPL", "###Tech", "MSFT", "NVDA"]})
    add("create_watchlist", {"name": "CC Test"})
    add("watchlist_add", {"list": "CC Test", "symbol": "AMZN", "section": "Tech"})
    add("watchlist_add", {"list": "CC Test", "symbol": "GOOG", "after": "AAPL"})
    add("watchlist_remove", {"list": "CC Test", "symbol": "NVDA"})
    add("watchlist_remove", {"list": "CC Test", "symbol": "ZZZ"})
    add("add_section", {"list": "CC Test", "name": "More"})
    add("rename_section", {"list": "CC Test", "name": "More", "new_name": "Other"})
    add("watchlist_move_symbol", {"list": "CC Test", "symbol": "AAPL", "section": "Other"})
    add("watchlist_add", {"list": "CC Test", "symbol": "GC1!"})
    add("watchlist_set_contract", {"list": "CC Test", "symbol": "GC1!", "contract": "GC2!"})
    add("watchlist_set_contract", {"list": "CC Test", "symbol": "GC2!", "contract": "ZZZ"})
    add("watchlist_set_contract", {"list": "CC Test", "symbol": "AAPL", "contract": "GC2!"})
    add("watchlist_set_contract", {"list": "CC Test", "symbol": "GC2!"})
    add("collapse_section", {"name": "Tech", "collapsed": True})
    add("remove_section", {"list": "CC Test", "name": "Other"})
    add("rename_watchlist", {"list": "CC Test", "new_name": "CC Test 2"})
    add("move_watchlist", {"list": "CC Test 2", "direction": "left"})
    add("select_watchlist", {"list": "CC Test 2"})
    add("list_watchlists")
    add("delete_watchlist", {"list": "CC Test 2"})
    add("delete_watchlist", {"list": "nope"})
    add("save_layout", {"name": "CC Layout"})
    add("list_layouts")
    add("rename_layout", {"name": "CC Layout", "new_name": "CC Layout 2"})
    add("load_layout", {"name": "CC Layout 2"})
    add("delete_layout", {"name": "CC Layout 2"})
    add("load_layout", {"name": "nope"})
    # Themes.
    add("create_theme", {"name": "CC Theme", "from": "ocean", "light": {"background": "#FAFAFA"}})
    add("list_themes")
    add("get_theme", {"theme": "CC Theme"})
    add("update_theme", {"theme": "CC Theme", "dark": {"background": "#101010"}})
    add("export_theme", {"theme": "CC Theme"})
    add("delete_theme", {"theme": "CC Theme"})
    add("get_theme", {"theme": "nope"})
    add("set_theme", {"theme": "paper"})
    add("update_theme", {"theme": "nope", "name": "x"})
    add("create_theme", {"light": {"background": "#ABCDEF", "nope": "#000000", "ma2": "#123456"}, "dark": {"text": "red"}})
    add("update_theme", {"theme": "My theme", "name": "CC Two", "monospaced": True, "dark": {"series3": "#00FF00"}})
    add("list_themes")
    add("import_theme", {"json": '{"name": "CC Import", "light": {"background": "#EEEEEE"}, "dark": {"background": "#111111"}, "monospaced": true}'})
    add("get_appearance")
    add("delete_theme", {"theme": "CC Import"})
    add("delete_theme", {"theme": "CC Two"})
    add("set_appearance", {"mode": "dark"})
    add("set_theme", {"theme": "ocean", "variant": "light"})
    add("set_appearance", {"light_theme": "paper-dark"})
    add("set_appearance", {"dark_theme": "nope"})
    add("set_appearance", {"mode": "sometimes"})
    add("set_appearance", {"mode": "light", "light_theme": "ocean", "dark_theme": "paper-dark"})
    add("set_theme", {"theme": "Paper Dark"})
    add("set_theme", {"theme": "nope"})
    add("set_theme", {"theme": "paper", "reset_colors": True})
    add("set_appearance", {"mode": "system", "light_theme": "paper"})
    # Portfolios.
    add("create_portfolio", {"name": "CC PF", "holdings": [{"symbol": "AAPL", "weight": 60}, {"symbol": "MSFT", "weight": 40}], "start": "2025-01-02"})
    add("list_portfolios")
    add("update_portfolio", {"name": "CC PF", "rebalance": "monthly"})
    add("get_portfolio_series", {"name": "CC PF", "count": 3})
    add("get_portfolio_series", {"name": "CC PF", "count": 2, "timeframe": "W", "net_volume": True})
    add("get_portfolio_series", {"name": "nope"})
    add("get_net_volume", {"symbol": "CC PF", "timeframe": "D", "count": 2})
    add("delete_portfolio", {"name": "CC PF"})
    add("delete_portfolio", {"name": "nope"})
    add("create_portfolio", {"name": "CC Two", "holdings": [{"symbol": "spy", "weight": "70"}, {"symbol": "TLT", "weight": -20, "currency": "usd"}],
                             "start": "2024-02-29", "start_value": 5000, "base_currency": "eur", "dividends": True})
    add("create_portfolio", {"name": "cc two", "holdings": [{"symbol": "SPY", "weight": 10}]})
    add("create_portfolio", {"name": "CC Bad", "holdings": [{"symbol": "SPY"}]})
    add("create_portfolio", {"name": "CC Bad", "holdings": [{"symbol": "SPY", "weight": 10}], "start": "soon"})
    add("create_portfolio", {"name": "CC Empty"})
    add("update_portfolio", {"name": "PF:CC_TWO", "new_name": "CC Three", "rebalance": "weekly"})
    add("update_portfolio", {"name": "PF:CC_TWO", "new_name": "CC Three", "rebalance": "Yearly", "start": "2023-06-01T00:00:00Z"})
    add("list_portfolios")
    add("get_state")
    add("delete_portfolio", {"name": "CC Three"})
    add("set_preferences", {"extended_hours_opacity": 90, "extended_hours_color": "#336699", "favorite_timeframes": ["1d", "60m", "nope"],
                            "show_futures_names": True, "drawing_tools_folded": True})
    add("set_preferences", {"extended_hours_color": "theme", "extended_hours_opacity": 10, "favorite_timeframes": ["5m", "1h", "D"]})
    add("set_setting", {"section": "chart", "key": "time_zone", "value": "europe/london"})
    add("set_setting", {"section": "chart", "key": "time_zone", "value": "Mars/Base"})
    add("set_setting", {"section": "chart", "key": "right_margin", "value": "12.7"})
    add("set_setting", {"section": "chart", "key": "right_margin", "value": 51})
    add("set_setting", {"section": "Data Sources", "key": "broker_order", "value": "schwab, IBKR"})
    add("set_setting", {"section": "brokers", "key": "brokers_off", "value": ["alpaca", "zzz"]})
    add("set_setting", {"section": "data", "key": "brokers_off", "value": []})
    add("set_setting", {"section": "data", "key": "broker_order", "value": "ibkr,schwab,etrade,tastytrade,tradier,alpaca"})
    add("set_setting", {"section": "appearance", "key": "dark_theme", "value": "Ocean Dark"})
    add("set_setting", {"section": "appearance", "key": "dark_theme", "value": "paper"})
    add("set_setting", {"section": "appearance", "key": "mode", "value": "LIGHT"})
    add("set_setting", {"section": "appearance", "key": "mode", "value": "system"})
    add("set_setting", {"section": "general", "key": "show_futures_names", "value": "off"})
    add("set_setting", {"section": "general", "key": "flash_ticks", "value": "maybe"})
    add("set_setting", {"section": "data", "key": "fred_key_set", "value": "true"})
    add("set_setting", {"section": "chart", "key": "time_zone", "value": "exchange"})
    add("get_settings")
    add("get_state")
    # Options (live chains drift; the builder's state is compared).
    add("list_strategy_presets")
    add("build_strategy", {"open": False, "legs": [{"type": "call", "quantity": 1, "strike": 100, "expiry": "2027-01-15", "price": 5, "iv": 0.25}]})
    add("add_option_leg", {"type": "put", "strike": 90, "expiry": "2027-01-15", "price": 2, "iv": 0.3, "quantity": -1})
    add("get_payoff", {"points": 5})
    add("set_payoff_range", {"min": 50, "max": 150})
    add("set_payoff_range", {"reset": True})
    add("save_strategy", {"name": "CC Strat"})
    add("list_strategies")
    add("remove_option_leg", {"leg": 2})
    add("remove_option_leg", {"leg": 9})
    add("load_strategy", {"name": "CC Strat"})
    add("delete_strategy", {"name": "CC Strat"})
    add("remove_option_leg", {"all": True})
    add("set_option_columns", {"columns": ["bid", "ask", "iv"]})
    add("set_option_columns", {"columns": ["nope"]})
    add("set_option_columns", {"reset": True})
    add("set_option_strikes", {"count": 20})
    add("set_option_strikes", {"count": 2})
    add("set_option_strikes", {"reset": True})
    add("get_option_expiries", {"symbol": "AAPL"})
    # Feeds, data sources, settings.
    add("set_crypto_feed", {"symbol": "BTCUSD", "feed": "KRAKEN:BTCUSD"})
    add("set_crypto_feed", {"symbol": "BTCUSD", "feed": "default"})
    add("set_index_feed", {"symbol": "NAS100", "feed": "futures"})
    add("set_index_feed", {"symbol": "NAS100", "feed": "automatic"})
    add("set_index_feed", {"symbol": "NAS100", "feed": "nope"})
    add("set_data_sources", {"order": ["alpaca", "ibkr"]})
    add("set_data_sources", {"off": ["tradier"]})
    add("set_data_sources", {"on": ["tradier"]})
    add("set_data_sources", {"order": ["nope"]})
    add("set_setting", {"section": "general", "key": "flashTicks", "value": "false"})
    add("set_setting", {"section": "general", "key": "nope", "value": "1"})
    add("get_settings", {"section": "general"})
    add("export_settings", {"path": exp})
    add("import_settings", {"path": exp})
    add("import_settings", {"path": os.path.join(SCRATCH, "control-compare-missing.json")})
    # Windows, grid, tabs, panels.
    add("set_grid", {"rows": 1, "cols": 2})
    add("select_chart", {"chart": 2})
    add("select_chart", {"chart": 5})
    add("set_pane_symbol", {"chart": 1, "symbol": "msft"})
    add("set_pane_interval", {"chart": 1, "timeframe": "1h"})
    add("clear_pane_interval", {})
    add("set_shared_timeframe", {"timeframe": "W"})
    add("set_chart_sync", {"crosshair": True})
    add("list_windows")
    add("set_grid", {"rows": 1, "cols": 1})
    add("show_watchlist", {"shown": False})
    add("show_watchlist", {"shown": True})
    add("new_window")
    add("list_windows")
    add("close_window", {"window": 2})
    add("new_tab", {"symbol": "nvda"})
    add("list_tabs")
    add("select_tab", {"window": 1})
    add("close_tab", {"window": 2})
    add("close_tab", {"window": 7})
    add("open_panel", {"panel": "search", "query": "tesla"})
    add("open_panel", {"panel": "none"})
    add("open_settings", {"section": "chart"})
    add("open_settings", {"close": True})
    add("show_event_card", {"hide": True})
    add("screenshot")
    add("reset_to_defaults")
    add("get_state")
    add("get_settings")
    add("undo")
    add("undo")
    add("get_state")
    add("get_settings")
    add("undo_edit")
    add("get_state")
    add("redo_edit")
    add("redo_edit")
    add("get_state")
    return c


def call(sock, cmd, args):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(90)
    s.connect(sock)
    req = {"command": cmd} if cmd == "list" else {"command": cmd, "args": args}
    s.sendall((json.dumps(req) + "\n").encode())
    buf = b""
    while b"\n" not in buf:
        d = s.recv(1 << 20)
        if not d:
            break
        buf += d
    s.close()
    try:
        return json.loads(buf.split(b"\n")[0])
    except Exception:
        return {"raw": buf.decode(errors="replace")}


UUID = re.compile(r"[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}")
TIMES = {"last_sync", "time", "updated", "generated", "fetched", "asOf", "as_of"}


def mask(v, key=""):
    if isinstance(v, dict):
        if "image_png_base64" in v:
            return {"image_png_base64": "<png>"}
        return {k: mask(x, k) for k, x in v.items()}
    if isinstance(v, list):
        return [mask(x, key) for x in v]
    if isinstance(v, str):
        v = UUID.sub("<id>", v)
        v = v.replace(SCRATCH, "<scratch>")
        v = re.sub(r"0x[0-9a-f]{6,}", "0x<addr>", v)
        v = re.sub(r"custom-[0-9a-f]{8}", "custom-<id>", v)
        v = re.sub(r"export-[0-9]\.json", "export-<n>.json", v)
        return re.sub(r"/[^ ]*\.test-copies/[^/ ]+", "<copy>", v)
    return v


def same(a, b, path=""):
    """Differences between two masked answers (numbers within 2 %)."""
    if isinstance(a, bool) or isinstance(b, bool):
        return [] if a == b else [f"{path}: {a!r} vs {b!r}"]
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if a == b or abs(a - b) <= 0.02 * max(abs(a), abs(b)):
            return []
        return [f"{path}: {a!r} vs {b!r}"]
    if isinstance(a, dict) and isinstance(b, dict):
        out = []
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append(f"{path}.{k}: only in {'b' if k not in a else 'a'}")
            else:
                out += same(a[k], b[k], f"{path}.{k}")
        return out
    if isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            return [f"{path}: {len(a)} items vs {len(b)}"]
        out = []
        for i, (x, y) in enumerate(zip(a, b)):
            out += same(x, y, f"{path}[{i}]")
        return out
    return [] if a == b else [f"{path}: {json.dumps(a)[:200]} vs {json.dumps(b)[:200]}"]


def run(socks):
    tools = [call(s, "list", {}) for s in socks]
    out = [[{"command": "list", "answer": t}] for t in tools]
    for cmd, args in script():
        for k, s in enumerate(socks):
            t = time.time()
            a = json.loads(json.dumps(args).replace("{copy}", str(k)))
            r = call(s, cmd, a)
            out[k].append({"command": cmd, "args": args, "answer": r, "ms": round((time.time() - t) * 1000)})
        time.sleep(0.3)
    return out


def compare(a, b):
    diffs = 0
    for x, y in zip(a, b):
        d = same(mask(x["answer"]), mask(y["answer"]), x["command"])
        if d:
            diffs += 1
            print(f"== {x['command']} {json.dumps(x.get('args', {}))}")
            for line in d[:12]:
                print("   " + line)
    if len(a) != len(b):
        print(f"recordings differ in length: {len(a)} vs {len(b)}")
        diffs += 1
    print(f"{diffs} of {len(a)} answers differ")
    return diffs


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "record":
        json.dump(run([sys.argv[2]])[0], open(sys.argv[3], "w"), indent=1, sort_keys=True)
    elif what == "compare":
        sys.exit(1 if compare(json.load(open(sys.argv[2])), json.load(open(sys.argv[3]))) else 0)
    elif what == "both":
        a, b = run([sys.argv[2], sys.argv[3]])
        os.makedirs(sys.argv[4], exist_ok=True)
        for n, r in (("a", a), ("b", b)):
            json.dump(r, open(os.path.join(sys.argv[4], n + ".json"), "w"), indent=1, sort_keys=True)
        sys.exit(1 if compare(a, b) else 0)
    else:
        print(__doc__)
        sys.exit(2)
