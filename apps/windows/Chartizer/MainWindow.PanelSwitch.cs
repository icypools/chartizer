using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Chartizer;

/// <summary>A panel's title (Financials, Options, futures curve) as a button (PanelSymbolSwitcher on the Mac): click it
/// to search for another symbol and switch the panel to it in place; the chart follows, so closing the panel shows the
/// same symbol. Before typing, the current watchlist's symbols.</summary>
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
        flyout.Opening += (_, _) => flyout.Content = SwitcherSearch(symbol, s => { flyout.Hide(); if (s != symbol) pick(s); });
        button.Flyout = flyout;
        var outer = new StackPanel { Orientation = Orientation.Horizontal };
        outer.Children.Add(button);
        if (Debug("PANEL_SWITCH") != null)
            button.Loaded += async (_, _) => { await Ci.Delay(800); flyout.ShowAt(button); };
        return outer;
    }

    /// <summary>Closes a panel's dialog and opens the same panel for another symbol once it's gone (one dialog at a
    /// time); the chart switches too.</summary>
    private void SwitchPanel(ContentDialog dlg, string symbol, Func<string, Task> open)
    {
        dlg.Closed += (_, _) => _ = open(symbol).ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
        Does(new { op = "symbol", symbol });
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
        var matches = new Matches(panel, "panel", view =>
        {
            list.Items.Clear();
            foreach (var h in Arr(view["hits"]))
            {
                var row = SymbolRow(h!);
                if (Text(h, "symbol") == current) row.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 12, Opacity = 0.6 });
                list.Items.Add(row);
            }
            list.SelectedIndex = (int?)view["pick"] ?? -1;
            caption.Text = Text(view, "note");
            caption.Visibility = caption.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        });
        void Move(int step)
        {
            list.SelectedIndex = (int?)matches.View(step: step)["pick"] ?? -1;
            if (list.SelectedItem != null) list.ScrollIntoView(list.SelectedItem);
        }
        matches.Look("");
        list.ItemClick += (_, e) => { if (e.ClickedItem is StackPanel { Tag: string s }) pick(s); };
        box.TextChanged += (_, _) => matches.Look(box.Text);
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
