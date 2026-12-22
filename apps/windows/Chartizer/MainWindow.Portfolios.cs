using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Portfolios: the saved ones (a click charts one, the pencil edits it) and the editor: name, start, holdings,
/// rules, the weights check and what it's worth now. Its state and every rule are the core's (portfolio_desk.rs): the
/// dialog sends what was done and draws the answer. portfolios.json is in the shape every platform shares.</summary>
public sealed partial class MainWindow
{
    private static string PortfoliosPath => Path.Combine(ConfigDir, "portfolios.json");
    private static string ReadPortfolios() => ReadUser(PortfoliosPath) ?? "";

    /// <summary>At start: the data layer learns the saved portfolios, so "PF:NAME" charts and quotes.</summary>
    private static void InitPortfolios() => Call(new JsonObject { ["fn"] = "portfoliosChanged", ["new"] = ReadPortfolios() });

    /// <summary>The portfolios' new text, saved; the watchlists, the layouts and the chart follow (portfolios.rs `follow`).</summary>
    private void SavePortfolios(string text)
    {
        var r = Call(new JsonObject { ["fn"] = "portfoliosChanged", ["old"] = ReadPortfolios(), ["new"] = text, ["layouts"] = layoutsFile });
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PortfoliosPath, text);
        if ((string?)r?["layouts"] is string layouts)
        {
            ShareLayouts(layouts);
            WriteUser(LayoutsPath, layouts);
        }
        if (r?["listEdit"] is JsonObject edit) Edit((JsonObject)edit.DeepClone());
        if (r?["chart"] is JsonObject follow) PortfolioOnChart((JsonObject)follow.DeepClone());
        NoteEdit();
    }

    /// <summary>What the portfolios do to the chart (the session's "portfolio").</summary>
    private void PortfolioOnChart(JsonObject v)
    {
        v["cmd"] = "portfolio";
        var r = Cmd(v);
        SaveChartSettings();
        RefreshCompares();
        if ((string?)r?["load"] is string symbol) { Load(symbol, null); return; }
        FetchCompares();
        LoadExtras();
        Canvas.Invalidate();
    }

    private void Portfolios_Click(object sender, RoutedEventArgs e) => _ = OpenPortfolios();

    private async Task OpenPortfolios()
    {
        static JsonArray Arr(JsonNode? n) => n as JsonArray ?? new JsonArray();
        static string Text(JsonNode? n, string k) => (string?)n?[k] ?? "";
        static bool On(JsonNode? n, string k) => (bool?)n?[k] == true;
        JsonObject last = new();
        bool syncing = false;
        Action<JsonNode>? refresh = null;
        var error = Of("down");

        Button Icon(string glyph, string tip)
        {
            var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 12 } };
            ToolTipService.SetToolTip(b, tip);
            return b;
        }
        TextBlock Heading(string text) => new() { Text = text, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) };
        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true, Width = 240 };
        var editor = new StackPanel { Spacing = 10, Padding = new Thickness(0, 0, 16, 8) };
        var newBtn = Icon("\uE710", W("newPortfolio"));
        var fromMenu = new MenuFlyout();
        var fromBtn = Icon("\uE8FD", W("newPortfolioHelp"));
        fromBtn.Flyout = fromMenu;
        var dupBtn = Icon("\uE8C8", W("duplicate"));
        var delBtn = Icon("\uE74D", W("delete"));
        var revertBtn = new Button { Content = W("revert") };
        // A sector basket's members or the prices are on their way.
        var busy = new ProgressRing { Width = 16, Height = 16, MinWidth = 0, MinHeight = 0, IsActive = false };
        var host = new Grid { Width = Math.Min(900, Root.ActualWidth - 120), Height = Math.Min(620, Root.ActualHeight - 200), ColumnSpacing = 16 };
        host.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        host.ColumnDefinitions.Add(new ColumnDefinition());
        var left = new Grid { RowSpacing = 8, Width = 240 };
        left.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        left.RowDefinitions.Add(new RowDefinition());
        left.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        left.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Children = { newBtn, fromBtn, dupBtn, delBtn, revertBtn, busy } });
        Grid.SetRow(list, 1);
        left.Children.Add(list);
        var about = new TextBlock { Text = W("portfoliosNote"), FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        Grid.SetRow(about, 2);
        left.Children.Add(about);
        host.Children.Add(left);
        var scroll = new ScrollViewer { Content = editor };
        Grid.SetColumn(scroll, 1);
        host.Children.Add(scroll);
        var dlg = new ContentDialog { Title = W("portfolios"), Content = host, PrimaryButtonText = W("openChart"), CloseButtonText = W("close"), DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 1000.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;

        // A step (portfolio_desk.rs `act`) and its answer drawn; what it needs from the network follows in the background.
        void Act(string op, JsonObject? args = null)
        {
            if (syncing) return;
            var typing = op is "set" or "holding";
            var req = args ?? new JsonObject();
            req["fn"] = "portfolioDo";
            req["desk"] = windowId;
            req["op"] = op;
            if (!typing)
            {
                req["file"] = ReadPortfolios();
                req["lists"] = JsonNode.Parse(watchlistJson)?["watchlists"]?.DeepClone();
                if (op != "newFrom") req["list"] = CurrentListId;
            }
            if (Call(req) is not JsonObject r) return;
            if ((string?)r["file"] is string file) SavePortfolios(file);
            if (r["listEdit"] is JsonObject edit) { Edit((JsonObject)edit.DeepClone()); Act(""); return; }
            if (r["chart"] is JsonNode chartIt) { PortfolioOnChart(new JsonObject { ["chart"] = chartIt.DeepClone() }); dlg.Hide(); return; }
            syncing = true;
            Show(r);
            syncing = false;
            if (On(r, "load")) _ = Run(typing);
        }
        async Task Run(bool typing)
        {
            var text = new JsonObject { ["fn"] = "portfolioRun", ["desk"] = windowId, ["typing"] = typing }.ToJsonString();
            await Ci.Run(() => Native.Call(text));
            Act("");
        }

        // The form is drawn again only when it is another one, never for what is being typed in it.
        void Show(JsonObject r)
        {
            var old = last;
            last = r;
            dlg.Title = Text(r, "title") + (Text(r, "badge") is { Length: > 0 } badge ? $"  ·  {badge}" : "");
            if (!(JsonNode.DeepEquals(old["portfolios"], r["portfolios"]) && JsonNode.DeepEquals(old["draftName"], r["draftName"]))) RenderSide();
            if (!JsonNode.DeepEquals(old["from"], r["from"])) RenderFrom();
            busy.IsActive = On(r, "running");
            dupBtn.IsEnabled = delBtn.IsEnabled = On(r, "saved");
            revertBtn.Visibility = On(r, "saved") && On(r, "dirty") ? Visibility.Visible : Visibility.Collapsed;
            dlg.SecondaryButtonText = On(r, "dirty") ? Text(r, "saveLabel") : "";
            dlg.IsSecondaryButtonEnabled = On(r, "canSave");
            dlg.IsPrimaryButtonEnabled = On(r, "canChart");
            if (!JsonNode.DeepEquals(old["form"], r["form"])) RenderForm();
            if (r["editor"] is JsonNode e) refresh?.Invoke(e);
        }

        void AskDelete(FrameworkElement at) => AskAt(at, Text(last, "deleteTitle") + "\n" + Text(last, "deleteText"), W("delete"), () => Act("delete"));

        void RenderSide()
        {
            list.Items.Clear();
            foreach (var p in Arr(last["portfolios"]))
            {
                var row = new Grid { Tag = Text(p, "id"), ColumnSpacing = 6, ColumnDefinitions = { new ColumnDefinition(), new ColumnDefinition { Width = GridLength.Auto }, new ColumnDefinition { Width = GridLength.Auto } } };
                var name = new StackPanel { Padding = new Thickness(0, 4, 0, 4) };
                name.Children.Add(new TextBlock { Text = Text(p, "name"), FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
                name.Children.Add(new TextBlock { Text = Text(p, "summary"), FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
                row.Children.Add(name);
                if ((string?)p!["gainText"] is string gain)
                {
                    var g = new TextBlock { Text = gain, FontSize = 12, Foreground = MoveBrush(On(p, "up") ? 1 : -1), VerticalAlignment = VerticalAlignment.Center };
                    Grid.SetColumn(g, 1);
                    row.Children.Add(g);
                }
                var id = Text(p, "id");
                var edit = Icon("\uE70F", Text(p, "editHelp"));
                edit.Padding = new Thickness(6);
                edit.VerticalAlignment = VerticalAlignment.Center;
                edit.Click += (_, _) => Act("edit", new JsonObject { ["id"] = id });
                Grid.SetColumn(edit, 2);
                row.Children.Add(edit);
                ToolTipService.SetToolTip(row, Text(p, "chartHelp"));
                MenuOn(row, () => CoreMenu(p["menu"], act =>
                {
                    // The question names the portfolio in the form: that one first.
                    if (act == "delete") { Act("edit", new JsonObject { ["id"] = id }); AskDelete(list); }
                    else Act(act, new JsonObject { ["id"] = id });
                }));
                list.Items.Add(new ListViewItem { Content = row, Tag = id, HorizontalContentAlignment = HorizontalAlignment.Stretch });
                if (On(p, "selected")) list.SelectedIndex = list.Items.Count - 1;
            }
            if ((string?)last["draftName"] is string draft)
                list.Items.Add(new ListViewItem { Content = new TextBlock { Text = draft, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis }, IsEnabled = false });
        }

        // New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
        void RenderFrom()
        {
            fromMenu.Items.Clear();
            void Add(IList<MenuFlyoutItemBase> to, JsonNode? x, string op, string key)
            {
                var item = new MenuFlyoutItem { Text = Text(x, "label") };
                var id = Text(x, "id");
                item.Click += (_, _) => Act(op, new JsonObject { [key] = id });
                to.Add(item);
            }
            foreach (var l in Arr(last["from"]?["lists"])) Add(fromMenu.Items, l, "newFrom", "list");
            var sectors = new MenuFlyoutSubItem { Text = W("sectorBaskets") };
            foreach (var b in Arr(last["from"]?["baskets"])) Add(sectors.Items, b, "newBasket", "id");
            fromMenu.Items.Add(sectors);
        }

        void RenderForm()
        {
            editor.Children.Clear();
            refresh = null;
            if (last["editor"] is not JsonNode e) return;
            void Set(string key, JsonNode? v) => Act("set", new JsonObject { [key] = v });
            var title = Heading(Text(e, "title"));
            var chartsAs = new TextBlock { Foreground = Secondary, FontSize = 12, TextWrapping = TextWrapping.Wrap };
            editor.Children.Add(title);
            editor.Children.Add(chartsAs);
            TextBox Field(string label, string key, string value)
            {
                var t = new TextBox { Header = label, Text = value };
                t.TextChanged += (_, _) => { if (t.Text != Text(last["editor"], key == "startValue" ? "startText" : key)) Set(key, t.Text); };
                return t;
            }
            ComboBox Choice(string label, string all, string id, string shown, string key)
            {
                var items = Arr(e[all]).Select(o => (Id: Text(o, id), Label: Text(o, shown))).ToList();
                var box = new ComboBox { Header = label, HorizontalAlignment = HorizontalAlignment.Stretch };
                foreach (var o in items) box.Items.Add(o.Label);
                box.SelectedIndex = items.FindIndex(o => o.Id == Text(e, key));
                box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0 && items[box.SelectedIndex].Id != Text(last["editor"], key)) Set(key, items[box.SelectedIndex].Id); };
                return box;
            }
            ToggleSwitch Switch(string label, string key, string? tip = null)
            {
                var t = new ToggleSwitch { Header = label, IsOn = On(e, key) };
                if (tip != null) ToolTipService.SetToolTip(t, tip);
                t.Toggled += (_, _) => { if (t.IsOn != On(last["editor"], key)) Set(key, t.IsOn); };
                return t;
            }
            editor.Children.Add(Field(W("name"), "name", Text(e, "name")));
            var rules = new Grid { ColumnSpacing = 12, RowSpacing = 8, ColumnDefinitions = { new ColumnDefinition(), new ColumnDefinition() }, RowDefinitions = { new RowDefinition { Height = GridLength.Auto }, new RowDefinition { Height = GridLength.Auto } } };
            // The start is a calendar day (the core's startDay).
            var invariant = System.Globalization.CultureInfo.InvariantCulture;
            DateTime? Day(string k) => DateTime.TryParseExact(Text(e, k), "yyyy-MM-dd", invariant, System.Globalization.DateTimeStyles.None, out var parsed) ? parsed : null;
            var fields = new FrameworkElement[]
            {
                DateField(W("startDate"), Day("startDay"), false, d => Set("start", d.ToString("yyyy-MM-dd", invariant)), max: Day("lastDay")), Field(W("startingValue"), "startValue", Text(e, "startText")),
                Choice(W("rebalance"), "rebalanceOptions", "value", "title", "rebalance"), Choice(W("baseCurrency"), "currencies", "id", "label", "base"),
            };
            for (int k = 0; k < 4; k++) { Grid.SetRow(fields[k], k / 2); Grid.SetColumn(fields[k], k % 2); rules.Children.Add(fields[k]); }
            editor.Children.Add(rules);
            editor.Children.Add(Switch(W("reinvest"), "dividends", W("reinvestHelp")));

            var hh = new Grid { Children = { Heading(W("holdings")) } };
            var add = new Button { Content = W("addHolding"), HorizontalAlignment = HorizontalAlignment.Right };
            add.Click += (_, _) => Act("addHolding");
            hh.Children.Add(add);
            editor.Children.Add(hh);
            var names = new List<TextBlock>();
            var currencies = new List<DropDownButton>();
            var hs = Arr(e["holdings"]);
            for (int k = 0; k < hs.Count; k++)
            {
                int i = k;
                var h = hs[i]!;
                var row = new Grid { ColumnSpacing = 8 };
                foreach (var w in new[] { new GridLength(110), new GridLength(80), new GridLength(96), new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
                void Holding(string key, JsonNode? v) => Act("holding", new JsonObject { ["i"] = i, [key] = v });
                JsonNode? Now() => last["editor"]?["holdings"]?[i];
                var s = new AutoSuggestBox { Text = Text(h, "symbol"), PlaceholderText = W("symbol") };
                Suggest(s, SymbolRow, 300, picked => s.Text = picked);
                s.TextChanged += (_, _) => { if (s.Text != Text(Now(), "symbol")) Holding("symbol", s.Text); };
                var weight = new TextBox { Text = Text(h, "weightText"), PlaceholderText = "%", TextAlignment = TextAlignment.Right };
                ToolTipService.SetToolTip(weight, W("weight"));
                weight.TextChanged += (_, _) => { if (weight.Text != Text(Now(), "weightText")) Holding("weight", weight.Text); };
                var side = new ComboBox { Items = { W("sideLong"), W("sideShort") }, SelectedIndex = On(h, "short") ? 1 : 0 };
                side.SelectionChanged += (_, _) => { if ((side.SelectedIndex == 1) != On(Now(), "short")) Holding("short", side.SelectedIndex == 1); };
                var name = new TextBlock { Foreground = Secondary, FontSize = 12, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
                var cur = new DropDownButton();
                var rm = Icon("\uE74D", W("removeHolding"));
                rm.Click += (_, _) => Act("removeHolding", new JsonObject { ["i"] = i });
                var cells = new FrameworkElement[] { s, weight, side, name, cur, rm };
                for (int c = 0; c < cells.Length; c++) { Grid.SetColumn(cells[c], c); row.Children.Add(cells[c]); }
                editor.Children.Add(row);
                names.Add(name);
                currencies.Add(cur);
            }
            var weights = new TextBlock { FontSize = 12, Foreground = Secondary };
            var problems = new TextBlock { FontSize = 12, Foreground = error, TextWrapping = TextWrapping.Wrap };
            editor.Children.Add(weights);
            editor.Children.Add(problems);
            editor.Children.Add(new TextBlock { Text = W("holdingsNote"), FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            var now = new StackPanel { Spacing = 8 };
            editor.Children.Add(now);
            editor.Children.Add(Heading(W("chart")));
            editor.Children.Add(Switch(W("compareGeo"), "geo"));
            editor.Children.Add(Switch(W("showNetVolume"), "netVolume"));
            editor.Children.Add(new TextBlock { Text = W("openChartNote"), FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            var addTo = new Button();
            addTo.Click += (_, _) => Act("addToList");
            editor.Children.Add(addTo);

            // What follows the typing: the texts, the currencies, the checks and what it's worth now.
            refresh = v =>
            {
                title.Text = Text(v, "title");
                chartsAs.Text = Text(v, "chartsAs");
                weights.Text = Text(v, "weightSummary");
                weights.Foreground = On(v, "overLong") ? Of("warn") : Secondary;
                var lines = Arr(v["problems"]).Select(p => (string?)p ?? "").ToList();
                problems.Text = string.Join("\n", lines);
                problems.Visibility = lines.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
                var rows = Arr(v["holdings"]);
                for (int k = 0; k < rows.Count && k < names.Count; k++)
                {
                    int i = k;
                    var h = rows[i]!;
                    names[i].Text = Text(h, "display");
                    var shown = new TextBlock { Text = (string?)h["shown"] ?? "…" };
                    // A pin: set by hand.
                    currencies[i].Content = On(h, "pinned") ? new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { new FontIcon { Glyph = "\uE718", FontSize = 9 }, shown } } : shown;
                    ToolTipService.SetToolTip(currencies[i], Text(h, "currencyHelp"));
                    var menu = new MenuFlyout();
                    void Pick(string? id, string label)
                    {
                        var item = new ToggleMenuFlyoutItem { Text = label, IsChecked = (string?)h["currency"] == id };
                        item.Click += (_, _) => Act("holding", new JsonObject { ["i"] = i, ["currency"] = id });
                        menu.Items.Add(item);
                    }
                    Pick(null, Text(h, "automatic"));
                    foreach (var c in Arr(v["currencies"])) Pick(Text(c, "id"), Text(c, "label"));
                    currencies[i].Flyout = menu;
                }
                addTo.Content = Text(v, "addToList");
                addTo.Visibility = v["addToList"] != null ? Visibility.Visible : Visibility.Collapsed;
                RenderNow(now, v["now"]);
            };
        }

        // The core's table: a row a holding (weight at the start, now, P&L), then the value line.
        void RenderNow(StackPanel into, JsonNode? now)
        {
            into.Children.Clear();
            if (now == null) return;
            into.Children.Add(Heading(W("now")));
            var g = new Grid { ColumnSpacing = 16, RowSpacing = 4 };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            foreach (var w in new[] { 70, 70, 90 }) g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(w) });
            int line = 0;
            void Cell(string text, int col, Brush? fg = null)
            {
                var t = new TextBlock { Text = text, HorizontalAlignment = col == 0 ? HorizontalAlignment.Left : HorizontalAlignment.Right };
                if (fg != null) t.Foreground = fg;
                Grid.SetRow(t, line); Grid.SetColumn(t, col); g.Children.Add(t);
            }
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            int c = 1;
            foreach (var h in Arr(now["columns"])) Cell((string?)h ?? "", c++, Secondary);
            foreach (var r in Arr(now["rows"]))
            {
                line++; g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                Cell(Text(r, "symbol"), 0); Cell(Text(r, "start"), 1, Secondary); Cell(Text(r, "now"), 2);
                Cell(Text(r, "pnl"), 3, MoveBrush((bool?)r?["up"] == false ? -1 : 1));
            }
            into.Children.Add(g);
            var value = new Grid();
            value.Children.Add(new TextBlock { Text = W("portfolioValue"), FontWeight = FontWeights.SemiBold });
            value.Children.Add(new TextBlock { Text = Text(now, "valueLine"), FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Right });
            into.Children.Add(value);
            into.Children.Add(new TextBlock { Text = Text(now, "note"), FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
        }

        list.ItemClick += (_, e) => { if (e.ClickedItem is Grid { Tag: string id }) Act("chart", new JsonObject { ["id"] = id }); };
        newBtn.Click += (_, _) => Act("new");
        dupBtn.Click += (_, _) => Act("duplicate");
        revertBtn.Click += (_, _) => Act("revert");
        delBtn.Click += (_, _) => AskDelete(delBtn);
        // Both stay open until the core says so: a name that is taken is told in the form.
        dlg.PrimaryButtonClick += (_, a) => { a.Cancel = true; Act("chart"); };
        dlg.SecondaryButtonClick += (_, a) => { a.Cancel = true; Act("save"); };

        // Opened on a portfolio's chart: that one.
        var at = Cmd(new { cmd = "portfolio" })?["now"]?.DeepClone() as JsonObject ?? new JsonObject();
        at["demo"] = demo;
        Act("open", at);
        await dlg.ShowAsync();
        syncing = true;
        Call(new { fn = "portfolioDo", desk = windowId, op = "close" });
    }
}
