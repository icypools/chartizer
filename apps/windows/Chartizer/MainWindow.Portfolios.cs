using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Portfolios (PortfolioView): the saved list, and the editor (name, holdings with weight and long / short,
/// start date and value, rebalance, dividends, base currency, the weights check, value now). portfolios.json is in the
/// Swift shape; the core applies every edit (portfolioEdit) and keeps the Portfolios watchlist in step.</summary>
public sealed partial class MainWindow
{
    private static string PortfoliosPath => Path.Combine(ConfigDir, "portfolios.json");
    private static string ReadPortfolios() => ReadUser(PortfoliosPath) ?? "";

    /// <summary>At start: the data layer learns the saved portfolios, so "PF:NAME" charts and quotes.</summary>
    private static void InitPortfolios() => Native.Call(new JsonObject { ["fn"] = "setPortfolios", ["file"] = ReadPortfolios() }.ToJsonString());

    private void Portfolios_Click(object sender, RoutedEventArgs e) => _ = OpenPortfolios();

    private async Task OpenPortfolios()
    {
        var file = ReadPortfolios();
        string? id = null;
        JsonObject view = new();
        string? error = null;

        JsonObject? Call(JsonObject o) => JsonNode.Parse(Native.Call(o.ToJsonString())) as JsonObject;
        void Edit(JsonObject op)
        {
            var r = Call(new JsonObject { ["fn"] = "portfolioEdit", ["file"] = file, ["op"] = op, ["watchlists"] = watchlistJson });
            if (r == null) return;
            error = (string?)r["error"];
            if ((bool?)r["changed"] == true)
            {
                file = (string)r["file"]!;
                Directory.CreateDirectory(ConfigDir);
                WriteUser(PortfoliosPath, file);
            }
            if ((string?)r["id"] is string nid) id = nid;
            if ((string?)r["watchlists"] is string wl) { watchlistJson = wl; SaveWatchlist(); ShowWatchlist(); }
        }
        var sym = Native.Symbol(chart);
        if (sym.StartsWith("PF", StringComparison.OrdinalIgnoreCase))
            id = (string?)Call(new JsonObject { ["fn"] = "portfolioView", ["file"] = file, ["symbol"] = sym })?["id"];

        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, Width = 220 };
        var editor = new StackPanel { Spacing = 10, Padding = new Thickness(0, 0, 16, 8) };
        var newBtn = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 } };
        ToolTipService.SetToolTip(newBtn, "New portfolio");
        var dupBtn = new Button { Content = "Duplicate" };
        var delBtn = new Button { Content = "Delete" };
        var errorText = new TextBlock { Foreground = HexBrush("#F23645"), TextWrapping = TextWrapping.Wrap, FontSize = 12 };
        var host = new Grid { Width = Math.Min(900, Root.ActualWidth - 120), Height = Math.Min(620, Root.ActualHeight - 200), ColumnSpacing = 16 };
        host.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        host.ColumnDefinitions.Add(new ColumnDefinition());
        var left = new Grid { RowSpacing = 8 };
        left.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        left.RowDefinitions.Add(new RowDefinition());
        var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        // New from a watchlist: its symbols, equally weighted (the core resolves the list).
        var fromBtn = new Button { Content = new FontIcon { Glyph = "\uE8FD", FontSize = 12 } };
        ToolTipService.SetToolTip(fromBtn, "New portfolio from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap)");
        tools.Children.Add(newBtn); tools.Children.Add(fromBtn); tools.Children.Add(dupBtn); tools.Children.Add(delBtn);
        left.Children.Add(tools);
        Grid.SetRow(list, 1);
        left.Children.Add(list);
        host.Children.Add(left);
        var scroll = new ScrollViewer { Content = editor };
        Grid.SetColumn(scroll, 1);
        host.Children.Add(scroll);
        var dlg = new ContentDialog { Title = "Portfolios", Content = host, PrimaryButtonText = "Chart", CloseButtonText = "Close", DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 1000.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;
        bool syncing = false;

        void Render()
        {
            var v = Call(new JsonObject { ["fn"] = "portfolioView", ["file"] = file, ["id"] = id });
            editor.Children.Clear();
            if (v == null || v["error"] != null) { editor.Children.Add(new TextBlock { Text = "No portfolios. Add one with +.", Foreground = Secondary }); return; }
            view = v;
            id = (string?)v["id"];
            syncing = true;
            list.Items.Clear();
            foreach (var p in v["portfolios"]!.AsArray())
            {
                var row = new StackPanel { Tag = (string)p!["id"]! };
                var head = new Grid();
                head.Children.Add(new TextBlock { Text = (string)p["name"]!, FontWeight = FontWeights.SemiBold });
                if ((double?)p["gain"] is double g)
                    head.Children.Add(new TextBlock { Text = $"{g:+0.0;-0.0}%", HorizontalAlignment = HorizontalAlignment.Right, Foreground = HexBrush(g >= 0 ? "#089981" : "#F23645") });
                row.Children.Add(head);
                row.Children.Add(new TextBlock { Text = (string?)p["summary"] ?? "", FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
                list.Items.Add(row);
                if ((string?)p["id"] == id) list.SelectedItem = row;
            }
            syncing = false;
            dlg.Title = (string?)v["name"];
            errorText.Text = error ?? "";
            editor.Children.Add(errorText);
            editor.Children.Add(new TextBlock { Text = $"Charts as {(string?)v["symbol"]}  ·  geometric index {(string?)v["geoSymbol"]}", Foreground = Secondary, FontSize = 12 });
            var name = new TextBox { Header = "Name", Text = (string?)v["name"] ?? "" };
            name.LostFocus += (_, _) => { if (name.Text != (string?)view["name"]) { Edit(new JsonObject { ["op"] = "rename", ["id"] = id, ["name"] = name.Text }); Render(); } };
            editor.Children.Add(name);

            var hh = new Grid();
            hh.Children.Add(new TextBlock { Text = "Holdings", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
            var add = new Button { Content = "Add", HorizontalAlignment = HorizontalAlignment.Right };
            add.Click += (_, _) => { Edit(new JsonObject { ["op"] = "addHolding", ["id"] = id }); Render(); };
            hh.Children.Add(add);
            editor.Children.Add(hh);
            var hs = v["holdings"]!.AsArray();
            for (int i = 0; i < hs.Count; i++)
            {
                var h = hs[i]!;
                int idx = i;
                var row = new Grid { ColumnSpacing = 8 };
                foreach (var w in new[] { new GridLength(120), new GridLength(110), new GridLength(100), new GridLength(1, GridUnitType.Star), GridLength.Auto })
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
                var s = new TextBox { Text = (string?)h["symbol"] ?? "", PlaceholderText = "Symbol" };
                s.LostFocus += (_, _) => { if (s.Text != (string?)h["symbol"]) { Edit(new JsonObject { ["op"] = "setHolding", ["id"] = id, ["holding"] = idx, ["symbol"] = s.Text }); Render(); } };
                var wt = new NumberBox { Value = (double?)h["weight"] ?? 0, Minimum = 0, Maximum = 1000, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact, SmallChange = 1 };
                wt.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue) && e.NewValue != e.OldValue) { Edit(new JsonObject { ["op"] = "setHolding", ["id"] = id, ["holding"] = idx, ["weight"] = e.NewValue }); Render(); } };
                var side = new ComboBox { Items = { "Long", "Short" }, SelectedIndex = (bool?)h["short"] == true ? 1 : 0 };
                side.SelectionChanged += (_, _) => { Edit(new JsonObject { ["op"] = "setHolding", ["id"] = id, ["holding"] = idx, ["short"] = side.SelectedIndex == 1 }); Render(); };
                var info = new List<string> { (string?)h["display"] ?? "" };
                if ((string?)h["shown"] is { Length: > 0 } cur) info.Add(cur);
                var desc = new TextBlock { Text = string.Join("  ·  ", info), Foreground = Secondary, FontSize = 12, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
                var rm = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 } };
                ToolTipService.SetToolTip(rm, "Remove this holding");
                rm.Click += (_, _) => { Edit(new JsonObject { ["op"] = "removeHolding", ["id"] = id, ["holding"] = idx }); Render(); };
                var cells = new FrameworkElement[] { s, wt, side, desc, rm };
                for (int c = 0; c < cells.Length; c++) { Grid.SetColumn(cells[c], c); row.Children.Add(cells[c]); }
                editor.Children.Add(row);
            }
            editor.Children.Add(new TextBlock { Text = (string?)v["weightSummary"] ?? "", FontSize = 12, Foreground = Secondary });
            foreach (var p in v["problems"]!.AsArray())
                editor.Children.Add(new TextBlock { Text = (string)p!, FontSize = 12, Foreground = HexBrush("#F23645"), TextWrapping = TextWrapping.Wrap });

            editor.Children.Add(new TextBlock { Text = "Start and Rules", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
            var rules = new Grid { ColumnSpacing = 12, RowSpacing = 8 };
            rules.ColumnDefinitions.Add(new ColumnDefinition());
            rules.ColumnDefinitions.Add(new ColumnDefinition());
            rules.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            rules.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            // The start is a calendar day (the core's startDay: a start at midnight UTC is that day in every zone),
            // shown at this machine's midnight so the picker doesn't move it to the day before west of UTC.
            var startDay = ((string?)v["startDay"] ?? "");
            var start = new CalendarDatePicker { Header = "Start Date", HorizontalAlignment = HorizontalAlignment.Stretch };
            if (DateTime.TryParseExact(startDay, "yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture, System.Globalization.DateTimeStyles.None, out var sd)) start.Date = new DateTimeOffset(sd);
            start.DateChanged += (_, e) => { if (e.NewDate is DateTimeOffset d && !syncing) { Edit(new JsonObject { ["op"] = "set", ["id"] = id, ["start"] = d.ToString("yyyy-MM-dd") }); Render(); } };
            var sv = new NumberBox { Header = "Starting Value", Value = (double?)v["startValue"] ?? 10000, Minimum = 1, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact, SmallChange = 1000 };
            sv.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue) && e.NewValue != e.OldValue) { Edit(new JsonObject { ["op"] = "set", ["id"] = id, ["startValue"] = e.NewValue }); Render(); } };
            var opts = v["rebalanceOptions"]!.AsArray().Select(o => ((string)o!["value"]!, (string)o["title"]!)).ToList();
            var reb = new ComboBox { Header = "Rebalance", HorizontalAlignment = HorizontalAlignment.Stretch };
            foreach (var o in opts) reb.Items.Add(o.Item2);
            reb.SelectedIndex = Math.Max(0, opts.FindIndex(o => o.Item1 == (string?)v["rebalance"]));
            reb.SelectionChanged += (_, _) => { Edit(new JsonObject { ["op"] = "set", ["id"] = id, ["rebalance"] = opts[reb.SelectedIndex].Item1 }); Render(); };
            var curs = v["currencies"]!.AsArray().Select(c => (string)c!).ToList();
            var bas = new ComboBox { Header = "Base Currency", HorizontalAlignment = HorizontalAlignment.Stretch };
            foreach (var c in curs) bas.Items.Add(c);
            bas.SelectedIndex = Math.Max(0, curs.IndexOf((string?)v["base"] ?? "USD"));
            bas.SelectionChanged += (_, _) => { Edit(new JsonObject { ["op"] = "set", ["id"] = id, ["base"] = curs[bas.SelectedIndex] }); Render(); };
            var cells2 = new FrameworkElement[] { WithDatePresets(start), sv, reb, bas };
            for (int k = 0; k < 4; k++) { Grid.SetRow(cells2[k], k / 2); Grid.SetColumn(cells2[k], k % 2); rules.Children.Add(cells2[k]); }
            editor.Children.Add(rules);
            var div = new ToggleSwitch { Header = "Reinvest dividends (paid into cash on the ex-date; shorts owe them)", IsOn = (bool?)v["dividends"] == true };
            div.Toggled += (_, _) => { Edit(new JsonObject { ["op"] = "set", ["id"] = id, ["dividends"] = div.IsOn }); Render(); };
            editor.Children.Add(div);

            if (v["now"] is JsonObject now)
            {
                editor.Children.Add(new TextBlock { Text = "Now", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
                // The core's table: a row a holding (weight at the start, now, P&L), then the value line.
                var g = new Grid { ColumnSpacing = 16, RowSpacing = 4 };
                g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                foreach (var w in new[] { 70, 70, 90 }) g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(w) });
                var (up, down) = ChangeBrushes(IsDark);
                int line = 0;
                void Cell(string text, int col, Brush? fg = null, bool strong = false)
                {
                    var t = new TextBlock { Text = text, HorizontalAlignment = col == 0 ? HorizontalAlignment.Left : HorizontalAlignment.Right, FontWeight = strong ? FontWeights.SemiBold : FontWeights.Normal };
                    if (fg != null) t.Foreground = fg;
                    Grid.SetRow(t, line); Grid.SetColumn(t, col); g.Children.Add(t);
                }
                g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                int c = 1;
                foreach (var h in now["columns"]?.AsArray() ?? new JsonArray()) Cell((string?)h ?? "", c++, Secondary);
                foreach (var r in now["rows"]?.AsArray() ?? new JsonArray())
                {
                    line++; g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                    Cell((string?)r?["symbol"] ?? "", 0); Cell((string?)r?["start"] ?? "", 1, Secondary); Cell((string?)r?["now"] ?? "", 2);
                    Cell((string?)r?["pnl"] ?? "", 3, (bool?)r?["up"] == false ? down : up);
                }
                editor.Children.Add(g);
                if ((string?)now["valueLine"] is string valueLine)
                {
                    var vg = new Grid();
                    vg.Children.Add(new TextBlock { Text = "Value", FontWeight = FontWeights.SemiBold });
                    vg.Children.Add(new TextBlock { Text = valueLine, FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Right });
                    editor.Children.Add(vg);
                }
                if ((string?)now["note"] is string note) editor.Children.Add(new TextBlock { Text = note, FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            }
            dlg.IsPrimaryButtonEnabled = (bool?)v["chartable"] ?? true;
        }

        list.SelectionChanged += (_, _) => { if (!syncing && list.SelectedItem is StackPanel sp) { id = (string)sp.Tag; Render(); } };
        newBtn.Click += (_, _) => { Edit(new JsonObject { ["op"] = "new" }); Render(); };
        fromBtn.Click += (_, _) =>
        {
            var menu = new MenuFlyout();
            try
            {
                foreach (var l in JsonNode.Parse(watchlistJson)?["watchlists"]?.AsArray() ?? new JsonArray())
                {
                    var name = (string?)l?["name"] ?? "";
                    var any = (l?["symbols"] as JsonArray)?.Any(x => (string?)x is string t && !t.StartsWith("###") && !t.StartsWith("PF:") && !t.StartsWith("PFGEO:")) ?? false;
                    if (!any) continue;
                    var item = new MenuFlyoutItem { Text = name };
                    item.Click += (_, _) => { Edit(new JsonObject { ["op"] = "new", ["watchlist"] = name }); Render(); };
                    menu.Items.Add(item);
                }
            }
            catch (System.Text.Json.JsonException) { }
            // The sector baskets: the S&P 500's stocks of one sector, weighted by market cap from their quotes.
            var sectors = new MenuFlyoutSubItem { Text = "Sector Baskets" };
            foreach (var b in (Call(new JsonObject { ["fn"] = "baskets" })?["baskets"] as JsonArray ?? new JsonArray()).Where(b => (bool?)b?["sector"] == true))
            {
                var bid = (string?)b!["id"] ?? "";
                var item = new MenuFlyoutItem { Text = (string?)b["label"] ?? bid };
                item.Click += (_, _) =>
                {
                    var req = new JsonObject { ["fn"] = "basketHoldings", ["basket"] = bid, ["demo"] = demo }.ToJsonString();
                    _ = Ci.Run(() => Native.Call(req)).ContinueWith(t => DispatcherQueue.TryEnqueue(() =>
                    {
                        if (!t.IsCompletedSuccessfully || JsonNode.Parse(t.Result) is not JsonObject h || h["holdings"] is not JsonArray hs) return;
                        Edit(new JsonObject { ["op"] = "new", ["name"] = (string?)h["name"], ["holdings"] = hs.DeepClone() });
                        Render();
                    }));
                };
                sectors.Items.Add(item);
            }
            menu.Items.Add(sectors);
            menu.ShowAt(fromBtn);
        };
        dupBtn.Click += (_, _) => { Edit(new JsonObject { ["op"] = "duplicate", ["id"] = id }); Render(); };
        delBtn.Click += (_, _) =>
        {
            var fly = new Flyout();
            var p = new StackPanel { Spacing = 8 };
            p.Children.Add(new TextBlock { Text = $"Delete “{(string?)view["name"]}”? Its chart and its row in the Portfolios list go with it.", TextWrapping = TextWrapping.Wrap, MaxWidth = 260 });
            var yes = new Button { Content = "Delete", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            yes.Click += (_, _) => { fly.Hide(); Edit(new JsonObject { ["op"] = "delete", ["id"] = id }); Render(); };
            p.Children.Add(yes);
            fly.Content = p;
            fly.ShowAt(delBtn);
        };
        Render();
        // Currencies and the value now need the network: fetch, then show again.
        var f0 = file; var id0 = id;
        _ = Ci.Run(() => Native.Call(new JsonObject { ["fn"] = "portfolioView", ["file"] = f0, ["id"] = id0, ["fetch"] = true }.ToJsonString()))
            .ContinueWith(_ => DispatcherQueue.TryEnqueue(Render));
        if (await dlg.ShowAsync() == ContentDialogResult.Primary && (string?)view["symbol"] is string s2) Load(s2, null);
    }
}
