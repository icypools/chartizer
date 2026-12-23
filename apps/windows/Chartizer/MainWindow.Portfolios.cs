using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Portfolios: the saved ones (a click charts one, the pencil edits it) and the editor: name, start, holdings,
/// rules, the weights check and what it's worth now. Its state and every rule are the core's (portfolio_desk.rs): the
/// dialog sends what was done and draws the answer; the core saves, charts and loads.</summary>
public sealed partial class MainWindow
{
    private async Task OpenPortfolios()
    {
        JsonObject last = new();
        bool syncing = false;
        Action<JsonNode>? refresh = null;
        var error = Of("down");

        TextBlock Heading(string text)
        {
            var t = Strong(text);
            t.Margin = new Thickness(0, 8, 0, 0);
            return t;
        }
        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true, Width = 240 };
        var editor = new StackPanel { Spacing = 10, Padding = new Thickness(0, 0, 16, 8) };
        var newBtn = IconButton("\uE710", W("newPortfolio"));
        // New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
        var fromBtn = IconButton("\uE8FD", W("newPortfolioHelp"));
        var save = new Button();
        var others = new DropDownButton { Content = new FontIcon { Glyph = "\uE712", FontSize = 14 } };
        ToolTipService.SetToolTip(others, W("more"));
        AutomationNameOf(others, W("more"));
        // A sector basket's members or the prices are on their way.
        var busy = new ProgressRing { Width = 16, Height = 16, MinWidth = 0, MinHeight = 0, IsActive = false };
        var host = new Grid { Width = Math.Min(900, Root.ActualWidth - 120), Height = Math.Min(620, Root.ActualHeight - 200), ColumnSpacing = 16 };
        host.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        host.ColumnDefinitions.Add(new ColumnDefinition());
        var left = new Grid { RowSpacing = 8, Width = 240 };
        left.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        left.RowDefinitions.Add(new RowDefinition());
        left.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        left.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Children = { newBtn, fromBtn, save, others, busy } });
        Grid.SetRow(list, 1);
        left.Children.Add(list);
        var about = Caption();
        Grid.SetRow(about, 2);
        left.Children.Add(about);
        host.Children.Add(left);
        var scroll = new ScrollViewer { Content = editor };
        var (title, badge) = (new TextBlock(), Caption());
        Grid.SetColumn(scroll, 1);
        host.Children.Add(scroll);
        var dlg = new ContentDialog { Title = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { title, badge } }, Content = host, PrimaryButtonText = W("openChart"), CloseButtonText = W("close"), DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 1000.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;

        // A step (portfolio_desk.rs `act`) and its answer drawn, and again when what it needs from the network is in.
        FrameworkElement? asking = null;
        void Act(string op, JsonObject? args = null)
        {
            if (syncing) return;
            var req = args ?? new JsonObject();
            req["fn"] = "portfolioDo";
            req["op"] = op;
            if (Here(req) is not JsonObject r) return;
            // On the chart now.
            if (r["open"] != null) { dlg.Hide(); return; }
            syncing = true;
            Show(r);
            syncing = false;
            if (asking != null) AskStep(asking, r, Act);
        }
        Follow(host, "portfolios/" + windowId, () => Act(""));

        // The form is drawn again only when it is another one, never for what is being typed in it.
        void Show(JsonObject r)
        {
            var old = last;
            last = r;
            (title.Text, badge.Text, about.Text) = (Text(r, "title"), Text(r, "badge"), Text(r, "note"));
            if (!(JsonNode.DeepEquals(old["portfolios"], r["portfolios"]) && JsonNode.DeepEquals(old["draftName"], r["draftName"]))) RenderSide();
            if (!JsonNode.DeepEquals(old["from"], r["from"])) fromBtn.Flyout = CoreMenu(r["from"], item => RunItem(item, fromBtn));
            busy.IsActive = On(r, "running");
            ShowActions(r["actions"], save, others, item => RunItem(item, others));
            dlg.IsPrimaryButtonEnabled = On(r, "canChart");
            if (!JsonNode.DeepEquals(old["form"], r["form"])) RenderForm();
            if (r["editor"] is JsonNode e) refresh?.Invoke(e);
        }

        // A menu's item, for the portfolio it is for or the open one; what the core asks first is asked beside `at`.
        void RunItem(string item, FrameworkElement at, string? id = null)
        {
            asking = at;
            Act("menu", new JsonObject { ["item"] = item, ["id"] = id });
            asking = null;
        }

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
                var edit = IconButton("\uE70F", Text(p, "editHelp"), size: 12);
                edit.Click += (_, _) => Act("edit", new JsonObject { ["id"] = id });
                Grid.SetColumn(edit, 2);
                row.Children.Add(edit);
                ToolTipService.SetToolTip(row, Text(p, "chartHelp"));
                MenuOn(row, () => CoreMenu(p["menu"], item => RunItem(item, list, id)));
                list.Items.Add(new ListViewItem { Content = row, Tag = id, HorizontalContentAlignment = HorizontalAlignment.Stretch });
                if (On(p, "selected")) list.SelectedIndex = list.Items.Count - 1;
            }
            if ((string?)last["draftName"] is string draft)
                list.Items.Add(new ListViewItem { Content = new TextBlock { Text = draft, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis }, IsEnabled = false });
        }

        void RenderForm()
        {
            editor.Children.Clear();
            refresh = null;
            if (last["editor"] is not JsonNode e) return;
            void Set(string key, JsonNode? v) => Act("set", new JsonObject { [key] = v });
            var heading = Heading(Text(e, "title"));
            var chartsAs = new TextBlock { Foreground = Secondary, FontSize = 12, TextWrapping = TextWrapping.Wrap };
            editor.Children.Add(heading);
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
            var fields = new FrameworkElement[]
            {
                DateField(e["startDate"]!, v => Set("start", v), header: true), Field(W("startingValue"), "startValue", Text(e, "startText")),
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
                var rm = IconButton("\uE74D", W("removeHolding"), size: 12);
                rm.Click += (_, _) => Act("removeHolding", new JsonObject { ["i"] = i });
                var cells = new FrameworkElement[] { s, weight, side, name, cur, rm };
                for (int c = 0; c < cells.Length; c++) { Grid.SetColumn(cells[c], c); row.Children.Add(cells[c]); }
                editor.Children.Add(row);
                names.Add(name);
                currencies.Add(cur);
            }
            var weights = new TextBlock { FontSize = 12, Foreground = Secondary };
            var problems = new StackPanel();
            editor.Children.Add(weights);
            editor.Children.Add(problems);
            editor.Children.Add(Caption(W("holdingsNote")));
            var now = new StackPanel { Spacing = 8 };
            editor.Children.Add(now);
            editor.Children.Add(Heading(W("chart")));
            editor.Children.Add(Switch(W("compareGeo"), "geo"));
            editor.Children.Add(Switch(W("showNetVolume"), "netVolume"));
            editor.Children.Add(Caption(W("openChartNote")));
            var addTo = new Button();
            addTo.Click += (_, _) => Act("addToList");
            editor.Children.Add(addTo);

            // What follows the typing: the texts, the currencies, the checks and what it's worth now.
            refresh = v =>
            {
                heading.Text = Text(v, "title");
                chartsAs.Text = Text(v, "chartsAs");
                weights.Text = Text(v, "weightSummary");
                weights.Foreground = On(v, "overLong") ? Of("warn") : Secondary;
                problems.Children.Clear();
                foreach (var p in Arr(v["problems"])) problems.Children.Add(new TextBlock { Text = (string?)p, FontSize = 12, Foreground = error, TextWrapping = TextWrapping.Wrap });
                problems.Visibility = Shown(problems.Children.Count > 0);
                var rows = Arr(v["holdings"]);
                for (int k = 0; k < rows.Count && k < names.Count; k++)
                {
                    int i = k;
                    var h = rows[i]!;
                    names[i].Text = Text(h, "display");
                    var shown = new TextBlock { Text = Text(h, "shown") };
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
                addTo.Visibility = Shown(v["addToList"] != null);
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
            into.Children.Add(Caption(Text(now, "note")));
        }

        list.ItemClick += (_, e) => { if (e.ClickedItem is Grid { Tag: string id }) Act("chart", new JsonObject { ["id"] = id }); };
        newBtn.Click += (_, _) => Act("new");
        // It stays open until the core says so: a name that is taken is told in the form.
        dlg.PrimaryButtonClick += (_, a) => { a.Cancel = true; Act("chart"); };

        // Opened on a portfolio's chart: that one.
        Act("open");
        await dlg.ShowAsync();
        syncing = true;
        Here(new { fn = "portfolioDo", op = "close" });
    }
}
