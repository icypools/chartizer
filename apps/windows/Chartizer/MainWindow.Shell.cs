using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The window around the chart: the watchlist panel, the toolbar's price, and what AI control asks of the app's
/// own windows and dialogs (`RunAppCommand`).</summary>
public sealed partial class MainWindow
{
    private Flyout? eventFly;

    /// <summary>The watchlist panel shown or not, as the window has it.</summary>
    private void ShowWatchlistPanel()
    {
        var shown = On(view, "showWatchlist");
        if (shown == (SidePanel.Visibility == Visibility.Visible) && WatchlistToggle.IsChecked == shown) return;
        SideColumn.Width = new GridLength(shown ? 300 : 0);
        SidePanel.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        WatchlistToggle.IsChecked = shown;
        FitHeader(Root.ActualWidth);
    }

    /// <summary>The chart's symbol highlighted in the watchlist (the Mac's selected row), when the list has it.</summary>
    private void SelectChartRow()
    {
        var row = rows.FirstOrDefault(r => !r.IsSection && r.Symbol == symbol);
        if (!ReferenceEquals(Watchlist.SelectedItem, row)) Watchlist.SelectedItem = row;
    }

    private void WatchlistToggle_Click(object sender, RoutedEventArgs e) => Does(new { op = "watchlist", shown = WatchlistToggle.IsChecked == true });

    /// <summary>The toolbar's reload (Ctrl+R): every chart of the window and the quotes, asked for again now.</summary>
    private void Reload_Click(object sender, RoutedEventArgs e) => Reload();

    private void Reload() => Does(new { op = "reload" });

    private bool quoteHasExt;

    /// <summary>The active symbol's last price and its day's change at the toolbar's right (the Mac's TopQuote), with the
    /// pre / post-market price, from the watchlist's quotes; hidden for a symbol they don't cover.</summary>
    private void ShowTopQuote()
    {
        var q = Call(new { fn = "chartQuote", chart })?["quote"];
        var shown = q != null;
        QuotePrice.Text = Text(q, "price");
        QuoteChange.Text = Text(q, Root.ActualWidth < 1300 ? "change" : "move");
        QuoteChange.Foreground = MoveBrush((int?)q?["dir"] ?? 0, IsDark);
        QuoteExt.Text = Text(q, "ext");
        QuoteExtChange.Text = Text(q, "extChange");
        QuoteExtChange.Foreground = MoveBrush((int?)q?["extDir"] ?? 0, IsDark);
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

    /// <summary>What a command leaves to the app (agent.rs), in the window it is for: <paramref name="r"/> is the core's
    /// answer, with the app's own result where there is one.</summary>
    private static async Task<JsonNode> RunAppCommand(JsonNode app, JsonObject r)
    {
        // A window the command made is there once the core's news has been read.
        var id = Text(app, "window");
        for (var k = 0; k < 40 && OpenWindows.All(o => o.windowId != id); k++) await Task.Delay(50);
        if ((OpenWindows.FirstOrDefault(o => o.windowId == id) ?? Front) is not { } w) return ControlError(W("appNotReady"));
        w.ShowNow();
        var args = app["args"];
        // (A dialog stays open: its task ends when the person closes it.)
        static void Stay(Task open) => open.ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
        JsonNode Answer(JsonNode? result) { r["result"] = result; return r; }
        switch (Text(app, "command"))
        {
            case "show_event_card":
                w.eventFly?.Hide();
                if (On(args, "hide")) return Answer("closed");
                Native.Render(w.chart, w.Canvas.ActualWidth, w.Canvas.ActualHeight);
                var pick = Call(new { fn = "controlEventCard", spots = w.Cmd(new { cmd = "eventSpots" }), args });
                if (pick?["spot"] is JsonObject spot) w.EventCard(spot);
                // None meant: the core says why and which bubbles are in view.
                return (string?)pick?["missing"] is { } why ? ControlError(why) : Answer(Text(pick, "shown"));
            case "open_settings":
                if (On(args, "close"))
                {
                    w.prefsDialog?.Hide();
                    w.dataSourcesDialog?.Hide();
                    return r;
                }
                await w.CloseDialogs();
                // Data sources have their own dialog here; the other sections are in the Settings dialog.
                var section = (string?)args?["section"];
                Stay(section == "data" ? w.OpenDataSources() : w.OpenPrefs(section));
                return r;
            case "screenshot":
                await Task.Delay(100);
                return await w.WindowPng() is { } png ? Answer(new JsonObject { ["image_png_base64"] = Convert.ToBase64String(png) }) : ControlError(W("noWindowToCapture"));
            case "open_panel" when Text(args, "panel") == "search":
                await w.CloseDialogs();
                w.SearchFor((string?)args!["query"] ?? w.SymbolBox.Text);
                return r;
            case "open_panel":
                await w.CloseDialogs();
                w.eventFly?.Hide();
                switch (Text(args, "panel"))
                {
                    case "financials": Stay(w.OpenFinancials((string?)args!["tab"])); break;
                    case "curve": Stay(w.OpenCurve()); break;
                    case "options": Stay(w.OpenOptions()); break;
                    case "portfolio": Stay(w.OpenPortfolios()); break;
                    case "screener": Stay(w.OpenScreener((string?)args!["query"])); break;
                    case "settings": Stay(w.OpenPrefs()); break;
                }
                return r;
        }
        // The options builder's commands show the Options dialog, as on the Mac; an open one shows what they changed.
        if (On(app, "open") && w.OpenDialogs().Count == 0) Stay(w.OpenOptions(builder: true));
        return r;
    }
}
