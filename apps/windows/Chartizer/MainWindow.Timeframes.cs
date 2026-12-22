using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The timeframe picker (TimeframePicker on the Mac): the starred timeframes as chips in the header, the
/// current one selected, beside a drop-down with every timeframe grouped (Minutes, Hours, Days, Weeks, Months), each
/// with a star. A group's heading folds it, "Add Timeframe" under the groups adds one of the person's own (any whole
/// number of minutes, hours, days, weeks or months) and those have a remove button. Stars, added timeframes and
/// folded groups are prefs ("tf.favorites", "tf.custom", "tf.collapsed" in prefs.json; Reset to defaults restores them). Chips that don't fit
/// the header hide, and the drop-down then shows the current timeframe. Debug hook: CHARTIZER_POPUP=timeframes.</summary>
public sealed partial class MainWindow
{

    private void InitTimeframes()
    {
        var fly = new Flyout { Placement = FlyoutPlacementMode.Bottom };
        // Every group side by side (the presenter's default 456 px would cut off Weeks and Months).
        var wide = new Style(typeof(FlyoutPresenter));
        wide.Setters.Add(new Setter(FrameworkElement.MaxWidthProperty, 1000.0));
        fly.FlyoutPresenterStyle = wide;
        fly.Content = TimeframePanel(fly);
        fly.Opening += (_, _) => fly.Content = TimeframePanel(fly);
        IntervalMore.Flyout = fly;
        BuildIntervalChips();
    }

    /// <summary>Rebuilds the chips from the active chart's timeframes (after a load, a star, a prefs change).</summary>
    private void BuildIntervalChips()
    {
        var tf = Cmd(new { cmd = "timeframes" });
        var current = (string?)tf?["current"] ?? Native.Interval(chart);
        var longNames = new Dictionary<string, string>();
        foreach (var g in tf?["groups"]?.AsArray() ?? new JsonArray())
            foreach (var iv in g?["intervals"]?.AsArray() ?? new JsonArray())
                if ((string?)iv?["name"] is { } n) longNames[n] = (string?)iv?["long"] ?? n;
        IntervalChips.Children.Clear();
        // The core's chips (the starred timeframes and the current one, in order), as on every platform.
        foreach (var name in (tf?["chips"]?.AsArray() ?? new JsonArray()).Select(x => (string?)x?["name"] ?? "").Where(x => x.Length > 0))
        {
            var b = new ToggleButton
            {
                Content = name, Tag = name, IsChecked = name == current,
                Padding = new Thickness(7, 3, 7, 4), MinWidth = 0, MinHeight = 0, FontSize = 12, VerticalAlignment = VerticalAlignment.Center,
            };
            ToolTipService.SetToolTip(b, longNames.GetValueOrDefault(name, name));
            var iv = name;
            b.Click += (_, _) => PickInterval(iv);
            IntervalChips.Children.Add(b);
        }
        FitHeader(Root.ActualWidth);
    }

    /// <summary>The drop-down's label: the current timeframe when no chip shows it.</summary>
    private void UpdateIntervalLabel()
    {
        var current = Native.Interval(chart);
        var chip = IntervalChips.Children.OfType<ToggleButton>().Any(b => b.Tag as string == current && b.Visibility == Visibility.Visible);
        IntervalMore.Content = chip ? null : current;
    }

    /// <summary>The header's buttons that move into the "More" menu when the window is too narrow, last first, with
    /// the menu's text and what they open.</summary>
    private (Button Button, string Text, string Glyph, Action Open)[] OverflowItems() => new (Button, string, string, Action)[]
    {
        (ChartSettingsButton, W("indicatorSettingsHelp"), "\uE9E9", () => OpenChartSettings(0)),
        (FinancialsButton, W("financials"), "\uE9D2", () => _ = OpenFinancials()),
        (OptionsButton, W("options"), "\uE8FD", () => _ = OpenOptions()),
        (PortfoliosButton, W("portfolios"), "\uE821", () => _ = OpenPortfolios()),
        (ScreenerButton, W("screener"), "\uE71C", () => _ = OpenScreener()),
        (CurveButton, W("futuresCurve"), "\uE9D9", () => _ = OpenCurve()),
        (PrefsButton, W("settings"), "\uE713", () => _ = OpenPrefs()),
    }.Where(i => i.Item1 != CurveButton || hasCurve).ToArray();

