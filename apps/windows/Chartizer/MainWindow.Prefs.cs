using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Settings dialog: the core's sections and rows (settings_ui.rs) one under the other, with the themes, the way to
/// the data sources and sync's own section, and "Reset to Defaults".</summary>
public sealed partial class MainWindow
{
    private void InitKeys()
    {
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

    /// <summary>Light or dark as the core says (look.rs `themeNow`): the choice in Settings, Windows' mode, or the variant of
    /// a theme being edited.</summary>
    private void ApplyAppearance()
    {
        Root.RequestedTheme = On(Call(new { fn = "themeNow" }), "dark") ? ElementTheme.Dark : ElementTheme.Light;
        ApplyWindowTheme();
    }

    /// <summary>The app's theme at start (App.xaml.cs): the backdrop, the window frame and every brush read from the app's
    /// resources follow the app's theme, which can only be set before the first window, not the element theme set above.</summary>
    internal static ApplicationTheme? SavedAppTheme() =>
        Text(Call(new { fn = "themeNow" }), "appearance") switch { "dark" => ApplicationTheme.Dark, "light" => ApplicationTheme.Light, _ => null };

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
            DwmSetWindowAttribute(WindowHandle, 20, ref on, sizeof(int)); // DWMWA_USE_IMMERSIVE_DARK_MODE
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

    /// <summary>The chart's time zone: search every zone, pick one; the one in use is checked.</summary>
    private AutoSuggestBox ZoneBox(JsonNode r, Func<JsonNode?> now)
    {
        var zone = new AutoSuggestBox { Header = Text(r, "label"), PlaceholderText = Text(r, "text"), QueryIcon = new SymbolIcon(Symbol.Find), UpdateTextOnSelect = false };
        ToolTipService.SetToolTip(zone, (string?)r["help"]);
        List<TextBlock> Zones(string query)
        {
            var rows = new List<TextBlock>();
            foreach (var part in Arr(Cmd(new { cmd = "timeZones", query })?["sections"]))
            {
                if ((string?)part?["title"] is { } title) rows.Add(Caption(title));
                foreach (var z in Arr(part?["rows"]))
                    rows.Add(new TextBlock { Text = (On(z, "on") ? "\u2713  " : "     ") + Text(z, "title"), Tag = Text(z, "id") });
            }
            return rows;
        }
        zone.GotFocus += (_, _) => { zone.ItemsSource = Zones(zone.Text); zone.IsSuggestionListOpen = true; };
        zone.TextChanged += (s, a) => { if (a.Reason == AutoSuggestionBoxTextChangeReason.UserInput) s.ItemsSource = Zones(s.Text); };
        zone.QuerySubmitted += (s, a) =>
        {
            if (a.ChosenSuggestion is not TextBlock { Tag: string id }) return;
            SetPref(Text(r, "key"), id);
            s.Text = "";
            s.PlaceholderText = Text(now(), "text");
        };
        return zone;
    }

    private ContentDialog? prefsDialog;

    /// <summary>The Settings dialog, on the section last shown.</summary>
    private async Task OpenPrefs()
    {
        var ui = Here(new { fn = "settingsUi" })!;
        var panel = new StackPanel { Spacing = 14, MinWidth = 420 };
        var controls = new Dictionary<string, Control>();
        JsonNode? Row(string key) => Arr(Here(new { fn = "settingsUi" })?["sections"]).SelectMany(s => Arr(s?["rows"])).FirstOrDefault(r => Text(r, "key") == key);
        // One setting may decide which others apply.
        void Enable() { foreach (var (key, c) in controls) c.IsEnabled = (bool?)Row(key)?["enabled"] != false; }
        var tops = new List<(string Id, FrameworkElement At)>();
        foreach (var s in Arr(ui["sections"]))
        {
            var (id, at) = (Text(s, "id"), panel.Children.Count);
            if (id == "data")
            {
                // (Data sources have a dialog of their own.)
                var data = new Button { Content = W("data.title"), Margin = new Thickness(0, 8, 0, 0) };
                ToolTipService.SetToolTip(data, W("data.entry"));
                data.Click += (_, _) => _ = Open("data");
                panel.Children.Add(data);
            }
            else if (id == "sync") AddSyncSection(panel);
            else
            {
                var head = Strong(Text(s, "title"));
                head.Margin = new Thickness(0, 8, 0, 0);
                panel.Children.Add(head);
                foreach (var r in Arr(s?["rows"]))
                {
                    var c = SettingRow(r!, () => Row(Text(r, "key")), Enable);
                    controls[Text(r, "key")] = c;
                    panel.Children.Add(c);
                }
                if (Text(s, "footer") is { Length: > 0 } footer) panel.Children.Add(Caption(footer));
                if (id == "appearance") AddThemesSection(panel);
            }
            tops.Add((id, (FrameworkElement)panel.Children[at]));
        }
        Enable();

        var scroll = new ScrollViewer { Content = panel, MaxHeight = 560, Padding = new Thickness(0, 0, 16, 0) };
        // The section at the top is the one Settings opens on next time.
        var section = Text(ui, "section");
        var start = tops.FindIndex(t => t.Id == section);
        if (start > 0) tops[start].At.Loaded += (_, _) => tops[start].At.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.0, AnimationDesired = false });
        scroll.ViewChanged += (_, e) =>
        {
            if (e.IsIntermediate) return;
            var top = tops.LastOrDefault(t => t.At.TransformToVisual(scroll).TransformPoint(default).Y < 24).Id ?? section;
            if (top != section) SetPref("settings.section", section = top);
        };

