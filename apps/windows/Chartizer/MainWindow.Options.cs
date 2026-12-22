using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Options dialog (OptionsView): the chain for one expiry (calls | strike | puts, ITM shading, the spot
/// line, the ATM strike) and a strategy builder (presets; click a bid to sell, an ask to buy; the payoff chart at expiry
/// and on a date, IV change, stats). What it shows, its words and every edit come from the core's optionsView call.
/// </summary>
public sealed partial class MainWindow
{
    private void Options_Click(object sender, RoutedEventArgs e) => _ = OpenOptions();

    /// <summary>The open Options dialog takes the builder's strategy (an AI agent built or loaded one).</summary>
    private Action? optionsFromBuilder;

    /// <summary>An options builder command through AI control's runner (saved strategies), its changes applied.</summary>
    private JsonObject? OptionsCommand(string command, JsonObject args) => RunSession(command, args, toast: false) as JsonObject;

    private async Task OpenOptions(string? preset = null, bool fromBuilder = false, string? forSymbol = null)
    {
        var symbol = forSymbol ?? Native.Symbol(chart);
        var demo = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 };
        double? expiry = null, hover = null;
        // payW: the payoff chart's width, the side panel's (340) until it is laid out.
        double days = 0, ivShift = 0, payW = 340;
        // The payoff chart's zoom (price range, and the P&L range once dragged): wheel, drag, double-click resets.
        JsonObject? view = null;
        JsonNode? strategy = preset != null ? new JsonObject { ["preset"] = preset } : null;
        // Changes to the legs the core hasn't answered yet; the epoch counts the strategies set here (an answer to an
        // older one is dropped); reload asks the source again with the next request.
        var edits = new List<JsonObject>();
        int epoch = 0;
        bool reload = false;
        JsonObject? last = null;
        bool syncing = false;
        void SetStrategy(JsonNode? s, JsonObject? v = null) { epoch++; edits.Clear(); strategy = s; view = v; }
        // Columns each side and two-sided strikes (prefs.json "options.columns" / "options.twoSided", as the Mac's).
        var first = JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "optionsView", ["symbol"] = "", ["demo"] = false }.ToJsonString()));
        var catalog = first?["columnsCatalog"];
        var words = first?["words"];
        string W(string k) => (string?)words?[k] ?? k;
        var allCols = catalog?["all"]?.AsArray().Select(x => ((string)x!["key"]!, (string)x["title"]!)).ToList() ?? new();
        var defaultCols = catalog?["defaults"]?.AsArray().Select(x => (string)x!).ToList() ?? new();
        List<string> columns = (FilePref("options.columns") as JsonArray)?.Select(x => (string?)x ?? "").Where(k => allCols.Any(c => c.Item1 == k)).ToList() ?? defaultCols;
        bool twoSided = (bool?)FilePref("options.twoSided") ?? (bool?)catalog?["twoSidedOnly"] ?? false;
        int strikes = (int?)(double?)FilePref("options.strikes") ?? (int?)catalog?["strikes"] ?? 15;
        bool allStrikes = (bool?)FilePref("options.allStrikes") ?? (bool?)catalog?["allStrikes"] ?? false;

        JsonNode? StrategyWithView()
        {
            var st = strategy?.DeepClone();
            if (st is JsonObject o && o["legs"] != null && view != null) o["view"] = view.DeepClone();
            return st;
        }
        JsonObject Request() => new()
        {
            ["fn"] = "optionsView", ["symbol"] = symbol, ["demo"] = demo, ["dark"] = IsDark, ["expiry"] = expiry,
            ["strategy"] = StrategyWithView(), ["daysForward"] = days, ["ivShift"] = ivShift, ["hover"] = hover, ["w"] = payW, ["h"] = 260.0,
            ["columns"] = new JsonArray(columns.Select(k => (JsonNode?)k).ToArray()), ["twoSidedOnly"] = twoSided,
            ["strikes"] = strikes, ["allStrikes"] = allStrikes, ["reload"] = reload, ["edits"] = new JsonArray(edits.Select(e => (JsonNode?)e.DeepClone()).ToArray()),
        };

        var host = new Grid { Width = Math.Min(1180, Root.ActualWidth - 100), Height = Math.Min(700, Root.ActualHeight - 200) };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        StackPanel Title(string sym, out TextBlock label) => SwitcherTitle(sym, W("title"), out label, s => SwitchPanel(dlgRef!, s, x => OpenOptions(forSymbol: x)));
        var titleBar = Title(symbol, out var titleText);
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = MainWindow.W("close"), XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 1260.0;
        dlg.Resources["ContentDialogMaxHeight"] = 900.0;
        var shown = dlg.ShowAsync();

        var expiryBox = new ComboBox { MinWidth = 180 };
        var presetsButton = new DropDownButton { Content = W("strategies") };
        ToolTipService.SetToolTip(presetsButton, W("strategiesHint"));
        var subtitle = new TextBlock { Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center, FontSize = 12 };
        var chainHost = new ScrollViewer { HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
        // Set once Refresh exists (a lambda here can't call a local function that uses locals declared after it).
        Action? refreshAgain = null;
        // ±N Strikes with − and +, or all of them, above the table (Columns joins them below).
        var strikesLabel = new TextBlock { FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
        var chainBar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Margin = new Thickness(0, 0, 0, 6) };
        var addLegMenu = new MenuFlyout();
        var addLeg = new DropDownButton { Content = W("addLeg"), Flyout = addLegMenu };
        ToolTipService.SetToolTip(addLeg, W("addLegHint"));
        var reloadButton = new Button { Content = new FontIcon { Glyph = "\uE72C", FontSize = 14 } };
        ToolTipService.SetToolTip(reloadButton, W("reload"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(reloadButton, W("reload"));
        reloadButton.Click += (_, _) => { reload = true; refreshAgain?.Invoke(); };
        chainBar.Children.Add(strikesLabel);
        var steps = new List<Button>();
        foreach (var (glyph, tip, d) in new[] { ("\uE738", W("fewer"), -1), ("\uE710", W("more"), 1) })
        {
            var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 11 }, Padding = new Thickness(7), IsEnabled = !allStrikes };
            ToolTipService.SetToolTip(b, tip);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
            b.Click += (_, _) => { strikes = Math.Clamp(strikes + d, 3, 60); SetFilePref("options.strikes", strikes); refreshAgain?.Invoke(); };
            steps.Add(b);
            chainBar.Children.Add(b);
        }
        var allToggle = new Microsoft.UI.Xaml.Controls.Primitives.ToggleButton { Content = W("allStrikes"), IsChecked = allStrikes };
        ToolTipService.SetToolTip(allToggle, W("allStrikesHint"));
        allToggle.Click += (_, _) =>
        {
            allStrikes = allToggle.IsChecked == true;
            foreach (var b in steps) b.IsEnabled = !allStrikes;
            SetFilePref("options.allStrikes", allStrikes);
            refreshAgain?.Invoke();
        };
        chainBar.Children.Add(allToggle);
        var legs = new StackPanel { Spacing = 4 };
        var payoff = new OpsChart(260);
        payoff.Painted += () =>
        {
            // Drawn at another width than the one the payoff was worked out for (it was clipped on the right when
            // an agent's strategy arrived before the panel's layout): work it out again at this width.
            if (payoff.ActualWidth > 1 && Math.Abs(payoff.ActualWidth - payW) > 1) { payW = payoff.ActualWidth; refreshAgain?.Invoke(); }
        };
        var daysSlider = new Slider { Minimum = 0, Maximum = 30, StepFrequency = 1 };
        var daysLabel = new TextBlock { FontSize = 12 };
        var ivSlider = new Slider { Minimum = -50, Maximum = 50, StepFrequency = 1 };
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
        foreach (var el in new UIElement[] { legsHead, legs, payoff, daysLabel, daysSlider, ivLabel, ivSlider, stats, note }) strategyPanel.Children.Add(el);
        var emptyPanel = new TextBlock { Text = W("empty"), TextWrapping = TextWrapping.Wrap, Foreground = Secondary, Margin = new Thickness(0, 24, 0, 0) };
        var side = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch, Width = 340 };

        JsonObject WithView(JsonObject so)
        {
            var c = (JsonObject)so.DeepClone();
            if (view != null) c["view"] = view.DeepClone();
            return c;
        }
        bool busy = false, again = false;
        // What the table and the legs show now: drawn again only when that changes (a hover or a slider doesn't), so a
        // number being typed in and the scroll position stay.
        string shownChain = "", shownLegs = "", centered = "";
        async Task Refresh()
        {
            if (busy) { again = true; return; }
            busy = true;
            var req = Request();
            reload = false;
            int asked = epoch, sent = edits.Count;
            var r = await Ci.Run(() => JsonNode.Parse(Native.Call(req.ToJsonString())) as JsonObject);
            busy = false;
            // Another symbol or strategy was asked for meanwhile: its own answer follows.
            if (r != null && asked == epoch)
            {
                edits.RemoveRange(0, sent);
                last = r;
                if (r["error"] == null)
                {
                    strategy = r["state"]?.DeepClone();
                    if (strategy == null) view = null;
                    // The window's strategy is the builder AI control sees (get_payoff, save_strategy), as on the Mac.
                    var st = strategy != null && r["strategy"] is JsonObject so
                        ? new JsonObject { ["strategy"] = WithView(so), ["spot"] = (double?)r["underlying"] ?? 0, ["daysForward"] = days, ["ivShift"] = ivShift }
                        : null;
                    Call(new JsonObject { ["fn"] = "optionsBuilder", ["set"] = st });
                }
                Apply();
            }
            if (again) { again = false; await Refresh(); }
        }
        refreshAgain = () => _ = Refresh();

        // An edit of the strategy's legs, applied by the core.
        void Change(JsonObject e) { edits.Add(e); _ = Refresh(); }

        void Apply()
        {
            var v = last!;
            syncing = true;
            titleText.Text = (string?)v["title"] ?? $"{Native.Display(symbol)} {W("title")}";
            subtitle.Text = (string?)v["subtitle"] ?? "";
            strikesLabel.Text = (string?)v["words"]?["strikesShown"] ?? "";
            var chain = (v["chain"]?.ToJsonString() ?? "") + v["note"] + v["error"];
            if (chain != shownChain) { shownChain = chain; ApplyChain(v); }
            var ls = v["strategy"]?.ToJsonString() ?? "";
            if (ls != shownLegs) { shownLegs = ls; ApplyLegs(v); }
            var pay = v["payoff"] as JsonObject;
            side.Content = pay == null ? emptyPanel : strategyPanel;
            if (pay != null)
            {
                payoff.Show((string?)pay["ops"] ?? "[]");
                daysSlider.Maximum = Math.Max(1, (double?)pay["maxDays"] ?? 30);
                daysSlider.Value = (double?)pay["daysForward"] ?? 0;
                daysLabel.Text = $"{W("date")}  {(string?)pay["dateLabel"]}";
                ivSlider.Value = ((double?)pay["ivShift"] ?? 0) * 100;
                ivLabel.Text = $"{W("ivChange")}  {(string?)pay["ivShiftText"]}";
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
                note.Text = (string?)pay["note"] ?? "";
            }
            syncing = false;
        }

        // The expiries and the chain table, or why there is none (a future, an error).
        void ApplyChain(JsonObject v)
        {
            var c = v["chain"];
            expiryBox.Items.Clear();
            expiryBox.Visibility = chainBar.Visibility = c == null ? Visibility.Collapsed : Visibility.Visible;
            if (c == null)
            {
                chainHost.Content = new TextBlock { Text = (string?)v["error"] ?? (string?)v["note"] ?? "", Foreground = Secondary, TextWrapping = TextWrapping.Wrap, MaxWidth = 420, Margin = new Thickness(0, 40, 0, 0), HorizontalAlignment = HorizontalAlignment.Center };
                return;
            }
            var exps = c["expiries"]!.AsArray();
            foreach (var e in exps) expiryBox.Items.Add($"{(string)e!["label"]!}  ({(string)e["dteText"]!})");
            expiryBox.SelectedIndex = exps.Select((e, i) => (e, i)).FirstOrDefault(x => (bool?)x.e!["selected"] == true).i;
            chainHost.Content = ChainGrid(c, W, Change, out var money);
            // Another expiry (or all strikes) opens at the money.
            var key = $"{symbol} {c["expiry"]?["t"]} {allStrikes}";
            if (key == centered || money == null) return;
            centered = key;
            void Center()
            {
                if (money.XamlRoot == null) return;
                var y = money.TransformToVisual((UIElement)chainHost.Content).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
                chainHost.ChangeView(null, Math.Max(0, y - chainHost.ViewportHeight / 2), null, true);
            }
            money.Loaded += (_, _) => DispatcherQueue.TryEnqueue(Center);
        }

        // The strategy's name, and each leg: − quantity +, what it is, its strike and expiry (from what the chain
        // lists), then its price and IV to type in.
        void ApplyLegs(JsonObject v)
        {
            name.Text = (string?)v["strategy"]?["title"] ?? "";
            addLegMenu.Items.Clear();
            foreach (var it in v["words"]?["addLegItems"]?.AsArray() ?? new JsonArray())
            {
                var id = (string)it![0]!;
                var item = new MenuFlyoutItem { Text = (string)it[1]! };
                item.Click += (_, _) => Change(new JsonObject { ["op"] = "add", ["id"] = id });
                addLegMenu.Items.Add(item);
            }
            legs.Children.Clear();
            var legArr = v["strategy"]?["legs"]?.AsArray() ?? new JsonArray();
            for (int i = 0; i < legArr.Count; i++)
            {
                var l = legArr[i]!;
                var idx = i;
                Button Small(string glyph, string tip, JsonObject e)
                {
                    var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 12 }, Padding = new Thickness(6), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), VerticalAlignment = VerticalAlignment.Center };
                    ToolTipService.SetToolTip(b, tip);
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
                    b.Click += (_, _) => Change((JsonObject)e.DeepClone());
                    return b;
                }
                var top = new Grid { ColumnSpacing = 4 };
                void Put(FrameworkElement e, bool grow = false)
                {
                    top.ColumnDefinitions.Add(new ColumnDefinition { Width = grow ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
                    Grid.SetColumn(e, top.ColumnDefinitions.Count - 1);
                    top.Children.Add(e);
                }
                Put(Small("\uE738", W("fewer"), new JsonObject { ["op"] = "bump", ["i"] = idx, ["d"] = -1 }));
                Put(new TextBlock { Text = (string)l["quantityText"]!, MinWidth = 28, TextAlignment = TextAlignment.Center, FontWeight = FontWeights.SemiBold, Foreground = HexBrush((string)l["quantityColor"]!), VerticalAlignment = VerticalAlignment.Center });
                Put(Small("\uE710", W("more"), new JsonObject { ["op"] = "bump", ["i"] = idx, ["d"] = 1 }));
                Put(new TextBlock { Text = (string)l["kindName"]!, VerticalAlignment = VerticalAlignment.Center }, grow: true);
                foreach (var (which, list, sel, tip) in new[] { ("strike", "strikes", "strikeIndex", W("strikeHint")), ("expiry", "expiries", "expiryIndex", W("expiryHint")) })
                {
                    var items = l[list]?.AsArray() ?? new JsonArray();
                    if (items.Count == 0)
                    {
                        // Without a chain a leg's expiry is only shown; shares have neither.
                        if (which == "expiry" && (string?)l["kind"] != "U") Put(new TextBlock { Text = (string?)l["expiryLabel"] ?? "", Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center });
                        continue;
                    }
                    var cb = new ComboBox { MinWidth = 84, VerticalAlignment = VerticalAlignment.Center };
                    foreach (var it in items) cb.Items.Add((string)it![1]!);
                    var now = (int?)l[sel] ?? -1;
                    cb.SelectedIndex = now;
                    ToolTipService.SetToolTip(cb, tip);
                    cb.SelectionChanged += (_, _) =>
                    {
                        if (cb.SelectedIndex >= 0 && cb.SelectedIndex != now) Change(new JsonObject { ["op"] = which, ["i"] = idx, ["v"] = (double)items[cb.SelectedIndex]![0]! });
                    };
                    Put(cb);
                }
                Put(Small("\uE74D", W("removeLeg"), new JsonObject { ["op"] = "remove", ["i"] = idx }));
                var values = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                void Field(string op, double value, int places)
                {
                    var shownValue = Math.Round(value, places);
                    var box = new NumberBox { Value = shownValue, Width = 90, Minimum = 0 };
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, W(op));
                    box.ValueChanged += (_, e) =>
                    {
                        if (double.IsNaN(e.NewValue)) box.Value = shownValue;
                        else if (e.NewValue != shownValue) Change(new JsonObject { ["op"] = op, ["i"] = idx, ["v"] = e.NewValue });
                    };
                    values.Children.Add(new TextBlock { Text = W(op), FontSize = 12, Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center });
                    values.Children.Add(box);
                }
                Field("price", (double?)l["price"] ?? 0, 2);
                if ((string?)l["kind"] != "U")
                {
                    Field("iv", ((double?)l["iv"] ?? 0) * 100, 1);
                    values.Children.Add(new TextBlock { Text = "%", FontSize = 12, Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center });
                }
                legs.Children.Add(new StackPanel { Spacing = 4, Padding = new Thickness(0, 4, 0, 8), Children = { top, values } });
            }
        }

        expiryBox.SelectionChanged += (_, _) =>
        {
            if (syncing || last?["chain"] == null || expiryBox.SelectedIndex < 0) return;
            expiry = (double?)last["chain"]!["expiries"]![expiryBox.SelectedIndex]!["t"];
            _ = Refresh();
        };
        daysSlider.ValueChanged += (_, e) => { if (!syncing) { days = Math.Round(e.NewValue); _ = Refresh(); } };
        ivSlider.ValueChanged += (_, e) => { if (!syncing) { ivShift = Math.Round(e.NewValue) / 100; _ = Refresh(); } };
        clear.Click += (_, _) => Change(new JsonObject { ["op"] = "clear" });
        // Zoom and pan (the core's payoff gestures: swift.optPayoff).
        static double Num(JsonNode? n) => n is JsonValue v && v.TryGetValue<string>(out var h) && h.Length == 16
            ? BitConverter.Int64BitsToDouble(Convert.ToInt64(h, 16)) : (double?)n ?? double.NaN;
        JsonObject CurrentView()
        {
            var pay = last?["payoff"];
            return view?.DeepClone().AsObject() ?? new JsonObject { ["lo"] = (double?)pay?["priceRange"]?[0] ?? 0, ["hi"] = (double?)pay?["priceRange"]?[1] ?? 1 };
        }
        // optPayoff's view is {lo, hi, pl, ph}; the strategy's {lo, hi, pnlLo, pnlHi}.
        JsonObject ToCore(JsonObject v) => new() { ["lo"] = v["lo"]?.DeepClone(), ["hi"] = v["hi"]?.DeepClone(), ["pl"] = v["pnlLo"]?.DeepClone(), ["ph"] = v["pnlHi"]?.DeepClone() };
        void TakeView(JsonNode? r)
        {
            if (r?["view"] is not JsonObject v) return;
            var next = new JsonObject { ["lo"] = Num(v["lo"]), ["hi"] = Num(v["hi"]) };
            if (v["pl"] is JsonNode pl && v["ph"] is JsonNode ph) { next["pnlLo"] = Num(pl); next["pnlHi"] = Num(ph); }
            view = next;
            _ = Refresh();
        }
        (double X, double Y, double W, double H) PlotRect()
        {
            var r = last?["payoff"]?["rect"]?.AsArray();
            return r == null ? (52, 8, Math.Max(10, payW - 60), 230) : ((double)r[0]!, (double)r[1]!, (double)r[2]!, (double)r[3]!);
        }
        double Spot() => (double?)last?["underlying"] ?? 0;
        payoff.PointerWheelChanged += (_, e) =>
        {
            if (last?["payoff"] == null) return;
            var pt = e.GetCurrentPoint(payoff);
            var (x, _, w, _) = PlotRect();
            var cur = CurrentView();
            var delta = pt.Properties.MouseWheelDelta / 120.0;
            var sc = Call(new JsonObject
            {
                ["fn"] = "swift.optPayoff", ["op"] = "scroll", ["dx"] = pt.Properties.IsHorizontalMouseWheel ? -delta * 40 : 0, ["dy"] = pt.Properties.IsHorizontalMouseWheel ? 0 : delta,
                ["precise"] = false, ["fraction"] = Math.Clamp((pt.Position.X - x) / w, 0, 1), ["width"] = w, ["x0"] = cur["lo"]?.DeepClone(), ["x1"] = cur["hi"]?.DeepClone(),
            });
            if (sc?["zoom"] is JsonArray z)
                TakeView(Call(new JsonObject { ["fn"] = "swift.optPayoff", ["op"] = "zoom", ["view"] = ToCore(cur), ["factor"] = Num(z[0]), ["price"] = Num(z[1]), ["spot"] = Spot() }));
            else if (sc?["pan"] is JsonNode pan && pan is not null)
                TakeView(Call(new JsonObject { ["fn"] = "swift.optPayoff", ["op"] = "pan", ["view"] = ToCore(cur), ["dp"] = Num(pan), ["spot"] = Spot() }));
            e.Handled = true;
        };
        Windows.Foundation.Point? payDrag = null;
        payoff.PointerPressed += (_, e) =>
        {
            if (last?["payoff"] == null) return;
            payDrag = e.GetCurrentPoint(payoff).Position;
            payoff.CapturePointer(e.Pointer);
        };
        payoff.PointerReleased += (_, e) => { payDrag = null; payoff.ReleasePointerCapture(e.Pointer); };
        payoff.DoubleTapped += (_, _) => { view = null; _ = Refresh(); };
        payoff.PointerMoved += (_, e) =>
        {
            var pos = e.GetCurrentPoint(payoff).Position;
            if (payDrag is { } from)
            {
                var (_, _, w, h) = PlotRect();
                payDrag = pos;
                TakeView(Call(new JsonObject { ["fn"] = "swift.optPayoff", ["op"] = "drag", ["view"] = ToCore(CurrentView()), ["dx"] = (pos.X - from.X) / w, ["dy"] = (pos.Y - from.Y) / h, ["spot"] = Spot() }));
                return;
            }
            hover = pos.X;
            _ = Refresh();
        };
        payoff.PointerExited += (_, _) => { hover = null; _ = Refresh(); };
        payoff.SizeChanged += (_, _) => { if (Math.Abs(payoff.ActualWidth - payW) > 1) { payW = payoff.ActualWidth; _ = Refresh(); } };

        // The strategy the builder holds (an agent's build_strategy / load_strategy): its legs, expiry and symbol.
        bool TakeBuilder()
        {
            var b = Call(new { fn = "optionsBuilder" });
            if (b?["strategy"]?["legs"] is not JsonArray bl || bl.Count == 0) return false;
            if ((string?)b["strategy"]!["symbol"] is { Length: > 0 } bs && !bs.Equals(symbol, StringComparison.OrdinalIgnoreCase))
            {
                symbol = bs;
                titleBar = Title(symbol, out titleText);
                dlg.Title = titleBar;
            }
            SetStrategy(new JsonObject { ["name"] = (string?)b["strategy"]!["name"], ["legs"] = bl.DeepClone() },
                b["strategy"]!["view"] is JsonObject bv && bv["lo"] != null ? (JsonObject)bv.DeepClone() : null);
            var exps = bl.Where(l => (string?)l!["kind"] != "U").Select(l => (double?)l!["expiry"]).Where(e => e != null).ToList();
            if (exps.Count > 0) expiry = exps.Min();
            days = (double?)b["daysForward"] ?? 0;
            ivShift = (double?)b["ivShift"] ?? 0;
            return true;
        }
        if (fromBuilder) TakeBuilder();
        optionsFromBuilder = () => { if (TakeBuilder()) _ = Refresh(); };
        dlg.Closed += (_, _) => optionsFromBuilder = null;

        var flyout = new MenuFlyout();
        foreach (var g in first?["presets"]?.AsArray() ?? new JsonArray())
        {
            var sub = new MenuFlyoutSubItem { Text = (string)g!["group"]! };
            foreach (var p in g["presets"]!.AsArray())
            {
                var pname = (string)p!["name"]!;
                var item = new MenuFlyoutItem { Text = pname, KeyboardAcceleratorTextOverride = (string?)p["blurb"] ?? "" };
                item.Click += (_, _) => { SetStrategy(new JsonObject { ["preset"] = pname }); days = 0; _ = Refresh(); };
                sub.Items.Add(item);
            }
            flyout.Items.Add(sub);
        }
        presetsButton.Flyout = flyout;

        // Saved strategies (strategies.json): load or delete; Save… keeps the one in the window under a name.
        var savedButton = new DropDownButton { Content = W("saved") };
        ToolTipService.SetToolTip(savedButton, W("savedHint"));
        var savedMenu = new MenuFlyout();
        savedMenu.Opening += (_, _) =>
        {
            savedMenu.Items.Clear();
            var list = Call(new JsonObject { ["fn"] = "savedStrategies", ["text"] = StrategiesText() })?["items"] as JsonArray ?? new JsonArray();
            if (list.Count == 0) savedMenu.Items.Add(new MenuFlyoutItem { Text = W("noSaved"), IsEnabled = false });
            foreach (var st in list)
            {
                var saved = (string?)st!["name"] ?? "";
                var sub = new MenuFlyoutSubItem { Text = (string?)st["label"] ?? saved };
                var load = new MenuFlyoutItem { Text = W("load") };
                load.Click += (_, _) => OptionsCommand("load_strategy", new JsonObject { ["name"] = saved });
                var del = new MenuFlyoutItem { Text = W("delete") };
                del.Click += (_, _) => OptionsCommand("delete_strategy", new JsonObject { ["name"] = saved });
                sub.Items.Add(load);
                sub.Items.Add(del);
                savedMenu.Items.Add(sub);
            }
        };
        savedButton.Flyout = savedMenu;
        var saveButton = new Button { Content = W("save") };
        var saveName = new TextBox { Header = W("saveName"), Width = 220 };
        var saveOk = new Button { Content = W("saveOk"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var saveNote = new TextBlock { Text = W("saveNote"), FontSize = 11, Foreground = Secondary };
        var savePanel = new StackPanel { Spacing = 8 };
        savePanel.Children.Add(saveName);
        savePanel.Children.Add(saveNote);
        savePanel.Children.Add(saveOk);
        var saveFlyout = new Flyout { Content = savePanel };
        saveButton.Flyout = saveFlyout;
        saveFlyout.Opening += (_, _) => saveName.Text = (string?)last?["strategy"]?["name"] ?? "";
        saveOk.Click += (_, _) =>
        {
            var n = saveName.Text.Trim();
            if (n.Length == 0) return;
            var r = OptionsCommand("save_strategy", new JsonObject { ["name"] = n });
            if ((bool?)r?["ok"] == true) saveFlyout.Hide(); else saveNote.Text = (string?)r?["error"] ?? "Not saved";
        };

        // Columns (each side), greeks included; empty volume / open interest columns are hidden by the core.
        var columnsButton = new DropDownButton { Content = W("columns") };
        ToolTipService.SetToolTip(columnsButton, W("columnsHint"));
        var colPanel = new StackPanel { Spacing = 2, MinWidth = 240 };
        void BuildColumns()
        {
            colPanel.Children.Clear();
            colPanel.Children.Add(new TextBlock { Text = W("columnsTitle"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 0, 0, 4) });
            foreach (var (key, title) in allCols)
            {
                var cb = new CheckBox { Content = title, IsChecked = columns.Contains(key), MinWidth = 0 };
                cb.Click += (_, _) =>
                {
                    var on = cb.IsChecked == true;
                    var next = allCols.Select(c => c.Item1).Where(k => k == key ? on : columns.Contains(k)).ToList();
                    columns = next;
                    SetFilePref("options.columns", new JsonArray(next.Select(k => (JsonNode?)k).ToArray()));
                    _ = Refresh();
                };
                colPanel.Children.Add(cb);
            }
            colPanel.Children.Add(new MenuFlyoutSeparator());
            var two = new CheckBox { Content = W("twoSided"), IsChecked = twoSided, MinWidth = 0 };
            ToolTipService.SetToolTip(two, W("twoSidedHint"));
            two.Click += (_, _) => { twoSided = two.IsChecked == true; SetFilePref("options.twoSided", twoSided); _ = Refresh(); };
            colPanel.Children.Add(two);
            colPanel.Children.Add(new TextBlock { Text = W("emptyColumns"), FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap, MaxWidth = 260 });
            colPanel.Children.Add(new MenuFlyoutSeparator());
            var reset = new Button { Content = W("reset") };
            reset.Click += (_, _) =>
            {
                columns = defaultCols;
                twoSided = (bool?)catalog?["twoSidedOnly"] ?? false;
                SetFilePref("options.columns", null);
                SetFilePref("options.twoSided", null);
                BuildColumns();
                _ = Refresh();
            };
            colPanel.Children.Add(reset);
        }
        BuildColumns();
        columnsButton.Flyout = new Flyout { Content = colPanel };
        saveButtonSlot.Content = saveButton;

        await Refresh();
        if (last == null) { await shown; return; }
        chainBar.Children.Add(columnsButton);
        host.Children.Clear();
        var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        top.Children.Add(expiryBox);
        top.Children.Add(presetsButton);
        top.Children.Add(addLeg);
        top.Children.Add(savedButton);
        top.Children.Add(reloadButton);
        top.Children.Add(subtitle);
        var body = new Grid { ColumnSpacing = 16, RowSpacing = 10 };
        body.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        body.RowDefinitions.Add(new RowDefinition());
        body.ColumnDefinitions.Add(new ColumnDefinition());
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumnSpan(top, 2);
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
        Grid.SetRow(sideScroll, 1); Grid.SetColumn(sideScroll, 1);
        body.Children.Add(sideScroll);
        host.Children.Add(body);
        // Debug hook: CHARTIZER_OPTIONS_COLUMNS=1 opens the Columns picker (CI).
        if (Environment.GetEnvironmentVariable("CHARTIZER_OPTIONS_COLUMNS") is { Length: > 0 })
            columnsButton.Loaded += (_, _) => columnsButton.Flyout.ShowAt(columnsButton);
        // CHARTIZER_PAYOFF_ZOOM=n: n wheel steps in at the payoff chart's middle (CI).
        if (int.TryParse(Environment.GetEnvironmentVariable("CHARTIZER_PAYOFF_ZOOM"), out var zoomSteps) && last?["payoff"] != null)
            for (var k = 0; k < zoomSteps; k++)
            {
                var cur = CurrentView();
                var mid = ((double)cur["lo"]! + (double)cur["hi"]!) / 2;
                TakeView(Call(new JsonObject { ["fn"] = "swift.optPayoff", ["op"] = "zoom", ["view"] = ToCore(cur), ["factor"] = 0.9, ["price"] = mid, ["spot"] = Spot() }));
            }
        // CHARTIZER_OPTIONS_SAVED=1 opens the Saved menu (CI).
        if (Environment.GetEnvironmentVariable("CHARTIZER_OPTIONS_SAVED") is { Length: > 0 })
            savedButton.Loaded += (_, _) => savedButton.Flyout.ShowAt(savedButton);
        await shown;
    }

    /// <summary>strategies.json as it is (empty without one).</summary>
    private static string StrategiesText() => ReadUser(StrategiesPath) ?? "";

    /// <summary>Calls | strike | puts, and the strike at the money. A click on a bid sells one, on an ask buys one.</summary>
    private UIElement ChainGrid(JsonNode c, Func<string, string> w, Action<JsonObject> change, out FrameworkElement? money)
    {
        money = null;
        var cols = c["columns"]!.AsArray().Select(x => ((string)x!["key"]!, (string)x["title"]!, (int?)x["tap"], (string)x["tapColor"]!)).ToList();
        int n = cols.Count;
        var grid = new Grid { ColumnSpacing = 0 };
        for (int i = 0; i < 2 * n + 1; i++) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var tint = HexBrush((string)c[IsDark ? "itmTintDark" : "itmTint"]!);
        var held = new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(56, 0x29, 0x62, 0xFF));
        int r = 0;
        void Add(UIElement e, int row, int col, int span = 1) { Grid.SetRow((FrameworkElement)e, row); Grid.SetColumn((FrameworkElement)e, col); Grid.SetColumnSpan((FrameworkElement)e, span); grid.Children.Add(e); }
        void NewRow() => grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        NewRow();
        Add(new TextBlock { Text = w("calls"), FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center }, r, 0, n);
        Add(new TextBlock { Text = w("puts"), FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center }, r, n + 1, n);
        r++; NewRow();
        for (int i = 0; i < n; i++)
        {
            Add(Head(cols[i].Item2), r, i);
            Add(Head(cols[i].Item2), r, n + 1 + (n - 1 - i));
        }
        Add(new TextBlock { Text = w("strike"), FontSize = 11, FontWeight = FontWeights.SemiBold, Margin = new Thickness(14, 0, 14, 4), HorizontalAlignment = HorizontalAlignment.Center }, r, n);
        r++;
        var spot = (int?)c["spotIndex"] ?? 0;
        var rows = c["rows"]!.AsArray();
        for (int k = 0; k < rows.Count; k++)
        {
            var row = rows[k]!;
            if (k == spot)
            {
                NewRow();
                var line = new Grid { Margin = new Thickness(0, 2, 0, 2) };
                line.Children.Add(new Border { Height = 1, Background = HexBrush((string)c["accent"]!), VerticalAlignment = VerticalAlignment.Center });
                line.Children.Add(new Border { Background = (Brush)Application.Current.Resources["SolidBackgroundFillColorBaseBrush"], HorizontalAlignment = HorizontalAlignment.Center, Padding = new Thickness(8, 0, 8, 0), Child = new TextBlock { Text = (string)c["spotText"]!, FontSize = 11, Foreground = HexBrush((string)c["accent"]!) } });
                Add(line, r, 0, 2 * n + 1);
                r++;
            }
            NewRow();
            foreach (var (side, kind, itm) in new[] { ("call", "C", (bool)row["callItm"]!), ("put", "P", (bool)row["putItm"]!) })
            {
                var cell = row[side];
                var panel = new Grid { Padding = new Thickness(0, 3, 0, 3) };
                for (int i = 0; i < n; i++) panel.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(58) });
                if (cell != null && (bool?)cell["inStrategy"] == true) panel.Background = held;
                else if (itm) panel.Background = tint;
                for (int i = 0; i < n; i++)
                {
                    int ci = side == "call" ? i : n - 1 - i;
                    var key = cols[ci].Item1;
                    var tb = new TextBlock { Text = cell == null ? "" : (string?)cell["text"]?[key] ?? "", FontSize = 11, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 0, 6, 0) };
                    if (key == "change" && cell != null) tb.Foreground = HexBrush((string)cell["changeColor"]!);
                    else if (key is "iv" or "volume" or "oi") tb.Foreground = Secondary;
                    FrameworkElement shown = tb;
                    if (cols[ci].Item3 is { } q && cell != null)
                    {
                        var color = (SolidColorBrush)HexBrush(cols[ci].Item4);
                        tb.Foreground = color;
                        tb.Margin = new Thickness(0, 0, 4, 0);
                        var box = new Border { Child = tb, CornerRadius = new CornerRadius(3), Margin = new Thickness(2, 0, 2, 0), Background = Soft(color, 20) };
                        box.PointerEntered += (_, _) => box.Background = Soft(color, 60);
                        box.PointerExited += (_, _) => box.Background = Soft(color, 20);
                        ToolTipService.SetToolTip(box, (string?)cell[q > 0 ? "buyHint" : "sellHint"]);
                        var strike = (double)row["strike"]!;
                        box.Tapped += (_, _) => change(new JsonObject { ["op"] = "quote", ["kind"] = kind, ["strike"] = strike, ["quantity"] = q });
                        shown = box;
                    }
                    Grid.SetColumn(shown, i);
                    panel.Children.Add(shown);
                }
                Add(panel, r, side == "call" ? 0 : n + 1, n);
            }
            var atm = (bool)row["atm"]!;
            var strikeText = new TextBlock { Text = (string)row["strikeText"]!, FontWeight = FontWeights.SemiBold, FontSize = 12, Margin = new Thickness(14, 3, 14, 3), HorizontalAlignment = HorizontalAlignment.Center, Foreground = atm ? HexBrush((string)c["accent"]!) : (Brush)Application.Current.Resources["TextFillColorPrimaryBrush"] };
            if (atm) money = strikeText;
            Add(strikeText, r, n);
            r++;
        }
        return grid;

        static SolidColorBrush Soft(SolidColorBrush b, byte a) => new(Microsoft.UI.ColorHelper.FromArgb(a, b.Color.R, b.Color.G, b.Color.B));
        TextBlock Head(string t) => new() { Text = t, FontSize = 11, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 0, 6, 4) };
    }
}
