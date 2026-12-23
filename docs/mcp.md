# AI control (MCP)

On the Mac, Linux and Windows, Chartizer can be driven by an AI agent such as Claude Code or Claude Desktop through
the Model Context Protocol. It is off by default. The iPhone and Android have no AI control (no new way into the
phone).

1. In Chartizer, open Settings and turn on **Allow AI control (MCP)** (Settings → AI Control on the Mac; saved as
   `aiControl` in prefs.json, per device, never synced; Reset to defaults turns it off). The app then listens on a
   local channel only your user account can open. Nothing listens on the network:
   - Mac: the socket `~/Library/Application Support/Chartizer/control.sock`
   - Linux: `$XDG_RUNTIME_DIR/chartizer/control.sock` (else `~/.config/chartizer/control.sock`; mode 0600 in a 0700
     folder)
   - Windows: the named pipe `\\.\pipe\chartizer-control-<user name>`, opened to your account only
   - `CHARTIZER_SOCKET` overrides the socket or pipe for both the app and the bridge.
2. Register the bridge, `chartizer-mcp` (the same Rust program, `core/chartizer-mcp`, on every platform). It ships
   with the app: inside the Mac app (`Chartizer.app/Contents/MacOS/chartizer-mcp`), in the Linux tarball (and inside
   the AppImage: `--appimage-extract usr/bin/chartizer-mcp`) and in the Windows zip (`chartizer-mcp.exe`):

   ```bash
   claude mcp add chartizer -- /Applications/Chartizer.app/Contents/MacOS/chartizer-mcp
   ```

   Use the path where your copy lives. For Claude Desktop, add it under `mcpServers`:
   `{ "mcpServers": { "chartizer": { "command": "/path/to/chartizer-mcp" } } }`.

What an agent can't do: read or change API keys, broker sign-ins, the FRED key or the AI-control switch itself; those
stay with you in Settings (connecting a broker needs your keys and sign-in). It can read the cache's size (`get_cache_status`) but can't clear
it or remove the damaged files kept aside (both destructive).

The agent gets one tool for each feature:

- **Reading:** chart state, bars, quotes (`get_quotes`: with `extended` {price, label pre / post / night, change_percent, session} when a US stock has a pre-market, after-hours or overnight price), events, financials, analyst estimates (`get_estimates`), futures curves, symbol search, screenshots.
- **Changing:** symbol, timeframe, chart type and style, scale toggles, indicators and their panes (`list_panes`, `move_pane`,
  the price chart included), moving averages,
  the moving averages and the volume as indicators like the others (`list_indicator_types` lists them as
  `ma` and `volume`; `remove_indicator` takes them off, the volume's band going to the price; `add_indicator` puts them
  back, the averages as your default set; `update_indicator` with `visible` hides or shows them; each step undoable),
  compares, drawings, layouts, watchlists and sections, panels, preferences, reset to defaults.
- **Options:** `get_option_expiries`, `get_option_chain`, `get_greeks` (price/IV/greeks from inputs),
  `build_strategy` (preset or legs), `list_strategy_presets`, `apply_preset`, `add_option_leg`, `remove_option_leg`, `get_payoff`, `save_strategy`,
  `list_strategies`, `load_strategy`, `delete_strategy`, `set_payoff_range` (payoff chart zoom), `set_option_columns`,
  `set_option_strikes` (±N or all; `get_option_chain` takes `all_strikes`); `open_panel` with `options`.
- **Symbols:** `describe_symbol` also returns the parsed instrument (asset class, root, venue, contract month,
  option fields) and each data source's symbol for it (Yahoo, Schwab, E*TRADE, Tradier, Alpaca, tastytrade; IBKR by lookup).
- **Settings:** `open_settings` (open the Settings window on a section: general, appearance, chart, data, sync, ai;
  or close it), `get_settings` (every setting by section, with its value and whether it can be set), `set_setting`
  (section, key, value; undoable). Keys, sign-ins and AI control itself stay with the person.
- **Data sources:** `list_data_sources` (brokers, their order and status, `sign_in`: connected, needs_reconnect or
  never_connected (read-only: reconnecting is the person's, from the app's prompt or Settings), which source served a symbol's quotes,
  history and options, and `source_label`: the chart's source label as the app shows it bottom left of the chart,
  e.g. "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history", "Coinbase · BTC/USD · spot · live"), `set_data_sources` (order, on / off: only a connected broker can be switched on),
  `disconnect_broker`. Connecting and reconnecting need your keys and sign-in, in the app only.
