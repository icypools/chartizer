using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>The Sync section of Settings: a folder the devices share (a cloud service's or any other), the same files and
/// format on every platform. The core syncs (sync_call.rs). Debug hooks: CHARTIZER_SYNC_DIR (the folder), CHARTIZER_SYNC=1
/// (on for this run), CHARTIZER_POPUP=sync (Settings scrolled to Sync).</summary>
public sealed partial class MainWindow
{
    private static string SyncWord(string key) => SettingsWord("sync", key);

    /// <summary>The core's status line with the time as this device writes it.</summary>
    private static string DescribeSync(JsonNode? s)
    {
        var when = s?["lastSync"] is JsonValue v && v.TryGetValue<double>(out var t) ? DateTimeOffset.FromUnixTimeMilliseconds((long)(t * 1000)).ToLocalTime().ToString("t") : "";
        return ((string?)s?["text"] ?? "").Replace("{time}", when);
    }

    private void AddSyncSection(StackPanel panel)
    {
        var s = Call(new { fn = "syncStatus" });
        var header = new TextBlock { Text = SyncWord("title"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) };
        panel.Children.Add(header);
        panel.Children.Add(Caption(SyncWord("footer")));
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
        var status = Caption();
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
        Follow(panel, "sync", () => Show(Call(new { fn = "syncStatus" })));

        async Task Pick()
        {
            var p = new Windows.Storage.Pickers.FolderPicker();
            p.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
            if (await p.PickSingleFolderAsync() is { } f) Use(f.Path);
        }
        void Use(string folder) => Show(Call(new { fn = "syncSet", folder }));
        // The cloud services' folders on this computer (the core's cloud_places), then any other.
        var places = new MenuFlyout();
        var found = Call(new { fn = "syncPlaces", platform = "windows", home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) });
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
            var st = Call(new { fn = "syncSet", enabled = on.IsOn });
            Show(st);
            if (on.IsOn && !On(st, "canSync")) await Pick();
        };
        now.Click += async (_, _) => Show(await Ci.Run(() => Call(new { fn = "syncNow" })));
        AddExportImport(panel);
    }

    /// <summary>"Export Settings…" / "Import…" (SyncSettingsSection on the Mac): one JSON file with the watchlists,
    /// layouts, strategies and settings (the core's syncExport / syncImport, the sync's files); an import is
    /// merged item by item, nothing here is dropped.</summary>
    private void AddExportImport(StackPanel panel)
    {
        var export = new Button { Content = SyncWord("export") };
        var import = new Button { Content = SyncWord("import") };
        var status = Caption();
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
        try { File.WriteAllText(path, Text(Call(new { fn = "syncExport" }), "text")); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return SyncWord("exportFailed"); }
        return SyncWord("exported");
    }

    /// <summary>Merges the file in.</summary>
    private static string ImportSettings(string path)
    {
        string text;
        try { text = File.ReadAllText(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return SyncWord("importFailed"); }
        var r = Call(new { fn = "syncImport", text });
        return (string?)r?["error"] ?? Text(r, "text");
    }

    /// <summary>Debug hooks (CI): CHARTIZER_EXPORT=&lt;file&gt; exports the settings at start, CHARTIZER_IMPORT=&lt;file&gt;
    /// imports one (the result is written next to it as .result.txt).</summary>
    private static void SettingsBundleDebug()
    {
        if (Debug("EXPORT") is { } e)
            File.WriteAllText(e + ".result.txt", ExportSettings(e));
        if (Debug("IMPORT") is { } i)
            File.WriteAllText(i + ".result.txt", ImportSettings(i));
    }
}
