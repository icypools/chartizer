using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Chartizer;

/// <summary>Keyboard shortcuts (the Mac's menu keys, Ctrl for ⌘): Ctrl+Z / Ctrl+Y undo and redo, Ctrl+K symbol search,
/// Ctrl+Shift+K compare, Ctrl+E financials, Ctrl+O options, Ctrl+/ indicators, Ctrl+S save the layout, Ctrl+N a new
/// window, Ctrl+T a new tab, Ctrl+, settings;
/// typing a letter or digit over the chart starts a symbol search with it. Text fields keep their own keys.</summary>
public sealed partial class MainWindow
{
    private bool HandleShortcut(KeyRoutedEventArgs e, bool ctrl, bool shift)
    {
        var typing = e.OriginalSource is TextBox or AutoSuggestBox or NumberBox or PasswordBox;
        if (typing) return false;
        var key = e.Key;
        if (ctrl)
        {
            switch (key)
            {
                case VirtualKey.K when shift: CompareButton.Flyout?.ShowAt(CompareButton); return true;
                case VirtualKey.K: SymbolBox.Text = ""; SymbolBox.Focus(Microsoft.UI.Xaml.FocusState.Keyboard); return true;
                case VirtualKey.R: Load(null, null); return true;
                case VirtualKey.E: if (FinancialsButton.IsEnabled) _ = OpenFinancials(); return true;
                case VirtualKey.O: if (OptionsButton.IsEnabled) _ = OpenOptions(); return true;
                case (VirtualKey)191: StudiesButton.Flyout?.ShowAt(StudiesButton); return true; // the / key
                case VirtualKey.S: SaveLayoutShortcut(); return true;
                case VirtualKey.N: OpenNewWindow(); return true;
                case VirtualKey.T: OpenNewTab(); return true;
            }
            return false;
        }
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
    private async void SaveLayoutShortcut()
    {
        var menu = Call(new { fn = "layoutsMenu", file = layoutsFile });
        var current = (string?)menu?["current"] ?? DefaultLayoutId;
        var include = (bool?)menu?["includeSymbol"] == true;
        if (current != DefaultLayoutId)
            EditLayouts(new JsonObject { ["op"] = "save", ["id"] = current, ["layout"] = Capture("", include) });
        else if (await AskName(W("saveLayoutAs")) is { } n)
            EditLayouts(new JsonObject { ["op"] = "saveAs", ["layout"] = Capture(n, include) });
    }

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
