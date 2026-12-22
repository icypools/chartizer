using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Options dialog (OptionsView): the chain for one expiry (calls | strike | puts, ITM shading, the spot
/// line, the ATM strike) and a strategy builder (presets; click a bid to sell, an ask to buy; the payoff chart at expiry
/// and on a date, IV change, stats). Its state, its words and every step are the core's (options_desk.rs): the dialog
/// sends what was done and draws the answer.</summary>
public sealed partial class MainWindow
{
    private void Options_Click(object sender, RoutedEventArgs e) => _ = OpenOptions();

    /// <summary>Shows in the open Options dialog what changed outside it (AI control, undo, sync).</summary>
    private Action? refreshOptions;

    private static JsonNode? optionWords;

    /// <summary>The files the core reads the dialog's settings and the saved strategies from.</summary>
    private static JsonObject OptionFiles() => new() { ["prefs"] = PrefsText(), ["strategies"] = ReadUser(StrategiesPath) ?? "" };

    /// <summary>Opens the dialog on the chart's symbol (or another); `builder`: on the strategy AI control built.</summary>
    private async Task OpenOptions(string? preset = null, bool builder = false, string? forSymbol = null)
    {
        var symbol = forSymbol ?? Native.Symbol(chart);
        optionWords ??= Call(new { fn = "optionsWords" });
        string W(string k) => (string?)optionWords?["words"]?[k] ?? k;
        JsonObject last = new();
        bool syncing = false, loading = false;
        string centered = "";
        var expiryTimes = new List<double>();

        var host = new Grid { Width = Math.Min(1180, Root.ActualWidth - 100), Height = Math.Min(700, Root.ActualHeight - 200) };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        StackPanel Title(string sym, out TextBlock label) => SwitcherTitle(sym, W("title"), out label, s => SwitchPanel(dlgRef!, s, x => OpenOptions(forSymbol: x)));
        var titleBar = Title(symbol, out var titleText);
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = MainWindow.W("close"), XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 1260.0;
        dlg.Resources["ContentDialogMaxHeight"] = 900.0;

        // Act, once everything it uses is there.
        Action<string, JsonObject?>? step = null;
        Button Glyph(string glyph, string tip, double size, string op, JsonObject? args = null)
        {
            var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = size }, Padding = new Thickness(7) };
            ToolTipService.SetToolTip(b, tip);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
            b.Click += (_, _) => step!(op, (JsonObject?)args?.DeepClone());
            return b;
        }
        DropDownButton Drop(string word, string hint, FlyoutBase flyout)
        {
            var b = new DropDownButton { Content = W(word), Flyout = flyout };
            ToolTipService.SetToolTip(b, W(hint));
            return b;
        }
        var expiryBox = new ComboBox { MinWidth = 180 };
        var subtitle = new TextBlock { Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center, FontSize = 12 };
        // The table: its titles stay above the rows, which scroll under them; both move sideways together.
        var chainHost = new ScrollViewer { HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollMode = ScrollMode.Disabled };
        var chainTitles = new Border();
        var chainRows = new ScrollViewer();
        Grid.SetRow(chainRows, 1);
        var chainTable = new Grid { RowDefinitions = { new RowDefinition { Height = GridLength.Auto }, new RowDefinition() }, Children = { chainTitles, chainRows } };
        var addLegMenu = new MenuFlyout();
        var addLeg = Drop("addLeg", "addLegHint", addLegMenu);
        var reloadButton = Glyph("\uE72C", W("reload"), 14, "reload");
        // ±N Strikes with − and +, or all of them, and the columns, above the table.
        var strikesLabel = new TextBlock { FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
        var fewer = Glyph("\uE738", W("fewer"), 11, "strikes", new JsonObject { ["d"] = -1 });
        var more = Glyph("\uE710", W("more"), 11, "strikes", new JsonObject { ["d"] = 1 });
        var allToggle = new ToggleButton { Content = W("allStrikes") };
        ToolTipService.SetToolTip(allToggle, W("allStrikesHint"));
        allToggle.Click += (_, _) => step!("allStrikes", new JsonObject { ["on"] = allToggle.IsChecked == true });
        var chainBar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Margin = new Thickness(0, 0, 0, 6) };
        var legs = new StackPanel { Spacing = 4 };
        // Its own fingers and drags: the panel around it doesn't scroll with them.
        var payoff = new OpsChart(260) { ManipulationMode = ManipulationModes.None };
        var zoomedNote = new TextBlock { Text = W("zoomedHint"), FontSize = 11, Foreground = Secondary };
        var daysSlider = new Slider { StepFrequency = 1 };
        var daysLabel = new TextBlock { FontSize = 12 };
        var ivSlider = new Slider { StepFrequency = 1 };
        var ivLabel = new TextBlock { FontSize = 12 };
        var stats = new Grid { ColumnSpacing = 16, RowSpacing = 6 };
        for (int i = 0; i < 3; i++) stats.ColumnDefinitions.Add(new ColumnDefinition());
        var note = new TextBlock { FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        var clear = new HyperlinkButton { Content = W("clear") };
        var saveButtonSlot = new ContentControl();
        var strategyPanel = new StackPanel { Spacing = 8 };
        var legsHead = new Grid();
        var name = new TextBlock { TextTrimming = TextTrimming.CharacterEllipsis, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center };
        legsHead.Children.Add(name);
        var legsActions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Right };
        legsActions.Children.Add(saveButtonSlot);
        legsActions.Children.Add(clear);
        legsHead.Children.Add(legsActions);
        var payoffPanel = new StackPanel { Spacing = 8 };
        foreach (var el in new UIElement[] { payoff, zoomedNote, daysLabel, daysSlider, ivLabel, ivSlider, stats, note }) payoffPanel.Children.Add(el);
        foreach (var el in new UIElement[] { legsHead, legs, payoffPanel }) strategyPanel.Children.Add(el);
        var emptyPanel = new TextBlock { Text = W("empty"), TextWrapping = TextWrapping.Wrap, Foreground = Secondary, Margin = new Thickness(0, 24, 0, 0) };
        var side = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch, Width = (double?)FilePref("options.strategyWidth") ?? 0 };
        // The chain or a price is on its way.
        var busy = new ProgressRing { Width = 16, Height = 16, MinWidth = 0, MinHeight = 0, IsActive = false };
        step = Act;

        // A step (options_desk.rs `act`) and its answer drawn; what must be fetched follows in the background.
        void Act(string op = "", JsonObject? args = null)
        {
            if (syncing) return;
            var req = args ?? new JsonObject();
            req["fn"] = "optionsDo";
            req["desk"] = windowId;
            req["op"] = op;
            req["have"] = (string?)last["table"];
            if (Call(req) is not JsonObject r) return;
            if (r["prefs"] is JsonObject prefs)
            {
                WriteKeys(prefs);
                if (prefs.ContainsKey("options.strategyWidth")) side.Width = (double?)FilePref("options.strategyWidth") ?? 0;
            }
            if ((string?)r["strategies"] is { } text)
            {
                Directory.CreateDirectory(ConfigDir);
                WriteUser(StrategiesPath, text);
            }
            if (r["was"] != null) NoteEdit();
            syncing = true;
            Show(r);
            syncing = false;
            if ((bool?)r["load"] == true) _ = LoadDesk();
            if ((string?)r["chartSymbol"] is { } s) ShowSymbol(s);
        }
        async Task LoadDesk()
        {
            if (loading) return;
            loading = true;
            var req = new JsonObject { ["fn"] = "optionsLoad", ["desk"] = windowId }.ToJsonString();
            await Ci.Run(() => Native.Call(req));
            loading = false;
            Act();
        }
        void ShowSymbol(string s)
        {
            if (s != symbol)
            {
                symbol = s;
                titleBar = Title(s, out titleText);
                titleText.Text = (string?)last["title"] ?? "";
                dlg.Title = titleBar;
            }
            if (Native.Symbol(chart) != s) Load(s, null);
        }

        // The table, the legs and the rest are drawn again only when they changed (a hover or a slider doesn't change
        // them), so a number being typed in and the scroll position stay.
        void Show(JsonObject r)
        {
            var old = last;
            last = r;
            titleText.Text = (string?)r["title"] ?? "";
            subtitle.Text = (string?)r["subtitle"] ?? "";
            busy.IsActive = (bool?)r["load"] == true;
            var set = r["settings"];
            strikesLabel.Text = (string?)set?["strikesText"] ?? "";
            fewer.IsEnabled = (bool?)set?["canFewer"] == true;
            more.IsEnabled = (bool?)set?["canMore"] == true;
            allToggle.IsChecked = (bool?)set?["allStrikes"] == true;
            expiryBox.Visibility = chainBar.Visibility = r["table"] == null ? Visibility.Collapsed : Visibility.Visible;
            if (r["chain"] is JsonNode c) ApplyChain(c);
            else if (r["table"] == null && ((string?)old["note"] != (string?)r["note"] || old["table"] != null))
                chainHost.Content = new TextBlock { Text = (string?)r["note"] ?? "", Foreground = Secondary, TextWrapping = TextWrapping.Wrap, MaxWidth = 420, Margin = new Thickness(0, 40, 0, 0), HorizontalAlignment = HorizontalAlignment.Center };
            if (r["strategy"] is JsonNode st && !JsonNode.DeepEquals(st, old["strategy"])) ApplyLegs(st);
            var pay = r["payoff"];
            side.Content = (bool?)r["empty"] == true ? emptyPanel : strategyPanel;
            // Legs without a price have no payoff.
            payoffPanel.Visibility = pay == null ? Visibility.Collapsed : Visibility.Visible;
            if (pay == null) return;
            zoomedNote.Visibility = (bool?)pay["zoomed"] == true ? Visibility.Visible : Visibility.Collapsed;
            payoff.Show((string?)pay["ops"] ?? "[]");
            daysSlider.Maximum = Math.Max(1, (double?)pay["maxDays"] ?? 1);
            daysSlider.Value = (double?)pay["days"] ?? 0;
            daysLabel.Text = $"{W("date")}  {(string?)pay["dateLabel"]}";
            ivSlider.Maximum = (double?)pay["ivRange"] ?? 1;
            ivSlider.Minimum = -ivSlider.Maximum;
            ivSlider.Value = (double?)pay["ivPercent"] ?? 0;
            ivLabel.Text = $"{W("ivChange")}  {(string?)pay["ivShiftText"]}";
            note.Text = (string?)pay["note"] ?? "";
            if (!JsonNode.DeepEquals(pay["rows"], old["payoff"]?["rows"]))
            {
                stats.Children.Clear();
                stats.RowDefinitions.Clear();
                var rows = pay["rows"]!.AsArray();
                for (int i = 0; i < rows.Count; i++)
                {
                    if (i % 3 == 0) stats.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                    var p = new StackPanel();
                    p.Children.Add(new TextBlock { Text = (string)rows[i]![0]!, FontSize = 11, Foreground = Secondary });
                    var value = new TextBlock { Text = (string)rows[i]![1]!, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap };
                    if ((string?)rows[i]![2] is { } color) value.Foreground = HexBrush(color);
                    p.Children.Add(value);
                    Grid.SetRow(p, i / 3); Grid.SetColumn(p, i % 3);
                    stats.Children.Add(p);
                }
            }
        }

        // The expiries and the chain table.
        void ApplyChain(JsonNode c)
        {
            var exps = c["expiries"]!.AsArray();
            expiryTimes = exps.Select(e => (double)e!["t"]!).ToList();
            expiryBox.Items.Clear();
            foreach (var e in exps) expiryBox.Items.Add((string)e!["text"]!);
            expiryBox.SelectedIndex = exps.Select((e, i) => (e, i)).FirstOrDefault(x => (bool?)x.e!["selected"] == true).i;
            (chainTitles.Child, chainRows.Content) = ChainGrid(c, W, Act, out var money);
            chainHost.Content = chainTable;
            // Another expiry (or all strikes) opens at the money.
            var key = c["center"]?.ToJsonString() ?? "";
            if (key == centered || money == null) return;
            centered = key;
            void Center()
            {
                if (money.XamlRoot == null) return;
                var y = money.TransformToVisual((UIElement)chainRows.Content).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
                chainRows.ChangeView(null, Math.Max(0, y - chainRows.ViewportHeight / 2), null, true);
            }
            money.Loaded += (_, _) => DispatcherQueue.TryEnqueue(Center);
        }

        // The strategy's name, and each leg: − quantity +, what it is, its strike and expiry (from what the chain
        // lists), then its price and IV to type in.
        void ApplyLegs(JsonNode v)
        {
            name.Text = (string?)v["title"] ?? "";
            addLegMenu.Items.Clear();
            foreach (var it in v["addLeg"]?.AsArray() ?? new JsonArray())
            {
                var id = (string)it![0]!;
                var item = new MenuFlyoutItem { Text = (string)it[1]! };
                item.Click += (_, _) => Act("add", new JsonObject { ["id"] = id });
                addLegMenu.Items.Add(item);
            }
            legs.Children.Clear();
            var legArr = v["legs"]?.AsArray() ?? new JsonArray();
            for (int i = 0; i < legArr.Count; i++)
            {
                var l = legArr[i]!;
                var idx = i;
                Button Small(string glyph, string tip, string op, JsonObject e)
                {
                    var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 12 }, Padding = new Thickness(6), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), VerticalAlignment = VerticalAlignment.Center };
                    ToolTipService.SetToolTip(b, tip);
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
                    b.Click += (_, _) => Act(op, (JsonObject)e.DeepClone());
                    return b;
                }
                var top = new Grid { ColumnSpacing = 4 };
                void Put(FrameworkElement e, bool grow = false)
                {
                    top.ColumnDefinitions.Add(new ColumnDefinition { Width = grow ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
                    Grid.SetColumn(e, top.ColumnDefinitions.Count - 1);
                    top.Children.Add(e);
                }
                Put(Small("\uE738", W("fewer"), "bump", new JsonObject { ["i"] = idx, ["d"] = -1 }));
                Put(new TextBlock { Text = (string)l["quantityText"]!, MinWidth = 28, TextAlignment = TextAlignment.Center, FontWeight = FontWeights.SemiBold, Foreground = HexBrush((string)l["quantityColor"]!), VerticalAlignment = VerticalAlignment.Center });
                Put(Small("\uE710", W("more"), "bump", new JsonObject { ["i"] = idx, ["d"] = 1 }));
                Put(new TextBlock { Text = (string)l["kindName"]!, VerticalAlignment = VerticalAlignment.Center }, grow: true);
                foreach (var (op, list, sel, tip) in new[] { ("strike", "strikes", "strikeIndex", W("strikeHint")), ("expiryOf", "expiries", "expiryIndex", W("expiryHint")) })
                {
                    var items = l[list]?.AsArray() ?? new JsonArray();
                    if (items.Count == 0)
                    {
                        // Without a chain a leg's expiry is only shown; shares have neither.
                        if (op == "expiryOf" && (bool?)l["option"] == true) Put(new TextBlock { Text = (string?)l["expiryLabel"] ?? "", Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center });
                        continue;
                    }
                    var cb = new ComboBox { MinWidth = 84, VerticalAlignment = VerticalAlignment.Center };
                    foreach (var it in items) cb.Items.Add((string)it![1]!);
                    var now = (int?)l[sel] ?? -1;
                    cb.SelectedIndex = now;
                    ToolTipService.SetToolTip(cb, tip);
                    cb.SelectionChanged += (_, _) =>
                    {
                        if (cb.SelectedIndex >= 0 && cb.SelectedIndex != now) Act(op, new JsonObject { ["i"] = idx, ["v"] = (double)items[cb.SelectedIndex]![0]! });
                    };
                    Put(cb);
                }
                Put(Small("\uE74D", W("removeLeg"), "remove", new JsonObject { ["i"] = idx }));
                var values = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                // Sent with Enter or on leaving the field; the core reads what was typed.
                void Field(string op, string text)
                {
                    var box = new TextBox { Text = text, Width = 90, TextAlignment = TextAlignment.Right };
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, W(op));
                    void Commit()
                    {
                        if (box.Text == text) return;
                        var typed = box.Text;
                        box.Text = text;
                        Act(op, new JsonObject { ["i"] = idx, ["v"] = typed });
                    }
                    box.LostFocus += (_, _) => Commit();
                    box.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Commit(); } };
                    values.Children.Add(new TextBlock { Text = W(op), FontSize = 12, Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center });
                    values.Children.Add(box);
                }
                Field("price", (string?)l["priceText"] ?? "");
                if ((bool?)l["option"] == true)
                {
                    Field("iv", (string?)l["ivText"] ?? "");
                    values.Children.Add(new TextBlock { Text = "%", FontSize = 12, Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center });
                }
                legs.Children.Add(new StackPanel { Spacing = 4, Padding = new Thickness(0, 4, 0, 8), Children = { top, values } });
            }
        }

        // SelectionChanged can come after Show is done: only another expiry than the one shown counts.
        expiryBox.SelectionChanged += (_, _) =>
        {
            if (expiryBox.SelectedIndex >= 0 && expiryBox.SelectedIndex < expiryTimes.Count) Act("expiry", new JsonObject { ["t"] = expiryTimes[expiryBox.SelectedIndex] });
        };
        daysSlider.ValueChanged += (_, e) => Act("days", new JsonObject { ["v"] = e.NewValue });
        ivSlider.ValueChanged += (_, e) => Act("ivShift", new JsonObject { ["v"] = e.NewValue });
        clear.Click += (_, _) => Act("clear");

        // The payoff chart's gestures go to the core as they come, as the main chart's do.
        payoff.SizeChanged += (_, e) => Act("", new JsonObject { ["w"] = e.NewSize.Width, ["h"] = e.NewSize.Height });
        payoff.PointerWheelChanged += (_, e) =>
        {
            var pt = e.GetCurrentPoint(payoff);
            var delta = pt.Properties.MouseWheelDelta / 120.0;
            var sideways = pt.Properties.IsHorizontalMouseWheel;
            Act("payoffWheel", new JsonObject { ["x"] = pt.Position.X, ["dx"] = sideways ? -delta : 0, ["dy"] = sideways ? 0 : delta, ["precise"] = false });
            e.Handled = true;
        };
        var held = false;
        JsonObject At(PointerRoutedEventArgs e) { var p = e.GetCurrentPoint(payoff).Position; return new() { ["x"] = p.X, ["y"] = p.Y }; }
        // Two fingers pinch it, around where they began.
        var touches = new Dictionary<uint, Windows.Foundation.Point>();
        (double X, double Spread)? pinched = null;
        double Apart()
        {
            var f = touches.Values.ToArray();
            return Math.Max(1, Math.Sqrt(Math.Pow(f[0].X - f[1].X, 2) + Math.Pow(f[0].Y - f[1].Y, 2)));
        }
        payoff.PointerPressed += (_, e) =>
        {
            held = payoff.CapturePointer(e.Pointer);
            if (e.Pointer.PointerDeviceType == Microsoft.UI.Input.PointerDeviceType.Touch) touches[e.Pointer.PointerId] = e.GetCurrentPoint(payoff).Position;
            if (touches.Count == 2) pinched = ((touches.Values.First().X + touches.Values.Last().X) / 2, Apart());
            else if (touches.Count < 2) Act("payoffDown", At(e));
        };
        payoff.PointerMoved += (_, e) =>
        {
            if (touches.ContainsKey(e.Pointer.PointerId)) touches[e.Pointer.PointerId] = e.GetCurrentPoint(payoff).Position;
            if (pinched is not { } p) Act(held ? "payoffDrag" : "hover", At(e));
            else if (touches.Count > 1) Act("payoffPinch", new JsonObject { ["m"] = Apart() / p.Spread, ["x"] = p.X });
        };
        void Lifted(PointerRoutedEventArgs e)
        {
            touches.Remove(e.Pointer.PointerId);
            if (!held || touches.Count > 0) return;
            held = false;
            Act(pinched != null ? "payoffPinchEnd" : "payoffUp");
            pinched = null;
        }
        payoff.PointerReleased += (_, e) => { payoff.ReleasePointerCapture(e.Pointer); Lifted(e); };
        payoff.PointerCaptureLost += (_, e) => Lifted(e);
        payoff.PointerExited += (_, _) => Act("hover", new JsonObject { ["x"] = null });
        payoff.DoubleTapped += (_, _) => Act("payoffReset");

        var presets = new MenuFlyout();
        foreach (var g in optionWords?["presets"]?.AsArray() ?? new JsonArray())
        {
            var sub = new MenuFlyoutSubItem { Text = (string)g!["group"]! };
            foreach (var p in g["presets"]!.AsArray())
            {
                var pname = (string)p!["name"]!;
                var item = new MenuFlyoutItem { Text = pname, KeyboardAcceleratorTextOverride = (string?)p["blurb"] ?? "" };
                item.Click += (_, _) => Act("preset", new JsonObject { ["name"] = pname });
                sub.Items.Add(item);
            }
            presets.Items.Add(sub);
        }

        // Saved strategies: load or delete; Save… keeps the one in the window under a name.
        void OnSaved(string op, JsonObject args) { args["strategies"] = ReadUser(StrategiesPath) ?? ""; Act(op, args); }
        var savedMenu = new MenuFlyout();
        savedMenu.Opening += (_, _) =>
        {
            savedMenu.Items.Clear();
            var list = last["saved"] as JsonArray ?? new JsonArray();
            if (list.Count == 0) savedMenu.Items.Add(new MenuFlyoutItem { Text = W("noSaved"), IsEnabled = false });
            foreach (var st in list)
            {
                var id = (string?)st!["id"];
                var sub = new MenuFlyoutSubItem { Text = (string?)st["label"] ?? "" };
                foreach (var op in new[] { "load", "delete" })
                {
                    var item = new MenuFlyoutItem { Text = W(op) };
                    item.Click += (_, _) => OnSaved(op, new JsonObject { ["id"] = id });
                    sub.Items.Add(item);
                }
                savedMenu.Items.Add(sub);
            }
        };
        var savedButton = Drop("saved", "savedHint", savedMenu);
        var saveName = new TextBox { Header = W("saveName"), Width = 220 };
        var saveOk = new Button { Content = W("saveOk"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var saveFlyout = new Flyout
        {
            Content = new StackPanel { Spacing = 8, Children = { saveName, new TextBlock { Text = W("saveNote"), FontSize = 11, Foreground = Secondary }, saveOk } },
        };
        saveFlyout.Opening += (_, _) => (saveName.Text, saveName.Description) = ((string?)last["strategy"]?["name"] ?? "", null);
        saveOk.Click += (_, _) =>
        {
            OnSaved("save", new JsonObject { ["name"] = saveName.Text });
            if ((string?)last["failed"] is { } why) saveName.Description = why; else saveFlyout.Hide();
        };
        saveButtonSlot.Content = new Button { Content = W("save"), Flyout = saveFlyout };

        // Columns (each side), greeks included; empty volume / open interest columns are hidden by the core.
        var colPanel = new StackPanel { Spacing = 2, MinWidth = 240 };
        void BuildColumns()
        {
            CheckBox Check(string title, JsonNode? on, string op, string? key = null)
            {
                var cb = new CheckBox { Content = title, IsChecked = (bool?)on == true, MinWidth = 0 };
                cb.Click += (_, _) => { Act(op, new JsonObject { ["key"] = key, ["on"] = cb.IsChecked == true }); BuildColumns(); };
                return cb;
            }
            var set = last["settings"];
            colPanel.Children.Clear();
            colPanel.Children.Add(new TextBlock { Text = W("columnsTitle"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 0, 0, 4) });
            foreach (var col in set?["columns"]?.AsArray() ?? new JsonArray())
            {
                var cb = Check((string)col!["title"]!, col["on"], "column", (string)col["key"]!);
                cb.IsEnabled = (bool?)col["enabled"] == true;
                colPanel.Children.Add(cb);
            }
            colPanel.Children.Add(new MenuFlyoutSeparator());
            var two = Check(W("twoSided"), set?["twoSided"], "twoSided");
            ToolTipService.SetToolTip(two, W("twoSidedHint"));
            colPanel.Children.Add(two);
            colPanel.Children.Add(new TextBlock { Text = W("emptyColumns"), FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap, MaxWidth = 260 });
            colPanel.Children.Add(new MenuFlyoutSeparator());
            var reset = new Button { Content = W("reset") };
            reset.Click += (_, _) => { Act("resetChain"); BuildColumns(); };
            colPanel.Children.Add(reset);
        }
        var colFlyout = new Flyout { Content = colPanel };
        colFlyout.Opening += (_, _) => BuildColumns();
        var columnsButton = Drop("columns", "columnsHint", colFlyout);
        foreach (var e in new FrameworkElement[] { strikesLabel, fewer, more, allToggle, columnsButton }) chainBar.Children.Add(e);

        var open = OptionFiles();
        open["symbol"] = symbol;
        open["builder"] = builder;
        open["demo"] = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 };
        open["preset"] = preset;
        open["dark"] = IsDark;
        // The payoff chart's size until it is laid out.
        open["w"] = side.Width;
        open["h"] = payoff.Height;
        Act("open", open);
        if (builder && (string?)last["symbol"] is { Length: > 0 } built) ShowSymbol(built);
        refreshOptions = () => Act("", OptionFiles());
        void Themed(FrameworkElement s, object e) => Act("", new JsonObject { ["dark"] = IsDark });
        Root.ActualThemeChanged += Themed;
        dlg.Closed += (_, _) =>
        {
            Root.ActualThemeChanged -= Themed;
            Act("close", OptionFiles());
            refreshOptions = null;
        };

        var shown = dlg.ShowAsync();
        while (loading) await Task.Delay(30);
        host.Children.Clear();
        var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        top.Children.Add(expiryBox);
        top.Children.Add(Drop("strategies", "strategiesHint", presets));
        top.Children.Add(addLeg);
        top.Children.Add(savedButton);
        top.Children.Add(reloadButton);
        top.Children.Add(subtitle);
        top.Children.Add(busy);
        var body = new Grid { ColumnSpacing = 4, RowSpacing = 10 };
        body.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        body.RowDefinitions.Add(new RowDefinition());
        body.ColumnDefinitions.Add(new ColumnDefinition());
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumnSpan(top, 3);
        body.Children.Add(top);
        var chainSide = new Grid();
        chainSide.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        chainSide.RowDefinitions.Add(new RowDefinition());
        chainSide.Children.Add(chainBar);
        Grid.SetRow(chainHost, 1);
        chainSide.Children.Add(chainHost);
        Grid.SetRow(chainSide, 1);
        body.Children.Add(chainSide);
        var sideScroll = new ScrollViewer { Content = side };
        Grid.SetRow(sideScroll, 1); Grid.SetColumn(sideScroll, 2);
        body.Children.Add(sideScroll);
        // The line between them: drag it to give either more room. Saved as the Mac's.
        var divider = new SideDivider();
        ToolTipService.SetToolTip(divider, W("resizeHint"));
        double? grabbed = null;
        double Limit(string key, double none) => (double?)last["settings"]?[key] ?? none;
        divider.PointerPressed += (_, e) => { if (divider.CapturePointer(e.Pointer)) grabbed = side.Width + e.GetCurrentPoint(body).Position.X; };
        divider.PointerMoved += (_, e) =>
        {
            if (grabbed is not { } from) return;
            var most = Math.Min(Limit("strategyWidthMax", body.ActualWidth), body.ActualWidth - divider.ActualWidth);
            side.Width = Math.Clamp(from - e.GetCurrentPoint(body).Position.X, Math.Min(Limit("strategyWidthMin", 0), most), most);
        };
        divider.PointerReleased += (_, e) => divider.ReleasePointerCapture(e.Pointer);
        divider.PointerCaptureLost += (_, _) => { if (grabbed != null) { grabbed = null; SetFilePref("options.strategyWidth", side.Width); } };
        Grid.SetRow(divider, 1); Grid.SetColumn(divider, 1);
        body.Children.Add(divider);
        host.Children.Add(body);
        // Debug hooks (CI): CHARTIZER_OPTIONS_COLUMNS=1 opens the Columns picker, CHARTIZER_OPTIONS_SAVED=1 the Saved
        // menu, CHARTIZER_PAYOFF_ZOOM=<factor> zooms the payoff chart around its middle.
        foreach (var (key, button) in new[] { ("CHARTIZER_OPTIONS_COLUMNS", columnsButton), ("CHARTIZER_OPTIONS_SAVED", savedButton) })
            if (Environment.GetEnvironmentVariable(key) is { Length: > 0 }) button.Loaded += (_, _) => button.Flyout.ShowAt(button);
        if (double.TryParse(Environment.GetEnvironmentVariable("CHARTIZER_PAYOFF_ZOOM"), System.Globalization.CultureInfo.InvariantCulture, out var factor))
            Act("payoffZoom", new JsonObject { ["factor"] = factor });
        await shown;
    }

    /// <summary>The line between two sides of a dialog, dragged to resize them.</summary>
    private sealed partial class SideDivider : Grid
    {
        public SideDivider()
        {
            Width = 9;
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            Children.Add(new Border { Width = 1, Background = (Brush)Application.Current.Resources["DividerStrokeColorDefaultBrush"] });
            ProtectedCursor = Microsoft.UI.Input.InputSystemCursor.Create(Microsoft.UI.Input.InputSystemCursorShape.SizeWestEast);
        }
    }

    /// <summary>Calls | strike | puts: the titles, the rows with the same columns, and the strike at the money. A click on a
    /// bid sells one, on an ask buys one.</summary>
    private (UIElement Titles, UIElement Rows) ChainGrid(JsonNode c, Func<string, string> w, Action<string, JsonObject> act, out FrameworkElement? money)
    {
        money = null;
        var cols = c["columns"]!.AsArray().Select(x => (Title: (string)x!["title"]!, Tap: (int?)x["tap"] ?? 0)).ToList();
        int n = cols.Count;
        const double cellWidth = 58;
        Grid Columns()
        {
            var g = new Grid();
            // The strike's column has a margin on both sides.
            for (int i = 0; i < 2 * n + 1; i++) g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(i == n ? (double)c["strikeWidth"]! + 14 : cellWidth) });
            return g;
        }
        var titles = Columns();
        var grid = titles;
        var tint = HexBrush((string)c["itmTint"]!);
        var held = Soft((SolidColorBrush)HexBrush((string)c["accent"]!), 56);
        int r = 0;
        void Add(UIElement e, int row, int col, int span = 1) { Grid.SetRow((FrameworkElement)e, row); Grid.SetColumn((FrameworkElement)e, col); Grid.SetColumnSpan((FrameworkElement)e, span); grid.Children.Add(e); }
        void NewRow() => grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        NewRow();
        Add(new TextBlock { Text = w("calls"), FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center }, r, 0, n);
        Add(new TextBlock { Text = w("puts"), FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center }, r, n + 1, n);
        r++; NewRow();
        for (int i = 0; i < n; i++)
        {
            Add(Head(cols[i].Title), r, i);
            Add(Head(cols[i].Title), r, n + 1 + (n - 1 - i));
        }
        Add(new TextBlock { Text = w("strike"), FontSize = 11, FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 0, 0, 4), HorizontalAlignment = HorizontalAlignment.Center }, r, n);
        grid = Columns();
        r = 0;
        var spot = (int?)c["spotIndex"] ?? 0;
        var rows = c["rows"]!.AsArray();
        void SpotLine()
        {
            NewRow();
            var line = new Grid { Margin = new Thickness(0, 2, 0, 2) };
            line.Children.Add(new Border { Height = 1, Background = HexBrush((string)c["accent"]!), VerticalAlignment = VerticalAlignment.Center });
            line.Children.Add(new Border { Background = (Brush)Application.Current.Resources["SolidBackgroundFillColorBaseBrush"], HorizontalAlignment = HorizontalAlignment.Center, Padding = new Thickness(8, 0, 8, 0), Child = new TextBlock { Text = (string)c["spotText"]!, FontSize = 11, Foreground = HexBrush((string)c["accent"]!) } });
            Add(line, r, 0, 2 * n + 1);
            r++;
        }
        for (int k = 0; k < rows.Count; k++)
        {
            var row = rows[k]!;
            if (k == spot) SpotLine();
            NewRow();
            foreach (var (side, kind) in new[] { ("call", "C"), ("put", "P") })
            {
                var cell = row[side];
                var panel = new Grid { Padding = new Thickness(0, 3, 0, 3) };
                for (int i = 0; i < n; i++) panel.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(cellWidth) });
                if ((bool?)cell?["held"] == true) panel.Background = held;
                else if ((bool?)cell?["itm"] == true) panel.Background = tint;
                for (int i = 0; i < n; i++)
                {
                    int ci = side == "call" ? i : n - 1 - i;
                    var tb = new TextBlock { Text = (string?)cell?["text"]?[ci] ?? "", FontSize = 11, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 0, 6, 0) };
                    if ((string?)cell?["color"]?[ci] is { } hex) tb.Foreground = HexBrush(hex);
                    FrameworkElement shown = tb;
                    if (cols[ci].Tap is var q && q != 0 && cell != null && tb.Foreground is SolidColorBrush color && (string?)cell["color"]?[ci] != null)
                    {
                        tb.Margin = new Thickness(0, 0, 4, 0);
                        var box = new Border { Child = tb, CornerRadius = new CornerRadius(3), Margin = new Thickness(2, 0, 2, 0), Background = Soft(color, 20) };
                        box.PointerEntered += (_, _) => box.Background = Soft(color, 60);
                        box.PointerExited += (_, _) => box.Background = Soft(color, 20);
                        ToolTipService.SetToolTip(box, (string?)cell["hint"]?[ci]);
                        var strike = (double)row["strike"]!;
                        box.Tapped += (_, _) => act("quote", new JsonObject { ["kind"] = kind, ["strike"] = strike, ["quantity"] = q });
                        shown = box;
                    }
                    Grid.SetColumn(shown, i);
                    panel.Children.Add(shown);
                }
                Add(panel, r, side == "call" ? 0 : n + 1, n);
            }
            var atm = (bool)row["atm"]!;
            var strikeText = new TextBlock { Text = (string)row["strikeText"]!, FontWeight = FontWeights.SemiBold, FontSize = 12, Margin = new Thickness(0, 3, 0, 3), HorizontalAlignment = HorizontalAlignment.Center, Foreground = atm ? HexBrush((string)c["accent"]!) : (Brush)Application.Current.Resources["TextFillColorPrimaryBrush"] };
            if (atm) money = strikeText;
            Add(strikeText, r, n);
            r++;
        }
        if (spot >= rows.Count) SpotLine();
        return (titles, grid);

        static SolidColorBrush Soft(SolidColorBrush b, byte a) => new(Microsoft.UI.ColorHelper.FromArgb(a, b.Color.R, b.Color.G, b.Color.B));
        TextBlock Head(string t) => new() { Text = t, FontSize = 11, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 0, 6, 4) };
    }
}
