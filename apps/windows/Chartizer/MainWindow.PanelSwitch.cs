using System.Text.Json.Nodes;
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
        var caption = Caption();
        var list = new ListView { Height = 300, SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true };
        panel.Children.Add(box);
        panel.Children.Add(caption);
        panel.Children.Add(list);
        // The core's rows (list_ui.rs `search_view`): the shown list before typing, then the matches.
        Matches matches = null!;
        matches = new(this, true, view =>
        {
            list.Items.Clear();
            foreach (var h in matches.Hits)
            {
                var row = SymbolRow(h);
                if (h.Symbol.Equals(current, StringComparison.OrdinalIgnoreCase)) row.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 12, Opacity = 0.6 });
                list.Items.Add(row);
            }
            if (list.Items.Count > 0) list.SelectedIndex = matches.Picked;
            caption.Text = Text(view, "note");
            caption.Visibility = caption.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        });
        void Move(int step)
        {
            if (matches.Hits.Count == 0) return;
            list.SelectedIndex = Math.Clamp(list.SelectedIndex + step, 0, matches.Hits.Count - 1);
            matches.Moved = matches.Hits[list.SelectedIndex].Symbol;
        }
        _ = matches.Look("");
        list.ItemClick += (_, e) => { if (e.ClickedItem is StackPanel { Tag: Hit h }) pick(h.Symbol); };
        box.TextChanged += (_, _) => _ = matches.Look(box.Text.Trim());
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Down) Move(1);
            else if (e.Key == Windows.System.VirtualKey.Up) Move(-1);
            else if (e.Key != Windows.System.VirtualKey.Enter) return;
            else if (matches.Choice(box.Text) is { } s) pick(s);
            e.Handled = true;
        };
        box.Loaded += (_, _) => box.Focus(FocusState.Programmatic);
        return panel;
    }
}
