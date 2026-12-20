# Technical follow-ups

Open work that isn't a missing feature on a platform (those are the "Open items" in `docs/parity.md`). Carried
over from the port to one Rust core (finished 2026-12-14; its step-by-step log is in git history).

## AI control

- The Mac still runs some commands in Swift because they act on its own state: windows, tabs and grids
  (`set_grid`, `select_chart`, `set_chart_sync`, the pane commands, `list_windows`, `new_window`, the tab commands,
  `show_watchlist`, `open_panel`, `open_settings`, `show_event_card`, `screenshot`); the Options panel's commands
  (they drive the panel's live chain and strategy); brokers, feeds and sync (`list_data_sources`,
  `set_data_sources`, `disconnect_broker`, `set_crypto_feed`, `list_index_feeds`, `set_index_feed`, the sync
  commands: Keychain, iCloud Drive, the Mac's routing). The core defines and checks them all.
- The core's argument messages for window commands differ from the Mac's (the Mac checks the window first, e.g.
  "No window 0; there are 1").
- `list_index_feeds` and `set_index_feed` are the core's too now (chartizer_data::index `info` / `set_choice`), but the
  Mac still answers them in Swift (Control.swift); `get_perp_stats` is the core's everywhere.
- Done on the Mac only: `set_theme` `reset_colors`, `set_price_scale` for an indicator pane, `set_toggles`
  `locked`; and `chart` / `window` arguments for a chart other than the active one (the core answers for the active
  one).

## Cache

- The transport doesn't hand response headers back, so logos send If-Modified-Since with the last check's time
  instead of the server's ETag / Last-Modified (a changed image is still caught by the hash).
- The 200 MB cap is fixed, with no setting: what the cache keeps is small (a few KB a symbol), so nobody has needed one.

## Sync

- Settings sync through iCloud Drive as plain files (CloudSync.swift), which works with a free Apple ID. With a paid
  Apple Developer account it could move to CloudKit: automatic, no folder to pick on iPhone, and push updates instead
  of polling every few seconds.
