using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Chartizer;

/// <summary>The chart's source label, bottom left of the chart (the Mac's SourceLabel): what served the chart (pages.rs
/// `chartSource`), a perpetual's funding and open interest beside it, and for a symbol with sources to pick (crypto, an
/// index name) the menu to pick one. The core saves the pick and loads the charts again.</summary>
public sealed partial class MainWindow
{
    /// <summary>The label as a menu's button, in place of the plain text.</summary>
    private readonly Button feedButton = new()
    {
        Visibility = Visibility.Collapsed, Padding = new Thickness(0), MinHeight = 0, FontSize = 12, BorderThickness = new Thickness(0),
        Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
    };
    private readonly TextBlock perpText = new() { FontSize = 12, Opacity = 0.75, VerticalAlignment = VerticalAlignment.Center, Visibility = Visibility.Collapsed };
    private readonly TextBlock sourceText = new() { FontSize = 12, Opacity = 0.75, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 460 };
    private Border? sourceBadge;
    private readonly HyperlinkButton sourceWarning = new()
    {
        Visibility = Visibility.Collapsed, Padding = new Thickness(0), FontSize = 12,
        Foreground = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Red),
    };
    private void InitFeeds()
    {
        ToolTipService.SetToolTip(feedButton, W("feedAbout"));
        feedButton.Click += async (_, _) => await ShowFeedMenu();
        // Bottom left of the chart, above the time axis and right of the drawing strip (the scale capsule is bottom right).
        // The red mark once a broker's reconnect prompt was closed (ShowBrokers shows it): to Data sources.
        sourceWarning.Click += (_, _) => _ = OpenDataSources();
        ToolTipService.SetToolTip(sourceWarning, W("reconnectHelp"));
        var sourceRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        sourceRow.Children.Add(sourceWarning);
        sourceRow.Children.Add(sourceText);
        sourceRow.Children.Add(feedButton);
        sourceRow.Children.Add(perpText);
        sourceBadge = new Border
        {
            Child = sourceRow, Padding = new Thickness(10, 2, 10, 3), CornerRadius = new CornerRadius(10), BorderThickness = new Thickness(1),
            HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(56, 0, 0, 46), // the 24 px axis + events.rs LABEL_CLEARANCE (clear of the dividend / earnings bubbles)
            Visibility = Visibility.Collapsed,
            Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["AcrylicInAppFillColorDefaultBrush"],
            BorderBrush = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"],
        };
        ChartGrid.Children.Add(sourceBadge);
    }

    /// <summary>The source pill's menu label: the source's text and a chevron.</summary>
    private string? feedText;

    private void SetFeedText(string text)
    {
        if (text == feedText) return;
        feedText = text;
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        row.Children.Add(new TextBlock { Text = text, Opacity = 0.75, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 460 });
        row.Children.Add(new FontIcon { Glyph = "\uE70D", FontSize = 9, Opacity = 0.75 });
        feedButton.Content = row;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(feedButton, W("dataSourceNamed", text));
    }

    /// <summary>What served the chart, as it reads now.</summary>
    private void ShowSource()
    {
        var s = Call(new { fn = "chartSource", chart });
        var (label, line, menu) = (Text(s, "label"), Text(s, "line"), On(s, "menu"));
        feedButton.Visibility = menu ? Visibility.Visible : Visibility.Collapsed;
        sourceText.Visibility = menu ? Visibility.Collapsed : Visibility.Visible;
        sourceText.Text = label;
        if (menu) SetFeedText(label.Length > 0 ? label : W("dataSource"));
        perpText.Text = line.Length > 0 ? "· " + line : "";
        perpText.Visibility = line.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        ShowSourceBadge();
    }

    /// <summary>The source pill shows with something in it; clicks go through it to the chart unless the warning or the
    /// menu is there to take one.</summary>
    private void ShowSourceBadge()
    {
        if (sourceBadge == null) return;
        var takesClicks = feedButton.Visibility == Visibility.Visible || sourceWarning.Visibility == Visibility.Visible;
        sourceBadge.Visibility = sourceText.Text.Length > 0 || takesClicks ? Visibility.Visible : Visibility.Collapsed;
        sourceBadge.IsHitTestVisible = takesClicks;
    }

    /// <summary>The source menu, the core's (menus.rs `crypto_feed` / `index_feed`): a crypto symbol's markets or an
    /// index name's sources, and a source as its own watchlist row.</summary>
    private async Task ShowFeedMenu()
    {
        var sym = symbol;
        if ((await Ci.Run(() => Call(new { fn = "feedMenu", symbol = sym })))?["items"] is not JsonArray items) return;
        var fly = CoreMenu(items, id => Here(new { fn = "feedPick", symbol = sym, id }));
        fly.Placement = FlyoutPlacementMode.Bottom;
        fly.ShowAt(feedButton);
    }
}
