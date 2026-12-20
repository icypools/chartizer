using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>AI control's window commands (the core's "shell" kind: it checks their arguments, the app answers), as the
/// Mac answers them. The app has one window and no window tabs: list_tabs shows that one, select_tab / close_tab /
/// close_window answer for it, and opening a second window or tab isn't available (the core's SHELL_SUPPORT). The
/// grid's shared and own timeframes follow the core's rules (controlPaneIntervals, Grid.swift's sharedInterval /
/// ownInterval), saved with the grid.</summary>
public sealed partial class MainWindow
{
    /// <summary>The timeframe every chart follows unless it has its own (null: the first chart's).</summary>
    private string? gridShared;
    /// <summary>The charts (0-based) with their own timeframe.</summary>
    private JsonArray gridOwn = new();
    private bool watchlistShown = true;
    private Flyout? eventFly;

    private static string StrategiesPath => System.IO.Path.Combine(ConfigDir, "strategies.json");

    private static JsonNode ShellOk(JsonNode? result) => new JsonObject { ["ok"] = true, ["result"] = result };

    private static string Unavailable(string name) => $"{name} isn't available on Windows";

    private JsonArray CellIntervals() => new(cells.Select(h => (JsonNode)Native.Interval(h)).ToArray());

    /// <summary>The core's answer for this grid: {"intervals", "own", "shared"} (or {"error"}).</summary>
    private JsonObject IntervalState(JsonObject? op = null)
    {
        var q = op ?? new JsonObject();
        q["fn"] = "controlPaneIntervals";
        q["intervals"] = CellIntervals();
        q["own"] = gridOwn.DeepClone();
        q["shared"] = gridShared;
        return Call(q) as JsonObject ?? new JsonObject { ["error"] = "No answer" };
    }

    /// <summary>Runs one of controlPaneIntervals' ops, keeps the answer and reloads the charts whose timeframe changed
    /// (the active one through Load). Null when it worked, else the error.</summary>
    private string? PlanIntervals(JsonObject op, bool reload = true)
    {
        var before = CellIntervals();
        var r = IntervalState(op);
        if (r["error"] is JsonNode e) return (string?)e ?? "Failed";
        gridOwn = r["own"] is JsonArray own ? (JsonArray)own.DeepClone() : new JsonArray();
        gridShared = (string?)r["shared"];
        var after = r["intervals"] as JsonArray ?? new JsonArray();
        for (var i = 0; i < cells.Count && i < after.Count; i++)
        {
            var iv = (string?)after[i] ?? "";
            if (iv == (string?)before[i]) continue;
            if (!reload && i == active) continue;
            lock (chartLock) Native.Command(cells[i], new JsonObject { ["cmd"] = "applyLayout", ["layout"] = new JsonObject { ["interval"] = iv } }.ToJsonString());
            if (i == active) Load(null, iv); else LoadCell(i);
        }
        SaveGrid();
        return null;
    }

    /// <summary>Puts a symbol on the active chart at once (what the next answer reads) and loads it.</summary>
    private void SetActiveSymbol(string sym)
    {
        lock (chartLock) Native.Command(chart, new JsonObject { ["cmd"] = "applyLayout", ["layout"] = new JsonObject { ["symbol"] = sym } }.ToJsonString());
        Load(sym, null);
    }