        var dlg = new ContentDialog
        {
            Title = W("settings"), Content = scroll, PrimaryButtonText = W("done"), SecondaryButtonText = W("resetToDefaultsMore"),
            DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 560.0;
        prefsDialog = dlg;
        var result = await dlg.ShowAsync();
        if (prefsDialog == dlg) prefsDialog = null;
        if (result == ContentDialogResult.Secondary && await Confirmed(ui["reset"])) Here(new { fn = "reset" });
    }

    /// <summary>One of the core's rows bound to its key: the label with the help under it, as Windows' Settings reads.
    /// <paramref name="now"/> reads the row again; <paramref name="refill"/> runs after a choice others go by.</summary>
    private Control SettingRow(JsonNode r, Func<JsonNode?> now, Action refill)
    {
        var (key, name) = (Text(r, "key"), Text(r, "label"));
        var label = new StackPanel { Children = { new TextBlock { Text = name } } };
        if ((string?)r["help"] is { } h)
        {
            var help = Caption(h);
            help.MaxWidth = 480;
            label.Children.Add(help);
        }
        switch (Text(r, "kind"))
        {
            case "toggle":
                var t = new ToggleSwitch { Header = label, IsOn = On(r, "value") };
                AutomationNameOf(t, name);
                t.Toggled += (_, _) => SetPref(key, t.IsOn);
                return t;
            case "choice":
                var choices = Arr(r["choices"]);
                var c = new ComboBox
                {
                    Header = label, HorizontalAlignment = HorizontalAlignment.Stretch, ItemsSource = choices.Select(x => (string?)x![1]).ToList(),
                    SelectedIndex = Math.Max(0, choices.ToList().FindIndex(x => (string?)x![0] == Text(r, "value"))),
                };
                AutomationNameOf(c, name);
                c.SelectionChanged += (_, _) =>
                {
                    if (c.SelectedIndex < 0) return;
                    SetPref(key, (string?)choices[c.SelectedIndex]![0]);
                    if (On(r, "refills")) refill();
                };
                return c;
            case "stepper":
                // "Right Margin: 6 bars": the core has the title of each value.
                var min = (double)r["min"]!;
                NumberBox n = null!;
                n = Number(name, (double)r["value"]!, min, (double)r["max"]!, 1, v => { n.Header = (string?)Arr(r["texts"]).ElementAtOrDefault((int)(v - min)); SetPref(key, v); });
                n.Header = Text(r, "text");
                return n;
            default:
                return ZoneBox(r, now);
        }
    }
}
