# AI control (MCP)

On the Mac, Linux and Windows, an AI agent such as Claude Code or Claude Desktop can drive Chartizer through the Model
Context Protocol. It is off by default. The iPhone and Android have none (no new way into the phone).

1. In Chartizer's Settings, under AI Control, turn on **Allow AI control (MCP)**. It is a setting of this device, never
   synced, and Reset to Defaults turns it off. The app then listens on a local channel that only your user account can
   open, never on the network:
   - Mac: the socket `~/Library/Application Support/Chartizer/control.sock`
   - Linux: `$XDG_RUNTIME_DIR/chartizer/control.sock` (else `~/.config/chartizer/control.sock`)
   - Windows: the named pipe `\\.\pipe\chartizer-control-<user name>`
   - `CHARTIZER_SOCKET` overrides it for both the app and the bridge.
2. Register the bridge, `chartizer-mcp`, which ships with the app: in the Mac app's `Contents/MacOS`, in the Linux
   tarball (AppImage: `--appimage-extract usr/bin/chartizer-mcp`) and in the Windows zip:

   ```bash
   claude mcp add chartizer -- /Applications/Chartizer.app/Contents/MacOS/chartizer-mcp
   ```

   Claude Desktop: `{ "mcpServers": { "chartizer": { "command": "/path/to/chartizer-mcp" } } }`.

**What an agent can't do:** read or change API keys, broker sign-ins, the FRED key or the AI-control switch; connect or
reconnect a broker; clear the cache or remove damaged files kept aside.

**Undo:** every change shows a "Changed by AI agent" note with an Undo button. `undo` takes back the agent's last step and
leaves what you changed since; `undo_edit` and `redo_edit` step through the app's whole history, yours and the agent's,
like ⌘Z and ⇧⌘Z.

## The tools

147, the same on the three desktops. Each one's description and parameters come with it (the registry is
`core/chartizer-ffi/src/control.rs`); a parameter a tool doesn't take is an error that lists the ones it does.

| Area | Tools |
|---|---|
| Chart | `get_state`, `set_symbol`, `set_timeframe`, `list_chart_types`, `set_chart_type`, `set_chart_style`, `set_toggles`, `set_visibility`, `get_zoom`, `set_zoom`, `pan_chart`, `get_price_scale`, `set_price_scale`, `get_visual_order`, `set_visual_order`, `get_time_zone`, `set_time_zone`, `show_event_card`, `screenshot` |
| Data | `search`, `describe_symbol`, `get_bars`, `get_quotes`, `get_events`, `get_financials`, `get_estimates`, `get_futures_curve`, `list_contracts`, `get_perp_stats`, `get_net_volume`, `get_volume_profile` |
| Timeframes | `get_timeframes`, `add_timeframe`, `remove_timeframe`, `fold_timeframe_group` |
| Indicators and compares | `list_indicator_types`, `add_indicator`, `update_indicator`, `remove_indicator`, `set_moving_averages`, `list_panes`, `move_pane`, `move_indicator_pane`, `add_compare`, `remove_compare` |
| Drawings | `list_drawings`, `add_drawing`, `remove_drawing`, `set_magnet_mode` |
| Grid, windows, tabs | `set_grid`, `select_chart`, `set_pane_symbol`, `set_pane_interval`, `clear_pane_interval`, `set_shared_timeframe`, `set_chart_sync`, `list_windows`, `new_window`, `close_window`, `list_tabs`, `new_tab`, `select_tab`, `close_tab`, `open_panel` |
| Layouts | `list_layouts`, `save_layout`, `load_layout`, `rename_layout`, `delete_layout` |
| Watchlists | `show_watchlist`, `list_watchlists`, `create_watchlist`, `rename_watchlist`, `delete_watchlist`, `move_watchlist`, `select_watchlist`, `watchlist_add`, `watchlist_remove`, `watchlist_move_symbol`, `watchlist_set_contract`, `add_section`, `rename_section`, `remove_section`, `collapse_section` |
| Flags | `list_flags`, `flag_symbol`, `unflag_all`, `add_flag_color`, `remove_flag_color` |
| Options | `get_option_expiries`, `get_option_chain`, `get_greeks`, `list_strategy_presets`, `build_strategy`, `apply_preset`, `add_option_leg`, `remove_option_leg`, `get_payoff`, `set_payoff_range`, `set_option_columns`, `set_option_strikes`, `list_strategies`, `save_strategy`, `load_strategy`, `delete_strategy` |
| Portfolios | `list_portfolios`, `create_portfolio`, `update_portfolio`, `delete_portfolio`, `get_portfolio_series` |
| Screener | `list_screens`, `list_screen_fields`, `run_screen`, `save_screen`, `rename_screen`, `delete_screen` |
| Sources | `list_data_sources`, `set_data_sources`, `disconnect_broker`, `list_crypto_feeds`, `set_crypto_feed`, `list_index_feeds`, `set_index_feed`, `get_cache_status` |
| Settings | `open_settings`, `get_settings`, `set_setting`, `set_preferences`, `reset_to_defaults`, `get_appearance`, `set_appearance` |
| Themes | `list_themes`, `get_theme`, `set_theme`, `create_theme`, `update_theme`, `delete_theme`, `export_theme`, `import_theme` |
| Sync | `sync_status`, `sync_now`, `set_sync_enabled`, `export_settings`, `import_settings` |
| Undo | `undo`, `undo_edit`, `redo_edit` |

Good to know:

- Right after a switch `get_state` says `loading: true` and has no `last_bar` until the new chart's bars are in.
- The moving averages and the volume are indicators like the others (`ma`, `volume`). Removing them and putting them
  back is undoable.
- `get_quotes` has `extended` when a US stock trades before or after hours or overnight; `get_state` has the same as
  `extended_price` on daily and longer charts.
- `run_screen` takes a screen's `name`, or one described in the call: `universe` (`us_stocks`, `us_etfs`, `sp500`,
  `nasdaq100`, a sector fund such as `xlk`, `watchlist:<name>`), `timeframe` and `filters` such as
  `{"field": "market_cap", "min": "10B"}`. `create_portfolio` takes `from_watchlist` or `from_basket`.
- `set_index_feed` picks between futures, a perpetual and the cash index for names such as NAS100, and between futures
  and a perpetual for commodities such as USOIL.
- `list_data_sources` says which source served a symbol, and each broker's `sign_in`.

- `screenshot` is the window as it is on the screen, on the Mac also when it is hidden or the screen is locked; with
  Settings open there, it is the Settings window. While the display sleeps (or before macOS 14.4) the Mac's window draws
  itself: without the glass, and with dark text on a dark theme.

A new feature brings its tool in the registry and in this table. `scripts/app-check.py` drives the apps through the tools.
