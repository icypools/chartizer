using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The window around the chart: the watchlist panel, the toolbar's price, and what AI control asks of the app's
/// own windows and dialogs (`DoAsked`).</summary>
public sealed partial class MainWindow
{
    /// <summary>The watchlist panel shown or not, as the window has it.</summary>
    private void ShowWatchlistPanel()
    {
        var shown = On(view, "showWatchlist");
        SidePanel.Visibility = Shown(shown);
        WatchlistToggle.IsChecked = shown;
        FitWatchlist();
    }

    /// <summary>The watchlist as wide as the core has it (<paramref name="to"/>: as dragged) in this window.</summary>
    private void FitWatchlist(double? to = null)
    {
        if (Root.ActualWidth is not (> 0 and var total)) return;
        SideColumn.Width = new GridLength(On(view, "showWatchlist") ? (double)Call(new { fn = "watchlistWidth", total, to })!["width"]! : 0);
    }

    /// <summary>The strip at the watchlist's left edge, to drag it wider or narrower.</summary>
    private void InitWatchlistEdge()
    {
        var strip = new Border { Width = 6, HorizontalAlignment = HorizontalAlignment.Left, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
        SetCursor(strip, Microsoft.UI.Input.InputSystemCursorShape.SizeWestEast);
        strip.PointerPressed += (_, e) => { strip.CapturePointer(e.Pointer); e.Handled = true; };
        strip.PointerMoved += (_, e) => { if (strip.PointerCaptures?.Count > 0) FitWatchlist(Root.ActualWidth - e.GetCurrentPoint(Root).Position.X); };
        strip.PointerReleased += (_, e) => strip.ReleasePointerCapture(e.Pointer);
        Grid.SetRowSpan(strip, 4);
        SidePanel.Children.Add(strip);
    }

    /// <summary>The chart's symbol highlighted in the watchlist (the Mac's selected row), when the list has it.</summary>
    private void SelectChartRow()
    {
        var row = rows.FirstOrDefault(r => !r.IsSection && r.Symbol == symbol);
        if (!ReferenceEquals(Watchlist.SelectedItem, row)) Watchlist.SelectedItem = row;
    }

    private void WatchlistToggle_Click(object sender, RoutedEventArgs e) => Does(new { op = "watchlist", shown = WatchlistToggle.IsChecked == true });

    /// <summary>A button that runs what its Tag names (windows/menu.rs `run`).</summary>
    private void Run_Click(object sender, RoutedEventArgs e) => Run((string)((FrameworkElement)sender).Tag);

    /// <summary>The reload button's tooltip says when the quotes last came: read as it opens.</summary>
    private void InitReloadTip()
    {
        static string Now() => Text(Call(new { fn = "reloadTip" }), "text");
        var tip = new ToolTip { Content = Now() };
        tip.Opened += (_, _) => tip.Content = Now();
        ToolTipService.SetToolTip(ReloadButton, tip);
    }

    private bool quoteHasExt;

    /// <summary>The active chart's symbol, and at the toolbar's right its last price and its day's change (the Mac's TopQuote)
    /// with the pre / post-market price, once there is one.</summary>
    private void ShowTopQuote()
    {
        var q = Call(new { fn = "chartQuote", chart });
        ShowSymbolChip(q);
        var shown = q?["price"] != null;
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

    /// <summary>What a command of AI control leaves to the app (serve.rs "asks"), done in the window it is for.</summary>
    private static async void DoAsked(JsonNode ask)
    {
        var w = OpenWindows.FirstOrDefault(o => o.windowId == Text(ask, "window")) ?? Front;
        JsonObject done;
        try { done = w == null ? new() { ["error"] = W("appNotReady") } : await w.ShowAsked(ask); }
        catch (Exception e) { done = new() { ["error"] = e.Message }; }
        done["fn"] = "controlDone";
        done["id"] = ask["id"]!.DeepClone();
        Call(done);
    }

    private async Task<JsonObject> ShowAsked(JsonNode ask)
    {
        switch (Text(ask, "do"))
        {
            case "screenshot":
                // The dialog open over the window (a panel, Settings) isn't in the window's own tree.
                await Task.Delay(100);
                try { return new() { ["result"] = new JsonObject { ["image_png_base64"] = Convert.ToBase64String(await Png(OpenDialogs().LastOrDefault() as UIElement ?? Root)) } }; }
                catch (Exception) { return new() { ["error"] = W("noWindowToCapture") }; }
            // (Data sources have a dialog of their own here.)
            case "close" when ask["page"] != null:
                prefsDialog?.Hide();
                dataSourcesDialog?.Hide();
                break;
            case "close": await CloseDialogs(); break;
            // (An open one follows what the command changed.)
            default:
                if ((bool?)ask["over"] != false || OpenDialogs().Count == 0) _ = Open(Text(ask, "page"), (string?)ask["name"], On(ask, "builder"));
                break;
        }
        return new();
    }
}
