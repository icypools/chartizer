using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The stock screener: saved and built-in screens on the left, the open screen's universe, filters and sort, and
/// its matches. A match charts on a click; the matches go to a watchlist. Its state and every rule are the core's
/// (screener_desk.rs): the dialog sends what was done and draws the answer; a run goes off the UI thread. The saved
/// screens are prefs.json's "screener.screens", which AI control's screen tools write too.
/// Debug hook: CHARTIZER_POPUP=screener, with CHARTIZER_SCREENER=&lt;screen name&gt; for the screen to open.</summary>
public sealed partial class MainWindow
{
    private void Screener_Click(object sender, RoutedEventArgs e) => _ = OpenScreener();

    private static JsonNode? screenerWords;

    private async Task OpenScreener(string? open = null)
    {
        screenerWords ??= Call(new { fn = "screenerWords" });
        string W(string k) => (string?)screenerWords?["words"]?[k] ?? k;
        static JsonArray Arr(JsonNode? n) => n as JsonArray ?? new JsonArray();
        static string Text(JsonNode? n, string k) => (string?)n?[k] ?? "";
        JsonObject last = new();
        bool syncing = false;
        string? charted = null;

        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, Width = 230 };
        var form = new StackPanel { Spacing = 8 };
        var status = new TextBlock { FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
        var header = new Grid { ColumnSpacing = 8, Padding = new Thickness(12, 0, 12, 0) };
        var table = new ListView { SelectionMode = ListViewSelectionMode.Single };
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
        right.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        right.RowDefinitions.Add(new RowDefinition());
        var formScroll = new ScrollViewer { Content = form, MaxHeight = 280 };
        right.Children.Add(formScroll);
        var statusRow = new Grid { ColumnSpacing = 10, ColumnDefinitions = { new ColumnDefinition(), new ColumnDefinition { Width = GridLength.Auto } } };
        var toList = new MenuFlyout();
        var addTo = new DropDownButton { Content = W("addToWatchlist"), Flyout = toList };
        ToolTipService.SetToolTip(addTo, W("addToHelp"));
        Grid.SetColumn(addTo, 1);
        statusRow.Children.Add(status);
        statusRow.Children.Add(addTo);
        Grid.SetRow(statusRow, 1); right.Children.Add(statusRow);
        Grid.SetRow(header, 2); right.Children.Add(header);
        Grid.SetRow(table, 3); right.Children.Add(table);
        Grid.SetColumn(right, 1);
        host.Children.Add(right);
        var dlg = new ContentDialog { Title = W("screener"), Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 1180.0;
        dlg.Resources["ContentDialogMaxHeight"] = 860.0;

        // A step (screener_desk.rs `act`) and its answer drawn; a run follows in the background.
        void Act(string op, JsonObject? args = null)
        {
            if (syncing) return;
            var typing = op is "min" or "max" or "name" or "choice";
            var req = args ?? new JsonObject();
            req["fn"] = "screenerDo";
            req["desk"] = windowId;
            req["op"] = op == "name" ? "set" : op;
            req["have"] = (string?)last["tableKey"];
            if (!typing)
            {
                req["prefs"] = FlagPrefsText();
                req["lists"] = JsonNode.Parse(watchlistJson)?["watchlists"]?.DeepClone();
            }
            if (Call(req) is not JsonObject r) return;
            if (r["prefs"] is JsonObject prefs) foreach (var (k, v) in prefs) SetFilePref(k, v?.DeepClone());
            if (r["listEdit"] is JsonObject edit) Edit((JsonObject)edit.DeepClone());
            syncing = true;
            Show(r, typing);
            syncing = false;
            if ((bool?)r["load"] == true) _ = Run();
        }
        async Task Run()
        {
            var text = new JsonObject { ["fn"] = "screenerRun", ["desk"] = windowId }.ToJsonString();
            await Ci.Run(() => Native.Call(text));
            Act("");
        }

        // Each part is drawn again only when it changed; never the form for what is being set in it.
        void Show(JsonObject r, bool typing)
        {
            var old = last;
            last = r;
            if (!JsonNode.DeepEquals(old["sections"], r["sections"])) RenderSide();
            if (!typing && !(JsonNode.DeepEquals(old["editor"], r["editor"]) && JsonNode.DeepEquals(old["name"], r["name"]) && JsonNode.DeepEquals(old["saved"], r["saved"]) && JsonNode.DeepEquals(old["canReset"], r["canReset"]))) RenderForm();
            var error = Text(r, "problem");
            var said = error.Length > 0 ? error : Text(r, "note");
            status.Text = string.Join("  ", new[] { Text(r, "status"), said, Text(r, "notes") }.Where(t => t.Length > 0));
            addTo.IsEnabled = (bool?)r["canAdd"] == true;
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
                    list.Items.Add(row);
                    if ((bool?)s!["selected"] == true) list.SelectedItem = row;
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
                var d = new List<ColumnDefinition> { new() { Width = new GridLength(2.2, GridUnitType.Star) } };
                d.AddRange(cols.Select(_ => new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) }));
                return d;
            }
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
                var name = new StackPanel();
                name.Children.Add(new TextBlock { Text = Text(r, "symbol"), FontWeight = FontWeights.SemiBold });
                name.Children.Add(new TextBlock { Text = Text(r, "name"), FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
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
                var item = new ListViewItem { Content = g, HorizontalContentAlignment = HorizontalAlignment.Stretch, Tag = Text(r, "symbol") };
                ToolTipService.SetToolTip(item, Text(r, "chartHelp"));
                table.Items.Add(item);
            }
            if (table.Items.Count == 0) table.Items.Add(new ListViewItem { Content = new TextBlock { Text = W("emptyBody"), Foreground = Secondary }, IsEnabled = false });
        }

