using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Options dialog (OptionsView): the chain for one expiry (calls | strike | puts, ITM shading, the spot
/// line, the ATM strike) and a strategy builder (presets; click a side to buy, right-click to sell; the payoff chart at
/// expiry and on a date, IV shift, stats). Everything comes from the core's optionsView call.</summary>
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
        JsonNode? strategy = preset != null ? new JsonObject { ["preset"] = preset } : null;
        JsonObject? last = null;
        bool syncing = false;
        // Columns each side and two-sided strikes (prefs.json "options.columns" / "options.twoSided", as the Mac's).
        var catalog = JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "optionsView", ["symbol"] = "", ["demo"] = false }.ToJsonString()))?["columnsCatalog"];
        var allCols = catalog?["all"]?.AsArray().Select(x => ((string)x!["key"]!, (string)x["title"]!)).ToList() ?? new();
        var defaultCols = catalog?["defaults"]?.AsArray().Select(x => (string)x!).ToList() ?? new();
        List<string> columns = (FilePref("options.columns") as JsonArray)?.Select(x => (string?)x ?? "").Where(k => allCols.Any(c => c.Item1 == k)).ToList() ?? defaultCols;
        bool twoSided = (bool?)FilePref("options.twoSided") ?? (bool?)catalog?["twoSidedOnly"] ?? false;

        // The payoff chart's zoom (price range, and the P&L range once dragged): wheel, drag, double-click resets.
        JsonObject? view = null;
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
        };

        var host = new Grid { Width = Math.Min(1180, Root.ActualWidth - 100), Height = Math.Min(700, Root.ActualHeight - 200) };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        StackPanel Title(string sym, out TextBlock label) => SwitcherTitle(sym, "Options", out label, s => SwitchPanel(dlgRef!, s, x => OpenOptions(forSymbol: x)));
        var titleBar = Title(symbol, out var titleText);
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = "Close", XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 1260.0;
        dlg.Resources["ContentDialogMaxHeight"] = 900.0;
        var shown = dlg.ShowAsync();

        var expiryBox = new ComboBox { MinWidth = 180 };
        var presetsButton = new DropDownButton { Content = "Strategies" };
        var subtitle = new TextBlock { Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center, FontSize = 12 };
        var chainHost = new ScrollViewer { HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
        var legs = new StackPanel { Spacing = 4 };
        string ops = "[]";
        var payoff = new CanvasControl { Height = 260, HorizontalAlignment = HorizontalAlignment.Stretch };
        // Set once Refresh exists (a lambda here can't call a local function that uses locals declared after it).
        Action? refreshAgain = null;
        payoff.Draw += (s, a) =>
        {
            ChartPainter.Paint(a.DrawingSession, s, ops);
            // Drawn at another width than the one the payoff was worked out for (it was clipped on the right when
            // an agent's strategy arrived before the panel's layout): work it out again at this width.
            if (s.ActualWidth > 1 && Math.Abs(s.ActualWidth - payW) > 1) { payW = s.ActualWidth; refreshAgain?.Invoke(); }
        };
        var daysSlider = new Slider { Minimum = 0, Maximum = 30, StepFrequency = 1 };
        var daysLabel = new TextBlock { FontSize = 12 };
        var ivSlider = new Slider { Minimum = -50, Maximum = 50, StepFrequency = 1 };
        var ivLabel = new TextBlock { FontSize = 12 };
        var stats = new Grid { ColumnSpacing = 16, RowSpacing = 6 };
        for (int i = 0; i < 3; i++) stats.ColumnDefinitions.Add(new ColumnDefinition());
        var note = new TextBlock { FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        var clear = new HyperlinkButton { Content = "Clear" };
        var saveButtonSlot = new ContentControl();
        var strategyPanel = new StackPanel { Spacing = 8 };
        var legsHead = new Grid();
        legsHead.Children.Add(new TextBlock { Text = "Legs", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
        var legsActions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Right };
        legsActions.Children.Add(saveButtonSlot);
        legsActions.Children.Add(clear);
        legsHead.Children.Add(legsActions);
        foreach (var el in new UIElement[] { legsHead, legs, payoff, daysLabel, daysSlider, ivLabel, ivSlider, stats, note }) strategyPanel.Children.Add(el);
        var emptyPanel = new TextBlock { Text = "No strategy yet. Pick one from Strategies, or click a call or put to buy it (right-click to sell).", TextWrapping = TextWrapping.Wrap, Foreground = Secondary, Margin = new Thickness(0, 24, 0, 0) };
        var side = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch, Width = 340 };

        JsonObject WithView(JsonObject so)
        {
            var c = (JsonObject)so.DeepClone();
            if (view != null) c["view"] = view.DeepClone();
            return c;
        }
        bool busy = false, again = false;
        async Task Refresh()
        {
            if (busy) { again = true; return; }
            busy = true;
            var req = Request();
            var r = await Ci.Run(() => JsonNode.Parse(Native.Call(req.ToJsonString())) as JsonObject);
            busy = false;
            if (r != null && r["error"] == null)
            {
                last = r;
                Apply();
                // The window's strategy is the builder AI control sees (get_payoff, save_strategy), as on the Mac.
                var st = r["strategy"] is JsonObject so && so["legs"] is JsonArray { Count: > 0 }
                    ? new JsonObject { ["strategy"] = WithView(so), ["spot"] = (double?)r["chain"]?["underlying"] ?? 0, ["daysForward"] = days, ["ivShift"] = ivShift }
                    : null;
                Call(new JsonObject { ["fn"] = "optionsBuilder", ["set"] = st });
            }
            else if (last == null) ShowError(r);
            if (again) { again = false; await Refresh(); }
        }
        refreshAgain = () => _ = Refresh();

        void ShowError(JsonObject? r)
        {
            host.Children.Clear();
            host.Height = 200;
            host.Children.Add(new TextBlock { Text = $"No options for {symbol}.\n{(string?)r?["error"]}", Foreground = Secondary, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center });
        }

        void AddLeg(string kind, int q, double strike, double? exp)
        {
            if (strategy?["legs"] is not JsonArray) strategy = new JsonObject { ["name"] = "Custom", ["legs"] = new JsonArray() };
            var arr = strategy!["legs"]!.AsArray();
            var hit = arr.FirstOrDefault(l => (string?)l!["kind"] == kind && (double?)l["strike"] == strike && (double?)l["expiry"] == exp);
            if (hit != null)
            {
                var nq = (int)(double)hit["quantity"]! + q;
                if (nq == 0) arr.Remove(hit); else hit["quantity"] = nq;
            }
            else arr.Add(new JsonObject { ["kind"] = kind, ["quantity"] = q, ["strike"] = strike, ["expiry"] = exp });
            _ = Refresh();
        }

        void Apply()
        {
            var v = last!;
            var c = v["chain"]!;
            syncing = true;
            titleText.Text = (string?)c["title"] ?? "Options";
            subtitle.Text = $"{(string?)c["underlyingText"]}  ·  {(string?)c["atmIvText"]}  ·  {(string?)c["sourceLine"]}";
            expiryBox.Items.Clear();
            var exps = c["expiries"]!.AsArray();
            foreach (var e in exps) expiryBox.Items.Add($"{(string)e!["label"]!}  ({(string)e["dteText"]!})");
            expiryBox.SelectedIndex = exps.Select((e, i) => (e, i)).FirstOrDefault(x => (bool?)x.e!["selected"] == true).i;
            // A preset becomes its legs, so later edits keep them.
            if (v["strategy"]?["legs"] is JsonArray sl)
                strategy = new JsonObject
                {
                    ["name"] = (string?)v["strategy"]!["name"],
                    ["legs"] = new JsonArray(sl.Select(l => (JsonNode)new JsonObject { ["kind"] = l!["kind"]!.DeepClone(), ["quantity"] = l["quantity"]!.DeepClone(), ["strike"] = l["strike"]!.DeepClone(), ["expiry"] = l["expiry"]!.DeepClone(), ["price"] = l["price"]!.DeepClone(), ["iv"] = l["iv"]!.DeepClone() }).ToArray()),
                };
            chainHost.Content = ChainGrid(c, AddLeg);
            var pay = v["payoff"] as JsonObject;
            side.Content = pay == null ? emptyPanel : strategyPanel;
            legs.Children.Clear();
            var legArr = v["strategy"]?["legs"]?.AsArray() ?? new JsonArray();
            for (int i = 0; i < legArr.Count; i++)
            {
                var l = legArr[i]!;
                var row = new Grid { ColumnSpacing = 8 };
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(40) });
                row.ColumnDefinitions.Add(new ColumnDefinition());
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var qty = new TextBlock { Text = (string)l["quantityText"]!, FontWeight = FontWeights.SemiBold, Foreground = HexBrush((string)l["quantityColor"]!), VerticalAlignment = VerticalAlignment.Center };
                var iv = (string?)l["ivText"] is { Length: > 0 } ivt ? $"  ·  IV {ivt}%" : "";
                var desc = new TextBlock { Text = $"{(string)l["kindName"]!} {(string)l["strikeText"]!}   {(string)l["expiryLabel"]!}  ·  {(string)l["priceText"]!}{iv}", VerticalAlignment = VerticalAlignment.Center };
                var idx = i;
                // The leg's strike and expiry, picked from what the chain lists (the strikes its table shows, its
                // expiries). The core prices the leg again (no price or IV sent).
                if ((string?)l["kind"] != "U")
                {
                    var strike = (double?)l["strike"] ?? 0;
                    var ks = (c["rows"] as JsonArray ?? new JsonArray()).Where(r => r?["strike"] != null).Select(r => ((double)r!["strike"]!, (string?)r["strikeText"] ?? "")).ToList();
                    if (!ks.Any(k => k.Item1 == strike)) { ks.Add((strike, (string?)l["strikeText"] ?? "")); ks.Sort((a, b) => a.Item1.CompareTo(b.Item1)); }
                    var es = exps.Where(e => e?["t"] != null).Select(e => ((double)e!["t"]!, (string?)e["label"] ?? "")).ToList();
                    var day = (string?)l["expiryDay"];
                    var picks = new[] { ("strike", ks, ks.FindIndex(k => k.Item1 == strike), "Strike", 2), ("expiry", es, exps.ToList().FindIndex(e => (string?)e?["day"] == day), "Expiry of this leg", 3) };
                    foreach (var (which, items, sel, tip, col) in picks)
                    {
                        if (items.Count == 0) continue;
                        var cb = new ComboBox { MinWidth = 84, VerticalAlignment = VerticalAlignment.Center };
                        foreach (var it in items) cb.Items.Add(it.Item2);
                        cb.SelectedIndex = sel;
                        ToolTipService.SetToolTip(cb, tip);
                        cb.SelectionChanged += (_, _) =>
                        {
                            if (syncing || cb.SelectedIndex < 0 || cb.SelectedIndex == sel) return;
                            if (strategy?["legs"] is JsonArray a && idx < a.Count && a[idx] is JsonObject leg)
                            {
                                leg[which] = items[cb.SelectedIndex].Item1;
                                leg.Remove("price"); leg.Remove("iv");
                                _ = Refresh();
                            }
                        };
                        Grid.SetColumn(cb, col);
                        row.Children.Add(cb);
                    }
                }
                var rm = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, Padding = new Thickness(6) };
                ToolTipService.SetToolTip(rm, "Remove this leg");
                rm.Click += (_, _) => { strategy?["legs"]?.AsArray().RemoveAt(idx); _ = Refresh(); };
                Grid.SetColumn(desc, 1); Grid.SetColumn(rm, 4);
                row.Children.Add(qty); row.Children.Add(desc); row.Children.Add(rm);
                legs.Children.Add(row);
            }
            if (pay != null)
            {
                ops = (string?)pay["ops"] ?? "[]";
                payoff.Invalidate();
                daysSlider.Maximum = Math.Max(1, (double?)pay["maxDays"] ?? 30);
                daysSlider.Value = (double?)pay["daysForward"] ?? 0;
                daysLabel.Text = $"P&L on {(string?)pay["dateLabel"]} (orange)";
                ivSlider.Value = ((double?)pay["ivShift"] ?? 0) * 100;
                ivLabel.Text = $"IV shift {(string?)pay["ivShiftText"]}";
                stats.Children.Clear();
                stats.RowDefinitions.Clear();
                var rows = pay["rows"]!.AsArray();
                for (int i = 0; i < rows.Count; i++)
                {
                    if (i % 3 == 0) stats.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                    var p = new StackPanel();
                    p.Children.Add(new TextBlock { Text = (string)rows[i]![0]!, FontSize = 11, Foreground = Secondary });
                    p.Children.Add(new TextBlock { Text = (string)rows[i]![1]!, FontWeight = FontWeights.SemiBold });
                    Grid.SetRow(p, i / 3); Grid.SetColumn(p, i % 3);
                    stats.Children.Add(p);
                }
                note.Text = (string?)pay["note"] ?? "";
            }
            syncing = false;
        }

        expiryBox.SelectionChanged += (_, _) =>
        {
            if (syncing || last == null || expiryBox.SelectedIndex < 0) return;
            expiry = (double?)last["chain"]!["expiries"]![expiryBox.SelectedIndex]!["t"];
            _ = Refresh();
        };
        daysSlider.ValueChanged += (_, e) => { if (!syncing) { days = Math.Round(e.NewValue); _ = Refresh(); } };
        ivSlider.ValueChanged += (_, e) => { if (!syncing) { ivShift = Math.Round(e.NewValue) / 100; _ = Refresh(); } };
        clear.Click += (_, _) => { strategy = null; view = null; _ = Refresh(); };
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
        double Spot() => (double?)last?["payoff"]?["spot"] ?? (double?)last?["chain"]?["underlying"] ?? 0;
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
            strategy = new JsonObject
            {
                ["name"] = (string?)b["strategy"]!["name"] ?? "Strategy",
                ["legs"] = new JsonArray(bl.Select(l => (JsonNode)new JsonObject { ["kind"] = l!["kind"]!.DeepClone(), ["quantity"] = l["quantity"]!.DeepClone(), ["strike"] = l["strike"]!.DeepClone(), ["expiry"] = l["expiry"]!.DeepClone(), ["price"] = l["price"]!.DeepClone(), ["iv"] = l["iv"]!.DeepClone() }).ToArray()),
            };
            var exps = bl.Where(l => (string?)l!["kind"] != "S").Select(l => (double?)l!["expiry"]).Where(e => e != null).ToList();
            if (exps.Count > 0) expiry = exps.Min();
            view = b["strategy"]!["view"] is JsonObject bv && bv["lo"] != null ? (JsonObject)bv.DeepClone() : null;
            days = (double?)b["daysForward"] ?? 0;
            ivShift = (double?)b["ivShift"] ?? 0;
            return true;
        }
        if (fromBuilder) TakeBuilder();
        optionsFromBuilder = () => { if (TakeBuilder()) _ = Refresh(); };
        dlg.Closed += (_, _) => optionsFromBuilder = null;

        var flyout = new MenuFlyout();
        foreach (var g in Native.Call(new JsonObject { ["fn"] = "optionsView", ["symbol"] = "", ["demo"] = false }.ToJsonString()) is var s && JsonNode.Parse(s)?["presets"]?.AsArray() is JsonArray groups ? groups : new JsonArray())
        {
            var sub = new MenuFlyoutSubItem { Text = (string)g!["group"]! };
            foreach (var p in g["presets"]!.AsArray())
            {
                var name = (string)p!["name"]!;
                var item = new MenuFlyoutItem { Text = name };
                ToolTipService.SetToolTip(item, (string?)p["blurb"]);
                item.Click += (_, _) => { strategy = new JsonObject { ["preset"] = name }; days = 0; view = null; _ = Refresh(); };
                sub.Items.Add(item);
            }
            flyout.Items.Add(sub);
        }
        presetsButton.Flyout = flyout;

        // Saved strategies (strategies.json): load or delete; Save… keeps the one in the window under a name.
        var savedButton = new DropDownButton { Content = "Saved" };
        ToolTipService.SetToolTip(savedButton, "Strategies you saved: load or delete");
        var savedMenu = new MenuFlyout();
        savedMenu.Opening += (_, _) =>
        {
            savedMenu.Items.Clear();
            var list = OptionsCommand("list_strategies", new JsonObject())?["result"] as JsonArray ?? new JsonArray();
            if (list.Count == 0) savedMenu.Items.Add(new MenuFlyoutItem { Text = "No saved strategies", IsEnabled = false });
            foreach (var st in list)
            {
                var name = (string?)st!["name"] ?? "";
                var first = st["legs"]?.AsArray().Select(l => (string?)l!["expiry"]).Where(e => e is { Length: > 0 }).OrderBy(e => e).FirstOrDefault();
                var sub = new MenuFlyoutSubItem { Text = $"{name} · {Native.Display((string?)st["symbol"] ?? "")}{(first != null ? " · " + first : "")}" };
                var load = new MenuFlyoutItem { Text = "Load" };
                load.Click += (_, _) => OptionsCommand("load_strategy", new JsonObject { ["name"] = name });
                var del = new MenuFlyoutItem { Text = "Delete" };
                del.Click += (_, _) => OptionsCommand("delete_strategy", new JsonObject { ["name"] = name });
                sub.Items.Add(load);
                sub.Items.Add(del);
                savedMenu.Items.Add(sub);
            }
        };
        savedButton.Flyout = savedMenu;
        var saveButton = new Button { Content = "Save…" };
        var saveName = new TextBox { Header = "Name", Width = 220 };
        var saveOk = new Button { Content = "Save", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var saveNote = new TextBlock { Text = "Saved on this computer, in strategies.json.", FontSize = 11, Foreground = Secondary };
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
        var columnsButton = new DropDownButton { Content = "Columns" };
        ToolTipService.SetToolTip(columnsButton, "Choose the columns, greeks included");
        var colPanel = new StackPanel { Spacing = 2, MinWidth = 240 };
        void BuildColumns()
        {
            colPanel.Children.Clear();
            colPanel.Children.Add(new TextBlock { Text = "Columns (Each Side)", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 0, 0, 4) });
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
            var two = new CheckBox { Content = "Only strikes with both a call and a put", IsChecked = twoSided, MinWidth = 0 };
            ToolTipService.SetToolTip(two, "Index weeklies list many strikes on one side only; hiding them keeps each row a call and a put");
            two.Click += (_, _) => { twoSided = two.IsChecked == true; SetFilePref("options.twoSided", twoSided); _ = Refresh(); };
            colPanel.Children.Add(two);
            colPanel.Children.Add(new TextBlock { Text = "Empty columns (no volume or open interest from the source) are hidden.", FontSize = 11, Foreground = Secondary, TextWrapping = TextWrapping.Wrap, MaxWidth = 260 });
            colPanel.Children.Add(new MenuFlyoutSeparator());
            var reset = new Button { Content = "Reset to Defaults" };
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
        host.Children.Clear();
        var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        top.Children.Add(expiryBox);
        top.Children.Add(presetsButton);
        top.Children.Add(savedButton);
        top.Children.Add(columnsButton);
        top.Children.Add(subtitle);
        var body = new Grid { ColumnSpacing = 16, RowSpacing = 10 };
        body.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        body.RowDefinitions.Add(new RowDefinition());
        body.ColumnDefinitions.Add(new ColumnDefinition());
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumnSpan(top, 2);
        body.Children.Add(top);
        Grid.SetRow(chainHost, 1);
        body.Children.Add(chainHost);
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

    /// <summary>Calls | strike | puts. Each side's cells are one target: click buys, right-click sells.</summary>
    private UIElement ChainGrid(JsonNode c, Action<string, int, double, double?> addLeg)
    {
        var cols = c["columns"]!.AsArray().Select(x => ((string)x!["key"]!, (string)x["title"]!)).ToList();
        int n = cols.Count;
        var grid = new Grid { ColumnSpacing = 0 };
        for (int i = 0; i < 2 * n + 1; i++) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var tint = HexBrush((string)c[IsDark ? "itmTintDark" : "itmTint"]!);
        var held = new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(56, 0x29, 0x62, 0xFF));
        int r = 0;
        void Add(UIElement e, int row, int col, int span = 1) { Grid.SetRow((FrameworkElement)e, row); Grid.SetColumn((FrameworkElement)e, col); Grid.SetColumnSpan((FrameworkElement)e, span); grid.Children.Add(e); }
        void NewRow() => grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        NewRow();
        Add(new TextBlock { Text = "Calls", FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center }, r, 0, n);
        Add(new TextBlock { Text = "Puts", FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center }, r, n + 1, n);
        r++; NewRow();
        for (int i = 0; i < n; i++)
        {
            Add(Head(cols[i].Item2), r, i);
            Add(Head(cols[i].Item2), r, n + 1 + (n - 1 - i));
        }
        Add(new TextBlock { Text = "Strike", FontSize = 11, FontWeight = FontWeights.SemiBold, Margin = new Thickness(14, 0, 14, 4), HorizontalAlignment = HorizontalAlignment.Center }, r, n);
        r++;
        var spot = (int?)c["spotIndex"] ?? 0;
        var rows = c["rows"]!.AsArray();
        var exp = (double?)c["expiry"]?["t"];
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
                    Grid.SetColumn(tb, i);
                    panel.Children.Add(tb);
                }
                if (cell != null)
                {
                    ToolTipService.SetToolTip(panel, $"{(string)cell["buyHint"]!} · right-click: {(string)cell["sellHint"]!}");
                    var strike = (double)row["strike"]!;
                    panel.Tapped += (_, _) => addLeg(kind, 1, strike, exp);
                    panel.RightTapped += (_, e) => { e.Handled = true; addLeg(kind, -1, strike, exp); };
                    if (panel.Background == null) panel.Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                }
                Add(panel, r, side == "call" ? 0 : n + 1, n);
            }
            var atm = (bool)row["atm"]!;
            Add(new TextBlock { Text = (string)row["strikeText"]!, FontWeight = FontWeights.SemiBold, FontSize = 12, Margin = new Thickness(14, 3, 14, 3), HorizontalAlignment = HorizontalAlignment.Center, Foreground = atm ? HexBrush((string)c["accent"]!) : (Brush)Application.Current.Resources["TextFillColorPrimaryBrush"] }, r, n);
            r++;
        }
        return grid;

        TextBlock Head(string t) => new() { Text = t, FontSize = 11, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 0, 6, 4) };
    }
}
