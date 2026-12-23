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
            w.RefreshDrawTools();     // the magnet's button
            w.SyncScaleButtons();     // extended hours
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
        Root.PreviewKeyDown += (_, e) => { if (HandleShortcut(e)) e.Handled = true; };
        Root.CharacterReceived += TypeToSearch;
        Activated += (_, _) => TakeKeys();
        Root.Loaded += (_, _) => TakeKeys();
        Root.AddHandler(UIElement.PointerReleasedEvent, new Microsoft.UI.Xaml.Input.PointerEventHandler((_, _) => TakeKeys()), handledEventsToo: true);
    }

    /// <summary>Keys reach the window only while something in it has the focus: at the start, and after a click on the
    /// chart, nothing may have it. The ticker button takes it then.</summary>
    private void TakeKeys() => DispatcherQueue.TryEnqueue(() =>
    {
        if (Root.XamlRoot is not { } root || VisualTreeHelper.GetOpenPopupsForXamlRoot(root).Count > 0) return;
        if (Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(root) is DependencyObject f && IsInside(f, Root)) return;
        SymbolChip.Focus(FocusState.Programmatic);
    });

    /// <summary>Saves the prefs the charts hold.</summary>
    private void SavePrefs() => WriteKeys(Cmd(new { cmd = "prefs" })!.AsObject());

    /// <summary>The saved default per indicator kind ("Save as My Default") and the saved averages into every chart, after
    /// AI control changed the file.</summary>
    private void LoadStudyDefaults() => ApplyPrefsAll(Call(new { fn = "prefsValues", prefs = PrefsText(), keys = new[] { "indicator.defaults", "indicator.movingAverages" } })!);

    /// <summary>prefs.json was written by something else (a sync, a reset, AI control): every window takes it as it is now.</summary>
    private static void RereadPrefs()
    {
        var text = PrefsText();
        foreach (var w in OpenWindows)
        {
            w.EachChart(new JsonObject { ["cmd"] = "readPrefs", ["text"] = text });
            w.ShowWatchlist();
            w.ShowToolRail();
            w.RefreshDrawTools();
        }
        ShowLegendFold();
        ShowPrefs();
    }

    /// <summary>Every window drawn again with the prefs its charts hold.</summary>
    private static void ShowPrefs()
    {
        foreach (var w in OpenWindows)
        {
            w.ApplyAppearance();
            lock (w.chartLock) foreach (var h in w.cells) Native.cz_chart_set_dark(h, w.IsDark ? 1 : 0);
            w.WatchlistPrefsChanged();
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

    /// <summary>The chart's time zone: search every zone, pick one. The core's sections, the zone in use checked.</summary>
    private AutoSuggestBox ZoneBox(JsonNode r, JsonObject prefs)
    {
        var zone = new AutoSuggestBox { Header = (string?)r["label"], PlaceholderText = (string?)prefs["timeZoneTitle"], QueryIcon = new SymbolIcon(Symbol.Find) };
        ToolTipService.SetToolTip(zone, (string?)r["help"]);
        zone.UpdateTextOnSelect = false;
        var key = (string)r["key"]!;
        List<TextBlock> Zones(string q)
        {
            var current = (string?)Cmd(new { cmd = "prefs" })?[key];
            var rows = new List<TextBlock>();
            foreach (var part in Cmd(new { cmd = "choices", query = q })!["timeZones"]!.AsArray())
            {
                if ((string?)part!["title"] is { } title)
                    rows.Add(Caption(title));
                foreach (var z in part["rows"]!.AsArray())
                    rows.Add(new TextBlock { Text = ((string?)z!["id"] == current ? "\u2713  " : "     ") + (string?)z["title"], Tag = (string?)z["id"] });
            }
            return rows;
        }
        zone.ItemsSource = Zones("");
        zone.GotFocus += (_, _) => zone.IsSuggestionListOpen = true;
        zone.TextChanged += (s, a) =>
        {
            if (a.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            s.ItemsSource = Zones(s.Text);
        };
        zone.QuerySubmitted += (s, a) =>
        {
            if (a.ChosenSuggestion is not TextBlock { Tag: string id }) return;
            SetPref(new JsonObject { [key] = id });
            s.Text = "";
            s.ItemsSource = Zones("");
            s.PlaceholderText = (string?)Cmd(new { cmd = "prefs" })?["timeZoneTitle"];
        };
        return zone;
    }

    /// <summary>The Settings dialog, from its top or on a section (the core's id).</summary>
    private async Task OpenPrefs(string? section = null)
    {
        var prefs = Cmd(new { cmd = "prefs" })!.AsObject();
        var panel = new StackPanel { Spacing = 14, MinWidth = 420 };
        TextBlock Header(string t) => new() { Text = t, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) };

        // The Mac's General, Appearance and Chart pages, from the core (settings_ui.rs), as headed groups.
        JsonNode Rows(string? appearance) => Call(new JsonObject { ["fn"] = "settingsUi", ["platform"] = "windows", ["prefs"] = new JsonObject { ["appearance"] = appearance } })!;
        var ui = Rows((string?)prefs["appearance"]);
        // A label with the core's help under it, as Windows' Settings rows read.
        object Label(JsonNode r)
        {
            var sp = new StackPanel();
            sp.Children.Add(new TextBlock { Text = (string?)r["label"] });
            if ((string?)r["help"] is { } h)
            {
                var help = Caption(h);
                help.MaxWidth = 480;
                sp.Children.Add(help);
            }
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
        var combos = new Dictionary<string, ComboBox>();
        var starts = new Dictionary<string, int>();
        foreach (var id in ui["sections"]!.AsArray().Select(s => (string)s!["id"]!))
        {
            starts[id] = panel.Children.Count;
            if (id == "data") AddDataSourcesEntry(panel);
            if (id == "sync") AddSyncSection(panel);
            if (id == "ai") AddAIControlSection(panel);
            if (ui["pages"]![id] is not { } page) continue;
            panel.Children.Add(Header((string?)page["title"] ?? id));
            foreach (var r in page["rows"]!.AsArray())
            {
                var key = (string)r!["key"]!;
                switch ((string?)r["kind"])
                {
                    case "toggle":
                        var t = new ToggleSwitch { Header = Label(r), IsOn = (bool?)prefs[key] == true };
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(t, (string?)r["label"]);
                        t.Toggled += (_, _) => { SetPref(new JsonObject { [key] = t.IsOn }); Canvas.Invalidate(); };
                        panel.Children.Add(t);
                        break;
                    case "choice":
                        var opts = r["choices"]!.AsArray().Select(a => ((string)a![0]!, (string)a[1]!)).ToList();
                        combos[key] = Combo(r, opts, (string?)prefs[key] ?? "", v =>
                        {
                            SetPref(new JsonObject { [key] = v });
                            // The appearance rules out one theme row or the other.
                            if ((bool?)r["refills"] == true)
                                foreach (var x in Rows(v)["pages"]![id]!["rows"]!.AsArray())
                                    if (combos.TryGetValue((string)x!["key"]!, out var box)) box.IsEnabled = (bool?)x["enabled"] != false;
                        });
                        panel.Children.Add(combos[key]);
                        break;
                    case "stepper":
                        // "Right Margin: 6 bars", the core's text, as on the Mac.
                        object StepperText(double v) => (string?)Call(new JsonObject { ["fn"] = "stepperText", ["row"] = r!.DeepClone(), ["value"] = (int)v })?["text"] ?? Label(r);
                        NumberBox margin = null!;
                        margin = Number(Text(r, "label"), (double?)prefs[key] ?? 0, (double?)r["min"] ?? 0, (double?)r["max"] ?? 0, 1, v => { margin.Header = StepperText(v); SetPref(new JsonObject { [key] = v }); });
                        margin.Header = StepperText(margin.Value);
                        panel.Children.Add(margin);
                        break;
                    case "timeZone":
                        panel.Children.Add(ZoneBox(r, prefs));
                        break;
                }
            }
            if ((string?)page["footer"] is { } f)
                panel.Children.Add(Caption(f));
            if (id == "appearance") AddThemesSection(panel, Cmd(new { cmd = "choices" })!.AsObject());
        }

        if (section != null && starts.TryGetValue(section, out var at) && panel.Children[at] is FrameworkElement top)
            top.Loaded += (_, _) => top.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.0 });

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
        if (prefsDialog == dlg) prefsDialog = null;
        if (await RunPendingThemeEdit(() => OpenPrefs())) return;
        if (await RunPendingDataSources()) return;
        if (result == ContentDialogResult.Secondary)
        {
            // The core's question first, as on the Mac.
            var confirm = ui["reset"]!;
            var ask = new ContentDialog
            {
                Title = (string?)confirm["title"], Content = new TextBlock { Text = (string?)confirm["message"], TextWrapping = TextWrapping.Wrap },
                PrimaryButtonText = (string?)confirm["button"] ?? "", CloseButtonText = W("cancel"), DefaultButton = ContentDialogButton.Close, XamlRoot = Root.XamlRoot,
            };
            if (await ask.ShowAsync() != ContentDialogResult.Primary) return;
            RunSession("reset_settings", new JsonObject(), false);
            zoomWidths = zoomNoted = new JsonObject();
            SaveChartSettings();
            zoomNoted = null;
            SetAIControl(false);
            EditWindow(new JsonObject { ["op"] = "defaults" });
        }
    }
}