        // A button that asks first, in a flyout.
        Button Asks(string label, string question, string yes, string op)
        {
            var fly = new Flyout();
            var go = new Button { Content = yes, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            go.Click += (_, _) => { fly.Hide(); Act(op); };
            fly.Content = new StackPanel { Spacing = 8, Children = { new TextBlock { Text = question, TextWrapping = TextWrapping.Wrap, MaxWidth = 260 }, go } };
            return new Button { Content = label, Flyout = fly };
        }

        void RenderForm()
        {
            form.Children.Clear();
            if (last["editor"] is not JsonNode ed) return;
            var isSaved = (bool?)last["saved"] == true;

            var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            var nameBox = new TextBox { Header = W("name"), Text = Text(last, "name"), PlaceholderText = Text(last, "title"), Width = 200 };
            nameBox.TextChanged += (_, _) => Act("name", new JsonObject { ["name"] = nameBox.Text });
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
            Choice(W("universe"), "universes", "universe", 180, W("universeHelp"));
            // The bars the moving-average, RSI, ADR and ATR filters are worked out on.
            Choice(W("technicalsOn"), "timeframes", "timeframe", 110, W("technicalsHelp"));
            Choice(W("sortBy"), "sorts", "sort", 180);
            var dir = new ComboBox { Header = W("order"), Items = { W("highest"), W("lowest") }, SelectedIndex = (bool?)ed["desc"] == false ? 1 : 0 };
            dir.SelectionChanged += (_, _) => { if ((dir.SelectedIndex == 0) != ((bool?)last["editor"]?["desc"] ?? true)) Act("set", new JsonObject { ["desc"] = dir.SelectedIndex == 0 }); };
            top.Children.Add(dir);
            form.Children.Add(top);

            var filters = Arr(ed["filters"]);
            if (filters.Count == 0) form.Children.Add(new TextBlock { Text = W("noFilters"), FontSize = 12, Foreground = Secondary });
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
                    TextBox Bound(string key)
                    {
                        var box = new TextBox { Text = Text(f, key), PlaceholderText = Text(f, key + "Label"), Width = 150 };
                        ToolTipService.SetToolTip(box, W(key + "Help"));
                        box.TextChanged += (_, _) => Act(key, new JsonObject { ["i"] = i, ["v"] = box.Text });
                        box.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Act("run"); } };
                        return box;
                    }
                    value = new StackPanel
                    {
                        Orientation = Orientation.Horizontal, Spacing = 6,
                        Children = { Bound("min"), new TextBlock { Text = W("to"), VerticalAlignment = VerticalAlignment.Center, Foreground = Secondary }, Bound("max") },
                    };
                }
                Grid.SetColumn(value, 1);
                row.Children.Add(value);
                var rm = new Button { Content = new FontIcon { Glyph = "\uE711", FontSize = 11 } };
                ToolTipService.SetToolTip(rm, W("removeFilter"));
                rm.Click += (_, _) => Act("removeFilter", new JsonObject { ["i"] = i });
                Grid.SetColumn(rm, 2);
                row.Children.Add(rm);
                form.Children.Add(row);
            }

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 4, 0, 0) };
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
            actions.Children.Add(new DropDownButton { Content = W("addFilter"), Flyout = addMenu });
            var run = new Button { Content = W("runShort"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            run.Click += (_, _) => Act("run");
            actions.Children.Add(run);
            var save = new Button { Content = isSaved ? W("save") : W("saveNew") };
            ToolTipService.SetToolTip(save, isSaved ? W("saveHelp") : W("saveAsHelp"));
            save.Click += (_, _) => Act("save");
            actions.Children.Add(save);
            if (isSaved) actions.Children.Add(Asks(W("delete"), Text(last, "deleteTitle"), W("deleteButton"), "delete"));
            if ((bool?)last["canReset"] == true)
            {
                var reset = Asks(W("reset"), W("resetTitle") + " " + W("resetBody"), W("resetButton"), "reset");
                ToolTipService.SetToolTip(reset, W("resetHelp"));
                actions.Children.Add(reset);
            }
            form.Children.Add(actions);
        }

        list.SelectionChanged += (_, _) =>
        {
            if (!syncing && list.SelectedItem is StackPanel { Tag: string id }) Act("pick", new JsonObject { ["id"] = id });
        };
        newBtn.Click += (_, _) => Act("new");
        table.SelectionChanged += (_, _) =>
        {
            if (table.SelectedItem is ListViewItem { Tag: string sym }) { charted = sym; dlg.Hide(); }
        };

        Act("open", new JsonObject { ["name"] = open ?? Environment.GetEnvironmentVariable("CHARTIZER_SCREENER"), ["demo"] = demo });
        await dlg.ShowAsync();
        syncing = true;
        Call(new { fn = "screenerDo", desk = windowId, op = "close" });
        if (charted != null) Load(charted, null);
    }
}