    /// <summary>The window's grid in the Mac's shape (gridInfo).</summary>
    private JsonObject WindowInfo()
    {
        var iv = IntervalState();
        var own = (iv["own"] as JsonArray ?? new JsonArray()).Select(x => (int?)x ?? -1).ToHashSet();
        var charts = new JsonArray();
        for (var k = 0; k < cells.Count; k++)
        {
            var l = CommandOn(cells[k], new { cmd = "layout", includeSymbol = true });
            var kinds = new JsonArray((l?["studies"] as JsonArray ?? new JsonArray()).Select(s => s?["kind"]?.DeepClone()).ToArray());
            var studies = Call(new JsonObject { ["fn"] = "studyShorts", ["kinds"] = kinds }) as JsonArray ?? new JsonArray();
            charts.Add(new JsonObject
            {
                ["chart"] = k + 1, ["symbol"] = Native.Symbol(cells[k]), ["timeframe"] = Native.Interval(cells[k]), ["own_timeframe"] = own.Contains(k),
                ["chart_type"] = l?["chartStyle"]?["type"]?.DeepClone(), ["indicators"] = studies,
            });
        }
        return new JsonObject
        {
            ["window"] = WindowNumber, ["layout"] = Call(new JsonObject { ["fn"] = "gridName", ["preset"] = gridPreset.DeepClone() })?["name"]?.DeepClone() ?? "",
            ["rows_or_columns"] = gridPreset["groups"]?.DeepClone(), ["columns"] = gridPreset["columns"]?.DeepClone(),
            ["active_chart"] = active + 1, ["shared_timeframe"] = iv["shared"]?.DeepClone(), ["charts"] = charts,
            ["sync"] = new JsonObject
            {
                ["symbol"] = gridSync["symbol"]?.DeepClone(), ["timeframe"] = gridSync["interval"]?.DeepClone(),
                ["crosshair"] = gridSync["crosshair"]?.DeepClone(), ["time"] = gridSync["time"]?.DeepClone(),
            },
            ["watchlist_shown"] = watchlistShown,
        };
    }

    /// <summary>A chart number (the core checked it is at least 1), 0-based; null past the window's charts.</summary>
    private int? ChartIndex(JsonObject args, out string? error)
    {
        var k = (int?)args["chart"] ?? 1;
        error = k > cells.Count ? $"No chart {k}; the window has {cells.Count}" : null;
        return error == null ? k - 1 : null;
    }

    private void SetWatchlistShown(bool shown)
    {
        watchlistShown = shown;
        var w = new GridLength(!shown ? 0 : Root.ActualWidth < 1150 ? 250 : 300);
        SideColumn.Width = w;
        SidePanel.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        WatchlistToggle.IsChecked = shown;
        FitHeader(Root.ActualWidth);
    }

    /// <summary>The chart's symbol highlighted in the watchlist (the Mac's selected row), when the list has it.</summary>
    private void SelectChartRow()
    {
        var sym = Native.Symbol(chart);
        var row = rows.FirstOrDefault(r => !r.IsSection && r.Symbol == sym);
        if (!ReferenceEquals(Watchlist.SelectedItem, row)) Watchlist.SelectedItem = row;
    }

    private void WatchlistToggle_Click(object sender, RoutedEventArgs e) => SetWatchlistShown(WatchlistToggle.IsChecked == true);

    /// <summary>The toolbar's reload (Ctrl+R): the chart's bars and what goes with them, fetched again.</summary>
    private void Reload_Click(object sender, RoutedEventArgs e) => Load(null, null);

    /// <summary>The active symbol's last price and its day's change at the toolbar's right (the Mac's TopQuote), from
    /// the watchlist's quotes; hidden for a symbol they don't cover.</summary>
    private void ShowTopQuote()
    {
        var sym = Native.Symbol(chart);
        var shown = false;
        if (lastQuotes != null)
        {
            using var doc = System.Text.Json.JsonDocument.Parse(lastQuotes);
            if (doc.RootElement.TryGetProperty(sym, out var q) && q.GetArrayLength() > 1)
            {
                double price = q[0].GetDouble(), prev = q[1].GetDouble();
                var pc = prev != 0 ? (price - prev) / prev * 100 : 0;
                var (up, down) = ChangeBrushes(IsDark);
                QuotePrice.Text = Native.FormatPrice(price);
                var ch = price - prev;
                QuoteChange.Text = Root.ActualWidth < 1300 ? $"{(pc >= 0 ? "+" : "")}{pc:0.00}%"
                    : $"{(ch >= 0 ? "+" : "−")}{Native.FormatPrice(Math.Abs(ch))} ({(pc >= 0 ? "+" : "")}{pc:0.00}%)";
                QuoteChange.Foreground = pc >= 0 ? up : down;
                shown = true;
            }
        }
        var was = QuotePanel.Visibility == Visibility.Visible;
        QuotePanel.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        if (was != shown) FitHeader(Root.ActualWidth);
    }

