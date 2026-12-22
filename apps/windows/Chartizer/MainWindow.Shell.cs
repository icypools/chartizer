using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>AI control's window commands (the core's "shell" kind: it checks their arguments, the app answers), as the
/// Mac answers them. The commands on a window's charts are the core's (window.rs `COMMANDS`).</summary>
public sealed partial class MainWindow
{
    private Flyout? eventFly;
    /// <summary>What the card show_event_card opened shows (null: closed).</summary>
    private string? eventShown;

    private static string StrategiesPath => System.IO.Path.Combine(ConfigDir, "strategies.json");

    private static JsonNode ShellOk(JsonNode? result) => new JsonObject { ["ok"] = true, ["result"] = result };

    /// <summary>The window as AI control reads it.</summary>
    private JsonNode? WindowInfo() => WindowCall(new JsonObject { ["op"] = "info" })["result"]?.DeepClone();

    /// <summary>The watchlist panel shown or not, as the window has it.</summary>
    private void ShowWatchlistPanel()
    {
        var shown = watchlistShown;
        SideColumn.Width = new GridLength(shown ? 300 : 0);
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

    private void WatchlistToggle_Click(object sender, RoutedEventArgs e) => EditWindow(new JsonObject { ["op"] = "watchlist", ["shown"] = WatchlistToggle.IsChecked == true });

    /// <summary>The toolbar's reload (Ctrl+R): the chart's bars and what goes with them, fetched again.</summary>
    private void Reload_Click(object sender, RoutedEventArgs e) => Reload();

    /// <summary>Every chart of the window and the quotes, asked for again now.</summary>
    private void Reload()
    {
        Call(new { fn = "streamRefresh" });
        for (var i = 0; i < cells.Count; i++) LoadCell(i);
    }

    private bool quoteHasExt;

    /// <summary>The active symbol's last price and its day's change at the toolbar's right (the Mac's TopQuote), with the
    /// pre / post-market price, from the watchlist's quotes; hidden for a symbol they don't cover.</summary>
    private void ShowTopQuote()
    {
        var sym = Native.Symbol(chart);
        var shown = false;
        if (quoteText != null && quoteText.RootElement.TryGetProperty(sym, out var t))
        {
            QuotePrice.Text = Str(t, "price");
            QuoteChange.Text = Root.ActualWidth < 1300 ? Str(t, "change") : Str(t, "move");
            QuoteChange.Foreground = MoveBrush(Dir(t, "dir"), IsDark);
            QuoteExt.Text = Str(t, "ext");
            QuoteExtChange.Text = Str(t, "extChange");
            QuoteExtChange.Foreground = MoveBrush(Dir(t, "extDir"), IsDark);
            shown = true;
        }
        else QuoteExt.Text = "";
        var was = (QuotePanel.Visibility == Visibility.Visible, quoteHasExt);
        QuotePanel.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        quoteHasExt = QuoteExt.Text.Length > 0;
        if (was != (shown, quoteHasExt)) FitHeader(Root.ActualWidth);
    }

    /// <summary>The dialogs open over the window (settings, panels: ContentDialogs).</summary>
    private List<ContentDialog> OpenDialogs() =>
        Root.XamlRoot == null ? new() : VisualTreeHelper.GetOpenPopupsForXamlRoot(Root.XamlRoot).Select(p => p.Child).OfType<ContentDialog>().ToList();

    /// <summary>Closes the open dialog, for another one or for none; its Tag says it didn't close by hand (the theme
    /// editor goes back to Settings then).</summary>
    private async Task CloseDialogs()
    {
        foreach (var d in OpenDialogs())
        {
            var closed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            d.Closed += (_, _) => closed.TrySetResult();
            d.Tag = "replaced";
            d.Hide();
            await closed.Task;
        }
    }

    /// <summary>Commands the shell runs itself, with the arguments the core checked.</summary>
    private async Task<JsonNode> RunShellCommand(string name, JsonObject args)
    {
        switch (name)
        {
            case "list_windows":
                return ShellOk(new JsonArray(OpenWindows.Select(x => x.WindowInfo()).ToArray()));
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
                if (OpenWindows.Count < 2) return ControlError(W("lastWindow"));
                Close();
                return ShellOk(new JsonObject { ["windows"] = OpenWindows.Count });
            case "set_grid" or "select_chart" or "set_chart_sync" or "set_pane_symbol" or "set_pane_interval" or "clear_pane_interval" or "set_shared_timeframe" or "show_watchlist":
            {
                var r = EditWindow(new JsonObject { ["op"] = "command", ["name"] = name, ["args"] = args.DeepClone() });
                if ((string?)r["error"] is { } e) return ControlError(e);
                RefreshQuotes();
                return ShellOk(r["result"]?.DeepClone());
            }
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
                    eventFly = EventCard(spot);
                    eventShown = (string?)pick["shown"];
                    eventFly.Closed += (_, _) => eventShown = null;
                }
                // None meant: the core says why and which bubbles are in view.
                if ((string?)pick?["missing"] is string why) return ControlError(why);
                return ShellOk(pick?["shown"]?.DeepClone() ?? "");
            }
            case "open_settings":
            {
                if ((bool?)args["close"] == true)
                {
                    prefsDialog?.Hide();
                    dataSourcesDialog?.Hide();
                    return ShellOk("closed");
                }
                var section = (string?)args["section"];
                await CloseDialogs();
                // Data sources have their own dialog here; the other sections are in the Settings dialog.
                var open = section == "data" ? OpenDataSources() : OpenPrefs(section);
                _ = open.ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
                return ShellOk(new JsonObject { ["section"] = section ?? (string?)Call(new { fn = "swift.prefsDefaults" })?["settingsSection"] });
            }
            case "screenshot":
                var png = await WindowPng();
                return png == null ? ControlError(W("noWindowToCapture")) : ShellOk(new JsonObject { ["image_png_base64"] = Convert.ToBase64String(png) });
            case "open_panel":
            {
                var panel = (string?)args["panel"] ?? "";
                if (panel == "none")
                {
                    await CloseDialogs();
                    eventFly?.Hide();
                    return ShellOk(panel);
                }
                // A symbol: the chart shows it first (the panel opens for it).
                if ((string?)args["symbol"] is { } sym && sym != Native.Symbol(chart))
                    EditWindow(new JsonObject { ["op"] = "symbol", ["cell"] = active, ["symbol"] = sym });
                if (panel == "search")
                {
                    SymbolBox.Focus(FocusState.Programmatic);
                    if ((string?)args["query"] is string q) SymbolBox.Text = q;
                    return ShellOk(panel);
                }
                await CloseDialogs();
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
                if (open == null) return ControlError(W("badRequest"));
                // The dialog stays open; its task ends when the person closes it.
                _ = open.ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
                return ShellOk(panel);
            }
            default:
                return ControlError(W("badRequest"));
        }
    }
}
