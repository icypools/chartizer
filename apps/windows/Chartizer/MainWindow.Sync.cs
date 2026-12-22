using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Settings sync through a folder the devices share (a cloud service's or any other): the same files and
/// format on every platform. The
/// engine is the core's (cz_call sync*, chartizer-ffi/src/sync_call.rs); this runs it on start, a few seconds after a
/// local save, every two minutes and on Sync now, and reads back what changed. Debug hooks: CHARTIZER_SYNC_DIR (the
/// folder), CHARTIZER_SYNC=1 (on for this run), CHARTIZER_POPUP=sync (Settings scrolled to Sync).</summary>
public sealed partial class MainWindow
{
    private readonly DispatcherTimer syncTimer = new() { Interval = TimeSpan.FromMinutes(2) };
    private bool syncRunning;
    /// <summary>The core's count of saves and notices (userFileWait) when the last pass ended: the pass's own writes
    /// don't start another.</summary>
    private ulong syncPassDone;
    /// <summary>Updates the Sync section of the open Settings dialog.</summary>
    private Action<JsonNode?>? syncShow;
    private bool syncScrollIntoView;

    private static JsonNode? SyncCall(JsonObject req)
    {
        req["localDir"] = ConfigDir;
        return JsonNode.Parse(Native.Call(req.ToJsonString()));
    }

    private void InitSync()
    {
        _ = WatchUserFiles();
        syncTimer.Tick += (_, _) => RunSync();
        syncTimer.Start();
        RunSync();
    }

    /// <summary>A local save: synced once the files have been still for two seconds. The core says when a save (or a
    /// notice of the user's files, shown here: ShowFileNotices) happens (userFileWait, off the UI thread), so nothing
    /// runs while nothing is saved.</summary>
    private async Task WatchUserFiles()
    {
        var since = UserFileWait(null, 0).Events;
        while (true)
        {
            var (n, notices) = await Task.Run(() => UserFileWait(since, 600_000));
            ShowFileNotices(notices);
            if (n == since) continue;
            since = n;
            while (true)
            {
                var (m, more) = await Task.Run(() => UserFileWait(since, 2000));
                ShowFileNotices(more);
                if (m == since) break;
                since = m;
            }
            if (since > syncPassDone && (bool?)SyncCall(new JsonObject { ["fn"] = "syncStatus" })?["enabled"] == true) RunSync();
        }
    }

    /// <summary>Waits up to <paramref name="ms"/> for a save or a notice after <paramref name="since"/> (null: answers at
    /// once): the count then, and the notices taken.</summary>
    private static (ulong Events, List<string> Notices) UserFileWait(ulong? since, int ms)
    {
        var req = new JsonObject { ["fn"] = "swift.userFileWait", ["ms"] = ms };
        if (since is { } s) req["since"] = s;
        JsonNode? r = null;
        try { r = JsonNode.Parse(Native.Call(req.ToJsonString())); } catch (Exception) { }
        var notices = r?["notices"] is JsonArray a ? a.Select(n => (string?)n ?? "").Where(n => n.Length > 0).ToList() : new List<string>();
        ulong events = since ?? 0;
        try { if (r?["events"] is JsonNode e) events = e.GetValue<ulong>(); } catch (Exception) { }
        return (events, notices);
    }

    /// <summary>One pass off the UI thread (the folder may be on a network drive), then the changed files read back in.</summary>
    private void RunSync()
    {
        if (syncRunning) return;
        syncRunning = true;
        var req = new JsonObject { ["fn"] = "syncNow", ["localDir"] = ConfigDir }.ToJsonString();
        _ = Ci.Run(() => Native.Call(req)).ContinueWith(t => DispatcherQueue.TryEnqueue(() =>
        {
            syncRunning = false;
            JsonNode? r = null;
            try { r = JsonNode.Parse(t.Result); } catch (Exception) { }
            var (done, notices) = UserFileWait(null, 0);
            syncPassDone = done;
            ShowFileNotices(notices);
            var names = r?["reload"]?.AsArray().Select(n => (string?)n ?? "").ToHashSet() ?? new HashSet<string>();
            ReloadSynced(names);
            syncShow?.Invoke(r);
        }));
    }

    /// <summary>Reads synced files back in after a pass brought changes from another device (Store.reloadSynced).</summary>
    private void ReloadSynced(HashSet<string> names)
    {
        if (names.Count == 0) return;
        if (names.Contains("watchlists.json") && File.Exists(WatchlistPath))
        {
            watchlistJson = Native.Watchlists((ReadUser(WatchlistPath) ?? ""), Convert.ToHexString(Guid.NewGuid().ToByteArray()));
            // Every window has its own copy of the lists: one left behind would write the old ones back at its next edit.
            foreach (var w in OpenWindows) { w.watchlistJson = watchlistJson; w.ShowWatchlist(); w.ResetUndoBase(); }
            ShowWatchlist();
            RefreshQuotes();
        }
        if (names.Contains("layouts.json")) ShareLayouts(ReadUser(LayoutsPath) ?? "");
        if (names.Contains("portfolios.json")) InitPortfolios();
        if (names.Contains("themes.json")) LoadThemes();
        if (names.Contains("prefs.json") && File.Exists(PrefsPath))
        {
            try { if (JsonNode.Parse(ReadUser(PrefsPath) ?? "null") is JsonObject p) ApplyPrefsAll(p); } catch (JsonException) { }
            LoadStudyDefaults();
            ApplyAppearance();
            WatchlistPrefsChanged();
            BuildIntervalChips();
        }
        if (names.Contains("chart.json"))
        {
            lock (chartLock) LoadChartSettings();
            SyncStudiesMenu();
            SyncScaleButtons();
            LoadExtras();
        }
        if (names.Contains("prefs.json") || names.Contains("strategies.json")) foreach (var w in OpenWindows) w.refreshOptions?.Invoke();
        lock (chartLock) foreach (var h in cells) Native.cz_chart_set_dark(h, IsDark ? 1 : 0);
        Canvas.Invalidate();
    }

    /// <summary>Reset to defaults: sync back to off (the picked folder is kept).</summary>
    private void ResetSync() => SyncCall(new JsonObject { ["fn"] = "syncSet", ["reset"] = true });

    private static string SyncWord(string key) => SettingsWord("sync", key);

    /// <summary>The core's status line with the time as this device writes it.</summary>
    private static string DescribeSync(JsonNode? s)
    {
        var when = s?["lastSync"] is JsonValue v && v.TryGetValue<double>(out var t) ? DateTimeOffset.FromUnixTimeMilliseconds((long)(t * 1000)).ToLocalTime().ToString("t") : "";
        return ((string?)s?["text"] ?? "").Replace("{time}", when);
    }

    private void AddSyncSection(StackPanel panel)
    {
        var s = SyncCall(new JsonObject { ["fn"] = "syncStatus" });
        var header = new TextBlock { Text = SyncWord("title"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) };
        panel.Children.Add(header);
        panel.Children.Add(new TextBlock
        {
            Text = SyncWord("footer"),
            TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        });
        var on = new ToggleSwitch { Header = SyncWord("on"), IsOn = (bool?)s?["enabled"] == true };
        panel.Children.Add(on);
        var folder = new TextBlock { TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center, IsTextSelectionEnabled = true };
        var choose = new DropDownButton { Content = SyncWord("choose") };
        if ((bool?)s?["envFolder"] == true) { choose.IsEnabled = false; ToolTipService.SetToolTip(choose, SyncWord("envFolder")); }
        var folderRow = new Grid { ColumnSpacing = 12 };
        folderRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        folderRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(choose, 1);
        folderRow.Children.Add(folder);
        folderRow.Children.Add(choose);
        panel.Children.Add(folderRow);
        var status = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        };
        var now = new Button { Content = SyncWord("now") };
        var statusRow = new Grid { ColumnSpacing = 12 };
        statusRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        statusRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(now, 1);
        statusRow.Children.Add(status);
        statusRow.Children.Add(now);
        panel.Children.Add(statusRow);

        var updating = false;
        void Show(JsonNode? st)
        {
            if (st == null) return;
            folder.Text = SyncWord("folder") + ": " + ((string?)st["folder"] ?? SyncWord("noFolder"));
            status.Text = DescribeSync(st);
            now.IsEnabled = (bool?)st["enabled"] == true && st["folder"] != null;
            updating = true;
            on.IsOn = (bool?)st["enabled"] == true;
            updating = false;
        }
        Show(s);
        syncShow = Show;
        panel.Unloaded += (_, _) => { if (syncShow == Show) syncShow = null; };

        async Task Pick()
        {
            var p = new Windows.Storage.Pickers.FolderPicker();
            p.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
            if (await p.PickSingleFolderAsync() is { } f) Use(f.Path);
        }
        void Use(string path)
        {
            Show(SyncCall(new JsonObject { ["fn"] = "syncSet", ["folder"] = path }));
            RunSync();
        }
        // The cloud services' folders on this computer (the core's cloud_places), then any other.
        var places = new MenuFlyout();
        var found = SyncCall(new JsonObject { ["fn"] = "syncPlaces", ["platform"] = "windows", ["home"] = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) });
        foreach (var pl in found?["places"] as JsonArray ?? new JsonArray())
        {
            var (title, path, byHand) = ((string?)pl?["title"] ?? "", (string?)pl?["path"] ?? "", (bool?)pl?["pick"] == true);
            var item = new MenuFlyoutItem { Text = byHand ? title + "…" : title };
            item.Click += async (_, _) => { if (byHand) await Pick(); else Use(path); };
            places.Items.Add(item);
        }
        if (places.Items.Count > 0) places.Items.Add(new MenuFlyoutSeparator());
        var other = new MenuFlyoutItem { Text = SyncWord("otherFolder") };
        other.Click += async (_, _) => await Pick();
        places.Items.Add(other);
        choose.Flyout = places;
        on.Toggled += async (_, _) =>
        {
            if (updating) return;
            var st = SyncCall(new JsonObject { ["fn"] = "syncSet", ["enabled"] = on.IsOn });
            Show(st);
            if (!on.IsOn) return;
            if (st?["folder"] == null) await Pick();
            else RunSync();
        };
        now.Click += (_, _) => RunSync();
        AddExportImport(panel);
        if (syncScrollIntoView)
        {
            syncScrollIntoView = false;
            header.Loaded += (_, _) => header.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.0 });
        }
    }

    /// <summary>"Export Settings…" / "Import…" (SyncSettingsSection on the Mac): one JSON file with the watchlists,
    /// layouts, strategies and settings (the core's export_settings / import_settings, the sync's files); an import is
    /// merged item by item, nothing here is dropped.</summary>
    private void AddExportImport(StackPanel panel)
    {
        var export = new Button { Content = SyncWord("export") };
        var import = new Button { Content = SyncWord("import") };
        var status = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        row.Children.Add(export);
        row.Children.Add(import);
        row.Children.Add(status);
        panel.Children.Add(row);
        export.Click += async (_, _) =>
        {
            var p = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = SyncWord("fileName") };
            WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
            p.FileTypeChoices.Add(SyncWord("file"), new List<string> { ".json" });
            var f = await p.PickSaveFileAsync();
            if (f == null) return;
            var r = SettingsBundle("export_settings", f.Path);
            status.Text = (bool?)r?["ok"] == true ? SyncWord("exported") : (string?)r?["error"] ?? SyncWord("exportFailed");
        };
        import.Click += async (_, _) =>
        {
            var p = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
            p.FileTypeFilter.Add(".json");
            var f = await p.PickSingleFileAsync();
            if (f == null) return;
            status.Text = ImportSettings(f.Path);
        };
    }

    /// <summary>Runs export_settings / import_settings on the settings folder; an import's changed files are reloaded
    /// as a sync's are.</summary>
    private JsonObject? SettingsBundle(string command, string path)
    {
        var q = new JsonObject { ["command"] = command, ["args"] = new JsonObject { ["path"] = path }, ["state"] = ControlState() };
        var r = JsonNode.Parse(Native.Control(IntPtr.Zero, q.ToJsonString())) as JsonObject;
        if (r?["changes"] is JsonObject ch && ch.Count > 0) ApplyControlChanges((JsonObject)ch.DeepClone());
        return r;
    }

    private string ImportSettings(string path)
    {
        var r = SettingsBundle("import_settings", path);
        if ((bool?)r?["ok"] != true) return (string?)r?["error"] ?? SyncWord("importFailed");
        var changed = r!["result"]?["changed"]?.AsArray().Select(x => (string?)x ?? "").ToList() ?? new();
        return changed.Count == 0 ? SyncWord("nothingNew") : SyncWord("imported") + string.Join(", ", changed);
    }

    /// <summary>Debug hooks (CI): CHARTIZER_EXPORT=&lt;file&gt; exports the settings at start, CHARTIZER_IMPORT=&lt;file&gt;
    /// imports one (the result is written next to it as .result.txt).</summary>
    private void SettingsBundleDebug()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_EXPORT") is { Length: > 0 } e)
            File.WriteAllText(e + ".result.txt", SettingsBundle("export_settings", e)?.ToJsonString() ?? "null");
        if (Environment.GetEnvironmentVariable("CHARTIZER_IMPORT") is { Length: > 0 } i)
            File.WriteAllText(i + ".result.txt", ImportSettings(i));
    }
}
