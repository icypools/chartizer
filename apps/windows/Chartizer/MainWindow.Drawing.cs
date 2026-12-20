using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The drawing tools: a floating toolbar over the chart's left edge (favorites, more tools, magnet, and
/// color and delete for the selected drawing), as on the Mac. Placing, selecting and dragging go through the core.</summary>
public sealed partial class MainWindow
{
    private readonly List<(string Name, ToggleButton Button)> toolButtons = new();
    private ToggleButton? magnetButton, cursorButton;
    private ToggleButton? lockButton;
    private Button? drawColorButton, deleteDrawingButton;
    private bool syncingTools;
    private Border? toolRailHost;
    private StackPanel? toolRail;

    /// <summary>prefs.json "draw.railCollapsed": the strip folded to one button (the Mac's toolRailCollapsed).</summary>
    private bool ToolRailFolded
    {
        get
        {
            try { return File.Exists(PrefsPath) && (bool?)JsonNode.Parse(ReadUser(PrefsPath) ?? "null")?["draw.railCollapsed"] == true; }
            catch (System.Text.Json.JsonException) { return false; }
        }
    }

    /// <summary>Folds the drawing-tools strip to one button, or shows it in full; kept in prefs.json (only when folded,
    /// as the default is shown).</summary>
    /// <summary>The "More drawing tools" button and its tools (CI: the menu with the tool in use checked).</summary>
    private (Button Button, List<string> Names)? moreTools;

