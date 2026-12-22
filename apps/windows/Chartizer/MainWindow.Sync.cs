using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Settings sync through a folder the devices share (a cloud service's or any other): the same files and
/// format on every platform. The
/// engine is the core's (cz_call sync*, chartizer-ffi/src/sync_call.rs); this runs it on start, when the core says a
/// pass is due and on Sync now, and reads back what changed. Debug hooks: CHARTIZER_SYNC_DIR (the
/// folder), CHARTIZER_SYNC=1 (on for this run), CHARTIZER_POPUP=sync (Settings scrolled to Sync).</summary>
public sealed partial class MainWindow
{
    private static bool syncRunning;
    /// <summary>Updates the Sync section of the open Settings dialog.</summary>
    private Action<JsonNode?>? syncShow;

    private static void ShowSync(JsonNode? status)
    {
        foreach (var w in OpenWindows) w.syncShow?.Invoke(status);
    }

    private static JsonNode? SyncCall(JsonObject req)
    {
        req["localDir"] = ConfigDir;
        return JsonNode.Parse(Native.Call(req.ToJsonString()));
    }

    private static void InitSync()
    {
        _ = WatchSync();
        RunSync();
    }

    /// <summary>Runs a pass whenever the core says one is due (`syncWait`: after a save, and every two minutes), and shows
    /// the notices of the user's files the same wait brings.</summary>
    private static async Task WatchSync()
    {
        while (true)
        {
            var r = JsonNode.Parse(await Task.Run(() => Native.Call(new JsonObject { ["fn"] = "syncWait", ["localDir"] = ConfigDir }.ToJsonString())));
            if (r?["notices"] is JsonArray notices) Front?.ShowFileNotices(notices.Select(n => (string?)n ?? "").ToList());
            if (r?["due"] != null) RunSync();
        }
    }

    /// <summary>One pass off the UI thread (the folder may be on a network drive), then the changed files read back in.</summary>
    private static void RunSync()
    {
        if (syncRunning) return;
        syncRunning = true;
        var req = new JsonObject { ["fn"] = "syncNow", ["localDir"] = ConfigDir }.ToJsonString();
        _ = Ci.Run(() => Native.Call(req)).ContinueWith(t => UiQueue.TryEnqueue(() =>
        {
            syncRunning = false;
            JsonNode? r = null;
            try { r = JsonNode.Parse(t.Result); } catch (Exception) { }
            var names = r?["reload"]?.AsArray().Select(n => (string?)n ?? "").ToHashSet() ?? new HashSet<string>();
            ReloadSynced(names);
            ShowSync(r);
        }));
    }

    /// <summary>Reads synced files back in after a pass brought changes from another device (Store.reloadSynced).</summary>
    private static void ReloadSynced(HashSet<string> names)
    {
        if (names.Count == 0 || Main is not { } main) return;
        if (names.Contains("watchlists.json") && File.Exists(WatchlistPath))
        {
            var lists = Native.Watchlists((ReadUser(WatchlistPath) ?? ""), Convert.ToHexString(Guid.NewGuid().ToByteArray()));
            // Every window has its own copy of the lists: one left behind would write the old ones back at its next edit.
            foreach (var w in OpenWindows) { w.watchlistJson = lists; w.ShowWatchlist(); }
        }
        if (names.Contains("layouts.json")) ShareLayouts(ReadUser(LayoutsPath) ?? "");
        if (names.Contains("portfolios.json")) InitPortfolios();
        if (names.Contains("themes.json")) { LoadThemes(); ApplyPrefsAll(new JsonObject()); }
        if (names.Contains("prefs.json")) RereadPrefs();
        if (names.Contains("chart.json"))
        {
            // The first window's chart, whichever window the sync was asked from.
            lock (main.chartLock) main.LoadChartSettings();
            main.LoadZoomWidths();
            main.SyncHeader();
            main.SyncScaleButtons();
            main.FetchCompares();
            main.LoadExtras();
            // Every chart of a grid is in grid.json too, which a restart shows.
            if (main.cells.Count > 1) main.SaveGrid();
        }
        if (names.Contains("prefs.json") || names.Contains("strategies.json")) foreach (var w in OpenWindows) w.refreshOptions?.Invoke();
        // What came in is no edit of the person's, and older steps keep it.
        Call(new { fn = "syncShown", names });
        foreach (var w in OpenWindows) w.ResetUndoBase();
        main.Canvas.Invalidate();
    }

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
            folder.Text = SyncWord("folder") + ": " + (string?)st["folderText"];
            status.Text = DescribeSync(st);
            now.IsEnabled = (bool?)st["canSync"] == true;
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
            var item = new MenuFlyoutItem { Text = title };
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
            if ((bool?)st?["canSync"] != true) await Pick();
            else RunSync();
        };
        now.Click += (_, _) => RunSync();
        AddExportImport(panel);
    }

    /// <summary>"Export Settings…" / "Import…" (SyncSettingsSection on the Mac): one JSON file with the watchlists,
    /// layouts, strategies and settings (the core's syncExport / syncImport, the sync's files); an import is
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
            status.Text = ExportSettings(f.Path);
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

    private static string ExportSettings(string path)
    {
        try { File.WriteAllText(path, (string?)SyncCall(new JsonObject { ["fn"] = "syncExport" })?["text"] ?? ""); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return SyncWord("exportFailed"); }
        return SyncWord("exported");
    }

    /// <summary>Merges the file in; what changed is read back as a sync's is.</summary>
    private string ImportSettings(string path)
    {
        string text;
        try { text = File.ReadAllText(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return SyncWord("importFailed"); }
        var r = SyncCall(new JsonObject { ["fn"] = "syncImport", ["text"] = text });
        if ((string?)r?["error"] is { } error) return error;
        ReloadSynced(r?["reload"]?.AsArray().Select(n => (string?)n ?? "").ToHashSet() ?? new());
        return (string?)r?["text"] ?? "";
    }

    /// <summary>Debug hooks (CI): CHARTIZER_EXPORT=&lt;file&gt; exports the settings at start, CHARTIZER_IMPORT=&lt;file&gt;
    /// imports one (the result is written next to it as .result.txt).</summary>
    private void SettingsBundleDebug()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_EXPORT") is { Length: > 0 } e)
            File.WriteAllText(e + ".result.txt", ExportSettings(e));
        if (Environment.GetEnvironmentVariable("CHARTIZER_IMPORT") is { Length: > 0 } i)
            File.WriteAllText(i + ".result.txt", ImportSettings(i));
    }
}
