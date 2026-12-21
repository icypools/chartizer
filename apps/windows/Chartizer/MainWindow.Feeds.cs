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
        var prefs = ReadUser(PrefsPath) ?? "";
        Call(new JsonObject { ["fn"] = "cryptoFeedsLoad", ["prefs"] = prefs, ["cacheDir"] = CryptoCacheDir });
        ToolTipService.SetToolTip(feedButton, "Where the prices come from. Pick an exchange, spot or perpetual; Default joins older daily history from the exchange that goes back furthest.");
        feedButton.Click += async (_, _) => await ShowFeedMenu();
        // Bottom left of the chart, above the time axis and right of the drawing strip (the scale capsule is bottom right).
        // The red mark once a broker's reconnect prompt was closed (InitDataSources' poll shows it): to Data sources.
        sourceWarning.Click += (_, _) => _ = OpenDataSources();
        ToolTipService.SetToolTip(sourceWarning, "Open Settings > Data sources to reconnect");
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
        perpTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(30) };
        perpTimer.Tick += (_, _) => _ = RefreshPerpLine();
        perpTimer.Start();
    }

    /// <summary>The active chart's index sources (null: not an index name).</summary>
    private static JsonObject? IndexFeeds(string symbol) => Call(new { fn = "indexFeeds", symbol }) as JsonObject;

    /// <summary>"funding 0.0013%/1h · OI $1.24B" beside the source in the pill when the chart shows a perpetual (a crypto perp,
    /// its picked perp feed, or an index name showing its Hyperliquid perp).</summary>
    private async Task RefreshPerpLine()
    {
        var token = ++perpToken;
        var sym = Native.Symbol(chart);
        var isDemo = demo;
        var line = await Ci.Run(() =>
        {
            if (!IsCrypto(sym) && IndexFeeds(sym) == null) return null;
            var r = Call(new { fn = "perpStats", symbol = sym, demo = isDemo });
            if (r?["line"] is null && IsCrypto(sym) && (string?)Call(new { fn = "cryptoFeeds", symbol = sym })?["current"] is { Length: > 0 } feed)
                r = Call(new { fn = "perpStats", symbol = feed, demo = isDemo });
            return (string?)r?["line"];
        });
        if (token != perpToken) return;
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
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(feedButton, $"Data source: {text}");
    }

    private void SyncFeedButton()
    {
        var sym = Native.Symbol(chart);
        var index = IndexFeeds(sym);
        feedButton.Visibility = IsCrypto(sym) || index != null ? Visibility.Visible : Visibility.Collapsed;
        ToolTipService.SetToolTip(feedButton, index != null
            ? $"{(string?)index["index"]}: pick where the prices come from. The perpetual, the future and the cash index are different series (funding, basis), so the chart shows one at a time."
            : "Where the prices come from. Pick an exchange, spot or perpetual; Default joins older daily history from the exchange that goes back furthest.");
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
        if (menu) SetFeedText(label ?? "Feed");
        if (sourceBadge == null) return;
        sourceBadge.Visibility = string.IsNullOrEmpty(label) && !menu ? Visibility.Collapsed : Visibility.Visible;
        // Clicks go through to the chart unless the warning or the menu is there to take one.
        sourceBadge.IsHitTestVisible = menu || sourceWarning.Visibility == Visibility.Visible;
    }

    /// <summary>New quotes from the stream: the source label again (the quote's source and session), at most once a
    /// second.</summary>
    private void SourceLabelQuoted()
    {
        if (sourceBadge != null && Environment.TickCount64 - sourceShownAt >= 1000) SyncSourceLabel();
    }

    /// <summary>Crypto: what the core calls a crypto symbol (symbols::crypto_product), with no network.</summary>
    private static bool IsCrypto(string symbol) => Call(new { fn = "swift.symbol", op = "cryptoProduct", raw = symbol })?["r"] is JsonValue;

    private async Task ShowFeedMenu()
    {
        var sym = Native.Symbol(chart);
        if (IndexFeeds(sym) is { } index) { ShowIndexFeedMenu(sym, index); return; }
        var menu = await Ci.Run(() => Call(new { fn = "cryptoFeeds", symbol = sym }));
        if (menu is not JsonObject m) return;
        var fly = new MenuFlyout { Placement = FlyoutPlacementMode.Bottom };
        var current = (string?)m["current"];
        var add = new MenuFlyoutSubItem { Text = "Add one source as its own watchlist row" };
        var def = new RadioMenuFlyoutItem { Text = $"Default: {(string?)m["default"] ?? "first exchange that lists it"}, longest history", IsChecked = current == null, GroupName = "feed" };
        def.Click += (_, _) => SetFeed(sym, null);
        fly.Items.Add(def);
        foreach (var (key, title) in new[] { ("spot", "Spot"), ("perp", "Perpetual futures") })
        {
            var items = m[key]?.AsArray();
            if (items == null || items.Count == 0) continue;
            fly.Items.Add(new MenuFlyoutSeparator());
            fly.Items.Add(new MenuFlyoutItem { Text = title, IsEnabled = false });
            foreach (var it in items)
            {
                var feed = (string?)it!["symbol"] ?? "";
                var item = new RadioMenuFlyoutItem { Text = (string?)it["label"] ?? feed, IsChecked = current == feed, GroupName = "feed" };
                item.Click += (_, _) => SetFeed(sym, feed);
                fly.Items.Add(item);
                AddRowItem(add, (string?)it["label"] ?? feed, feed);
            }
        }
        AddRowsMenu(fly, add);
        fly.ShowAt(feedButton);
    }

    /// <summary>One entry of "Add one source as its own watchlist row": adds the source's own symbol to the open list
    /// (off when the list has it already).</summary>
    private void AddRowItem(MenuFlyoutSubItem add, string text, string symbol)
    {
        var row = new MenuFlyoutItem { Text = text, IsEnabled = !rows.Any(r => r.Symbol == symbol) };
        row.Click += (_, _) => Edit(Op("add", ("symbol", symbol)));
        add.Items.Add(row);
    }

    /// <summary>"Add one source as its own watchlist row" in every source menu, whenever the symbol has more than one
    /// source.</summary>
    private static void AddRowsMenu(MenuFlyout fly, MenuFlyoutSubItem add)
    {
        if (add.Items.Count < 2) return;
        fly.Items.Add(new MenuFlyoutSeparator());
        fly.Items.Add(add);
    }

    /// <summary>An index name's sources: automatic, each source with its freshness, and adding one as a watchlist row.</summary>
    private void ShowIndexFeedMenu(string sym, JsonObject index)
    {
        var fly = new MenuFlyout { Placement = FlyoutPlacementMode.Bottom };
        var choice = (string?)index["choice"] ?? "automatic";
        var auto = new RadioMenuFlyoutItem { Text = $"Automatic: {(string?)index["automatic_source"]}", IsChecked = choice == "automatic", GroupName = "index" };
        auto.Click += (_, _) => SetIndexFeed(sym, "automatic");
        fly.Items.Add(auto);
        fly.Items.Add(new MenuFlyoutSeparator());
        var add = new MenuFlyoutSubItem { Text = "Add one source as its own watchlist row" };
        foreach (var f in index["feeds"]?.AsArray() ?? new JsonArray())
        {
            var feed = (string?)f!["feed"] ?? "";
            var item = new RadioMenuFlyoutItem { Text = $"{(string?)f["source"]} · {(string?)f["freshness"]}", IsChecked = choice == feed, GroupName = "index" };
            item.Click += (_, _) => SetIndexFeed(sym, feed);
            fly.Items.Add(item);
            if ((string?)f["row"] is { Length: > 0 } s) AddRowItem(add, (string?)f["source"] ?? s, s);
        }
        AddRowsMenu(fly, add);
        fly.ShowAt(feedButton);
    }

    private void SetIndexFeed(string symbol, string feed)
    {
        var prefs = ReadUser(PrefsPath) ?? "{}";
        if (Call(new JsonObject { ["fn"] = "indexFeedSet", ["prefs"] = prefs, ["symbol"] = symbol, ["feed"] = feed }) is JsonObject r && (string?)r["prefs"] is { } next)
        {
            Directory.CreateDirectory(ConfigDir);
            WriteUser(PrefsPath, next);
        }
        Load(null, null);
    }

    private void SetFeed(string symbol, string? feed)
    {
        var prefs = ReadUser(PrefsPath) ?? "";
        if (Call(new JsonObject { ["fn"] = "cryptoFeedSet", ["prefs"] = prefs, ["symbol"] = symbol, ["feed"] = feed }) is JsonValue v && v.GetValue<string>() is { } next)
        {
            Directory.CreateDirectory(ConfigDir);
            WriteUser(PrefsPath, next);
        }
        feedButton.Content = "Feed";
        Load(null, null);
    }
}
