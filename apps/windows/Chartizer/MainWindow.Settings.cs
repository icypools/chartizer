using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The indicators: the header's list to add them from, and their settings with the moving averages', the core's
/// pages (study_ui.rs, averages_ui.rs) with WinUI's controls.</summary>
public sealed partial class MainWindow
{
    private readonly TextBox indicatorSearch = new() { PlaceholderText = W("searchIndicators") };
    private readonly StackPanel indicatorRows = new();

    /// <summary>The Indicators flyout: "Settings…", a search, then the core's rows (menus.rs `indicator_picker`), read when it
    /// opens and while it is open.</summary>
    private void BuildIndicatorPicker()
    {
        var settings = new Button { Content = W("settingsMore"), HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left };
        settings.Click += (_, _) => { StudiesFlyout.Hide(); Run("studies"); };
        indicatorSearch.TextChanged += (_, _) => SyncStudiesMenu();
        StudiesFlyout.Content = new StackPanel { Spacing = 6, Width = 320, Children = { settings, indicatorSearch, new ScrollViewer { Content = indicatorRows, MaxHeight = 420 } } };
        StudiesFlyout.Opening += (_, _) => { indicatorSearch.Text = ""; SyncStudiesMenu(); };
    }

    private void SyncStudiesMenu()
    {
        indicatorRows.Children.Clear();
        TextBlock Small(string text, Thickness margin) => new() { Text = text, Opacity = 0.7, TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Margin = margin };
        void Row(JsonNode? it)
        {
            var b = new Button
            {
                Content = Ends(new TextBlock { Text = Text(it, "label") }, Small(Text(it, "detail"), default)), HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0),
            };
            AutomationProperties.SetName(b, Text(it, "label"));
            var (id, key) = (Text(it, "id"), (string?)it?["key"]);
            // (Its settings open over the window: the list makes way.)
            b.Click += (_, _) => { if (key != null) StudiesFlyout.Hide(); Run(id, key); };
            indicatorRows.Children.Add(b);
        }
        var answer = Cmd(new { cmd = "indicatorPicker", query = indicatorSearch.Text });
        foreach (var r in Arr(answer?["items"]))
        {
            if ((string?)r?["section"] is not { } title) { Row(r); continue; }
            indicatorRows.Children.Add(Small(title, new Thickness(12, 8, 0, 2)));
            foreach (var it in Arr(r["items"])) Row(it);
        }
        // What's on the chart, as the line under the Mac's picker.
        if ((string?)answer?["footer"] is { } footer) indicatorRows.Children.Add(Small(footer, new Thickness(12, 8, 12, 0)));
    }

    private static string Hex(Windows.UI.Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";

    /// <summary>A swatch that opens a color picker flyout.</summary>
    private static Button ColorButton(string? hex, Action<string> changed)
    {
        var swatch = new Microsoft.UI.Xaml.Shapes.Rectangle { Width = 22, Height = 22, RadiusX = 4, RadiusY = 4, Fill = HexBrush(hex) };
        var picker = new ColorPicker { Color = ParseColor(hex), IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorChannelTextInputVisible = false };
        picker.ColorChanged += (_, e) => { swatch.Fill = new SolidColorBrush(e.NewColor); changed(Hex(e.NewColor)); };
        return new Button { Content = swatch, Padding = new Thickness(5), Flyout = new Flyout { Content = picker }, VerticalAlignment = VerticalAlignment.Center };
    }

    /// <summary>The settings of what is on the chart: "studies" or "averages" (the dialog's two pages), or one legend line's
    /// alone ("st:&lt;id&gt;", "ma"), which closes once that is removed.</summary>
    private async Task OpenChartSettings(string page)
    {
        var only = page is "studies" or "averages" ? null : page.StartsWith("st:") ? page[3..] : page;
        var body = new ScrollViewer { Height = 520, Padding = new Thickness(0, 0, 12, 0) };
        var root = new StackPanel { Spacing = 8, Width = 600 };
        var dlg = new ContentDialog { Title = W("chartSettings"), Content = root, CloseButtonText = W("done"), XamlRoot = Root.XamlRoot };
        dlg.Resources["ContentDialogMaxWidth"] = 720.0;
        JsonNode? Page(string of) => Cmd(new { cmd = "studyPage", id = of });
        if (only is { } id)
        {
            dlg.Title = Text(Page(id), "title");
            void Show()
            {
                if (Page(id) is { } pg && pg["error"] == null) body.Content = StudyCard(id, pg, Show);
                else dlg.Hide();
            }
            Show();
        }
        else
        {
            var bar = new SelectorBar();
            bar.Items.Add(new SelectorBarItem { Text = W("indicators"), Icon = new FontIcon { Glyph = "\uE9D9" } });
            bar.Items.Add(new SelectorBarItem { Text = W("movingAverages"), Icon = new FontIcon { Glyph = "\uE8FD" } });
            void Show() => body.Content = bar.SelectedItem == bar.Items[1] ? StudyCard("ma", Page("ma")!, Show) : StudiesPanel(Show);
            bar.SelectedItem = bar.Items[page == "averages" ? 1 : 0];
            bar.SelectionChanged += (_, _) => Show();
            Show();
            root.Children.Add(bar);
        }
        root.Children.Add(body);
        await dlg.ShowAsync();
    }

    private static Grid LabeledRow(string label, FrameworkElement control)
    {
        var g = Ends(new TextBlock { Text = label }, control);
        g.MinHeight = 36;
        return g;
    }

    /// <summary>A button that runs an item which removes something ({"id", "label"}).</summary>
    private Button Trash(JsonNode? item, Action rebuild)
    {
        var b = IconButton("\uE74D", Text(item, "label"));
        var id = Text(item, "id");
        b.Click += (_, _) => { Run(id); rebuild(); };
        return b;
    }

    /// <summary>A card for each indicator on the chart.</summary>
    private StackPanel StudiesPanel(Action rebuild)
    {
        var panel = new StackPanel { Spacing = 10 };
        // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
        foreach (var b in Arr(Cmd(new { cmd = "builtins" })).Where(b => On(b, "on")))
        {
            var key = Text(b, "key");
            var card = new StackPanel { Spacing = 4 };
            card.Children.Add(Ends(Strong(Text(b, "title")), Trash(new JsonObject { ["id"] = "remove:" + key, ["label"] = W("removeIndicator") }, rebuild)));
            card.Children.Add(Caption(Text(b, "detail")));
            var shown = new ToggleSwitch { IsOn = !On(b, "hidden"), OnContent = "", OffContent = "", MinWidth = 0 };
            shown.Toggled += (_, _) => Run("toggleHidden", key);
            card.Children.Add(LabeledRow(W("shown"), shown));
            panel.Children.Add(Card(card));
        }
        foreach (var s in Arr(Cmd(new { cmd = "studies" })))
            panel.Children.Add(StudyCard(Text(s, "id"), Cmd(new { cmd = "studyPage", id = Text(s, "id") })!, rebuild));
        if (panel.Children.Count == 0)
            panel.Children.Add(new TextBlock { Text = W("noIndicators"), TextWrapping = TextWrapping.Wrap, Opacity = 0.7 });
        return panel;
    }

    /// <summary>The core's page of an indicator (study_ui.rs) or of the moving averages ("ma", averages_ui.rs).
    /// <paramref name="rebuild"/> draws it again.</summary>
    private Border StudyCard(string id, JsonNode pg, Action rebuild)
    {
        var averages = pg["items"] is JsonArray;
        var card = new StackPanel { Spacing = 4 };
        var (keep, reset) = DefaultButtons(pg["defaults"], () => Cmd(new { cmd = "saveStudyDefault", id }), to => { Cmd(new { cmd = "resetStudy", id, to }); rebuild(); });
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { keep, reset } };
        if (averages)
        {
            var add = new Button { Content = Text(pg, "add"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            add.Click += (_, _) => { Cmd(new { cmd = "averageAdd" }); rebuild(); };
            actions.Children.Add(add);
        }
        else actions.Children.Add(Trash(pg["remove"], rebuild));
        card.Children.Add(Ends(Strong(Text(pg, "title")), actions));
        var opened = false;
        foreach (var m in Arr(pg["items"])) card.Children.Add(Average(m!, rebuild, ref opened));
        foreach (var sec in Arr(pg["sections"]))
        {
            card.Children.Add(new TextBlock { Text = Text(sec, "title").ToUpperInvariant(), FontSize = 11, FontWeight = FontWeights.SemiBold, Opacity = 0.7, Margin = new Thickness(0, 6, 0, 0) });
            foreach (var r in Arr(sec?["rows"])) PageRow(card, id, r!, rebuild, ref opened);
        }
        // Something it tells is still loading (net volume's venues): drawn again when that is in.
        if (On(pg, "waits")) Follow(card, "charts", () => { if (!On(Cmd(new { cmd = "studyPage", id }), "waits")) rebuild(); });
        card.Children.Add(Caption(averages ? (string?)pg["empty"] ?? Text(pg, "help") : Text(pg, "footer")));
        return Card(card);
    }

    /// <summary>The averages opened in the editor: they stay open when the page is drawn again.</summary>
    private readonly HashSet<string> openAverages = new();

    /// <summary>One moving average: shown or not, its color, and its rows folded under its title. (A capture shows the first
    /// thing that unfolds <paramref name="opened"/>.)</summary>
    private Expander Average(JsonNode m, Action rebuild, ref bool opened)
    {
        var id = Text(m, "id");
        void Set(string field, JsonNode? value) => Cmd(new { cmd = "studyEdit", id = "ma", row = id, field, value });
        var shown = new CheckBox { IsChecked = On(m, "shown"), MinWidth = 0, Padding = new Thickness(0) };
        ToolTipService.SetToolTip(shown, W("averages.show"));
        AutomationProperties.SetName(shown, W("averages.show"));
        shown.Click += (_, _) => Set("shown", shown.IsChecked == true);
        var head = new StackPanel
        {
            Orientation = Orientation.Horizontal, Spacing = 12,
            Children = { shown, ColorButton((string?)m["color"], c => Set("color", c)), new TextBlock { Text = Text(m, "title"), VerticalAlignment = VerticalAlignment.Center } },
        };
        var body = new StackPanel { Spacing = 4 };
        var none = true;
        foreach (var r in Arr(m["rows"])) PageRow(body, "ma", r!, rebuild, ref none);
        var card = new Expander
        {
            Header = Ends(head, Trash(m["remove"], rebuild)), Content = body, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsExpanded = openAverages.Contains(id) || !opened && Debug("POPUP") != null,
        };
        opened = true;
        card.Expanding += (_, _) => openAverages.Add(id);
        card.Collapsed += (_, _) => openAverages.Remove(id);
        return card;
    }

    /// <summary>One row of the core's page with WinUI's controls; an edit goes back as the core's studyEdit. <paramref name="rebuild"/>
    /// draws the page again, for a row others come and go with, or whose notes follow the data it loads.</summary>
    private void PageRow(StackPanel card, string id, JsonNode r, Action rebuild, ref bool opened)
    {
        var row = (string?)r["id"] ?? "";
        var label = (string?)r["label"] ?? "";
        JsonNode? Send(JsonNode? value, string? field = null, string? item = null)
        {
            var page = Cmd(new JsonObject { ["cmd"] = "studyEdit", ["id"] = id, ["row"] = item ?? row, ["value"] = value, ["field"] = field });
            if (On(r, "redraw") || On(r, "loads")) DispatcherQueue.TryEnqueue(() => rebuild());
            return page;
        }
        double N(string k, double d = 0) => (double?)r[k] ?? d;
        switch ((string?)r["kind"])
        {
            case "number":
            case "percent":
            case "stepper":
            {
                // "Default 14", while it is another number.
                var hint = new TextBlock { Text = (string?)r["hint"] ?? "", FontSize = 11, Opacity = 0.7, VerticalAlignment = VerticalAlignment.Center };
                var nb = Number(label, N("value"), N("min"), N("max"), N("step", 1), v =>
                {
                    hint.Text = Text(Arr(Send(v)?["sections"]).SelectMany(s => Arr(s!["rows"])).FirstOrDefault(x => Text(x, "id") == row), "hint");
                });
                nb.Width = 150;
                ToolTipService.SetToolTip(nb, (string?)r["help"]);
                card.Children.Add(LabeledRow(label, new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { hint, nb } }));
                break;
            }
            case "choice":
            {
                card.Children.Add(LabeledRow(label, ChoiceBox(label, r["options"], r["value"], v => Send(v))));
                break;
            }
            case "line":
            {
                var body = new StackPanel { Spacing = 4 };
                body.Children.Add(LabeledRow(W("color"), ColorButton((string?)r["color"], c => Send(c, "color"))));
                if ((bool?)r["sized"] != false)
                {
                    var w = Number(W("width"), N("width"), N("minWidth"), N("maxWidth"), N("widthStep"), v => Send(v, "width"));
                    w.Width = 150;
                    body.Children.Add(LabeledRow(W("width"), w));
                }
                if ((bool?)r["dashable"] == true)
                {
                    var dashed = new CheckBox { Content = W("dashed"), IsChecked = (bool?)r["dashed"] == true };
                    dashed.Click += (_, _) => Send(dashed.IsChecked == true, "dashed");
                    body.Children.Add(dashed);
                }
                var visible = new ToggleSwitch { IsOn = (bool?)r["shown"] != false, OnContent = "", OffContent = "", MinWidth = 0 };
                AutomationProperties.SetName(visible, label);
                visible.Toggled += (_, _) => Send(visible.IsOn, "shown");
                card.Children.Add(new Expander
                {
                    Header = Ends(new TextBlock { Text = label }, visible), Content = body, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
                    IsExpanded = !opened && Debug("POPUP") != null,
                });
                opened = true;
                break;
            }
            case "levels":
            {
                var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                var show = new CheckBox { IsChecked = (bool?)r["shown"] != false, MinWidth = 0 };
                AutomationProperties.SetName(show, label);
                show.Click += (_, _) => Send(show.IsChecked == true);
                var text = new TextBox { Text = (string?)r["text"] ?? "", Width = 150 };
                ToolTipService.SetToolTip(text, (string?)r["help"]);
                var sent = text.Text;
                void SendLevels()
                {
                    if (text.Text == sent) return;
                    sent = text.Text;
                    Send(sent);
                }
                text.LostFocus += (_, _) => SendLevels();
                text.KeyDown += (_, e) =>
                {
                    if (e.Key != Windows.System.VirtualKey.Enter) return;
                    SendLevels();
                    e.Handled = true;
                };
                sp.Children.Add(show);
                sp.Children.Add(text);
                card.Children.Add(LabeledRow(label, sp));
                break;
            }
            case "toggle":
            {
                FrameworkElement control;
                if ((string?)r["detail"] is { } detail)
                {
                    var t = new CheckBox { Content = detail, IsChecked = (bool?)r["value"] == true, MinWidth = 0 };
                    t.Click += (_, _) => Send(t.IsChecked == true);
                    control = t;
                }
                else
                {
                    var t = new ToggleSwitch { IsOn = (bool?)r["value"] == true, OnContent = "", OffContent = "", MinWidth = 0 };
                    t.Toggled += (_, _) => Send(t.IsOn);
                    control = t;
                }
                AutomationProperties.SetName(control, label);
                card.Children.Add(LabeledRow(label, control));
                break;
            }
            case "toggles":
            {
                var boxes = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
                foreach (var it in r["items"]?.AsArray() ?? new JsonArray())
                {
                    var item = (string?)it?["id"];
                    var cb = new CheckBox { Content = (string?)it?["title"], IsChecked = (bool?)it?["value"] == true, MinWidth = 0 };
                    AutomationProperties.SetName(cb, (string?)it?["long"]);
                    cb.Click += (_, _) => Send(cb.IsChecked == true, item: item);
                    boxes.Children.Add(cb);
                }
                card.Children.Add(LabeledRow(label, boxes));
                break;
            }
            case "date":
            {
                var field = DateField(r, v => Send(v));
                field.Width = 250;
                card.Children.Add(LabeledRow(label, field));
                break;
            }
            case "heading":
                card.Children.Add(new TextBlock { Text = label, FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 6, 0, 0) });
                break;
            case "caption":
                card.Children.Add(Caption(label));
                break;
            case "note":
                card.Children.Add(new TextBlock { Text = label, Opacity = 0.7 });
                break;
        }
    }

    /// <summary>A combo box over the core's [{value, title}] options, showing the titles; changed gets the chosen value.</summary>
    private static ComboBox ChoiceBox(string? name, JsonNode? options, JsonNode? current, Action<JsonNode?> changed)
    {
        var opts = Arr(options);
        var values = opts.Select(o => o?["value"]?.ToJsonString()).ToList();
        var box = new ComboBox { ItemsSource = opts.Select(o => (string?)o?["title"] ?? "").ToList(), SelectedIndex = Math.Max(0, values.IndexOf(current?.ToJsonString())), Width = 190 };
        AutomationProperties.SetName(box, name);
        box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0) changed(opts[box.SelectedIndex]?["value"]?.DeepClone()); };
        return box;
    }
}
