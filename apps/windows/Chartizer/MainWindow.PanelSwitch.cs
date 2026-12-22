using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Chartizer;

/// <summary>A panel's title (Financials, Options, futures curve) as a button (PanelSymbolSwitcher on the Mac): click it
/// to search for another symbol and switch the panel to it in place; the chart follows, so closing the panel shows the
/// same symbol. Before typing, the current watchlist's symbols; local matches at once, online ones after a pause.</summary>
public sealed partial class MainWindow
{
    /// <summary>The title with a chevron; picking a symbol calls <paramref name="pick"/>.</summary>
    private StackPanel SwitcherTitle(string symbol, string text, out TextBlock label, Action<string> pick)
    {
        var inner = LogoTitle(symbol, text, out label);
        inner.Children.Add(new FontIcon { Glyph = "", FontSize = 12, Opacity = 0.6, VerticalAlignment = VerticalAlignment.Center });
        var button = new Button
        {
            Content = inner, Padding = new Thickness(4, 2, 6, 2), BorderThickness = new Thickness(0),
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
        };
        ToolTipService.SetToolTip(button, W("switchSymbol"));
        var flyout = new Flyout();
        flyout.Opening += (_, _) => flyout.Content = SwitcherSearch(symbol, s => { flyout.Hide(); if (!s.Equals(symbol, StringComparison.OrdinalIgnoreCase)) pick(s); });
        button.Flyout = flyout;
        var outer = new StackPanel { Orientation = Orientation.Horizontal };
        outer.Children.Add(button);
        if (Environment.GetEnvironmentVariable("CHARTIZER_PANEL_SWITCH") is { Length: > 0 })
            button.Loaded += async (_, _) => { await Ci.Delay(800); flyout.ShowAt(button); };
        return outer;
    }

    /// <summary>Closes a panel's dialog and opens the same panel for another symbol once it's gone (one dialog at a
    /// time); the chart switches too.</summary>
    private void SwitchPanel(ContentDialog dlg, string symbol, Func<string, Task> open)
    {
        dlg.Closed += (_, _) => _ = open(symbol).ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
        Load(symbol, null);
        dlg.Hide();
    }

    private UIElement SwitcherSearch(string current, Action<string> pick)
    {
        var panel = new StackPanel { Spacing = 8, Width = 380 };
        var box = new TextBox { PlaceholderText = W("switchPrompt") };
        var caption = new TextBlock { Text = CurrentListName, FontSize = 12, Foreground = Secondary };
        var list = new ListView { Height = 300, SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true };
        panel.Children.Add(box);
        panel.Children.Add(caption);
        panel.Children.Add(list);
        var results = new List<(string Symbol, string Name)>();
        void Show(List<(string Symbol, string Name)> hits)
        {
            results = hits;
            list.Items.Clear();
            foreach (var (s, n) in hits)
            {
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Tag = s };
                var logo = Logo(s, 20);
                logo.VerticalAlignment = VerticalAlignment.Center;
                row.Children.Add(logo);
                row.Children.Add(new TextBlock { Text = Native.Display(s), FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
                row.Children.Add(new TextBlock { Text = n, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 220, VerticalAlignment = VerticalAlignment.Center });
                if (s.Equals(current, StringComparison.OrdinalIgnoreCase)) row.Children.Add(new FontIcon { Glyph = "", FontSize = 12, Opacity = 0.6 });
                list.Items.Add(row);
            }
            if (list.Items.Count > 0) list.SelectedIndex = 0;
        }
        // Before typing: the current watchlist.
        Show(rows.Where(r => !r.IsSection).Select(r => (r.Symbol, r.Subtitle)).ToList());
        list.ItemClick += (_, e) => { if (e.ClickedItem is StackPanel { Tag: string s }) pick(s); };
        var token = 0;
        box.TextChanged += async (_, _) =>
        {
            var q = box.Text.Trim();
            caption.Visibility = q.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
            var t = ++token;
            if (q.Length == 0) { Show(rows.Where(r => !r.IsSection).Select(r => (r.Symbol, r.Subtitle)).ToList()); return; }
            var wl = WatchlistSymbolsJson();
            Show(Hits(Native.Search(q, wl, false)).Select(h => (h.Symbol, h.Name)).ToList());
            await Ci.Delay(150);
            if (t != token) return;
            var online = await Ci.Run(() => Native.Search(q, wl, true));
            if (t == token) Show(Hits(online).Select(h => (h.Symbol, h.Name)).ToList());
        };
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Down) { list.SelectedIndex = Math.Min(list.SelectedIndex + 1, list.Items.Count - 1); e.Handled = true; }
            else if (e.Key == Windows.System.VirtualKey.Up) { list.SelectedIndex = Math.Max(list.SelectedIndex - 1, 0); e.Handled = true; }
            else if (e.Key == Windows.System.VirtualKey.Enter)
            {
                var q = box.Text.Trim().ToUpperInvariant();
                if (list.SelectedIndex >= 0 && list.SelectedIndex < results.Count) pick(results[list.SelectedIndex].Symbol);
                else if (q.Length > 0) pick(q);
                e.Handled = true;
            }
        };
        box.Loaded += (_, _) => box.Focus(FocusState.Programmatic);
        return panel;
    }
}
