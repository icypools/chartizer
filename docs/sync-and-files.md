# Sync, settings and files

## Sync between devices

Settings → **Sync Between Devices** (off by default) keeps watchlists, layouts, option strategies, portfolios, custom
themes, chart settings and preferences the same on every device, through a folder they share. Any service works, since
the app only reads and writes files: turn sync on on each device and choose the same Chartizer folder.

- **Mac, Windows, Linux:** **Choose** lists the cloud folders on the computer (iCloud Drive, Dropbox, OneDrive, Google
  Drive) and **Other Folder…** (Syncthing, a network drive …). The Mac uses iCloud Drive/Chartizer until you choose.
- **iPhone, Android:** **Choose Folder…** where the cloud app offers its folders. Many only offer files: then use
  **Choose Sync File…** and pick `Chartizer Sync.json` in that folder, which the first device to sync makes. **New
  Sync File…** starts one when no computer takes part.

How it works:

- Each device keeps its own copy, so it works offline. Changes are merged item by item: a symbol added on one device and
  another removed on the other both count. Moving to another folder merges what is there with what this device has.
- A change is sent two seconds after it is made and shows on another device within seconds while the app is in front
  (Android: half a minute for a picked folder), else within two minutes.
- What a screen shows (symbol, timeframe, window sizes, tabs), the AI-control switch and the sync settings stay per device.
- The folder holds one file for each kind of setting, `Chartizer Sync.json` with all of them, and the previous version of
  each as `.bak`.
- A copy that doesn't read (cut short, locked, not downloaded yet) is never taken from the folder or sent to it. When one
  of your own files doesn't read, it is restored from the folder's copy, except what belongs to this device, and you are
  told.
- AI control can turn sync on and off, but not choose the folder.

**Export Settings…** / **Import…** do the same once, through a single file.

## Settings and files

Every setting has one shipped default, in the core (prefs.rs); **Reset to Defaults** goes back to them and keeps
watchlists, drawings and layouts. What you change is saved on the device: on the Mac in
`~/Library/Application Support/Chartizer/`, on Linux in `~/.config/chartizer/`, on Windows in `%APPDATA%\Chartizer`, on the
phones in the app's own storage. None of it is in the repository. The format is the same everywhere:

| File | What |
|---|---|
| `settings.json` (`chart.json` on Linux, Windows, Android) | the chart's settings, indicators and drawings |
| `prefs.json` | the app's preferences: prices flashing, starred timeframes, column widths, flags, themes in use |
| `windows.json` (`grid.json` on Linux, Windows, Android) | every window and tab with its charts; never synced |
| `watchlists.json`, `layouts.json`, `strategies.json`, `portfolios.json`, `themes.json` | what their names say |

Every file is saved whole, so a crash leaves the version before. One that can't be read is never written over: it is moved
aside as `<name>-damaged-<date and time>.json`, you are told, and the app starts from the defaults (or the sync folder's
copy). Only the newest damaged copy of each file is kept, for 30 days; until then Settings → Data Sources has a line with
**Remove…**.

Downloads are kept apart, in the [cache](data-sources.md#cache).
