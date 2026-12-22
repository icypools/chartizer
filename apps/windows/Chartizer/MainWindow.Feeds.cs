using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Chartizer;

/// <summary>The crypto Feed menu (CryptoFeedMenu.swift): where a crypto chart's prices come from. Default (the symbol's
/// own exchange, with older daily history from the exchange that goes back furthest) or one exchange's spot market or
/// perpetual (Coinbase, Kraken, Binance, OKX). Saved in prefs.json ("crypto.feeds"), as on the Mac. The button shows
/// only for crypto symbols. Index names (NAS100, US500, US30, US2000; IndexFeedLabel on the Mac) get their own menu:
/// automatic or one source (Hyperliquid perp, CME futures, cash index), saved in prefs.json "index.feeds". A
/// perpetual shows its funding and open interest beside the button, refreshed every 30 s.</summary>
public sealed partial class MainWindow
{
    /// <summary>A crypto symbol's or an index name's source label as a menu to pick the source, in the source pill
    /// (the Mac's CryptoFeedLabel / IndexFeedLabel), in place of the plain text.</summary>
    private readonly Button feedButton = new()
    {
        Visibility = Visibility.Collapsed, Padding = new Thickness(0), MinHeight = 0, FontSize = 12, BorderThickness = new Thickness(0),
        Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
    };
    private readonly TextBlock perpText = new() { FontSize = 12, Opacity = 0.75, VerticalAlignment = VerticalAlignment.Center, Visibility = Visibility.Collapsed };
    /// <summary>The chart's source label, bottom left of the chart, always shown (the Mac's SourceLabel): one rule for
    /// every symbol, the core's source::label: "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history" (the live
    /// quote's source, the freshest, and the session that source reports; the history's source when it differs), a
    /// crypto symbol's exchange market, an index name's market in use. Hidden only for a formula or a portfolio;
    /// refreshed with no network when the chart loads and when the stream brings quotes (SyncSourceLabel).</summary>
    private readonly TextBlock sourceText = new() { FontSize = 12, Opacity = 0.75, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 460 };
    private Border? sourceBadge;
    private readonly HyperlinkButton sourceWarning = new()
    {
        Visibility = Visibility.Collapsed, Padding = new Thickness(0), FontSize = 12,
        Foreground = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Red),
    };
    /// <summary>When the source label was last asked for (Environment.TickCount64).</summary>
    private long sourceShownAt;
    private DispatcherTimer? perpTimer;
    private int perpToken;

    private static string CryptoCacheDir => System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Chartizer");

    private void InitFeeds()
    {
        Call(new JsonObject { ["fn"] = "cryptoFeedsLoad", ["prefs"] = PrefsText(), ["cacheDir"] = CryptoCacheDir });
        ToolTipService.SetToolTip(feedButton, W("feedAbout"));
        feedButton.Click += async (_, _) => await ShowFeedMenu();
        // Bottom left of the chart, above the time axis and right of the drawing strip (the scale capsule is bottom right).
        // The red mark once a broker's reconnect prompt was closed (InitReconnectBar's poll shows it): to Data sources.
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
        perpTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) }; // then the core's pace
        perpTimer.Tick += (_, _) => _ = RefreshPerpLine();
        perpTimer.Start();
    }

    /// <summary>"funding 0.0013%/1h · OI $1.24B" beside the source in the pill when the chart's prices are a perpetual's.</summary>
    private async Task RefreshPerpLine()
    {
        var token = ++perpToken;
        if (feedButton.Visibility != Visibility.Visible) { perpText.Visibility = Visibility.Collapsed; return; }
        var (symbol, isDemo) = (Native.Symbol(chart), demo);
        var r = await Ci.Run(() => Call(new { fn = "swift.perpLine", symbol, demo = isDemo }));
        if (token != perpToken) return;
        perpTimer!.Interval = (double?)r?["everyMs"] is { } ms ? TimeSpan.FromMilliseconds(ms) : TimeSpan.FromSeconds(Native.Pause);
        var line = (string?)r?["line"];
        perpText.Text = line is { Length: > 0 } ? "· " + line : "";
        perpText.Visibility = line is { Length: > 0 } ? Visibility.Visible : Visibility.Collapsed;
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

    private void SyncFeedButton()
    {
        var sym = Native.Symbol(chart);
        feedButton.Visibility = (bool?)Call(new { fn = "swift.symbolInfo", symbol = sym })?["sourceMenu"] == true ? Visibility.Visible : Visibility.Collapsed;
        perpText.Visibility = Visibility.Collapsed;
        _ = RefreshPerpLine();
        SyncSourceLabel();
    }

    /// <summary>The source label (no network: the core keeps what served the last poll), when the chart loads or its
    /// feed changes, and when the stream brings quotes (SourceLabelQuoted): never on a timer.</summary>
    private void SyncSourceLabel()
    {
        sourceShownAt = Environment.TickCount64;
        var label = (string?)Call(new { fn = "sourceLabel", symbol = Native.Symbol(chart) })?["label"];
        // A symbol with sources to pick (crypto, an index name): the label is the menu's button.
        var menu = feedButton.Visibility == Visibility.Visible;
        sourceText.Text = label ?? "";
        sourceText.Visibility = menu ? Visibility.Collapsed : Visibility.Visible;
        if (menu) SetFeedText(label ?? W("dataSource"));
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

    /// <summary>New quotes from the stream: the source label again (the quote's source and session), at most once a
    /// second.</summary>
    private void SourceLabelQuoted()
    {
        if (sourceBadge != null && Environment.TickCount64 - sourceShownAt >= 1000) SyncSourceLabel();
    }

    /// <summary>The source menu, the core's (menus.rs `crypto_feed` / `index_feed`): a crypto symbol's markets or an
    /// index name's sources, and a source as its own watchlist row.</summary>
    private async Task ShowFeedMenu()
    {
        var sym = Native.Symbol(chart);
        var file = watchlistJson;
        var menu = await Ci.Run(() => Call(new JsonObject { ["fn"] = "feedMenu", ["symbol"] = sym, ["file"] = file }));
        if (menu?["items"] is not JsonArray items) return;
        var fly = CoreMenu(items, id => PickSource(sym, id));
        fly.Placement = FlyoutPlacementMode.Bottom;
        fly.ShowAt(feedButton);
    }

    /// <summary>Runs an item of the source menu (the core's feedPick): saves the pick and loads
    /// every chart of the symbol again, or adds the row.</summary>
    private void PickSource(string symbol, string id)
    {
        var r = Call(new { fn = "swift.feedPick", prefs = PrefsText(), symbol, id });
        if (r?["listEdit"] is JsonObject edit) Edit((JsonObject)edit.DeepClone());
        if (r?["prefs"] is not JsonObject prefs) return;
        WriteKeys(prefs);
        foreach (var w in OpenWindows)
            for (var i = 0; i < w.cells.Count; i++)
                if (Native.Symbol(w.cells[i]) == symbol) w.LoadCell(i);
    }
}
