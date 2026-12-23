using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The stock screener: saved and built-in screens on the left, the open screen's universe, filters and sort, and
/// its matches. A match charts on a click, its menu adds it to a watchlist; the matches go to one too. Its state and every
/// rule are the core's (screener_desk.rs): the dialog sends what was done and draws the answer; the core saves and runs.
/// Debug hook: CHARTIZER_POPUP=screener.</summary>
public sealed partial class MainWindow
{
    private async Task OpenScreener(string? open = null)
    {
        JsonObject last = new();
        bool syncing = false;

        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true, Width = 230 };
        var form = new StackPanel { Spacing = 8 };
        // What the matches are, what was said of the last step, and the notes under them.
        var (status, said, notes) = (Caption(), Caption(), Caption());
        var header = new Grid { ColumnSpacing = 8, Padding = new Thickness(12, 0, 12, 0) };
        var table = new ListView { SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true };
        var host = new Grid { Width = Math.Min(1080, Root.ActualWidth - 100), Height = Math.Min(680, Root.ActualHeight - 180), ColumnSpacing = 16 };
        host.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        host.ColumnDefinitions.Add(new ColumnDefinition());
        var left = new Grid { RowSpacing = 8 };
        left.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        left.RowDefinitions.Add(new RowDefinition());
        var newBtn = new Button { Content = W("newScreen"), HorizontalAlignment = HorizontalAlignment.Stretch };
        left.Children.Add(newBtn);
        Grid.SetRow(list, 1);
        left.Children.Add(list);
        host.Children.Add(left);
        var right = new Grid { RowSpacing = 8 };
        right.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        right.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        right.RowDefinitions.Add(new RowDefinition());
        right.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var formScroll = new ScrollViewer { Content = form, MaxHeight = 280 };
        right.Children.Add(formScroll);
        var statusRow = new Grid { ColumnSpacing = 10, ColumnDefinitions = { new ColumnDefinition { Width = GridLength.Auto }, new ColumnDefinition(), new ColumnDefinition { Width = GridLength.Auto } } };
        var toList = new MenuFlyout();
        var addTo = new DropDownButton { Content = W("addToWatchlist"), Flyout = toList };
        ToolTipService.SetToolTip(addTo, W("screener.addToHelp"));
        Grid.SetColumn(said, 1);
        Grid.SetColumn(addTo, 2);
        foreach (var part in new UIElement[] { status, said, addTo }) statusRow.Children.Add(part);
        Grid.SetRow(statusRow, 1); right.Children.Add(statusRow);
        // The titles and the rows move sideways together when the columns need more room than there is.
        Grid.SetRow(table, 1);
        var results = new Grid { RowSpacing = 8, RowDefinitions = { new RowDefinition { Height = GridLength.Auto }, new RowDefinition() }, Children = { header, table } };
        var sideways = new ScrollViewer { Content = results, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollMode = ScrollMode.Disabled };
        double least = 0;
        void Fit() => results.Width = Math.Max(least, sideways.ActualWidth);
        sideways.SizeChanged += (_, _) => Fit();
        Grid.SetRow(sideways, 2); right.Children.Add(sideways);
        Grid.SetRow(notes, 3); right.Children.Add(notes);
        Grid.SetColumn(right, 1);
        host.Children.Add(right);
        var dlg = new ContentDialog { Title = W("screener"), Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 1180.0;
        dlg.Resources["ContentDialogMaxHeight"] = 860.0;

        // A step (screener_desk.rs `act`) and its answer drawn, and again when a run ends.
        FrameworkElement? asking = null;
        // Run, and what can be done with the screen: saved here, the rest in a menu.
        var save = new Button();
        var others = new DropDownButton { Content = new FontIcon { Glyph = "\uE712", FontSize = 14 } };
        ToolTipService.SetToolTip(others, W("screenerActions"));
        AutomationNameOf(others, W("screenerActions"));
        void Act(string op, JsonObject? args = null)
        {
            if (syncing) return;
            var req = args ?? new JsonObject();
            req["fn"] = "screenerDo";
            req["op"] = op;
            req["have"] = (string?)last["tableKey"];
            if (Here(req) is not JsonObject r) return;
            syncing = true;
            Show(r);
            syncing = false;
            if (asking != null) AskStep(asking, r, Act);
        }
        Follow(host, "screener/" + windowId, () => Act(""));

        // A menu's item, for the screen it is for or the open one; what the core asks first is asked beside `at`.
        void RunItem(string item, FrameworkElement at, string? id = null)
        {
            asking = at;
            Act("menu", new JsonObject { ["item"] = item, ["id"] = id });
            asking = null;
        }

        // Each part is drawn again only when it changed; never the form for what is being set in it.
        void Show(JsonObject r)
        {
            var old = last;
            last = r;
            if (!JsonNode.DeepEquals(old["sections"], r["sections"])) RenderSide();
            if (!On(r, "typing") && !(JsonNode.DeepEquals(old["editor"], r["editor"]) && JsonNode.DeepEquals(old["name"], r["name"]))) RenderForm();
            ShowActions(r["actions"], save, others, item => RunItem(item, others));
            status.Text = Text(r, "status");
            (said.Text, notes.Text) = (Text(r, "problem"), Text(r, "notes"));
            if (said.Text.Length == 0) said.Text = Text(r, "note");
            notes.Visibility = Shown(notes.Text.Length > 0);
            addTo.IsEnabled = On(r, "canAdd");
            toList.Items.Clear();
            foreach (var l in Arr(r["addTo"]))
            {
                var item = new MenuFlyoutItem { Text = Text(l, "label") };
                var id = (string?)l!["id"];
                item.Click += (_, _) => Act("addMatches", new JsonObject { ["list"] = id });
                toList.Items.Add(item);
                if (id == null) toList.Items.Add(new MenuFlyoutSeparator());
            }
            if (r["tableKey"] == null || r["table"] != null) RenderResults(r["table"]);
        }

        void RenderSide()
        {
            list.Items.Clear();
            foreach (var g in Arr(last["sections"]))
            {
                list.Items.Add(new ListViewItem { Content = new TextBlock { Text = Text(g, "title"), FontSize = 11, Foreground = Secondary }, IsEnabled = false, MinHeight = 28 });
                foreach (var s in Arr(g!["screens"]))
                {
                    var row = new StackPanel { Tag = Text(s, "id"), Padding = new Thickness(0, 4, 0, 4) };
                    row.Children.Add(new TextBlock { Text = Text(s, "name"), FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
                    row.Children.Add(new TextBlock { Text = Text(s, "summary"), FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
                    ToolTipService.SetToolTip(row, Text(s, "summary"));
                    var (id, menu) = (Text(s, "id"), s!["menu"]);
                    MenuOn(row, () => CoreMenu(menu, item => RunItem(item, list, id)));
                    list.Items.Add(row);
                    if (On(s, "selected")) list.SelectedItem = row;
                }
            }
        }

        void RenderResults(JsonNode? res)
        {
            header.Children.Clear();
            header.ColumnDefinitions.Clear();
            table.Items.Clear();
            if (res == null) return;
            var cols = Arr(res["columns"]);
            List<ColumnDefinition> Defs()
            {
                var d = new List<ColumnDefinition> { new() { Width = new GridLength(2.2, GridUnitType.Star), MinWidth = 190 } };
                d.AddRange(cols.Select(_ => new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star), MinWidth = 86 }));
                return d;
            }
            least = 190 + cols.Count * (86 + 8) + 32;
            Fit();
            foreach (var d in Defs()) header.ColumnDefinitions.Add(d);
            header.Children.Add(new TextBlock { Text = W("symbol"), FontSize = 11, Foreground = Secondary });
            for (int c = 0; c < cols.Count; c++)
            {
                var id = Text(cols[c], "id");
                var arrow = Text(cols[c], "arrow") switch { "down" => " ↓", "up" => " ↑", _ => "" };
                var h = new HyperlinkButton
                {
                    Content = new TextBlock { Text = Text(cols[c], "label") + arrow, FontSize = 11, Foreground = Secondary },
                    HorizontalAlignment = HorizontalAlignment.Right, Padding = new Thickness(0),
                };
                ToolTipService.SetToolTip(h, Text(cols[c], "help"));
                h.Click += (_, _) => Act("sortBy", new JsonObject { ["id"] = id });
                Grid.SetColumn(h, c + 1);
                header.Children.Add(h);
            }
            foreach (var r in Arr(res["rows"]))
            {
                var g = new Grid { ColumnSpacing = 8 };
                foreach (var d in Defs()) g.ColumnDefinitions.Add(d);
                var sym = Text(r, "symbol");
                var name = new Grid { ColumnSpacing = 8, ColumnDefinitions = { new ColumnDefinition { Width = GridLength.Auto }, new ColumnDefinition() } };
                var logo = Logo(sym, 22);
                logo.VerticalAlignment = VerticalAlignment.Center;
                name.Children.Add(logo);
                var names = new StackPanel();
                names.Children.Add(new TextBlock { Text = sym, FontWeight = FontWeights.SemiBold });
                names.Children.Add(new TextBlock { Text = Text(r, "name"), FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
                Grid.SetColumn(names, 1);
                name.Children.Add(names);
                g.Tag = sym;
                g.Children.Add(name);
                var cells = Arr(r!["cells"]);
                for (int c = 0; c < cells.Count; c++)
                {
                    var tone = (int?)r["tones"]?[c] ?? 0;
                    var t = new TextBlock { Text = (string?)cells[c] ?? "", HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
                    if (tone != 0) t.Foreground = MoveBrush(tone);
                    Grid.SetColumn(t, c + 1);
                    g.Children.Add(t);
                }
                var item = new ListViewItem { Content = g, HorizontalContentAlignment = HorizontalAlignment.Stretch };
                ToolTipService.SetToolTip(item, Text(r, "chartHelp"));
                MenuOn(item, () => WatchMenu("match", new { symbol = sym }, why => said.Text = why));
                table.Items.Add(item);
            }
            if (table.Items.Count == 0) table.Items.Add(new ListViewItem { Content = new TextBlock { Text = W("screener.emptyBody"), Foreground = Secondary }, IsEnabled = false });
        }

        void RenderForm()
        {
            form.Children.Clear();
            if (last["editor"] is not JsonNode ed) return;
            var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            var nameBox = new TextBox { Header = W("name"), Text = Text(last, "name"), PlaceholderText = Text(last, "title"), Width = 200 };
            nameBox.TextChanged += (_, _) => Act("set", new JsonObject { ["name"] = nameBox.Text });
            top.Children.Add(nameBox);
            void Choice(string header, string all, string key, double width, string? tip = null)
            {
                var items = Arr(ed[all]).Select(u => (Id: Text(u, "id"), Label: Text(u, "label"))).ToList();
                var box = new ComboBox { Header = header, MinWidth = width };
                foreach (var u in items) box.Items.Add(u.Label);
                box.SelectedIndex = items.FindIndex(u => u.Id == Text(ed, key));
                box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0 && items[box.SelectedIndex].Id != Text(last["editor"], key)) Act("set", new JsonObject { [key] = items[box.SelectedIndex].Id }); };
                if (tip != null) ToolTipService.SetToolTip(box, tip);
                top.Children.Add(box);
            }
            Choice(W("screener.universe"), "universes", "universe", 180, W("screener.universeHelp"));
            // The bars the moving-average, RSI, ADR and ATR filters are worked out on.
            Choice(W("screener.technicalsOn"), "timeframes", "timeframe", 110, W("screener.technicalsHelp"));
            Choice(W("screener.sortBy"), "sorts", "sort", 180);
            var dir = new ComboBox { Header = W("screener.order"), Items = { W("screener.highest"), W("screener.lowest") }, SelectedIndex = (bool?)ed["desc"] == false ? 1 : 0 };
            dir.SelectionChanged += (_, _) => { if ((dir.SelectedIndex == 0) != ((bool?)last["editor"]?["desc"] == true)) Act("set", new JsonObject { ["desc"] = dir.SelectedIndex == 0 }); };
            top.Children.Add(dir);
            form.Children.Add(top);

            var filters = Arr(ed["filters"]);
            if (filters.Count == 0) form.Children.Add(new TextBlock { Text = W("screener.noFilters"), FontSize = 12, Foreground = Secondary });
            for (int k = 0; k < filters.Count; k++)
            {
                int i = k;
                var f = filters[i]!;
                var row = new Grid { ColumnSpacing = 8 };
                foreach (var w in new[] { new GridLength(190), new GridLength(1, GridUnitType.Star), GridLength.Auto })
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
                var label = new TextBlock { Text = Text(f, "label"), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
                ToolTipService.SetToolTip(label, label.Text);
                row.Children.Add(label);
                FrameworkElement value;
                if ((bool?)f["choice"] == true)
                {
                    var menu = new MenuFlyout();
                    var pick = new DropDownButton { HorizontalAlignment = HorizontalAlignment.Stretch, Content = Text(f, "text"), Flyout = menu };
                    foreach (var c in Arr(f["choices"]))
                    {
                        var item = new ToggleMenuFlyoutItem { Text = Text(c, "label"), IsChecked = (bool?)c!["on"] == true };
                        item.Click += (_, _) =>
                        {
                            Act("choice", new JsonObject { ["i"] = i, ["v"] = item.Text, ["on"] = item.IsChecked });
                            var now = last["editor"]?["filters"]?[i];
                            pick.Content = Text(now, "text");
                            // The last one stays on.
                            item.IsChecked = Arr(now?["choices"]).Any(x => Text(x, "label") == item.Text && (bool?)x!["on"] == true);
                        };
                        menu.Items.Add(item);
                    }
                    value = pick;
                }
                else
                {
                    TextBox Bound(string key, string help)
                    {
                        var box = new TextBox { Text = Text(f, key), PlaceholderText = Text(f, key + "Label"), Width = 150 };
                        ToolTipService.SetToolTip(box, W(help));
                        box.TextChanged += (_, _) => Act(key, new JsonObject { ["i"] = i, ["v"] = box.Text });
                        box.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Act("run"); } };
                        return box;
                    }
                    value = new StackPanel
                    {
                        Orientation = Orientation.Horizontal, Spacing = 6,
                        Children = { Bound("min", "screener.minHelp"), new TextBlock { Text = W("screener.to"), VerticalAlignment = VerticalAlignment.Center, Foreground = Secondary }, Bound("max", "screener.maxHelp") },
                    };
                }
                Grid.SetColumn(value, 1);
                row.Children.Add(value);
                var rm = IconButton("\uE711", W("screener.removeFilter"), size: 11);
                rm.Click += (_, _) => Act("removeFilter", new JsonObject { ["i"] = i });
                Grid.SetColumn(rm, 2);
                row.Children.Add(rm);
                form.Children.Add(row);
            }

            var addMenu = new MenuFlyout();
            foreach (var g in Arr(ed["addFilter"]))
            {
                var sub = new MenuFlyoutSubItem { Text = Text(g, "title") };
                foreach (var f in Arr(g!["fields"]))
                {
                    var id = Text(f, "id");
                    var item = new MenuFlyoutItem { Text = Text(f, "label") };
                    item.Click += (_, _) => Act("addFilter", new JsonObject { ["id"] = id });
                    sub.Items.Add(item);
                }
                addMenu.Items.Add(sub);
            }
            var run = new Button { Content = W("screener.runShort"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            run.Click += (_, _) => Act("run");
            // (The two that stay leave the row they were in.)
            if (save.Parent is Panel row0) row0.Children.Clear();
            form.Children.Add(new StackPanel
            {
                Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 4, 0, 0),
                Children = { new DropDownButton { Content = W("screener.addFilter"), Flyout = addMenu }, run, save, others },
            });
        }

        // Also the one already open: it runs again.
        list.ItemClick += (_, e) => { if (e.ClickedItem is StackPanel { Tag: string id }) Act("pick", new JsonObject { ["id"] = id }); };
        newBtn.Click += (_, _) => Act("new");
        table.ItemClick += (_, e) => { if (e.ClickedItem is Grid { Tag: string symbol }) _ = RunWatchItem("open", new { symbol }); };

        Act("open", new JsonObject { ["name"] = open });
        await dlg.ShowAsync();
        syncing = true;
        Here(new { fn = "screenerDo", op = "close" });
    }
}