    private bool hasCurve;

    /// <summary>The symbol's panels, as on the Mac: Financials and Options greyed out where they don't apply, the
    /// futures curve's button only for a future with a curve (the core's panelsFor).</summary>
    private void SyncPanelButtons()
    {
        var p = JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "panelsFor", ["symbol"] = Native.Symbol(chart) }.ToJsonString()));
        FinancialsButton.IsEnabled = (bool?)p?["financials"] == true;
        OptionsButton.IsEnabled = (bool?)p?["options"] == true;
        var curve = (bool?)p?["curve"] ?? false;
        if (curve == hasCurve && (curve || CurveButton.Visibility == Visibility.Collapsed)) return;
        hasCurve = curve;
        CurveButton.Visibility = Visibility.Collapsed;
        QueueFit();
    }

    private bool fitQueued;

    /// <summary>Fits the header again once the current change has laid out: after something in it changed width (the
    /// feed button's source, the perpetual's line, the quote).</summary>
    private void QueueFit()
    {
        if (fitQueued) return;
        fitQueued = true;
        DispatcherQueue.TryEnqueue(() => { fitQueued = false; FitHeader(Root.ActualWidth); });
    }

    /// <summary>Fits the header's controls beside the quote and the caption buttons (at 1024 px the header ran under
    /// the caption buttons): Indicators and Layout go compact, then the panel buttons move, from the last, into the
    /// "More" menu, then the timeframe chips go one by one from the last, then the chart type box.</summary>
    private void FitHeader(double width)
    {
        if (width <= 0) { UpdateIntervalLabel(); return; }
        var items = OverflowItems();
        foreach (var it in items) it.Button.Visibility = Visibility.Visible;
        OverflowButton.Visibility = Visibility.Collapsed;
        var chips = IntervalChips.Children.OfType<ToggleButton>().ToList();
        foreach (var c in chips) c.Visibility = Visibility.Visible;
        TypeBox.Visibility = Visibility.Visible;
        double Room()
        {
            HeaderEnd.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
            return width - TitleBar.Padding.Right - HeaderEnd.DesiredSize.Width - HeaderEnd.Margin.Left - HeaderEnd.Margin.Right - Controls.Margin.Left - 8;
        }
        double Needed()
        {
            Controls.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
            return Controls.DesiredSize.Width;
        }
        // The text buttons go compact (their tooltips keep the names).
        StudiesButton.Content = W("indicators");
        LayoutButton.Content = W("layout");
        // Before all of it, what only adds a detail goes: the pre / post-market price, then why the chart is a line.
        QuoteExtra.Visibility = QuoteExt.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        TypeNote.Visibility = TypeNote.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (Needed() > Room()) QuoteExtra.Visibility = Visibility.Collapsed;
        var room = Room();
        if (Needed() > room) TypeNote.Visibility = Visibility.Collapsed;
        if (Needed() > room)
        {
            StudiesButton.Content = "ƒx";
            LayoutButton.Content = new FontIcon { Glyph = "\uE81E", FontSize = 14 };
        }
        // Then the panel buttons move, from the last, into the More menu (the timeframes stay buttons, as on the Mac).
        var moved = 0;
        if (Needed() > room)
        {
            OverflowButton.Visibility = Visibility.Visible;
            for (var k = items.Length - 1; k >= 0 && Needed() > room; k--)
            {
                items[k].Button.Visibility = Visibility.Collapsed;
                moved++;
            }
        }
        if (moved == 0) OverflowButton.Visibility = Visibility.Collapsed;
        // Then as many timeframe chips as fit, the last first; the chart's own timeframe goes last of all (the drop-down
        // names it then).
        var current = Native.Interval(chart);
        foreach (var c in chips.AsEnumerable().Reverse().OrderBy(c => c.Tag as string == current ? 1 : 0))
        {
            if (Needed() <= room) break;
            c.Visibility = Visibility.Collapsed;
        }
        // Still too wide (the narrowest windows): the chart type box goes (the chart style dialog has the same picker).
        if (Needed() > room) TypeBox.Visibility = Visibility.Collapsed;
        OverflowMenu.Items.Clear();
        foreach (var it in items.Where(i => i.Button.Visibility == Visibility.Collapsed))
        {
            var mi = new MenuFlyoutItem { Text = it.Text, Icon = new FontIcon { Glyph = it.Glyph }, IsEnabled = it.Button.IsEnabled };
            var open = it.Open;
            mi.Click += (_, _) => open();
            OverflowMenu.Items.Add(mi);
        }
        UpdateIntervalLabel();
    }

    private void PickInterval(string name)
    {
        foreach (var b in IntervalChips.Children.OfType<ToggleButton>()) b.IsChecked = b.Tag as string == name;
        if (name == Native.Interval(chart)) return;
        Load(null, name);
    }

    /// <summary>Stars or unstars a timeframe: every chart takes the new favorites, saved to prefs.json.</summary>
    private void ToggleFavorite(string name)
    {
        var r = Cmd(new { cmd = "toggleFavorite", interval = name });
        if ((bool?)r?["changed"] != true) return;
        ApplyPrefsAll(new JsonObject { ["tf.favorites"] = r?["favorites"]?.DeepClone() ?? new JsonArray() });
        SavePrefs();
        foreach (var w in OpenWindows) w.BuildIntervalChips();
    }

    /// <summary>A picker edit's answer: every chart takes the new lists, saved to prefs.json.</summary>
    private void TookTimeframes(JsonNode? r)
    {
        ApplyPrefsAll(new JsonObject
        {
            ["tf.favorites"] = r?["favorites"]?.DeepClone() ?? new JsonArray(),
            ["tf.custom"] = r?["custom"]?.DeepClone() ?? new JsonArray(),
            ["tf.collapsed"] = r?["collapsed"]?.DeepClone() ?? new JsonArray(),
        });
        SavePrefs();
        foreach (var w in OpenWindows) w.BuildIntervalChips();
    }

    /// <summary>Every timeframe in its group: a click picks it, the star adds or removes its chip.</summary>
    private FrameworkElement TimeframePanel(Flyout fly)
    {
        var tf = Cmd(new { cmd = "timeframes" });
        var current = (string?)tf?["current"] ?? "";
        var columns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        var transparent = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        foreach (var g in tf?["groups"]?.AsArray() ?? new JsonArray())
        {
            var col = new StackPanel { Spacing = 2, MinWidth = 140 };
            var title = (string?)g?["title"] ?? "";
            var folded = (bool?)g?["collapsed"] == true;
            // The heading folds its group.
            var head = new Button
            {
                Content = new TextBlock
                {
                    Text = (folded ? "\u25B8  " : "\u25BE  ") + (string?)g?["heading"],
                    Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                    Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
                },
                HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left,
                Background = transparent, BorderThickness = new Thickness(0), Padding = new Thickness(10, 3, 10, 3), Margin = new Thickness(0, 0, 0, 2),
            };
            ToolTipService.SetToolTip(head, (string?)g?["tip"]);
            head.Click += (_, _) =>
            {
                var r = Cmd(new { cmd = "toggleTimeframeGroup", title });
                if ((bool?)r?["changed"] == true) TookTimeframes(r);
                fly.Content = TimeframePanel(fly);
            };
            col.Children.Add(head);
            foreach (var iv in folded ? new JsonArray() : g?["intervals"]?.AsArray() ?? new JsonArray())
            {
                var name = (string?)iv?["name"] ?? "";
                if (name.Length == 0) continue;
                var starred = (bool?)iv?["starred"] == true;
                var row = new Grid();
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var pick = new Button
                {
                    // The current timeframe: a checkmark (MenuChoice on the Mac).
                    Content = new TextBlock { Text = (name == current ? "\u2713  " : "     ") + ((string?)iv?["long"] ?? name), FontWeight = name == current ? FontWeights.SemiBold : FontWeights.Normal },
                    HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left,
                    Background = name == current ? (Brush)Application.Current.Resources["SubtleFillColorSecondaryBrush"] : transparent,
                    BorderThickness = new Thickness(0), Padding = new Thickness(10, 5, 10, 5),
                };
                pick.Click += (_, _) => { fly.Hide(); PickInterval(name); };
                var star = new Button
                {
                    Content = new FontIcon { Glyph = starred ? "" : "", FontSize = 13 },
                    Background = transparent, BorderThickness = new Thickness(0), Padding = new Thickness(8, 5, 8, 5), VerticalAlignment = VerticalAlignment.Stretch,
                };
                if (starred) star.Foreground = (Brush)Application.Current.Resources["AccentTextFillColorPrimaryBrush"];
                ToolTipService.SetToolTip(star, starred ? W("removeFromFavorites") : W("addToFavorites"));
                star.Click += (_, _) => { ToggleFavorite(name); fly.Content = TimeframePanel(fly); };
                Grid.SetColumn(star, 2);
                row.Children.Add(pick);
                if ((bool?)iv?["custom"] == true)
                {
                    var remove = new Button
                    {
                        Content = new FontIcon { Glyph = "\uE74D", FontSize = 12 },
                        Background = transparent, BorderThickness = new Thickness(0), Padding = new Thickness(6, 5, 6, 5), VerticalAlignment = VerticalAlignment.Stretch,
                    };
                    ToolTipService.SetToolTip(remove, W("removeTimeframe"));
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(remove, W("removeNamed", name));
                    remove.Click += (_, _) =>
                    {
                        var r = Cmd(new { cmd = "removeTimeframe", interval = name });
                        if ((bool?)r?["changed"] == true) TookTimeframes(r);
                        fly.Content = TimeframePanel(fly);
                    };
                    Grid.SetColumn(remove, 1);
                    row.Children.Add(remove);
                }
                row.Children.Add(star);
                col.Children.Add(row);
            }
            columns.Children.Add(col);
        }
        // Add timeframe: a count and a unit.
        var units = (tf?["units"]?.AsArray() ?? new JsonArray()).Select(u => (Suffix: (string?)u?["suffix"] ?? "", Name: (string?)u?["name"] ?? "")).ToList();
        var count = new TextBox { Text = "1", Width = 72 };
        ToolTipService.SetToolTip(count, W("timeframeCountHelp"));
        var unit = new ComboBox { ItemsSource = units.Select(u => u.Name).ToList(), SelectedIndex = 0, MinWidth = 110 };
        ToolTipService.SetToolTip(unit, W("timeframeUnit"));
        var add = new Button { Content = W("add") };
        ToolTipService.SetToolTip(add, W("addTimeframeHelp"));
        var error = new TextBlock
        {
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], TextWrapping = TextWrapping.Wrap, MaxWidth = 520,
            Foreground = (Brush)Application.Current.Resources["SystemFillColorCriticalBrush"], Visibility = Visibility.Collapsed,
        };
        void Add()
        {
            var r = Cmd(new { cmd = "addTimeframe", count = count.Text, unit = units[unit.SelectedIndex].Suffix });
            if ((string?)r?["error"] is { } e) { error.Text = e; error.Visibility = Visibility.Visible; return; }
            TookTimeframes(r);
            fly.Content = TimeframePanel(fly);
        }
        add.Click += (_, _) => Add();
        count.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Add(); } };
        var addRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(10, 10, 0, 0) };
        addRow.Children.Add(new TextBlock
        {
            Text = W("addTimeframe"), VerticalAlignment = VerticalAlignment.Center, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        });
        addRow.Children.Add(count);
        addRow.Children.Add(unit);
        addRow.Children.Add(add);
        var panel = new StackPanel { Spacing = 4 };
        panel.Children.Add(columns);
        panel.Children.Add(addRow);
        panel.Children.Add(error);
        return panel;
    }
}
