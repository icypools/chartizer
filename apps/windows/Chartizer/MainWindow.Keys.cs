using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Chartizer;

/// <summary>The core's keyboard shortcuts (shortcuts.rs), with Ctrl; typing a letter or digit over the chart starts a
/// symbol search with it. Text fields keep their own keys.</summary>
public sealed partial class MainWindow
{
    private static readonly Lazy<List<JsonNode>> ShortcutItems = new(() =>
        (Call(new { fn = "shortcuts" })?["groups"]?.AsArray() ?? new JsonArray()).SelectMany(g => g!["items"]!.AsArray()).Select(i => i!).ToList());

    /// <summary>A shortcut as a menu shows it ("Ctrl+N").</summary>
    private static string KeyText(string id) => (string?)ShortcutItems.Value.FirstOrDefault(i => (string?)i["id"] == id)?["text"] ?? "";

    /// <summary>The core's shortcut for each combination with Ctrl ("mod+shift+k").</summary>
    private static readonly Lazy<Dictionary<string, string>> Shortcuts = new(() =>
        ShortcutItems.Value
            .SelectMany(i => i!["keys"]!.AsArray().Select(k => ((string)k!, (string)i["id"]!)))
            .ToDictionary(x => x.Item1, x => x.Item2));

    private bool HandleShortcut(KeyRoutedEventArgs e, bool ctrl, bool shift)
    {
        var typing = e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox;
        var key = e.Key;
        if (ctrl)
        {
            // The comma and slash keys have no VirtualKey name.
            var name = (int)key switch { 188 => ",", 191 => "/", _ => key.ToString().ToLowerInvariant() };
            if (!Shortcuts.Value.TryGetValue("mod+" + (shift ? "shift+" : "") + name, out var id)) return false;
            if (typing && id != "settings") return false;
            switch (id)
            {
                case "settings": _ = OpenPrefs(); return true;
                case "undo" or "redo": UndoRedo(id); return true;
                case "compare": CompareButton.Flyout?.ShowAt(CompareButton); return true;
                case "search": SymbolBox.Text = ""; SymbolBox.Focus(Microsoft.UI.Xaml.FocusState.Keyboard); return true;
                case "reload": Load(null, null); return true;
                case "financials": if (FinancialsButton.IsEnabled) _ = OpenFinancials(); return true;
                case "options": if (OptionsButton.IsEnabled) _ = OpenOptions(); return true;
                case "screener": _ = OpenScreener(); return true;
                case "indicators": StudiesButton.Flyout?.ShowAt(StudiesButton); return true;
                case "saveLayout": SaveLayoutShortcut(); return true;
                case "newWindow": OpenNewWindow(); return true;
                case "newTab": OpenNewTab(); return true;
            }
            return false;
        }
        if (typing) return false;
        // A letter or digit with no modifier, nothing open over the window: the symbol search, starting with it.
        var alt = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Menu).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var letter = key >= VirtualKey.A && key <= VirtualKey.Z;
        var digit = key >= VirtualKey.Number0 && key <= VirtualKey.Number9;
        if (alt || !(letter || digit) || Root.XamlRoot == null || VisualTreeHelper.GetOpenPopupsForXamlRoot(Root.XamlRoot).Count > 0) return false;
        SymbolBox.Text = ((char)key).ToString();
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
        return true;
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
