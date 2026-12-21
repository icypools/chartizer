using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The stock screener (the core's screener.rs): saved and built-in screens on the left, the open screen's
/// universe, filters and sort, and its matches. A match charts on a click; the matches go to a watchlist. The saved
/// screens are prefs.json's "screener.screens" (screenerEdit), which AI control's screen tools write too; a run is
/// the core's screenerRun (Yahoo's screener and quotes), off the UI thread.
/// Debug hook: CHARTIZER_POPUP=screener, with CHARTIZER_SCREENER=&lt;screen name&gt; for the screen to open.</summary>
public sealed partial class MainWindow
{
    private void Screener_Click(object sender, RoutedEventArgs e) => _ = OpenScreener();

    private async Task OpenScreener(string? open = null)
    {
        JsonObject? Call(JsonObject o) => JsonNode.Parse(Native.Call(o.ToJsonString())) as JsonObject;
        JsonObject Catalog() => Call(new JsonObject { ["fn"] = "screener", ["prefs"] = FlagPrefsText(), ["watchlists"] = new JsonArray(ListNames.Select(l => (JsonNode?)JsonValue.Create(l.Name)).ToArray()) }) ?? new JsonObject();

        var cat = Catalog();
        // The screener's words from the core (screener.rs WORDS), {name}, {n} and {m} filled in.
        string W(string k, string name = "", int n = 0, int m = 0) =>
            ((string?)cat["words"]?[k] ?? k).Replace("{name}", name).Replace("{n}", n.ToString()).Replace("{m}", m.ToString());
        JsonArray Arr(JsonNode? n) => n as JsonArray ?? new JsonArray();
        var fields = Arr(cat["fields"]).Select(f => f!.AsObject()).ToList();
        JsonObject? Field(string? id) => fields.FirstOrDefault(f => (string?)f["id"] == id);
        IEnumerable<JsonObject> Screens() => Arr(cat["saved"]).Concat(Arr(cat["builtin"])).Select(s => s!.AsObject());

        // The screen being edited: {id?, name, builtin, universe, sort, desc, filters: [{field, min, max, values}]}
        // (min and max as typed: "1.5B", "20").
        JsonObject Draft(JsonObject s) => new()
        {
            ["id"] = (string?)s["id"], ["name"] = (string?)s["name"] ?? "", ["builtin"] = (bool?)s["builtin"] ?? false,
            ["universe"] = (string?)s["universe"] ?? "us_stocks", ["timeframe"] = (string?)s["timeframe"] ?? "1d", ["sort"] = (string?)s["sort"], ["desc"] = (bool?)s["desc"] ?? true,
            ["filters"] = new JsonArray(Arr(s["filters"]).Select(f => (JsonNode?)new JsonObject
            {
                ["field"] = (string?)f!["field"], ["min"] = (string?)f["minText"] ?? "", ["max"] = (string?)f["maxText"] ?? "",
                ["values"] = f["values"]?.DeepClone() ?? new JsonArray(),
            }).ToArray()),
        };
        JsonObject NewDraft() => new() { ["name"] = W("newScreen"), ["builtin"] = false, ["universe"] = "us_stocks", ["timeframe"] = "1d", ["desc"] = true, ["filters"] = new JsonArray() };
        // What the core takes: empty bounds left out.
        JsonObject ScreenJson(JsonObject d)
        {
            var o = new JsonObject { ["name"] = (string?)d["name"], ["universe"] = (string?)d["universe"], ["timeframe"] = (string?)d["timeframe"] ?? "1d", ["desc"] = (bool?)d["desc"] ?? true };
            if ((string?)d["id"] is { Length: > 0 } id && (bool?)d["builtin"] != true) o["id"] = id;
            if ((string?)d["sort"] is { Length: > 0 } sort) o["sort"] = sort;
            var fs = new JsonArray();
            foreach (var f in Arr(d["filters"]))
            {
                var x = new JsonObject { ["field"] = (string?)f!["field"] };
                if (((string?)f["min"])?.Trim() is { Length: > 0 } mn) x["min"] = mn;
                if (((string?)f["max"])?.Trim() is { Length: > 0 } mx) x["max"] = mx;
                if (Arr(f["values"]).Count > 0) x["values"] = f["values"]!.DeepClone();
                fs.Add(x);
            }
            o["filters"] = fs;
            return o;
        }

        var want = open ?? Environment.GetEnvironmentVariable("CHARTIZER_SCREENER");
        var first = Screens().FirstOrDefault(x => string.Equals((string?)x["name"], want, StringComparison.OrdinalIgnoreCase)) ?? Screens().FirstOrDefault();
        var draft = first != null ? Draft(first) : NewDraft();
        JsonObject? results = null;
        string message = "";
        bool running = false, syncing = false;
        int runId = 0;
        string? charted = null;

        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, Width = 230 };
        var form = new StackPanel { Spacing = 8 };
        var status = new TextBlock { FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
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
        Grid.SetRow(status, 1); right.Children.Add(status);
        Grid.SetRow(header, 2); right.Children.Add(header);
        Grid.SetRow(table, 3); right.Children.Add(table);
        Grid.SetColumn(right, 1);
        host.Children.Add(right);
        var dlg = new ContentDialog { Title = W("screener"), Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 1180.0;
        dlg.Resources["ContentDialogMaxHeight"] = 860.0;

        void RenderSide()
        {
            syncing = true;
            list.Items.Clear();
            void Group(string title, JsonArray screens)
            {
                if (screens.Count == 0) return;
                list.Items.Add(new ListViewItem { Content = new TextBlock { Text = title, FontSize = 11, Foreground = Secondary }, IsEnabled = false, MinHeight = 28 });
                foreach (var s in screens)
                {
                    var row = new StackPanel { Tag = s!.AsObject(), Padding = new Thickness(0, 4, 0, 4) };
                    row.Children.Add(new TextBlock { Text = (string?)s["name"] ?? "", FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
                    row.Children.Add(new TextBlock { Text = (string?)s["summary"] ?? "", FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
                    list.Items.Add(row);
                    if ((string?)s["id"] is { } sid && sid == (string?)draft["id"]) list.SelectedItem = row;
                }
            }
            Group(W("myScreens"), Arr(cat["saved"]));
            Group(W("builtIn"), Arr(cat["builtin"]));
            syncing = false;
        }

        void RenderResults()
        {
            header.Children.Clear();
            header.ColumnDefinitions.Clear();
            table.Items.Clear();
            if (running) { status.Text = W("screening"); return; }
            if (message.Length > 0) { status.Text = message; return; }
            if (results == null) { status.Text = W("idle"); return; }
            var cols = Arr(results["columns"]);
            var rows = Arr(results["rows"]);
            var notes = string.Join("  ", Arr(results["notes"]).Select(n => (string?)n));
            var matched = (int?)results["matched"] ?? rows.Count;
            status.Text = (rows.Count == 0 ? W("empty") + ". " + W("emptyBody") : matched > rows.Count ? W("matchesOf", n: rows.Count, m: matched) : rows.Count == 1 ? W("match") : W("matches", n: rows.Count)) + (notes.Length > 0 ? "  " + notes : "");
            ColumnDefinition[] Defs()
            {
                var d = new List<ColumnDefinition> { new() { Width = new GridLength(2.2, GridUnitType.Star) } };
                d.AddRange(cols.Select(_ => new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) }));
                return d.ToArray();
            }
            foreach (var d in Defs()) header.ColumnDefinitions.Add(d);
            header.Children.Add(new TextBlock { Text = W("symbol"), FontSize = 11, Foreground = Secondary });
            for (int c = 0; c < cols.Count; c++)
            {
                var id = (string?)cols[c]!["id"];
                var sorted = id == (string?)results["sort"];
                var h = new HyperlinkButton
                {
                    Content = new TextBlock { Text = ((string?)cols[c]!["label"] ?? "") + (sorted ? ((bool?)results["desc"] == true ? " ↓" : " ↑") : ""), FontSize = 11, Foreground = Secondary },
                    HorizontalAlignment = HorizontalAlignment.Right, Padding = new Thickness(0),
                };
                ToolTipService.SetToolTip(h, $"Sort by {(string?)cols[c]!["title"]}");
                h.Click += (_, _) =>
                {
                    if ((string?)draft["sort"] == id) draft["desc"] = !((bool?)draft["desc"] ?? true);
                    else { draft["sort"] = id; draft["desc"] = true; }
                    RenderForm();
                    Run();
                };
                Grid.SetColumn(h, c + 1);
                header.Children.Add(h);
            }
            foreach (var r in rows)
            {
                var g = new Grid { ColumnSpacing = 8, Tag = (string?)r!["symbol"] };
                foreach (var d in Defs()) g.ColumnDefinitions.Add(d);
                var name = new StackPanel();
                name.Children.Add(new TextBlock { Text = (string?)r["symbol"] ?? "", FontWeight = FontWeights.SemiBold });
                name.Children.Add(new TextBlock { Text = (string?)r["name"] ?? "", FontSize = 11, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis });
                g.Children.Add(name);
                var cells = Arr(r["cells"]);
                var tones = Arr(r["tones"]);
                for (int c = 0; c < cells.Count; c++)
                {
                    var tone = c < tones.Count ? (int?)tones[c] ?? 0 : 0;
                    var t = new TextBlock { Text = (string?)cells[c] ?? "", HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
                    if (tone != 0) t.Foreground = HexBrush(tone > 0 ? "#089981" : "#F23645");
                    Grid.SetColumn(t, c + 1);
                    g.Children.Add(t);
                }
                table.Items.Add(new ListViewItem { Content = g, HorizontalContentAlignment = HorizontalAlignment.Stretch, Tag = (string?)r["symbol"] });
            }
        }

        void Run()
        {
            var screen = ScreenJson(draft);
            var req = new JsonObject { ["fn"] = "screenerRun", ["screen"] = screen, ["limit"] = 200, ["demo"] = demo };
            if (((string?)draft["universe"] ?? "").StartsWith("watchlist:", StringComparison.OrdinalIgnoreCase))
            {
                var name = ((string)draft["universe"]!)["watchlist:".Length..].Trim();
                var syms = new JsonArray();
                try
                {
                    foreach (var l in Arr(JsonNode.Parse(watchlistJson)?["watchlists"]))
                        if (string.Equals((string?)l?["name"], name, StringComparison.OrdinalIgnoreCase))
                            foreach (var s in Arr(l?["symbols"])) syms.Add((string?)s);
                }
                catch (System.Text.Json.JsonException) { }
                req["symbols"] = syms;
            }
            var id = ++runId;
            running = true;
            message = "";
            RenderResults();
            var text = req.ToJsonString();
            _ = Ci.Run(() => Native.Call(text)).ContinueWith(t => DispatcherQueue.TryEnqueue(() =>
            {
                if (id != runId) return;
                running = false;
                JsonObject? r = null;
                try { r = t.IsCompletedSuccessfully ? JsonNode.Parse(t.Result) as JsonObject : null; }
                catch (System.Text.Json.JsonException) { }
                if (r?["rows"] is JsonArray) results = r;
                else message = (string?)r?["error"] ?? "The screen couldn't be run. Check the connection and try again.";
                RenderResults();
            }));
        }

        // One edit of the saved screens; the core's message when it is refused.
        string? EditScreens(JsonObject op)
        {
            var r = Call(new JsonObject { ["fn"] = "screenerEdit", ["prefs"] = FlagPrefsText(), ["op"] = op });
            if ((string?)r?["prefs"] is not { } text) return (string?)r?["error"] ?? "Couldn't save the screen";
            Directory.CreateDirectory(ConfigDir);
            WriteUser(PrefsPath, text);
            cat = Catalog();
            return null;
        }
        void Saved(string? error, string name)
        {
            if (error != null) { message = error; RenderResults(); return; }
            if (Arr(cat["saved"]).Select(x => x!.AsObject()).FirstOrDefault(x => string.Equals((string?)x["name"], name, StringComparison.OrdinalIgnoreCase)) is { } now) draft = Draft(now);
            RenderSide();
            RenderForm();
        }

        void AddMatches(string? listId)
        {
            var syms = Arr(results?["symbols"]).Select(s => (string?)s ?? "").Where(s => s.Length > 0).ToList();
            if (syms.Count == 0) return;
            var id = listId;
            if (id == null)
            {
                var taken = ListNames.Select(l => l.Name.ToLowerInvariant()).ToHashSet();
                var baseName = ((string?)draft["name"])?.Trim() is { Length: > 0 } n ? n : W("listName");
                var name = baseName;
                for (int k = 2; taken.Contains(name.ToLowerInvariant()); k++) name = $"{baseName} {k}";
                id = Native.NewId();
                Edit(Op("newList", ("name", name), ("id", id)));
            }
            var have = new HashSet<string>();
            try
            {
                foreach (var l in Arr(JsonNode.Parse(watchlistJson)?["watchlists"]))
                    if ((string?)l?["id"] == id) foreach (var s in Arr(l?["symbols"])) have.Add((string?)s ?? "");
            }
            catch (System.Text.Json.JsonException) { }
            int added = 0;
            foreach (var s in syms.Where(x => !have.Contains(x)))
            {
                var next = Native.WatchlistApply(watchlistJson, Op("add", ("symbol", s), ("list", id)).ToJsonString());
                if (next != null) { watchlistJson = next; added++; }
            }
            Edit(Op("select", ("id", id)));
            var listName = ListNames.FirstOrDefault(l => l.Id == id).Name ?? "";
            status.Text = added == 0 ? W("allThere", listName) : W("added", listName, added);
        }

        void RenderForm()
        {
            form.Children.Clear();
            var builtin = (bool?)draft["builtin"] == true;
            var isSaved = !builtin && (string?)draft["id"] is { Length: > 0 };

            var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            var nameBox = new TextBox { Header = W("name"), Text = (string?)draft["name"] ?? "", Width = 200 };
            nameBox.TextChanged += (_, _) => draft["name"] = nameBox.Text;
            top.Children.Add(nameBox);
            // The fields' names follow the screen's timeframe ("50-week average" on a weekly screen).
            var tfId = (string?)draft["timeframe"] ?? "1d";
            string Label(JsonNode? f) => (string?)f?["labels"]?[tfId] ?? (string?)f?["label"] ?? "";
            var universes = Arr(cat["universes"]).Select(u => ((string)u!["id"]!, (string)u["label"]!)).ToList();
            var uni = new ComboBox { Header = W("universe"), MinWidth = 180 };
            foreach (var u in universes) uni.Items.Add(u.Item2);
            uni.SelectedIndex = Math.Max(0, universes.FindIndex(u => string.Equals(u.Item1, (string?)draft["universe"], StringComparison.OrdinalIgnoreCase)));
            uni.SelectionChanged += (_, _) => { if (uni.SelectedIndex >= 0) draft["universe"] = universes[uni.SelectedIndex].Item1; };
            top.Children.Add(uni);
            // The bars the moving-average, RSI, ADR and ATR filters are worked out on.
            var frames = Arr(cat["timeframes"]).Select(t => ((string)t!["id"]!, (string)t["label"]!)).ToArray();
            var frame = new ComboBox { Header = W("technicalsOn"), MinWidth = 110 };
            foreach (var t in frames) frame.Items.Add(t.Item2);
            frame.SelectedIndex = Math.Max(0, Array.FindIndex(frames, t => t.Item1 == ((string?)draft["timeframe"] ?? "1d")));
            frame.SelectionChanged += (_, _) => { if (frame.SelectedIndex >= 0) { draft["timeframe"] = frames[frame.SelectedIndex].Item1; RenderForm(); } };
            ToolTipService.SetToolTip(frame, W("technicalsHelp"));
            top.Children.Add(frame);
            var sortable = fields.Where(f => (bool?)f["sortable"] == true).ToList();
            var sort = new ComboBox { Header = W("sortBy"), MinWidth = 180 };
            foreach (var f in sortable) sort.Items.Add(Label(f));
            sort.SelectedIndex = sortable.FindIndex(f => (string?)f["id"] == (string?)draft["sort"]);
            sort.SelectionChanged += (_, _) => { if (sort.SelectedIndex >= 0) draft["sort"] = (string?)sortable[sort.SelectedIndex]["id"]; };
            top.Children.Add(sort);
            var dir = new ComboBox { Header = W("order"), Items = { W("highest"), W("lowest") }, SelectedIndex = (bool?)draft["desc"] == false ? 1 : 0 };
            dir.SelectionChanged += (_, _) => draft["desc"] = dir.SelectedIndex == 0;
            top.Children.Add(dir);
            form.Children.Add(top);

            var filters = Arr(draft["filters"]);
            if (filters.Count == 0) form.Children.Add(new TextBlock { Text = W("noFilters"), FontSize = 12, Foreground = Secondary });
            for (int i = 0; i < filters.Count; i++)
            {
                var f = filters[i]!.AsObject();
                var fd = Field((string?)f["field"]);
                var row = new Grid { ColumnSpacing = 8 };
                foreach (var w in new[] { new GridLength(190), new GridLength(1, GridUnitType.Star), GridLength.Auto })
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
                row.Children.Add(new TextBlock { Text = fd != null ? Label(fd) : (string?)f["field"] ?? "", VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
                FrameworkElement value;
                if ((string?)fd?["unit"] == "choice")
                {
                    var pick = new DropDownButton { HorizontalAlignment = HorizontalAlignment.Stretch };
                    void SetPickLabel() => pick.Content = Arr(f["values"]).Count == 0 ? W("choose") : string.Join(", ", Arr(f["values"]).Select(v => (string?)v));
                    SetPickLabel();
                    var menu = new MenuFlyout();
                    foreach (var c in Arr(fd?["choices"]))
                    {
                        var choice = (string)c!;
                        var item = new ToggleMenuFlyoutItem { Text = choice, IsChecked = Arr(f["values"]).Any(v => (string?)v == choice) };
                        item.Click += (_, _) =>
                        {
                            var vals = Arr(f["values"]).Select(v => (string?)v ?? "").Where(v => v != choice).ToList();
                            if (item.IsChecked) vals.Add(choice);
                            f["values"] = new JsonArray(vals.Select(v => (JsonNode?)JsonValue.Create(v)).ToArray());
                            SetPickLabel();
                        };
                        menu.Items.Add(item);
                    }
                    pick.Flyout = menu;
                    value = pick;
                }
                else
                {
                    var unit = (string?)fd?["unit"] switch { "percent" => "%", "amount" => "e.g. 1.5B", "price" => "price", _ => "" };
                    var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
                    var mn = new TextBox { Text = (string?)f["min"] ?? "", PlaceholderText = unit.Length > 0 ? $"{W("min")} ({unit})" : W("min"), Width = 150 };
                    var mx = new TextBox { Text = (string?)f["max"] ?? "", PlaceholderText = unit.Length > 0 ? $"{W("max")} ({unit})" : W("max"), Width = 150 };
                    mn.TextChanged += (_, _) => f["min"] = mn.Text;
                    mx.TextChanged += (_, _) => f["max"] = mx.Text;
                    void OnKey(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e) { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Run(); } }
                    mn.KeyDown += OnKey;
                    mx.KeyDown += OnKey;
                    sp.Children.Add(mn);
                    sp.Children.Add(new TextBlock { Text = W("to"), VerticalAlignment = VerticalAlignment.Center, Foreground = Secondary });
                    sp.Children.Add(mx);
                    value = sp;
                }
                Grid.SetColumn(value, 1);
                row.Children.Add(value);
                var rm = new Button { Content = new FontIcon { Glyph = "\uE711", FontSize = 11 } };
                ToolTipService.SetToolTip(rm, W("removeFilter"));
                int idx = i;
                rm.Click += (_, _) => { Arr(draft["filters"]).RemoveAt(idx); RenderForm(); };
                Grid.SetColumn(rm, 2);
                row.Children.Add(rm);
                form.Children.Add(row);
            }

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 4, 0, 0) };
            var addMenu = new MenuFlyout();
            var used = filters.Select(f => (string?)f!["field"]).ToHashSet();
            foreach (var g in Arr(cat["groups"]))
            {
                var sub = new MenuFlyoutSubItem { Text = (string?)g ?? "" };
                foreach (var f in fields.Where(x => (string?)x["group"] == (string?)g && !used.Contains((string?)x["id"])))
                {
                    var fid = (string?)f["id"];
                    var item = new MenuFlyoutItem { Text = Label(f) };
                    item.Click += (_, _) =>
                    {
                        Arr(draft["filters"]).Add(new JsonObject { ["field"] = fid, ["min"] = "", ["max"] = "", ["values"] = new JsonArray() });
                        RenderForm();
                    };
                    sub.Items.Add(item);
                }
                if (sub.Items.Count > 0) addMenu.Items.Add(sub);
            }
            actions.Children.Add(new DropDownButton { Content = W("addFilter"), Flyout = addMenu });
            var run = new Button { Content = W("runShort"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            run.Click += (_, _) => Run();
            actions.Children.Add(run);
            var save = new Button { Content = isSaved ? W("save") : W("saveNew") };
            ToolTipService.SetToolTip(save, isSaved ? W("saveHelp") : W("saveAsHelp"));
            save.Click += (_, _) =>
            {
                var screen = ScreenJson(draft);
                var name = ((string?)draft["name"] ?? "").Trim();
                // A built-in screen saved as yours keeps the built-in one apart.
                if (builtin && Arr(cat["builtin"]).Any(x => string.Equals((string?)x!["name"], name, StringComparison.OrdinalIgnoreCase))) name = W("copyName", name);
                screen["name"] = name;
                Saved(EditScreens(new JsonObject { ["op"] = "save", ["screen"] = screen }), name);
            };
            actions.Children.Add(save);
            if (isSaved)
            {
                var del = new Button { Content = W("delete") };
                var delFly = new Flyout();
                var delPanel = new StackPanel { Spacing = 8 };
                delPanel.Children.Add(new TextBlock { Text = W("deleteTitle", (string?)draft["name"] ?? ""), TextWrapping = TextWrapping.Wrap, MaxWidth = 260 });
                var delYes = new Button { Content = W("deleteButton"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
                delYes.Click += (_, _) =>
                {
                    delFly.Hide();
                    var err = EditScreens(new JsonObject { ["op"] = "delete", ["id"] = (string?)draft["id"] });
                    if (err != null) { message = err; RenderResults(); return; }
                    draft = Screens().FirstOrDefault() is { } next ? Draft(next) : NewDraft();
                    results = null;
                    RenderSide(); RenderForm(); RenderResults();
                };
                delPanel.Children.Add(delYes);
                delFly.Content = delPanel;
                del.Flyout = delFly;
                actions.Children.Add(del);
            }
            var toList = new MenuFlyout();
            var fresh = new MenuFlyoutItem { Text = W("newWatchlist", ((string?)draft["name"])?.Trim() is { Length: > 0 } dn ? dn : W("listName")) };
            fresh.Click += (_, _) => AddMatches(null);
            toList.Items.Add(fresh);
            toList.Items.Add(new MenuFlyoutSeparator());
            foreach (var l in ListNames.Where(x => !string.Equals(x.Name, "Portfolios", StringComparison.OrdinalIgnoreCase)))
            {
                var item = new MenuFlyoutItem { Text = l.Name };
                var lid = l.Id;
                item.Click += (_, _) => AddMatches(lid);
                toList.Items.Add(item);
            }
            actions.Children.Add(new DropDownButton { Content = W("addToWatchlist"), Flyout = toList });
            if (Arr(cat["saved"]).Count > 0)
            {
                var reset = new Button { Content = W("reset") };
                ToolTipService.SetToolTip(reset, W("resetHelp"));
                var fly = new Flyout();
                var p = new StackPanel { Spacing = 8 };
                p.Children.Add(new TextBlock { Text = W("resetTitle") + " " + W("resetBody"), TextWrapping = TextWrapping.Wrap, MaxWidth = 260 });
                var yes = new Button { Content = W("resetButton"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
                yes.Click += (_, _) =>
                {
                    fly.Hide();
                    var err = EditScreens(new JsonObject { ["op"] = "reset" });
                    if (err != null) { message = err; RenderResults(); return; }
                    if ((bool?)draft["builtin"] != true) draft = Screens().FirstOrDefault() is { } next ? Draft(next) : NewDraft();
                    RenderSide(); RenderForm();
                };
                p.Children.Add(yes);
                fly.Content = p;
                reset.Flyout = fly;
                actions.Children.Add(reset);
            }
            form.Children.Add(actions);
        }

        list.SelectionChanged += (_, _) =>
        {
            if (syncing || list.SelectedItem is not StackPanel sp || sp.Tag is not JsonObject s) return;
            draft = Draft(s);
            results = null;
            RenderForm();
            Run();
        };
        newBtn.Click += (_, _) => { draft = NewDraft(); results = null; message = ""; syncing = true; list.SelectedItem = null; syncing = false; RenderForm(); RenderResults(); };
        table.SelectionChanged += (_, _) =>
        {
            if (table.SelectedItem is ListViewItem it && it.Tag is string sym) { charted = sym; dlg.Hide(); }
        };

        RenderSide();
        RenderForm();
        Run();
        await dlg.ShowAsync();
        runId++;
        if (charted != null) Load(charted, null);
    }
}
