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
/// folded groups are the core's (Reset to defaults restores them). Chips that don't fit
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
    }

    private string shownTimeframes = "";

    /// <summary>The chips of the active chart's timeframes.</summary>
    private void BuildIntervalChips()
    {
        var tf = Cmd(new { cmd = "timeframes" });
        var text = tf?.ToJsonString() ?? "";
        if (text == shownTimeframes) return;
        shownTimeframes = text;
        ToolTipService.SetToolTip(IntervalMore, Text(tf, "tip"));
        IntervalChips.Children.Clear();
        // The core's chips (the starred timeframes and the current one, in order), as on every platform.
        foreach (var iv in Arr(tf?["chips"]))
        {
            var name = Text(iv, "name");
            var b = new ToggleButton
            {
                Content = name, Tag = name, IsChecked = On(iv, "current"),
                Padding = new Thickness(7, 3, 7, 4), MinWidth = 0, MinHeight = 0, FontSize = 12, VerticalAlignment = VerticalAlignment.Center,
            };
            ToolTipService.SetToolTip(b, Text(iv, "long"));
            b.Click += (_, _) => PickInterval(name);
            IntervalChips.Children.Add(b);
        }
        FitHeader(Root.ActualWidth);
    }

    /// <summary>The drop-down's label: the current timeframe when no chip shows it.</summary>
    private void UpdateIntervalLabel()
    {
        var current = interval;
        var chip = IntervalChips.Children.OfType<ToggleButton>().Any(b => b.Tag as string == current && b.Visibility == Visibility.Visible);
        IntervalMore.Content = chip ? null : current;
    }

    private string shownPanels = "";

    /// <summary>The panels' buttons, those the core has for the chart's symbol (the view's "panels").</summary>
    private void SyncPanelButtons()
    {
        var panels = Arr(view["panels"]?["items"]);
        var text = panels.ToJsonString();
        if (text == shownPanels) return;
        shownPanels = text;
        PanelButtons.Children.Clear();
        foreach (var p in panels.Where(p => On(p, "shown")))
        {
            var id = Text(p, "id");
            var glyph = id switch { "financials" => "\uE9D2", "options" => "\uE8FD", "portfolios" => "\uE821", "screener" => "\uE71C", _ => "\uE9D9" };
            var b = new Button { Tag = id, Content = new FontIcon { Glyph = glyph, FontSize = 14 }, IsEnabled = On(p, "enabled") };
            b.Click += Run_Click;
            ToolTipService.SetToolTip(b, Text(p, "tip"));
            AutomationNameOf(b, Text(p, "title"));
            PanelButtons.Children.Add(b);
        }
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

    /// <summary>What the header folds as the window narrows, step by step (`toolbarSteps`).</summary>
    private static readonly string[][] FoldSteps = Arr(Call(new { fn = "toolbarSteps" })?["steps"]).Select(s => Arr(s).Select(f => (string)f!).ToArray()).ToArray();

    /// <summary>Fits the header's controls beside the quote and the caption buttons, at the first step that does. The buttons
    /// folded away are in the More menu.</summary>
    private void FitHeader(double width)
    {
        if (width <= 0) { UpdateIntervalLabel(); return; }
        var endless = new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity);
        bool Fits()
        {
            HeaderEnd.Measure(endless);
            Controls.Measure(endless);
            return Controls.DesiredSize.Width <= width - TitleBar.Padding.Right - HeaderEnd.DesiredSize.Width - HeaderEnd.Margin.Left - HeaderEnd.Margin.Right - Controls.Margin.Left - 8;
        }
        static Visibility Shown(bool on) => on ? Visibility.Visible : Visibility.Collapsed;
        var chips = IntervalChips.Children.OfType<ToggleButton>().ToList();
        var panels = PanelButtons.Children.OfType<Button>().ToList();
        foreach (var folded in FoldSteps)
        {
            bool In(string what) => !folded.Contains(what);
            Controls.Spacing = In("tight") ? 5 : 3;
            TypeNote.Visibility = Shown(In("labels") && TypeNote.Text.Length > 0);
            StudiesButton.Content = In("labels") ? W("indicators") : "ƒx";
            LayoutButton.Content = In("layout") ? W("layout") : new FontIcon { Glyph = "\uE81E", FontSize = 14 };
            foreach (var b in new FrameworkElement[] { GridButton, WatchlistToggle, ChartSettingsButton, PrefsButton }) b.Visibility = Shown(In("buttons"));
            OverflowButton.Visibility = Shown(!In("buttons"));
            QuoteExtra.Visibility = Shown(In("quoteExt") && QuoteExt.Text.Length > 0);
            QuoteChange.Visibility = Shown(In("quoteMove"));
            foreach (var c in chips) c.Visibility = Shown(In("timeframes") || c.Tag as string == interval);
            foreach (var b in panels) b.Visibility = Shown(In((string)b.Tag));
            TypeBox.Visibility = Shown(In("chartType"));
            if (!Fits()) continue;
            // As many of the starred timeframes back as the room left takes.
            foreach (var c in chips.Where(c => c.Visibility == Visibility.Collapsed))
            {
                c.Visibility = Visibility.Visible;
                if (Fits()) continue;
                c.Visibility = Visibility.Collapsed;
                break;
            }
            break;
        }
        UpdateIntervalLabel();
    }

    /// <summary>The More menu: the core's items for the grid and the watchlist, then the other buttons folded away.</summary>
    private void OverflowMenu_Opening(object sender, object e)
    {
        OverflowMenu.Items.Clear();
        AddCoreItems(OverflowMenu.Items, Here(new { fn = "windowMenu", menu = "more" })?["items"], id => Run(id));
        foreach (var b in PanelButtons.Children.OfType<Button>().Prepend(ChartSettingsButton).Append(PrefsButton).Where(b => b.Visibility == Visibility.Collapsed))
        {
            var mi = new MenuFlyoutItem
            {
                Tag = b.Tag, Text = Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(b), Icon = new FontIcon { Glyph = ((FontIcon)b.Content).Glyph }, IsEnabled = b.IsEnabled,
            };
            mi.Click += Run_Click;
            OverflowMenu.Items.Add(mi);
        }
    }

    private void PickInterval(string name)
    {
        foreach (var b in IntervalChips.Children.OfType<ToggleButton>()) b.IsChecked = b.Tag as string == name;
        if (name != interval) Does(new { op = "interval", interval = name });
    }

    /// <summary>Every timeframe in its group: a click picks it, the star adds or removes its chip.</summary>
    private FrameworkElement TimeframePanel(Flyout fly)
    {
        var tf = Cmd(new { cmd = "timeframes" });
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
                    Foreground = Res("TextFillColorSecondaryBrush"),
                },
                HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left,
                Background = transparent, BorderThickness = new Thickness(0), Padding = new Thickness(10, 3, 10, 3), Margin = new Thickness(0, 0, 0, 2),
            };
            ToolTipService.SetToolTip(head, (string?)g?["tip"]);
            head.Click += (_, _) =>
            {
                Cmd(new { cmd = "toggleTimeframeGroup", title });
                fly.Content = TimeframePanel(fly);
            };
            col.Children.Add(head);
            foreach (var iv in folded ? new JsonArray() : g?["intervals"]?.AsArray() ?? new JsonArray())
            {
                var name = Text(iv, "name");
                var (current, starred) = (On(iv, "current"), On(iv, "starred"));
                var row = new Grid();
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var pick = new Button
                {
                    // The current timeframe: a checkmark (MenuChoice on the Mac).
                    Content = new TextBlock { Text = (current ? "\u2713  " : "     ") + Text(iv, "long"), FontWeight = current ? FontWeights.SemiBold : FontWeights.Normal },
                    HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left,
                    Background = current ? Res("SubtleFillColorSecondaryBrush") : transparent,
                    BorderThickness = new Thickness(0), Padding = new Thickness(10, 5, 10, 5),
                };
                pick.Click += (_, _) => { fly.Hide(); PickInterval(name); };
                var star = new Button
                {
                    Content = new FontIcon { Glyph = starred ? "" : "", FontSize = 13 },
                    Background = transparent, BorderThickness = new Thickness(0), Padding = new Thickness(8, 5, 8, 5), VerticalAlignment = VerticalAlignment.Stretch,
                };
                if (starred) star.Foreground = Res("AccentTextFillColorPrimaryBrush");
                ToolTipService.SetToolTip(star, Text(iv, "starTip"));
                AutomationNameOf(star, Text(iv, "starTip"));
                star.Click += (_, _) => { Cmd(new { cmd = "toggleFavorite", interval = name }); fly.Content = TimeframePanel(fly); };
                Grid.SetColumn(star, 2);
                row.Children.Add(pick);
                if ((bool?)iv?["custom"] == true)
                {
                    var remove = new Button
                    {
                        Content = new FontIcon { Glyph = "\uE74D", FontSize = 12 },
                        Background = transparent, BorderThickness = new Thickness(0), Padding = new Thickness(6, 5, 6, 5), VerticalAlignment = VerticalAlignment.Stretch,
                    };
                    ToolTipService.SetToolTip(remove, Text(iv, "removeTip"));
                    AutomationNameOf(remove, Text(iv, "removeTip"));
                    remove.Click += (_, _) =>
                    {
                        Cmd(new { cmd = "removeTimeframe", interval = name });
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
        var count = new TextBox { Text = Text(tf, "count"), Width = 72 };
        ToolTipService.SetToolTip(count, W("timeframeCountHelp"));
        var unit = new ComboBox { ItemsSource = Arr(tf?["units"]).Select(u => new ComboBoxItem { Content = Text(u, "name"), Tag = Text(u, "suffix") }).ToList(), SelectedIndex = 0, MinWidth = 110 };
        ToolTipService.SetToolTip(unit, W("timeframeUnit"));
        var add = new Button { Content = W("add") };
        ToolTipService.SetToolTip(add, W("addTimeframeHelp"));
        var error = new TextBlock
        {
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], TextWrapping = TextWrapping.Wrap, MaxWidth = 520,
            Foreground = Res("SystemFillColorCriticalBrush"), Visibility = Visibility.Collapsed,
        };
        void Add()
        {
            var r = Cmd(new { cmd = "addTimeframe", count = count.Text, unit = (string)((ComboBoxItem)unit.SelectedItem).Tag });
            if ((string?)r?["error"] is { } e) { error.Text = e; error.Visibility = Visibility.Visible; return; }
            fly.Content = TimeframePanel(fly);
        }
        add.Click += (_, _) => Add();
        count.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Add(); } };
        var addRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(10, 10, 0, 0) };
        addRow.Children.Add(new TextBlock
        {
            Text = W("addTimeframe"), VerticalAlignment = VerticalAlignment.Center, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = Res("TextFillColorSecondaryBrush"),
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