- **Portfolios:** `list_portfolios`, `create_portfolio` (`from_watchlist` holds a watchlist's symbols, equally
  weighted; `from_basket` a sector fund's members, `xlk`, `xlf` …, weighted by market cap), `update_portfolio`, `delete_portfolio`,
  `get_portfolio_series` (value, drifted weights, P&L, rebalances, the geometric index, optionally net dollar volume);
  `get_net_volume` for any symbol or portfolio (venues counted and filtered); `add_indicator` / `update_indicator` take
  the Net Dollar Volume options (`mode`, `all_venues`, `perps`, `filter_outliers`, `exclude_venues`); `open_panel` with `portfolio`.
- **Screener:** `list_screens` (yours and the built-in ones), `list_screen_fields` (what a filter can be on, with
  units and choices), `run_screen` (a saved or built-in screen by `name`, or one described in the call: `universe`
  `us_stocks` / `us_etfs` / `sp500` / `nasdaq100` / a sector fund such as `xlk` / `watchlist:<name>`, `timeframe`
  `1h` / `1d` / `1w` / `1q` / `1y` for the technical filters, `filters` such as `{"field": "market_cap", "min": "10B"}`, `sort`,
  `desc`, `limit`; the answer has the matching symbols, ready for `watchlist_add` or `set_symbol`), `save_screen`,
  `rename_screen`, `delete_screen`; `open_panel` with `screener` (`query`: the screen to open).
- **Price axis:** `get_price_scale`, `set_price_scale` (auto-fit, or a stretch and shift of the fitted range; also per indicator pane).
- **Timeframes:** `get_timeframes` (the picker's groups, the starred ones and the current one); `set_preferences` stars them.
  `add_timeframe` / `remove_timeframe` add and remove a timeframe of your own (7m, 90m, 5h, 4D, 3W, 2M; `set_timeframe`
  takes it like any other), `fold_timeframe_group` folds a group of the picker.
- **Legend:** `set_preferences` `legend_folded` folds the chart legend's indicator rows to a count (the chevron under them), on every app and chart.
- **Extended-hours shading:** `set_preferences` `extended_hours_color` (hex or `theme`), `extended_hours_opacity`
  (pre/post-market, 0–40 %) and `overnight_opacity` (8 PM–4 AM ET, same color, 0–40 %, 0 turns it off).
- **Zoom:** `get_zoom`, `set_zoom` (candle width in points per bar, saved per chart, the same on every timeframe).
- **Loading:** right after a switch `get_state` says `loading: true` and has no `last_bar` until the new chart's bars are in.
- **Scroll:** `pan_chart` (by a number of bars, past the first or last bar into empty space, or back to the latest).
- **Extended-hours price line:** on daily and longer charts, when the quote's newest price is a pre-market,
  after-hours or overnight one, `get_state` shows it as `extended_price` (`{"price", "session", "shown"}`, or null);
  `set_setting` with section `chart`, key `extended_price_line` (true/false; undoable) shows or hides the line.
  `set_setting` with section `chart`, key `event_bubbles` (true/false; undoable) shows or hides the earnings and
  dividend bubbles, as the indicator picker's "Earnings & dividends" does.
- **Drawing:** `set_magnet_mode` (snap points to high, low, open or close; `get_state` shows `magnet_mode`).
- **Crypto feeds:** `list_crypto_feeds`, `set_crypto_feed`, `get_perp_stats` (`describe_symbol` shows the bar sources).
- **Index sources:** `list_index_feeds`, `set_index_feed` (`perp`, `futures`, `cash` or `automatic`) for CFD-style index names
  (NAS100, US500, US30, US2000, JP225, KR200 …); `get_perp_stats` works on an index showing its perpetual. `watchlist_add` takes `after`.
  The same two tools pick a commodity's source (USOIL, UKOIL, NATURALGAS, SILVER, COPPER, PLATINUM and their
  front-month futures CL1!, BZ1!, NG1!, GC1!, SI1!, HG1!, PL1!, PA1!, HO1!): `futures` or `perp`.
- **Futures contracts:** `list_contracts` (a future's choices: front month, next, third, then the dated contracts with
  their months, and which one the symbol is; `set_symbol` charts one), `watchlist_set_contract` (a watchlist row
  switched to another contract in place; undoable).
- **Symbol flags:** `list_flags` (the colors and every flagged symbol), `flag_symbol` (a color: red, blue, green,
  orange, purple, cyan, pink or an added one; `none` removes it), `unflag_all`, `add_flag_color` and
  `remove_flag_color` (colors of your own, up to 12); all undoable.
- **Sync:** `sync_status`, `sync_now`, `set_sync_enabled`, `export_settings`, `import_settings`.
- **Tabs:** `list_tabs`, `new_tab`, `select_tab`, `close_tab`.
- **Charts and windows:** grid layout, active chart, per-chart symbol and timeframe, shared timeframe, sync options,
  windows (open, close, list), watchlist panel.

Every change shows a "Changed by AI agent" note in the window with an Undo button. The agent also has an `undo` tool. `undo_edit` and `redo_edit` step through the app's whole history (the person's changes and the agent's), like ⌘Z and ⇧⌘Z.
The tool list (names, descriptions, parameters) comes from the Rust core's registry (`core/chartizer-ffi/src/control.rs`),
the same on every platform; the Mac app runs the commands that act on its windows and panels itself
(`apps/apple/Sources/Chartizer/Control.swift`, CoreControl.swift) and lets the core run the rest. A new feature needs
its tool in the registry and, where it acts on a shell's own state, the command in each desktop shell.

Every tool (147); a parameter a tool doesn't take is an error that lists the ones it does: `add_compare`, `add_drawing`, `add_flag_color`, `add_indicator`, `add_option_leg`, `add_section`, `add_timeframe`, `apply_preset`, `build_strategy`, `clear_pane_interval`, `close_tab`, `close_window`, `collapse_section`, `create_portfolio`, `create_theme`, `create_watchlist`, `delete_layout`, `delete_portfolio`, `delete_screen`, `delete_strategy`, `delete_theme`, `delete_watchlist`, `describe_symbol`, `disconnect_broker`, `export_settings`, `export_theme`, `flag_symbol`, `fold_timeframe_group`, `get_appearance`, `get_bars`, `get_cache_status`, `get_estimates`, `get_events`, `get_financials`, `get_futures_curve`, `get_greeks`, `get_net_volume`, `get_option_chain`, `get_option_expiries`, `get_payoff`, `get_perp_stats`, `get_portfolio_series`, `get_price_scale`, `get_quotes`, `get_settings`, `get_state`, `get_theme`, `get_time_zone`, `get_timeframes`, `get_visual_order`, `get_volume_profile`, `get_zoom`, `import_settings`, `import_theme`, `list_chart_types`, `list_contracts`, `list_crypto_feeds`, `list_data_sources`, `list_drawings`, `list_flags`, `list_index_feeds`, `list_indicator_types`, `list_layouts`, `list_panes`, `list_portfolios`, `list_screen_fields`, `list_screens`, `list_strategies`, `list_strategy_presets`, `list_tabs`, `list_themes`, `list_watchlists`, `list_windows`, `load_layout`, `load_strategy`, `move_indicator_pane`, `move_pane`, `move_watchlist`, `new_tab`, `new_window`, `open_panel`, `open_settings`, `pan_chart`, `redo_edit`, `remove_compare`, `remove_drawing`, `remove_flag_color`, `remove_indicator`, `remove_option_leg`, `remove_section`, `remove_timeframe`, `rename_layout`, `rename_screen`, `rename_section`, `rename_watchlist`, `reset_to_defaults`, `run_screen`, `save_layout`, `save_screen`, `save_strategy`, `screenshot`, `search`, `select_chart`, `select_tab`, `select_watchlist`, `set_appearance`, `set_chart_style`, `set_chart_sync`, `set_chart_type`, `set_crypto_feed`, `set_data_sources`, `set_grid`, `set_index_feed`, `set_magnet_mode`, `set_moving_averages`, `set_option_columns`, `set_option_strikes`, `set_pane_interval`, `set_pane_symbol`, `set_payoff_range`, `set_preferences`, `set_price_scale`, `set_setting`, `set_shared_timeframe`, `set_symbol`, `set_sync_enabled`, `set_theme`, `set_time_zone`, `set_timeframe`, `set_toggles`, `set_visibility`, `set_visual_order`, `set_zoom`, `show_event_card`, `show_watchlist`, `sync_now`, `sync_status`, `undo`, `undo_edit`, `unflag_all`, `update_indicator`, `update_portfolio`, `update_theme`, `watchlist_add`, `watchlist_move_symbol`, `watchlist_remove`, `watchlist_set_contract`.

## On Linux and Windows

The tool list, every argument check and most commands are the core's, shared by the three desktop apps
(`core/chartizer-ffi/src/control.rs`, also reachable as `cz_control` over the C ABI); each shell answers the window
commands itself. Each change shows a notice with Undo, and `undo` reverts the last one.
On Linux and Windows the window commands cover several windows and window tabs (`new_window`, `new_tab`, numbered
together in the order they opened), and `undo` reverts a window or grid command too.
The core lists every tool the Mac has, with the same names, parameters and descriptions
(core/chartizer-ffi/tests/control_more.rs compares with `tests/fixtures/swift-tools.json`, recorded from the Mac's
list by `RECORD_SWIFT_TOOLS=1 swift test --package-path apps/apple --filter ControlToolsTests`); `scripts/linux-checks.sh mcp` and
`scripts/windows-checks.ps1 mcp` drive the Linux and Windows apps through them.