    private void SetToolRailFolded(bool folded, bool save = true)
    {
        if (save)
        {
            JsonObject file;
            try { file = File.Exists(PrefsPath) ? JsonNode.Parse(ReadUser(PrefsPath) ?? "null") as JsonObject ?? new() : new(); }
            catch (System.Text.Json.JsonException) { file = new(); }
            if (folded) file["draw.railCollapsed"] = true; else file.Remove("draw.railCollapsed");
            Directory.CreateDirectory(ConfigDir);
            WriteUser(PrefsPath, file.ToJsonString(new System.Text.Json.JsonSerializerOptions { WriteIndented = true }));
        }
        if (toolRailHost == null || toolRail == null) return;
        if (folded)
        {
            var open = new Button
            {
                Content = new FontIcon { Glyph = "\uE70F", FontSize = 15 }, Width = 36, Height = 34, Padding = new Thickness(0),
                Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0),
            };
            ToolTipService.SetToolTip(open, "Show drawing tools");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(open, "Show drawing tools");
            open.Click += (_, _) => SetToolRailFolded(false);
            toolRailHost.Child = new Border { Child = open, Padding = new Thickness(4) };
        }
        else toolRailHost.Child = toolRail;
    }

    private static PathIcon Glyph(string path) => new()
    {
        Data = (Geometry)XamlBindingHelper.ConvertValue(typeof(Geometry), path), Width = 16, Height = 16,
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
    };

    private void SetTool(string? name)
    {
        Cmd(new JsonObject { ["cmd"] = "setTool", ["tool"] = name });
        RefreshDrawTools();
        Canvas.Invalidate();
    }

    private void BuildDrawTools()
    {
        var tools = Cmd(new { cmd = "tools" })?.AsArray() ?? new JsonArray();
        var icons = Cmd(new { cmd = "icons" });
        var bar = new StackPanel { Spacing = 2, Padding = new Thickness(4) };
        Button Plain(UIElement content, string tip)
        {
            var b = new Button { Content = content, Width = 36, Height = 34, Padding = new Thickness(0), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
            ToolTipService.SetToolTip(b, tip);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
            return b;
        }
        // Fold the strip to one button (as the Mac's chevron at its top).
        var fold = Plain(new FontIcon { Glyph = "\uE76B", FontSize = 10, Opacity = 0.7 }, "Hide drawing tools");
        fold.Height = 20;
        fold.Click += (_, _) => SetToolRailFolded(true);
        bar.Children.Add(fold);
        // The cursor: lit while no tool is being placed; a click puts the tool down (the Mac's).
        cursorButton = new ToggleButton { Content = new FontIcon { Glyph = "\uE8B0", FontSize = 14 }, Width = 36, Height = 34, Padding = new Thickness(0), BorderThickness = new Thickness(0) };
        ToolTipService.SetToolTip(cursorButton, "Cursor");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(cursorButton, "Cursor");
        cursorButton.Click += (_, _) => { if (!syncingTools) SetTool(null); };
        bar.Children.Add(cursorButton);
        bar.Children.Add(new MenuFlyoutSeparator());
        foreach (var t in tools.Where(t => (bool?)t!["favorite"] == true))
        {
            var name = (string?)t!["name"] ?? "";
            var b = new ToggleButton { Content = Glyph((string?)t["icon"] ?? ""), Width = 36, Height = 34, Padding = new Thickness(0), BorderThickness = new Thickness(0) };
            ToolTipService.SetToolTip(b, name);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, name);
            b.Click += (_, _) => { if (!syncingTools) SetTool(b.IsChecked == true ? name : null); };
            toolButtons.Add((name, b));
            bar.Children.Add(b);
        }
        var more = Plain(new FontIcon { Glyph = "", FontSize = 14 }, "More drawing tools");
        var menu = new MenuFlyout { Placement = FlyoutPlacementMode.Right };
        var moreItems = new List<(string Name, ToggleMenuFlyoutItem Item)>();
        foreach (var t in tools.Where(t => (bool?)t!["favorite"] != true))
        {
            var name = (string?)t!["name"] ?? "";
            // The tool being placed is checked (MenuChoice on the Mac).
            var item = new ToggleMenuFlyoutItem { Text = name, Icon = Glyph((string?)t["icon"] ?? "") };
            item.Click += (_, _) => SetTool(item.IsChecked ? name : null);
            menu.Items.Add(item);
            moreItems.Add((name, item));
        }
        menu.Opening += (_, _) =>
        {
            var tool = (string?)Cmd(new { cmd = "drawState" })?["tool"];
            foreach (var (n, i) in moreItems) i.IsChecked = n == tool;
        };
        more.Flyout = menu;
        moreTools = (more, moreItems.Select(m => m.Name).ToList());
        bar.Children.Add(more);
        bar.Children.Add(new MenuFlyoutSeparator());
        magnetButton = new ToggleButton { Content = Glyph((string?)icons?["magnet"] ?? ""), Width = 36, Height = 34, Padding = new Thickness(0), BorderThickness = new Thickness(0) };
        ToolTipService.SetToolTip(magnetButton, "Magnet: snap points to the nearest high, low, open or close");
        magnetButton.Click += (_, _) => { Cmd(new { cmd = "magnet", on = magnetButton.IsChecked == true }); SaveChartSettings(); };
        bar.Children.Add(magnetButton);
        // Lock chart in place: no moving, zooming or drawing by hand until unlocked (the core refuses the gestures).
        lockButton = new ToggleButton { Content = new FontIcon { Glyph = "\uE785", FontSize = 14 }, Width = 36, Height = 34, Padding = new Thickness(0), BorderThickness = new Thickness(0) };
        lockButton.Click += (_, _) => { Cmd(new { cmd = "lock", on = lockButton.IsChecked == true }); SaveChartSettings(); RefreshDrawTools(); Canvas.Invalidate(); };
        bar.Children.Add(lockButton);
        drawColorButton = Plain(new Border(), "Drawing color");
        bar.Children.Add(drawColorButton);
        deleteDrawingButton = Plain(new FontIcon { Glyph = "", FontSize = 14 }, "Delete drawing (Delete)");
        deleteDrawingButton.Click += (_, _) => DeleteSelectedDrawing();
        bar.Children.Add(deleteDrawingButton);
        var clear = Plain(new FontIcon { Glyph = "\uE74D", FontSize = 14 }, "Remove all drawings on this symbol");
        clear.Click += (_, _) => { Cmd(new { cmd = "clearDrawings" }); SaveChartSettings(); RefreshDrawTools(); Canvas.Invalidate(); };
        bar.Children.Add(clear);
        var host = new Border
        {
            Child = bar, CornerRadius = new CornerRadius(8), Margin = new Thickness(8, 0, 0, 0),
            HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center,
            Background = (Brush)Application.Current.Resources["AcrylicInAppFillColorDefaultBrush"],
            BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"], BorderThickness = new Thickness(1),
        };
        ChartGrid.Children.Add(host);
        (toolRailHost, toolRail) = (host, bar);
        if (ToolRailFolded) SetToolRailFolded(true, save: false);
        Root.KeyDown += (_, e) =>
        {
            if (e.OriginalSource is TextBox or AutoSuggestBox) return;
            if (e.Key == Windows.System.VirtualKey.Escape) { SetTool(null); SelectSeries(null); e.Handled = true; }
            else if (e.Key is Windows.System.VirtualKey.Delete or Windows.System.VirtualKey.Back)
            {
                if (!DeleteSelectedSeries()) DeleteSelectedDrawing();
                e.Handled = true;
            }
        };
        RefreshDrawTools();
        InitSeriesMenu();
    }

    private void DeleteSelectedDrawing()
    {
        Cmd(new { cmd = "deleteSelected" });
        SaveChartSettings();
        RefreshDrawTools();
        Canvas.Invalidate();
    }

    /// <summary>Syncs the toolbar with the core: the tool being placed, magnet, the selection's color and delete.</summary>
    private void RefreshDrawTools()
    {
        var ds = Cmd(new { cmd = "drawState" });
        if (ds == null || magnetButton == null) return;
        syncingTools = true;
        foreach (var (name, b) in toolButtons) b.IsChecked = (string?)ds["tool"] == name;
        if (cursorButton != null) cursorButton.IsChecked = ds["tool"] == null;
        magnetButton.IsChecked = (bool?)ds["magnet"] == true;
        var locked = (bool?)ds["locked"] == true;
        lockButton!.IsChecked = locked;
        ((FontIcon)lockButton.Content).Glyph = locked ? "\uE72E" : "\uE785";
        ToolTipService.SetToolTip(lockButton, locked ? "Unlock chart (allow moving, zooming and drawing)" : "Lock chart in place");
        var selected = ds["selected"] != null;
        drawColorButton!.Visibility = deleteDrawingButton!.Visibility = selected ? Visibility.Visible : Visibility.Collapsed;
        if (selected)
        {
            var swatch = ColorButton((string?)ds["color"], c => { Cmd(new { cmd = "setDrawingColor", color = c }); SaveChartSettings(); Canvas.Invalidate(); });
            // Move the swatch and its picker onto the toolbar's button (detached first: an element has one parent).
            var (content, flyout) = (swatch.Content, swatch.Flyout);
            swatch.Content = null;
            swatch.Flyout = null;
            drawColorButton.Content = content;
            drawColorButton.Flyout = flyout;
        }
        syncingTools = false;
    }

    // Debug hook: CHARTIZER_DRAW_DEMO places one of each favorite tool once the chart has loaded (CI screenshots).
    private void DrawDemoIfAsked()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_DRAW_DEMO") is not { Length: > 0 }) return;
        lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
        Cmd(new { cmd = "demoDrawings" });
        RefreshDrawTools();
        Canvas.Invalidate();
    }
}
