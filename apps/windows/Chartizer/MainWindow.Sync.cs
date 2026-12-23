using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>The Sync section of Settings: a folder the devices share (a cloud service's or any other), the same files and
/// format on every platform. The core syncs and says what there is to sync with (sync_call.rs). Debug hooks:
/// CHARTIZER_SYNC_DIR (the folder), CHARTIZER_SYNC=1 (on for this run), CHARTIZER_POPUP=sync (Settings on it).</summary>
public sealed partial class MainWindow
{
    private void AddSyncSection(StackPanel panel)
    {
        static JsonNode Status() => Call(new { fn = "syncStatus" })!;
        var header = Strong(W("sync.title"));
        header.Margin = new Thickness(0, 8, 0, 0);
        panel.Children.Add(header);
        panel.Children.Add(Caption(W("sync.footer")));
        var on = new ToggleSwitch { Header = W("sync.on") };
        panel.Children.Add(on);
        // While it is on: a line's name with what it says under it, and its button.
        var lines = new StackPanel { Spacing = 14 };
        panel.Children.Add(lines);
        TextBlock Line(string name, Button button)
        {
            var text = Caption();
            text.IsTextSelectionEnabled = true;
            lines.Children.Add(Ends(new StackPanel { Children = { new TextBlock { Text = name }, text } }, button));
            return text;
        }
        // The cloud services' folders on this computer, then any other.
        var choose = new Button { Content = W("sync.choose") };
        var now = new Button { Content = W("sync.now") };
        var folder = Line(W("sync.folder"), choose);
        var status = Line(W("sync.status"), now);
        choose.Flyout = CoreMenu(Call(new { fn = "syncChoices" })?["items"], id => Took(Call(new { fn = "syncChoose", id })));
        if (On(Status(), "envFolder"))
        {
            choose.IsEnabled = false;
            ToolTipService.SetToolTip(choose, W("sync.envFolder"));
        }
        void Show(JsonNode? s)
        {
            folder.Text = Text(s, "folderText");
            ToolTipService.SetToolTip(folder, (string?)s?["folderTip"]);
            status.Text = Text(s, "text");
            now.IsEnabled = On(s, "canSync");
            on.IsOn = On(s, "enabled");
            lines.Visibility = Shown(on.IsOn);
        }
        // What a change answers: the status, and maybe a folder to pick first.
        async void Took(JsonNode? s)
        {
            Show(s);
            if (s?["ask"] == null) return;
            var p = new Windows.Storage.Pickers.FolderPicker();
            p.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
            if (await p.PickSingleFolderAsync() is { } f) Took(Call(new { fn = "syncSet", folder = f.Path }));
        }
        Show(Status());
        Follow(panel, "sync", () => Show(Status()));
        on.Toggled += (_, _) => { if (On(Status(), "enabled") != on.IsOn) Took(Call(new { fn = "syncSet", enabled = on.IsOn })); };
        // (Off the UI thread: the folder may be on a network drive.)
        now.Click += (_, _) => _ = Ci.Run(() => Call(new { fn = "syncNow" }));
        AddExportImport(panel);
    }

    /// <summary>"Export Settings…" / "Import…" (SyncSettingsSection on the Mac): one JSON file with the watchlists,
    /// layouts, strategies and settings (the core's syncExport / syncImport, the sync's files); an import is
    /// merged item by item, nothing here is dropped.</summary>
    private void AddExportImport(StackPanel panel)
    {
        var export = new Button { Content = W("sync.export") };
        var import = new Button { Content = W("sync.import") };
        var status = Caption();
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        row.Children.Add(export);
        row.Children.Add(import);
        row.Children.Add(status);
        panel.Children.Add(row);
        export.Click += async (_, _) =>
        {
            var p = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = W("sync.fileName") };
            WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
            p.FileTypeChoices.Add(W("sync.file"), new List<string> { ".json" });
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
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return W("sync.exportFailed"); }
        return W("sync.exported");
    }

    /// <summary>Merges the file in.</summary>
    private static string ImportSettings(string path)
    {
        string text;
        try { text = File.ReadAllText(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return W("sync.importFailed"); }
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
