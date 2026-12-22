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

The folder holds one file for each kind of setting, plus `Chartizer Sync.json` with all of them in one; a device that
has the folder keeps both in step. Each device keeps its own copy, so it works offline; changes are merged item by item
(a symbol added on one device and another removed on the other both count) and the previous version of each file is
kept as `<file>.bak` in the folder. Moving to another folder or service merges what is there with what this device has;
nothing is dropped. A change is sent two seconds after it is made and shows on another computer within seconds while the
app is in front (Android looks at a picked folder every 30 seconds), else within two minutes. An
undo puts back what was done on this device and leaves what the others changed. What a screen shows (symbol, timeframe, window sizes, tabs) stays per device, and so do the
AI-control switch and the sync settings. AI control can turn sync on and off, but not choose the folder. No paid
developer account is needed. **Export settings…** / **Import…** (on all five) do the same once, through a single file.

A copy that doesn't read (cut short by a crash or a full disk, half synced, locked or not downloaded) is never taken from the folder or sent to
it. If one of your own files doesn't read when Chartizer opens it and sync is on, it is restored from the folder's
copy when that copy reads; your device's own keys (the selected watchlist and layout, the screen's symbol and
timeframe, column widths) are not taken from it. You are told ("restored from your sync folder"), and the damaged file
is still kept next to the original (see [Settings and files](#settings-and-files)). On the Mac and iPhone, `prefs.json`
holds the sync switch itself, so it isn't restored this way: turn sync back on and the next pass merges the
folder's copy back in (nothing in the folder is deleted). Only the synced files themselves go to and from the folder:
never a damaged copy kept aside, a temporary file or a `.bak`.

## Settings and files

Every setting has one shipped default, defined in the core (`core/chartizer-core/src/prefs.rs`). Whatever you change is saved on the device: on the Mac in
`~/Library/Application Support/Chartizer/` (the iPhone in the app's container), on Linux in `~/.config/chartizer/`,
on Windows in `%APPDATA%\Chartizer`, on Android in the app's private storage. The files have the same format
everywhere (Linux, Windows and Android keep `settings.json` as `chart.json`):

- `settings.json`: chart state (timeframe, symbol, indicators, moving averages, chart options, divider position)
- `prefs.json`: app preferences (price flash, starred and added timeframes, column widths, hidden series)
- `layouts.json`: saved chart layouts
- `watchlists.json`: your watchlists
- `strategies.json`: saved option strategies
- `portfolios.json`, `themes.json`: portfolios and custom themes
- `windows.json` (Mac and iPhone) or `grid.json` (Linux, Windows, Android): every window and tab with its charts; not synced

A file that can't be read is never written over: Chartizer moves it aside as `<name>-damaged-<date and time>.json`
in the same folder, tells you, and starts from the defaults for that file (or from your sync folder's copy, see
[Sync between devices](#sync-between-devices)). Every file is saved whole (written to a temporary file, then renamed
over the old one), so a crash mid-save leaves the previous version. The same rule runs on all five apps
(`core/chartizer-core/src/userfile.rs`).

Nothing piles up: only the newest damaged copy of each file is kept (an older one is deleted when a new one is set
aside), damaged copies older than 30 days are deleted when the app starts, and so are temporary files a crash left
between writing and renaming (`.<name>.tmp`, in the settings folder, its `.sync-base` and a sync folder the app writes
itself). While any damaged copy is left, Settings → Data Sources (Cache) shows a line such as "1 damaged file kept
aside" with **Remove…**, which deletes them after you confirm. **Clear cache** doesn't touch them, and AI control
can't remove them.

The cache (downloads only) is separate: see [Cache](data-sources.md#cache).

None of this is in the repository. **Settings → Reset to defaults** goes back to the shipped values (watchlists,
drawings and layouts are kept). New features follow the same rule: add the default to the core (`prefs.rs`), save the
user's choice to the local config, never to the repo.
