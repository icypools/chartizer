using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Chartizer;

/// <summary>The core's keyboard shortcuts (shortcuts.rs); typing a letter or digit over the chart starts a
/// symbol search with it. Text fields keep their own keys.</summary>
public sealed partial class MainWindow
{
    private static readonly Lazy<List<JsonNode>> ShortcutItems = new(() =>
        (Call(new { fn = "shortcuts" })?["groups"]?.AsArray() ?? new JsonArray()).SelectMany(g => g!["items"]!.AsArray()).Select(i => i!).ToList());

    /// <summary>The keys pressed as the core's table writes them ("mod+shift+k", "alt+return").</summary>
    private static string Combo(KeyRoutedEventArgs e)
    {
        static bool Down(VirtualKey k) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var shift = Down(VirtualKey.Shift);
        // The comma and slash keys have no VirtualKey name; a question mark is typed with Shift.
        var name = (int)e.Key switch
        {
            188 => ",", 191 => shift ? "?" : "/", (int)VirtualKey.Enter => "return", (int)VirtualKey.Back => "backspace", _ => e.Key.ToString().ToLowerInvariant(),
        };
        return (Down(VirtualKey.Control) ? "mod+" : "") + (shift && name != "?" ? "shift+" : "") + (Down(VirtualKey.Menu) ? "alt+" : "") + name;
    }

    private static bool Has(string id, string combo) =>
        ShortcutItems.Value.FirstOrDefault(i => (string?)i["id"] == id)?["keys"]!.AsArray().Any(k => (string?)k == combo) == true;

    /// <summary>The shortcut the keys pressed are for (the search's own ones aside: MainWindow.Search.cs).</summary>
    private static string? Shortcut(KeyRoutedEventArgs e)
    {
        var combo = Combo(e);
        return ShortcutItems.Value.Select(i => (string)i["id"]!).FirstOrDefault(id => id is not ("searchCompare" or "searchAdd") && Has(id, combo));
    }

    /// <summary>Every shortcut with what it does (Ctrl+?), the core's groups.</summary>
    private async Task OpenShortcuts()
    {
        var panel = new StackPanel { Spacing = 6, MinWidth = 380 };
        foreach (var g in Call(new { fn = "shortcuts" })?["groups"]?.AsArray() ?? new JsonArray())
        {
            panel.Children.Add(new TextBlock { Text = (string?)g?["title"], Style = (Microsoft.UI.Xaml.Style)Microsoft.UI.Xaml.Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Microsoft.UI.Xaml.Thickness(0, 8, 0, 0) });
            foreach (var i in g?["items"]?.AsArray() ?? new JsonArray())
                panel.Children.Add(new Grid
                {
                    Children =
                    {
                        new TextBlock { Text = (string?)i?["label"] },
                        new TextBlock { Text = (string?)i?["text"], Foreground = Secondary, HorizontalAlignment = Microsoft.UI.Xaml.HorizontalAlignment.Right },
                    },
                });
        }
        await new ContentDialog
        {
            Title = W("keyboardShortcuts"), Content = new ScrollViewer { Content = panel, MaxHeight = 560, Padding = new Microsoft.UI.Xaml.Thickness(0, 0, 16, 0) },
            PrimaryButtonText = W("done"), DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        }.ShowAsync();
    }

    /// <summary>Runs the shortcut by the core's name for it (windows/menu.rs `run`); those of the watchlist while the keys go to
    /// it, those of the chart's drawings in their own place (BuildDrawTools).</summary>
    private bool HandleShortcut(KeyRoutedEventArgs e)
    {
        if (Shortcut(e) is not { } id) return false;
        if (e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox && id != "settings") return false;
        switch (id)
        {
            case "stopDrawing" or "delete": return false;
            case "previousSymbol" or "nextSymbol" or "flag" or "removeRow":
                if (e.OriginalSource is not Microsoft.UI.Xaml.DependencyObject at || !IsInside(at, Watchlist)) return false;
                ListKey(id);
                break;
            case "search": SearchFor(""); break;
            case "saveLayout": Run("save"); break;
            default: Run(id); break;
        }
        return true;
    }

    /// <summary>A key on the watchlist, for its picked row; the keys stay on the row of the chart's symbol.</summary>
    private async void ListKey(string id)
    {
        await RunWatchItem(id, new { symbol = Watchlist.SelectedItem is Row { IsSection: false } picked ? picked.Symbol : null });
        ShowNow();
        if (Watchlist.SelectedItem is not { } row) return;
        Watchlist.ScrollIntoView(row);
        Watchlist.UpdateLayout();
        (Watchlist.ContainerFromItem(row) as Control)?.Focus(Microsoft.UI.Xaml.FocusState.Keyboard);
    }

    /// <summary>A letter or digit, of any script, typed with nothing open over the window: the symbol search, starting with it.</summary>
    private void TypeToSearch(Microsoft.UI.Xaml.UIElement sender, CharacterReceivedRoutedEventArgs e)
    {
        if (e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox) return;
        if (Root.XamlRoot == null || VisualTreeHelper.GetOpenPopupsForXamlRoot(Root.XamlRoot).Count > 0) return;
        if ((string?)Call(new { fn = "searchStart", key = e.Character.ToString() })?["query"] is not { } start) return;
        e.Handled = true;
        SearchFor(start);
        // The caret after the typed letter (the box's inner TextBox), now and again on the next key: focus events
        // arrive later and may select the text after this line ran (NVDA, never VDA).
        if (FindChild<TextBox>(SymbolBox) is { } tb)
        {
            tb.SelectionStart = tb.Text.Length;
            void CaretToEnd(object s, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e)
            {
                tb.PreviewKeyDown -= CaretToEnd;
                if (tb.Text.Length > 0 && tb.SelectionLength == tb.Text.Length) tb.Select(tb.Text.Length, 0);
            }
            tb.PreviewKeyDown -= typedCaret;
            typedCaret = CaretToEnd;
            tb.PreviewKeyDown += CaretToEnd;
        }
    }

    /// <summary>The one-shot handler that puts the caret after a typed-to-open letter (replaced on each such letter).</summary>
    private Microsoft.UI.Xaml.Input.KeyEventHandler? typedCaret;

    private static T? FindChild<T>(Microsoft.UI.Xaml.DependencyObject parent) where T : Microsoft.UI.Xaml.DependencyObject
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var c = VisualTreeHelper.GetChild(parent, i);
            if (c is T t) return t;
            if (FindChild<T>(c) is { } found) return found;
        }
        return null;
    }
}
