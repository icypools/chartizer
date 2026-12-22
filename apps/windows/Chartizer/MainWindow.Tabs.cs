using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Window tabs (macOS window tabs): windows sharing a tab group show one at a time, in the same place, with a
/// tab strip under the title bar listing the group (a tab's title is its window's, "NVDA · D"). Ctrl+T or Layout >
/// New tab opens a tab (its own charts, a copy of the active chart); the strip's + does the same, a tab's × closes
/// its window. Each tab is still a window (AI control's window numbers); the group and the shown tab are saved in
/// grid.json ("tabGroup", "tabShown").</summary>
public sealed partial class MainWindow
{
    private string? tabGroup;
    /// <summary>Hidden behind another tab of its group.</summary>
    private bool hiddenAsTab;
    private TabView? tabStrip;
    private bool syncingTabs;

    /// <summary>The windows of this one's tab group (itself alone when it has none), in window order.</summary>
    private List<MainWindow> TabMates() =>
        tabGroup == null ? new() { this } : OpenWindows.Where(w => w.tabGroup == tabGroup).ToList();

    /// <summary>The strip: a row under the title bar (collapsed while the window has no other tab).</summary>
    private void InitTabs()
    {
        tabGroup = (string?)startGrid?["tabGroup"];
        Root.RowDefinitions.Insert(1, new RowDefinition { Height = GridLength.Auto });
        foreach (var c in Root.Children.OfType<FrameworkElement>())
        {
            var r = Grid.GetRow(c);
            if (r >= 1) Grid.SetRow(c, r + 1);
        }
        tabStrip = new TabView
        {
            Visibility = Visibility.Collapsed, IsAddTabButtonVisible = true, TabWidthMode = TabViewWidthMode.SizeToContent,
            Margin = new Thickness(8, 0, 8, 4), CanReorderTabs = false, CanDragTabs = false,
        };
        tabStrip.AddTabButtonClick += (_, _) => OpenNewTab();
        tabStrip.TabCloseRequested += (_, e) => { if (e.Tab.Tag is MainWindow w) w.Close(); };
        tabStrip.SelectionChanged += (_, _) =>
        {
            if (syncingTabs || tabStrip.SelectedItem is not TabViewItem { Tag: MainWindow w } || w == this) return;
            ShowTab(w);
        };
        Grid.SetRow(tabStrip, 1);
        Grid.SetColumnSpan(tabStrip, 2);
        Root.Children.Add(tabStrip);
    }

    /// <summary>Rebuilds every window's strip (after a tab opens, closes or changes its title).</summary>
    private static void RefreshTabStrips()
    {
        foreach (var w in OpenWindows) w.RebuildTabStrip();
    }

    private void RebuildTabStrip()
    {
        if (tabStrip == null) return;
        var mates = TabMates();
        syncingTabs = true;
        try
        {
            tabStrip.TabItems.Clear();
            foreach (var m in mates)
            {
                var item = new TabViewItem { Header = m.AppWindow.Title, Tag = m, };
                tabStrip.TabItems.Add(item);
                if (m == this) tabStrip.SelectedItem = item;
            }
            tabStrip.Visibility = mates.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        }
        finally { syncingTabs = false; }
    }

    /// <summary>Shows tab <paramref name="target"/> of this window's group in this window's place.</summary>
    private void ShowTab(MainWindow target)
    {
        if (target == this) { Activate(); return; }
        var pos = AppWindow.Position;
        var size = AppWindow.Size;
        target.AppWindow.MoveAndResize(new Windows.Graphics.RectInt32(pos.X, pos.Y, size.Width, size.Height));
        target.hiddenAsTab = false;
        target.AppWindow.Show();
        target.Activate();
        if (target.tabGroup == tabGroup && tabGroup != null)
        {
            hiddenAsTab = true;
            AppWindow.Hide();
        }
        target.RebuildTabStrip();
        SaveGrid();
        target.SaveGrid();
    }

    /// <summary>A new tab beside this window (Ctrl+T): its own charts, starting with a copy of the active chart.</summary>
    private MainWindow OpenNewTab(string? symbol = null)
    {
        tabGroup ??= Guid.NewGuid().ToString();
        var start = ChartCopy();
        if (symbol is { Length: > 0 }) start["cells"]![0]!["symbol"] = symbol.Trim().ToUpperInvariant();
        start["tabGroup"] = tabGroup;
        var w = new MainWindow(Guid.NewGuid().ToString(), start);
        w.Activate();
        hiddenAsTab = true;
        AppWindow.Hide();
        SaveGrid();
        RefreshTabStrips();
        return w;
    }

    /// <summary>A closing tab: the next tab of its group shows in its place; a group of one is no group.</summary>
    private void TabClosed()
    {
        if (tabGroup == null) return;
        var rest = OpenWindows.Where(w => w.tabGroup == tabGroup && w != this).ToList();
        if (rest.Count > 0 && !hiddenAsTab && rest.All(w => w.hiddenAsTab)) ShowTab(rest[0]);
        if (rest.Count == 1) { rest[0].tabGroup = null; rest[0].SaveGrid(); }
        RefreshTabStrips();
    }

    /// <summary>At start: of each saved tab group, only the tab that was showing stays visible.</summary>
    private static void HideBackTabs()
    {
        foreach (var g in OpenWindows.Where(w => w.tabGroup != null).GroupBy(w => w.tabGroup))
        {
            var shown = g.FirstOrDefault(w => (bool?)w.startGrid?["tabShown"] != false) ?? g.First();
            foreach (var w in g)
            {
                if (w == shown) continue;
                w.hiddenAsTab = true;
                w.AppWindow.Hide();
            }
        }
        RefreshTabStrips();
    }

    /// <summary>AI control's list_tabs: each group (a window without tabs is a group of one) with the tab showing.</summary>
    private static JsonArray TabGroupsJson()
    {
        var groups = new JsonArray();
        var seen = new HashSet<MainWindow>();
        foreach (var w in OpenWindows)
        {
            if (!seen.Add(w)) continue;
            var mates = w.TabMates();
            foreach (var m in mates) seen.Add(m);
            var shown = mates.FirstOrDefault(m => !m.hiddenAsTab) ?? mates[0];
            groups.Add(new JsonObject
            {
                ["tabs"] = new JsonArray(mates.Select(m => (JsonNode)new JsonObject { ["window"] = m.WindowNumber, ["title"] = m.AppWindow.Title, ["key"] = m == LastActive }).ToArray()),
                ["showing"] = shown.WindowNumber,
            });
        }
        return groups;
    }
}
