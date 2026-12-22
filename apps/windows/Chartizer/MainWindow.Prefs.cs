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

    /// <summary>prefs.json's text now.</summary>
    private static string PrefsText() => ReadUser(PrefsPath) ?? "";

    /// <summary>Runs a prefs command on every chart of the window.</summary>
    private void EachChart(JsonObject cmd)
    {
        var text = cmd.ToJsonString();
        lock (chartLock)
            foreach (var h in cells) Native.Command(h, text);
    }

    /// <summary>Every chart of every window takes the same prefs (there is one prefs.json).</summary>
    private static void ApplyPrefsAll(JsonNode prefs)
    {
        foreach (var w in OpenWindows)
        {
            w.EachChart(new JsonObject { ["cmd"] = "applyPrefs", ["prefs"] = prefs.DeepClone() });
            w.Canvas.Invalidate();
        }
    }

    private void LoadPrefs()
    {
        // Custom themes first, so prefs naming one of them keep it.
        LoadThemes();
        EachChart(new JsonObject { ["cmd"] = "readPrefs", ["text"] = PrefsText() });
        // Debug hook: CHARTIZER_PREFS, a prefs object applied at start (CI screenshots; not saved).
        if (Environment.GetEnvironmentVariable("CHARTIZER_PREFS") is { Length: > 0 } j && JsonNode.Parse(j) is JsonObject d) EachChart(new JsonObject { ["cmd"] = "applyPrefs", ["prefs"] = d });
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

    /// <summary>Saves the prefs the charts hold.</summary>
    private void SavePrefs() => WriteKeys(Cmd(new { cmd = "prefs" })!.AsObject());

    /// <summary>The saved default per indicator kind ("Save as My Default") and the saved averages into every chart, after
    /// AI control changed the file.</summary>
    private void LoadStudyDefaults() => ApplyPrefsAll(Call(new { fn = "prefsValues", prefs = PrefsText(), keys = new[] { "indicator.defaults", "indicator.movingAverages" } })!);

    /// <summary>prefs.json was written by something else (a sync, a reset, AI control): every window takes it as it is now.</summary>
    private void RereadPrefs()
    {
        var text = PrefsText();
        foreach (var w in OpenWindows)
        {
            w.EachChart(new JsonObject { ["cmd"] = "readPrefs", ["text"] = text });
            w.ShowWatchlist();
            w.ShowToolRail();
        }
        ShowLegendFold();
        ShowPrefs();
    }

    /// <summary>Every window drawn again with the prefs its charts hold.</summary>
    private void ShowPrefs()
    {
        foreach (var w in OpenWindows)
        {
            w.ApplyAppearance();
            lock (w.chartLock) foreach (var h in w.cells) Native.cz_chart_set_dark(h, w.IsDark ? 1 : 0);
            if (w == this || w.IsMainWindow) w.WatchlistPrefsChanged();
            w.BuildIntervalChips();
            w.SyncScaleButtons();
            w.Canvas.Invalidate();
        }
    }

    /// <summary>Writes the saved defaults a saveStudyDefault / resetStudy answer gives (null removes the key, as the Mac
    /// does) and gives them to every chart, so new indicators there start from them too.</summary>
    private void SetStudyDefaults(JsonNode? defaults) =>
        SetFilePrefs(new JsonObject { ["indicator.defaults"] = defaults is JsonObject ? defaults.DeepClone() : null });

    /// <summary>Writes the prefs.json keys a command's answer gives ("prefs": key → value, null removes the key) and gives
    /// them to every chart: the saved moving-average set of saveAveragesDefault / resetAverages.</summary>
    private void SetFilePrefs(JsonObject prefs)
    {
        WriteKeys(prefs);
        ApplyPrefsAll(prefs);
    }

    /// <summary>A prefs.json key as the core reads it: the saved value, else the default.</summary>
    private static JsonNode? FilePref(string key) => Call(new { fn = "prefsValues", prefs = PrefsText(), keys = new[] { key } })?[key]?.DeepClone();

    /// <summary>Writes (or with null removes) one prefs.json key.</summary>
    private static void SetFilePref(string key, JsonNode? value) => WriteKeys(new JsonObject { [key] = value });

    /// <summary>Writes these keys over prefs.json (the core's prefsEdit; null removes one).</summary>
    private static void WriteKeys(JsonObject set)
    {
        if ((string?)Call(new JsonObject { ["fn"] = "prefsEdit", ["prefs"] = PrefsText(), ["set"] = set.DeepClone() })?["prefs"] is { } text) WritePrefs(text);
    }

    private static void WritePrefs(string text)
    {
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PrefsPath, text);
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
        ShowPrefs();
    }

    private void MoreSettings_Click(object sender, RoutedEventArgs e) => _ = OpenPrefs();

    /// <summary>The chart's time zone: search every zone, pick one.</summary>
    private AutoSuggestBox ZoneBox(JsonNode r, JsonObject prefs)
    {
        var zone = new AutoSuggestBox { Header = (string?)r["label"], PlaceholderText = (string?)prefs["timeZoneTitle"], QueryIcon = new SymbolIcon(Symbol.Find) };
        ToolTipService.SetToolTip(zone, (string?)r["help"]);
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
            SetPref(new JsonObject { [(string)r["key"]!] = shown[i].id });
            s.Text = "";
            s.PlaceholderText = (string?)Cmd(new { cmd = "prefs" })?["timeZoneTitle"];
        };
        return zone;
    }

    private async Task OpenPrefs()
    {
        var prefs = Cmd(new { cmd = "prefs" })!.AsObject();
        var choices = Cmd(new { cmd = "choices" })!.AsObject();
        var panel = new StackPanel { Spacing = 14, MinWidth = 420 };
        TextBlock Header(string t) => new() { Text = t, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) };

        // The Mac's General, Appearance and Chart pages, from the core (settings_ui.rs), as headed groups.
        var ui = Call(new JsonObject { ["fn"] = "settingsUi", ["platform"] = "windows", ["prefs"] = new JsonObject { ["appearance"] = (string?)prefs["appearance"] ?? "system" } })!;
        // A label with the core's help under it, as Windows' Settings rows read.
        object Label(JsonNode r)
        {
            var sp = new StackPanel();
            sp.Children.Add(new TextBlock { Text = (string?)r["label"] });
            if ((string?)r["help"] is { } h)
                sp.Children.Add(new TextBlock { Text = h, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Opacity = 0.7, TextWrapping = TextWrapping.Wrap, MaxWidth = 480 });
            return sp;
        }
        ComboBox Combo(JsonNode r, List<(string id, string name)> items, string current, Action<string> set)
        {
            var c = new ComboBox { Header = Label(r), HorizontalAlignment = HorizontalAlignment.Stretch, IsEnabled = (bool?)r["enabled"] != false };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(c, (string?)r["label"]);
            foreach (var (_, n) in items) c.Items.Add(n);
            c.SelectedIndex = Math.Max(0, items.FindIndex(i => i.id == current));
            c.SelectionChanged += (_, _) => { if (c.SelectedIndex >= 0) set(items[c.SelectedIndex].id); };
            return c;
        }
        var themeRows = new List<(ComboBox box, string key)>();
        foreach (var id in new[] { "general", "appearance", "chart" })
        {
            var page = ui["pages"]![id]!;
            panel.Children.Add(Header((string?)page["title"] ?? id));
            foreach (var r in page["rows"]!.AsArray())
            {
                var key = (string)r!["key"]!;
                switch ((string?)r["kind"])
                {
                    case "toggle":
                        var t = new ToggleSwitch { Header = Label(r), IsOn = (bool?)prefs[key] ?? true };
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(t, (string?)r["label"]);
                        t.Toggled += (_, _) => { SetPref(new JsonObject { [key] = t.IsOn }); Canvas.Invalidate(); };
                        panel.Children.Add(t);
                        break;
                    case "choice":
                        var opts = r["choices"]!.AsArray().Select(a => ((string)a![0]!, (string)a[1]!)).ToList();
                        panel.Children.Add(Combo(r, opts, (string?)prefs[key] ?? "", v =>
                        {
                            SetPref(new JsonObject { [key] = v });
                            // The appearance rules out one theme row or the other.
                            foreach (var (box, k) in themeRows) box.IsEnabled = !(v == "dark" && k == "lightTheme" || v == "light" && k == "darkTheme");
                        }));
                        break;
                    case "theme":
                        var dark = (bool?)r["dark"] == true;
                        var items = choices["themes"]!.AsArray().Where(x => (bool?)x!["dark"] == dark).Select(x => ((string)x!["id"]!, (string)x["name"]!)).ToList();
                        var cb = Combo(r, items, (string?)prefs[key] ?? "", v => SetPref(new JsonObject { [key] = v }));
                        themeRows.Add((cb, key));
                        panel.Children.Add(cb);
                        break;
                    case "stepper":
                        // "Right Margin: 6 bars", the core's text, as on the Mac.
                        object StepperText(double v) => (string?)Call(new JsonObject { ["fn"] = "stepperText", ["row"] = r!.DeepClone(), ["value"] = (int)v })?["text"] ?? Label(r);
                        var margin = new NumberBox { Header = StepperText((double?)prefs[key] ?? 6), Minimum = (double?)r["min"] ?? 0, Maximum = (double?)r["max"] ?? 50, Value = (double?)prefs[key] ?? 6, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(margin, (string?)r["label"]);
                        margin.ValueChanged += (_, a) => { if (double.IsNaN(a.NewValue)) return; margin.Header = StepperText(a.NewValue); SetPref(new JsonObject { [key] = a.NewValue }); };
                        panel.Children.Add(margin);
                        break;
                    case "timeZone":
                        panel.Children.Add(ZoneBox(r, prefs));
                        break;
                }
            }
            if ((string?)page["footer"] is { } f)
                panel.Children.Add(new TextBlock { Text = f, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Opacity = 0.7, TextWrapping = TextWrapping.Wrap });
            if (id == "appearance") AddThemesSection(panel, choices);
        }

        AddAIControlSection(panel);
        AddSyncSection(panel);
        AddDataSourcesEntry(panel);
        AddCachePanel(panel);

        var dlg = new ContentDialog
        {
            Title = W("settings"),
            Content = new ScrollViewer { Content = panel, MaxHeight = 560, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = W("done"),
            SecondaryButtonText = W("resetToDefaultsMore"),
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
            // The core's question first, as on the Mac.
            var confirm = ui["reset"]!;
            var ask = new ContentDialog
            {
                Title = (string?)confirm["title"], Content = new TextBlock { Text = (string?)confirm["message"], TextWrapping = TextWrapping.Wrap },
                PrimaryButtonText = (string?)confirm["button"] ?? "OK", CloseButtonText = W("cancel"), DefaultButton = ContentDialogButton.Close, XamlRoot = Root.XamlRoot,
            };
            if (await ask.ShowAsync() != ContentDialogResult.Primary) return;
            var reset = Cmd(new { cmd = "resetPrefs" })!;
            // Out of prefs.json too, the keys the app reads itself among them (the core's list).
            if (reset["file"] is JsonObject file) WriteKeys(file);
            SetAIControl(false);
            ResetSync();
            ResetDataSources();
            RereadPrefs();
            // The scale switches are chart settings.
            SaveChartSettings();
            Load(null, null);
        }
    }
}
