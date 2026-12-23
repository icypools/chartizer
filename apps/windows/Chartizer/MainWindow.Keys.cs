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

    /// <summary>A shortcut as a menu shows it ("Ctrl+N").</summary>
    private static string KeyText(string id) => (string?)ShortcutItems.Value.FirstOrDefault(i => (string?)i["id"] == id)?["text"] ?? "";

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

    private bool HandleShortcut(KeyRoutedEventArgs e)
    {
        if (Shortcut(e) is not { } id) return false;
        if (e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox && id != "settings") return false;
        switch (id)
        {
            case "settings": _ = OpenPrefs(); return true;
            case "shortcuts": _ = OpenShortcuts(); return true;
            case "undo" or "redo": UndoRedo(id); return true;
            case "compare": CompareButton.Flyout?.ShowAt(CompareButton); return true;
            case "search": SymbolBox.Text = ""; SymbolBox.Focus(Microsoft.UI.Xaml.FocusState.Keyboard); return true;
            case "reload": Reload(); return true;
            case "financials": if (FinancialsButton.IsEnabled) _ = OpenFinancials(); return true;
            case "options": if (OptionsButton.IsEnabled) _ = OpenOptions(); return true;
            case "screener": _ = OpenScreener(); return true;
            case "indicators": StudiesButton.Flyout?.ShowAt(StudiesButton); return true;
            case "saveLayout": SaveLayoutShortcut(); return true;
            case "newWindow": OpenNewWindow(); return true;
            case "newTab": OpenNewTab(); return true;
        }
        // The rest are the watchlist's, while the keys go to it.
        if (e.OriginalSource is not Microsoft.UI.Xaml.DependencyObject at || !IsInside(at, Watchlist)) return false;
        var picked = Watchlist.SelectedItem is Row { IsSection: false } row ? row.Symbol : null;
        var fixedList = (bool?)listView?["readOnly"] == true;
        switch (id)
        {
            case "previousSymbol" or "nextSymbol": StepSymbol(picked, id == "previousSymbol"); return true;
            case "flag" when picked != null: FlagEdit(new JsonObject { ["op"] = "toggle", ["symbol"] = picked }); return true;
            case "removeRow" when picked != null && !fixedList: _ = RunWatchItem("remove", new JsonObject { ["symbol"] = picked }); return true;
        }
        return false;
    }

    /// <summary>The arrow keys on the watchlist: the next or previous symbol on the chart (list_ui.rs `step`).</summary>
    private void StepSymbol(string? from, bool back)
    {
        var to = (string?)ListCall("listStep", new JsonObject { ["collapsed"] = CollapsedSections().DeepClone(), ["symbol"] = from ?? Native.Symbol(chart), ["back"] = back })?["symbol"];
        if (to == null || to == from || rows.FirstOrDefault(r => !r.IsSection && r.Symbol == to) is not { } row) return;
        Watchlist.SelectedItem = row;
        Watchlist.ScrollIntoView(row);
        Watchlist.UpdateLayout();
        (Watchlist.ContainerFromItem(row) as Control)?.Focus(Microsoft.UI.Xaml.FocusState.Keyboard);
        Load(to, null);
    }

    /// <summary>A letter or digit, of any script, typed with nothing open over the window: the symbol search, starting with it.</summary>
    private void TypeToSearch(Microsoft.UI.Xaml.UIElement sender, CharacterReceivedRoutedEventArgs e)
    {
        if (e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox) return;
        if (Root.XamlRoot == null || VisualTreeHelper.GetOpenPopupsForXamlRoot(Root.XamlRoot).Count > 0) return;
        if ((string?)Call(new { fn = "searchStart", key = e.Character.ToString() })?["query"] is not { } start) return;
        e.Handled = true;
        typedSearch = true;
        SymbolBox.Text = start;
        // Programmatic focus: keyboard focus selects the box's text, and the next letter would replace the first.
        SymbolBox.Focus(Microsoft.UI.Xaml.FocusState.Programmatic);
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

    /// <summary>Ctrl+S: saves the current layout, or asks a name when it is the built-in one (Save layout on the Mac).</summary>
    private void SaveLayoutShortcut() => LayoutAction("save");

    /// <summary>Debug hook: CHARTIZER_KEYS=search types "N" over the chart (the search starts with it); =indicators
    /// presses Ctrl+/; =newwindow opens a second window (Ctrl+N) (CI).</summary>
    private void KeysDebug()
    {
        switch (Environment.GetEnvironmentVariable("CHARTIZER_KEYS"))
        {
            case "search":
                SymbolBox.Text = "N";
                SymbolBox.Focus(Microsoft.UI.Xaml.FocusState.Keyboard);
                break;
            case "indicators": StudiesButton.Flyout?.ShowAt(StudiesButton); break;
            case "newwindow": OpenNewWindow(); break;
            case "newtab": OpenNewTab("NVDA"); break;
            case "drawmenu" when moreTools is { } mt && mt.Names.Count > 0:
                SetTool(mt.Names[0]);
                mt.Button.Flyout?.ShowAt(mt.Button);
                break;
        }
    }
}
