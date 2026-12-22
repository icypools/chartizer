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
        var caption = new TextBlock { FontSize = 12, Foreground = Secondary };
        var list = new ListView { Height = 300, SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true };
        panel.Children.Add(box);
        panel.Children.Add(caption);
        panel.Children.Add(list);
        var (results, shownFor, token) = (new List<Hit>(), "", 0);
        string? moved = null;
        // The core's rows (list_ui.rs `search_view`): the shown list before typing, then the matches.
        void Show(string q, JsonNode? view)
        {
            (results, shownFor) = (Hits(view), q);
            list.Items.Clear();
            foreach (var h in results)
            {
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Tag = h.Symbol };
                var logo = Logo(h.Symbol, 20);
                logo.VerticalAlignment = VerticalAlignment.Center;
                row.Children.Add(logo);
                row.Children.Add(new TextBlock { Text = h.Display, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
                row.Children.Add(new TextBlock { Text = h.Name, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 220, VerticalAlignment = VerticalAlignment.Center });
                if (h.Symbol.Equals(current, StringComparison.OrdinalIgnoreCase)) row.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 12, Opacity = 0.6 });
                list.Items.Add(row);
            }
            // The row the arrow keys moved to stays picked when the online matches come.
            var at = results.FindIndex(h => h.Symbol == moved);
            if (list.Items.Count > 0) list.SelectedIndex = Math.Max(at, 0);
            caption.Text = (string?)view?["caption"] ?? "";
            caption.Visibility = caption.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        }
        async void Look()
        {
            var (q, t) = (box.Text.Trim(), ++token);
            moved = null;
            var local = await SearchView(new JsonObject { ["q"] = q, ["panel"] = true });
            Show(q, local);
            if (q.Length == 0) return;
            await Ci.Delay((int?)local?["pauseMs"] ?? 0);
            if (t != token) return;
            var online = await SearchView(new JsonObject { ["q"] = q, ["online"] = true });
            if (t == token) Show(q, online);
        }
        void Move(int step)
        {
            if (results.Count == 0) return;
            list.SelectedIndex = Math.Clamp(list.SelectedIndex + step, 0, results.Count - 1);
            moved = results[list.SelectedIndex].Symbol;
        }
        Look();
        list.ItemClick += (_, e) => { if (e.ClickedItem is StackPanel { Tag: string s }) pick(s); };
        box.TextChanged += (_, _) => Look();
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Down) Move(1);
            else if (e.Key == Windows.System.VirtualKey.Up) Move(-1);
            else if (e.Key != Windows.System.VirtualKey.Enter) return;
            else if (SearchChoice(box.Text, results.ElementAtOrDefault(list.SelectedIndex), shownFor) is { } s) pick(s);
            e.Handled = true;
        };
        box.Loaded += (_, _) => box.Focus(FocusState.Programmatic);
        return panel;
    }
}