    /// <summary>The dialogs open over the window (settings, panels: ContentDialogs).</summary>
    private List<ContentDialog> OpenDialogs() =>
        Root.XamlRoot == null ? new() : VisualTreeHelper.GetOpenPopupsForXamlRoot(Root.XamlRoot).Select(p => p.Child).OfType<ContentDialog>().ToList();

    /// <summary>Commands the shell runs itself, with the arguments the core checked.</summary>
    private async Task<JsonNode> RunShellCommand(string name, JsonObject args)
    {
        var supported = (bool?)Call(new JsonObject { ["fn"] = "controlShellSupports", ["command"] = name, ["platform"] = "windows" })?["supported"] ?? false;
        if (!supported) return ControlError(Unavailable(name));
        if (args["window"] is JsonNode wn && (int?)wn is int w && (w < 1 || w > OpenWindows.Count)) return ControlError($"No window {w}; there are {OpenWindows.Count}");
        switch (name)
        {
            case "list_windows":
                return ShellOk(new JsonArray(OpenWindows.Select(x => (JsonNode)x.WindowInfo()).ToArray()));
            case "new_window":
            {
                OpenNewWindow();
                return ShellOk(new JsonObject { ["window"] = OpenWindows.Count });
            }
            case "list_tabs":
                return ShellOk(TabGroupsJson());
            case "new_tab":
            {
                var tab = OpenNewTab((string?)args["symbol"]);
                return ShellOk(new JsonObject { ["window"] = tab.WindowNumber });
            }
            case "select_tab":
            {
                // The tab shows in place of its group's tab in front.
                if (TabMates().FirstOrDefault(m => !m.hiddenAsTab) is { } shown && shown != this) shown.ShowTab(this);
                else Activate();
                return ShellOk(new JsonObject { ["window"] = WindowNumber });
            }
            case "close_window":
            case "close_tab":
                // Window 1 is refused by the core ("The main window stays open").
                Close();
                return ShellOk(new JsonObject { ["windows"] = OpenWindows.Count });
            case "show_watchlist":
                SetWatchlistShown((bool?)args["shown"] ?? true);
                SaveGrid();
                return ShellOk(WindowInfo());
            case "set_pane_symbol":
            {
                if (ChartIndex(args, out var e) is not int k) return ControlError(e!);
                var sym = (string?)args["symbol"] ?? "";
                if (k == active) SetActiveSymbol(sym);
                else
                {
                    lock (chartLock) Native.Command(cells[k], new JsonObject { ["cmd"] = "applyLayout", ["layout"] = new JsonObject { ["symbol"] = sym } }.ToJsonString());
                    LoadCell(k);
                    SaveGrid();
                }
                RefreshQuotes();
                return ShellOk(WindowInfo());
            }
            case "set_pane_interval":
            {
                if (ChartIndex(args, out var e) is not int k) return ControlError(e!);
                return PlanIntervals(new JsonObject { ["op"] = "set", ["cell"] = k, ["interval"] = args["timeframe"]?.DeepClone() }) is string err ? ControlError(err) : ShellOk(WindowInfo());
            }
            case "clear_pane_interval":
            {
                JsonNode? cell = null;
                if (args["chart"] != null)
                {
                    if (ChartIndex(args, out var e) is not int k) return ControlError(e!);
                    cell = k;
                }
                return PlanIntervals(new JsonObject { ["op"] = "clear", ["cell"] = cell }) is string err ? ControlError(err) : ShellOk(WindowInfo());
            }
            case "set_shared_timeframe":
                return PlanIntervals(new JsonObject { ["op"] = "shared", ["interval"] = args["timeframe"]?.DeepClone() }) is string err2 ? ControlError(err2) : ShellOk(WindowInfo());
            case "show_event_card":
            {
                eventFly?.Hide();
                eventFly = null;
                if ((bool?)args["hide"] == true) return ShellOk("closed");
                lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
                var spots = Cmd(new { cmd = "eventSpots" }) ?? new JsonArray();
                var pick = Call(new JsonObject { ["fn"] = "controlEventCard", ["spots"] = spots.DeepClone(), ["args"] = args.DeepClone() });
                if (pick?["spot"] is JsonObject spot)
                {
                    var off = cells.Count > 1 && active < frames.Count ? frames[active] : new Windows.Foundation.Rect();
                    eventFly = EventCard(spot, (double)spot["x"]! + off.X, (double)spot["y"]! + off.Y);
                }
                // None meant: the core says why and which bubbles are in view.
                if ((string?)pick?["missing"] is string why) return ControlError(why);
                return ShellOk(pick?["shown"]?.DeepClone() ?? "");
            }
            case "open_settings":
            {
                if ((bool?)args["close"] == true)
                {
                    foreach (var d in OpenDialogs().Where(d => d == prefsDialog || (d.Title as string) == "Data sources")) d.Hide();
                    return ShellOk(new JsonObject { ["closed"] = true });
                }
                var section = (string?)args["section"];
                if (OpenDialogs().Count > 0) return ControlError("Another dialog is open: open_panel none closes it");
                // Data sources have their own dialog here; the other sections are in the Settings dialog.
                var open = section == "data" ? OpenDataSources() : OpenPrefs();
                _ = open.ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
                return ShellOk(new JsonObject { ["section"] = section ?? "general", ["sections"] = new JsonArray("general", "appearance", "chart", "data", "sync", "ai") });
            }
            case "screenshot":
                var png = await WindowPng();
                return png == null ? ControlError("No window to capture") : ShellOk(new JsonObject { ["image_png_base64"] = Convert.ToBase64String(png) });
            case "open_panel":
            {
                var panel = (string?)args["panel"] ?? "";
                if (panel == "none")
                {
                    foreach (var d in OpenDialogs()) d.Hide();
                    eventFly?.Hide();
                    return ShellOk(new JsonObject { ["opened"] = panel });
                }
                // A symbol: the chart shows it first (the panel opens for it).
                if ((string?)args["symbol"] is { Length: > 0 } s && s.Trim().ToUpperInvariant() is var sym && sym != Native.Symbol(chart)) SetActiveSymbol(sym);
                if (panel == "search")
                {
                    SymbolBox.Focus(FocusState.Programmatic);
                    if ((string?)args["query"] is string q) SymbolBox.Text = q.ToUpperInvariant();
                    return ShellOk(new JsonObject { ["opened"] = panel });
                }
                if (OpenDialogs().Count > 0) return ControlError("Another dialog is open: open_panel none closes it");
                var tab = ((string?)args["tab"])?.ToLowerInvariant();
                Task? open = panel switch
                {
                    "financials" => OpenFinancials(tab),
                    "curve" => OpenCurve(),
                    "options" => OpenOptions(),
                    "portfolio" => OpenPortfolios(),
                    "screener" => OpenScreener((string?)args["query"]),
                    "settings" => OpenPrefs(),
                    _ => null,
                };
                if (open == null) return ControlError($"No panel {panel}");
                // The dialog stays open; its task ends when the person closes it.
                _ = open.ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
                return ShellOk(new JsonObject { ["opened"] = panel });
            }
            default:
                return ControlError(Unavailable(name));
        }
    }
}
