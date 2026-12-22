# Technical follow-ups

Open work that isn't a missing feature on a platform (those are the "Open items" in `docs/parity.md`). Carried
over from the port to one Rust core (finished 2026-12-14; its step-by-step log is in git history).

## AI control

- What the Mac still runs in Swift, and why:
  - Windows, tabs, grids and panels (`set_grid`, `select_chart`, `set_chart_sync`, the pane commands, `list_windows`,
    `new_window`, the tab commands, `show_watchlist`, `open_panel`, `open_settings`, `show_event_card`, `screenshot`):
    each shell runs these itself, on its own windows (Linux and Windows too). The core defines and checks them.
  - Platform services: `disconnect_broker` (the Keychain item), the sync commands and `export_settings` /
    `import_settings` (CloudSync.swift: iCloud Drive), `reset_to_defaults` (the Store's reset).
  Moved 2026-12-20, the core checks and answers and the Mac only applies the pick: `list_index_feeds`,
  `set_index_feed`, `set_crypto_feed`, `list_data_sources`, `set_data_sources`, and every Options command (the chain
  and its expiries in one answer shape on every desktop; the strategy builder takes the Mac window's strategy with
  the request, `state.builder`, and hands it back, `changes.builder`; a future, which has no chain, is priced with
  Black-76 from its last close on every desktop).
- The core's argument messages for window commands differ from the Mac's (the Mac checks the window first, e.g.
  "No window 0; there are 1").

## Speed (from the optimization review, not done)

- Linux, Windows and Android hold a new symbol's bars back until its extras and compares are in (load.rs).
- Linux and Windows poll some state every 2 to 5 seconds; Windows and Android read each drawn frame as JSON.
- The Mac's BarCache has no size limit.

## Cache

- The transport doesn't hand response headers back, so logos send If-Modified-Since with the last check's time
  instead of the server's ETag / Last-Modified (a changed image is still caught by the hash).
- The 200 MB cap is fixed, with no setting: what the cache keeps is small (a few KB a symbol), so nobody has needed one.

## Sync

- Settings sync as plain files in a shared folder (iCloud Drive or any service), which works with a free Apple ID. With a paid
  Apple Developer account it could move to CloudKit: automatic between Apple devices, no folder to pick on iPhone, and push updates instead
  of polling every few seconds.

## Futures

- Which contract is the front month: `futures.rs` `expired` is a calendar rule for when Yahoo's front month (=F)
  rolls, and Yahoo doesn't follow one. Checked live on 2026-12-20 (chartizer-data tests/contracts_live.rs,
  `front_month_is_yahoos_live`): 23 of 32 curve roots matched; Yahoo had already rolled Brent, soybeans, soybean
  oil and meal, coffee and cocoa one contract further, and natural gas not yet. On those days N! (NG2!, ZS2! …) and
  the futures curve start one contract off for that root. The fix is to ask the feed which contract =F is (match its
  quote against the first dated contracts, kept for the day) instead of the calendar.
