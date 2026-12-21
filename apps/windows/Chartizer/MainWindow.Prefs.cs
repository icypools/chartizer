using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Settings dialog (SettingsView): appearance and chart themes, time zone, right margin, extended hours,
/// with Reset to defaults. Values live in the core (Session prefs), saved to prefs.json.</summary>
public sealed partial class MainWindow
{
    private static string PrefsPath => System.IO.Path.Combine(ConfigDir, "prefs.json");

    /// <summary>Every chart in the window takes the same prefs.</summary>
    private void ApplyPrefsAll(JsonNode prefs)
    {
        lock (chartLock)
            foreach (var h in cells) Native.Command(h, new JsonObject { ["cmd"] = "applyPrefs", ["prefs"] = prefs.DeepClone() }.ToJsonString());
    }

    private void LoadPrefs()
    {
        // Custom themes first, so prefs naming one of them keep it.
        LoadThemes();
        if (File.Exists(PrefsPath))
            try { if (JsonNode.Parse(ReadUser(PrefsPath) ?? "null") is JsonObject p) ApplyPrefsAll(p); } catch (JsonException) { }
        // Debug hook: CHARTIZER_PREFS, a prefs object applied at start (CI screenshots; not saved).
        if (Environment.GetEnvironmentVariable("CHARTIZER_PREFS") is { Length: > 0 } j && JsonNode.Parse(j) is JsonObject d) ApplyPrefsAll(d);
        ThemeDemoHook();
        ApplyAppearance();
        WatchlistPrefsChanged();
        InitPortfolios();
        // Ctrl+, opens Settings (the comma key has no VirtualKey name, so no KeyboardAccelerator).
        Root.PreviewKeyDown += (_, e) =>
        {
            var ctrl = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Control)
                .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
            if (ctrl && (int)e.Key == 188) { e.Handled = true; _ = OpenPrefs(); }
            // Undo / redo of your own changes (a text field keeps its own).
            var typing = e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox;
            var shiftDown = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Shift)
                .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
            if (ctrl && !typing && e.Key == Windows.System.VirtualKey.Z) { e.Handled = true; UndoRedo(shiftDown ? "redo" : "undo"); }
            if (ctrl && !typing && e.Key == Windows.System.VirtualKey.Y) { e.Handled = true; UndoRedo("redo"); }
            var shift = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Shift)
                .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
            if (ctrl && shift && e.Key == Windows.System.VirtualKey.F) { e.Handled = true; _ = OpenFinancials(); }
            else if (ctrl && shift && e.Key == Windows.System.VirtualKey.O) { e.Handled = true; _ = OpenOptions(); }
            else if (!e.Handled && HandleShortcut(e, ctrl, shift)) e.Handled = true;
        };
    }

    private void SavePrefs()
    {
        var prefs = Cmd(new { cmd = "prefs" })!.AsObject();
        var file = File.Exists(PrefsPath) ? JsonNode.Parse(ReadUser(PrefsPath) ?? "null") as JsonObject ?? new() : new JsonObject();
        foreach (var (k, v) in prefs)
            if (k is not ("dark" or "timeZoneTitle")) file[k] = v?.DeepClone();
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PrefsPath, file.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
    }

    /// <summary>prefs.json "indicator.defaults" (the saved default per indicator kind, "Save as My Default") into every
    /// chart; none when the file has no such key. At start, after a sync and after AI control changed the file.</summary>
    private void LoadStudyDefaults() => ApplyPrefsAll(new JsonObject { ["indicator.defaults"] = FilePref("indicator.defaults") });

    /// <summary>Writes the saved defaults a saveStudyDefault / resetStudy answer gives (null removes the key, as the Mac
    /// does) and gives them to every chart, so new indicators there start from them too.</summary>
    private void SetStudyDefaults(JsonNode? defaults)
    {
        var d = defaults is JsonObject ? defaults.DeepClone() : null;
        SetFilePref("indicator.defaults", d);
        ApplyPrefsAll(new JsonObject { ["indicator.defaults"] = d?.DeepClone() });
    }

    /// <summary>A prefs.json key the shell keeps itself (not in the session's prefs), or null.</summary>
    private static JsonNode? FilePref(string key)
    {
        try { return File.Exists(PrefsPath) ? JsonNode.Parse(ReadUser(PrefsPath) ?? "null")?[key]?.DeepClone() : null; }
        catch (JsonException) { return null; }
    }

    /// <summary>Writes (or with null removes) a prefs.json key the shell keeps itself; the other keys stay.</summary>
    private static void SetFilePref(string key, JsonNode? value)
    {
        JsonObject file;
        try { file = File.Exists(PrefsPath) ? JsonNode.Parse(ReadUser(PrefsPath) ?? "null") as JsonObject ?? new() : new(); }
        catch (JsonException) { file = new(); }
        if (value == null) file.Remove(key); else file[key] = value;
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PrefsPath, file.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
    }

    private void ApplyAppearance()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_DARK") is { Length: > 0 }) { ApplyWindowTheme(); return; }
        Root.RequestedTheme = (string?)Cmd(new { cmd = "prefs" })?["appearance"] switch
        {
            "light" => ElementTheme.Light,
            "dark" => ElementTheme.Dark,
            _ => ElementTheme.Default,
        };
        ApplyWindowTheme();
    }

    /// <summary>The app's theme at start (App.xaml.cs), from prefs.json's "appearance" (and the CHARTIZER_PREFS debug
    /// hook): the backdrop, the window frame and every brush read from the app's resources follow the app's theme,
    /// which can only be set before the first window, not the element theme set above.</summary>
    internal static ApplicationTheme? SavedAppTheme()
    {
        string? appearance = null;
        try { if (File.Exists(PrefsPath) && JsonNode.Parse(File.ReadAllText(PrefsPath)) is JsonObject p) appearance = (string?)p["appearance"]; } catch (Exception) { }
        try { if (Environment.GetEnvironmentVariable("CHARTIZER_PREFS") is { Length: > 0 } j && JsonNode.Parse(j) is JsonObject d && d["appearance"] is JsonNode a) appearance = (string?)a; } catch (Exception) { }
        return appearance switch { "dark" => ApplicationTheme.Dark, "light" => ApplicationTheme.Light, _ => null };
    }

    [LibraryImport("dwmapi.dll")]
    private static partial int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);

    /// <summary>The window around the content in the theme it shows: the frame (DWM immersive dark mode), the caption
    /// buttons, and, when the theme was changed after start (the app's theme is fixed then), a solid background in
    /// place of the backdrop, which follows the app's theme.</summary>
    private void ApplyWindowTheme()
    {
        var dark = IsDark;
        var appDark = Application.Current.RequestedTheme == ApplicationTheme.Dark;
        Root.Background = dark == appDark ? null : new SolidColorBrush(dark ? Windows.UI.Color.FromArgb(255, 32, 32, 32) : Windows.UI.Color.FromArgb(255, 243, 243, 243));
        try
        {
            var on = dark ? 1 : 0;
            DwmSetWindowAttribute(WinRT.Interop.WindowNative.GetWindowHandle(this), 20, ref on, sizeof(int)); // DWMWA_USE_IMMERSIVE_DARK_MODE
        }
        catch (Exception) { }
        var tb = AppWindow.TitleBar;
        var fg = dark ? Colors.White : Colors.Black;
        tb.ButtonBackgroundColor = Colors.Transparent;
        tb.ButtonInactiveBackgroundColor = Colors.Transparent;
        tb.ButtonForegroundColor = fg;
        tb.ButtonInactiveForegroundColor = dark ? Windows.UI.Color.FromArgb(255, 150, 150, 150) : Windows.UI.Color.FromArgb(255, 120, 120, 120);
        tb.ButtonHoverForegroundColor = fg;
        tb.ButtonHoverBackgroundColor = dark ? Windows.UI.Color.FromArgb(24, 255, 255, 255) : Windows.UI.Color.FromArgb(16, 0, 0, 0);
        tb.ButtonPressedForegroundColor = fg;
        tb.ButtonPressedBackgroundColor = dark ? Windows.UI.Color.FromArgb(14, 255, 255, 255) : Windows.UI.Color.FromArgb(10, 0, 0, 0);
    }

    private void SetPref(JsonObject change)
    {
        ApplyPrefsAll(change);
        SavePrefs();
        ApplyAppearance();
        lock (chartLock) foreach (var h in cells) Native.cz_chart_set_dark(h, IsDark ? 1 : 0);
        WatchlistPrefsChanged();
        BuildIntervalChips();
        SyncScaleButtons();
        Canvas.Invalidate();
        // The other windows take the same prefs (one prefs.json).
        foreach (var w in OpenWindows.Where(w => w != this))
        {
            w.ApplyPrefsAll(change);
            w.ApplyAppearance();
            lock (w.chartLock) foreach (var h in w.cells) Native.cz_chart_set_dark(h, w.IsDark ? 1 : 0);
            w.BuildIntervalChips();
            w.SyncScaleButtons();
            w.Canvas.Invalidate();
        }
    }

    private void MoreSettings_Click(object sender, RoutedEventArgs e) => _ = OpenPrefs();

    private async Task OpenPrefs()
    {
        var prefs = Cmd(new { cmd = "prefs" })!.AsObject();
        var choices = Cmd(new { cmd = "choices" })!.AsObject();
        var panel = new StackPanel { Spacing = 14, MinWidth = 420 };
        TextBlock Header(string t) => new() { Text = t, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) };

        panel.Children.Add(Header("Appearance"));
        ComboBox Combo(string header, List<(string id, string name)> items, string current, Action<string> set)
        {
            var c = new ComboBox { Header = header, HorizontalAlignment = HorizontalAlignment.Stretch };
            foreach (var (_, n) in items) c.Items.Add(n);
            c.SelectedIndex = Math.Max(0, items.FindIndex(i => i.id == current));
            c.SelectionChanged += (_, _) => { if (c.SelectedIndex >= 0) set(items[c.SelectedIndex].id); };
            return c;
        }
        var modes = choices["appearances"]!.AsArray().Select(a => ((string)a![0]!, (string)a[1]!)).ToList();
        panel.Children.Add(Combo("Appearance", modes, (string?)prefs["appearance"] ?? "system", id => SetPref(new JsonObject { ["appearance"] = id })));
        foreach (var (key, dark, title) in new[] { ("lightTheme", false, "Light Theme"), ("darkTheme", true, "Dark Theme") })
        {
            var items = choices["themes"]!.AsArray().Where(t => (bool?)t!["dark"] == dark).Select(t => ((string)t!["id"]!, (string)t["name"]!)).ToList();
            panel.Children.Add(Combo(title, items, (string?)prefs[key] ?? "", id => SetPref(new JsonObject { [key] = id })));
        }
        AddThemesSection(panel, choices);

        panel.Children.Add(Header("Time"));
        var zone = new AutoSuggestBox { Header = "Time Zone", PlaceholderText = (string?)prefs["timeZoneTitle"], QueryIcon = new SymbolIcon(Symbol.Find) };
        List<(string id, string title)> Zones(string q) =>
            Cmd(new { cmd = "choices", query = q })!["timeZones"]!.AsArray().Take(200).Select(z => ((string)z!["id"]!, (string)z["title"]!)).ToList();
        var shown = Zones("");
        zone.ItemsSource = shown.Select(z => z.title).ToList();
        zone.GotFocus += (_, _) => zone.IsSuggestionListOpen = true;
        zone.TextChanged += (s, a) =>
        {
            if (a.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            shown = Zones(s.Text);
            s.ItemsSource = shown.Select(z => z.title).ToList();
        };
        zone.SuggestionChosen += (s, a) =>
        {
            var i = shown.FindIndex(z => z.title == (string)a.SelectedItem);
            if (i < 0) return;
            SetPref(new JsonObject { ["chart.timeZone"] = shown[i].id });
            s.Text = "";
            s.PlaceholderText = (string?)Cmd(new { cmd = "prefs" })?["timeZoneTitle"];
        };
        panel.Children.Add(zone);
        ToggleSwitch Toggle(string header, string key, bool on, Action? after = null)
        {
            var t = new ToggleSwitch { Header = header, IsOn = on };
            t.Toggled += (_, _) => { SetPref(new JsonObject { [key] = t.IsOn }); after?.Invoke(); };
            return t;
        }
        panel.Children.Add(Toggle("Also show my time zone (intraday, when it differs)", "chart.showLocalTime", (bool?)prefs["chart.showLocalTime"] ?? true));
        panel.Children.Add(Toggle("Extended Hours (Pre- and Post-Market Bars)", "chart.eth", (bool?)prefs["chart.eth"] ?? true, () => Load(null, null)));
        panel.Children.Add(Toggle("Earnings and dividend bubbles (the E and D bubbles along the bottom of the chart)", "chart.events", (bool?)prefs["chart.events"] ?? true, () => Canvas.Invalidate()));
        panel.Children.Add(Toggle("Extended-hours price line (daily and longer charts: a dotted line with its own tag)", "chart.extPriceLine", (bool?)prefs["chart.extPriceLine"] ?? true, () => Canvas.Invalidate()));
        var margin = new NumberBox { Header = "Right margin (empty bars after the last one)", Minimum = 0, Maximum = 50, Value = (double?)prefs["chart.rightMargin"] ?? 6, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
        margin.ValueChanged += (_, a) => { if (!double.IsNaN(a.NewValue)) SetPref(new JsonObject { ["chart.rightMargin"] = a.NewValue }); };
        panel.Children.Add(margin);

        panel.Children.Add(Header("Watchlist"));
        panel.Children.Add(Toggle("Show Futures Names", "watchlist.futuresNames", (bool?)prefs["watchlist.futuresNames"] ?? true));
        panel.Children.Add(Toggle("Flash Price Changes", "flashTicks", (bool?)prefs["flashTicks"] ?? true));

        AddAIControlSection(panel);
        AddSyncSection(panel);
        AddDataSourcesEntry(panel);
        AddCachePanel(panel);

        var dlg = new ContentDialog
        {
            Title = "Settings",
            Content = new ScrollViewer { Content = panel, MaxHeight = 560, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = "Done",
            SecondaryButtonText = "Reset to Defaults",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = Root.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 560.0;
        prefsDialog = dlg;
        var result = await dlg.ShowAsync();
        prefsDialog = null;
        if (await RunPendingThemeEdit()) return;
        if (await RunPendingDataSources()) return;
        if (result == ContentDialogResult.Secondary)
        {
            var reset = Cmd(new { cmd = "resetPrefs" })!;
            SetAIControl(false);
            ResetSync();
            ResetDataSources();
            ApplyPrefsAll(reset);
            // The saved indicator defaults go too (IndicatorDefaults.clearAll).
            SetStudyDefaults(null);
            SetPref(new JsonObject());
            SetToolRailFolded(false);
            Load(null, null);
        }
    }
}
