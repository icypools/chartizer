using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>A click on the dimmed window around a dialog closes it, as a click outside the Mac's popovers and sheets
/// does (Esc already closes every ContentDialog), and it opens in the light or dark the windows show. Set on every
/// ContentDialog by the implicit style in App.xaml; a question or a name prompt (`Asks`) stays until it is answered, as the
/// Mac's alerts do.</summary>
public static class LightDismiss
{
    public static readonly DependencyProperty EnabledProperty = DependencyProperty.RegisterAttached(
        "Enabled", typeof(bool), typeof(LightDismiss), new PropertyMetadata(false, (d, e) =>
        {
            if (d is not ContentDialog dlg || e.NewValue is not true) return;
            dlg.RequestedTheme = MainWindow.Look;
            dlg.Opened += Hook;
        }));

    public static bool GetEnabled(DependencyObject d) => (bool)d.GetValue(EnabledProperty);
    public static void SetEnabled(DependencyObject d, bool v) => d.SetValue(EnabledProperty, v);

    /// <summary>The Tag of a dialog that waits for an answer.</summary>
    public static readonly object Asks = new();

    private static void Hook(ContentDialog dlg, ContentDialogOpenedEventArgs _)
    {
        if (dlg.Tag == Asks) return;
        var smoke = Find(dlg, "SmokeLayerBackground") as UIElement;
        if (smoke == null && dlg.XamlRoot != null)
            // The dimmed background is a popup of its own, next to the dialog's (only one dialog shows at a time).
            foreach (var popup in VisualTreeHelper.GetOpenPopupsForXamlRoot(dlg.XamlRoot).Reverse())
                if (popup.Child is FrameworkElement { Name: "SmokeLayerBackground" } s2) { smoke = s2; break; }
        if (smoke == null) return;
        smoke.PointerPressed -= Close;
        smoke.PointerPressed += Close;
        void Close(object s, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
        {
            smoke.PointerPressed -= Close;
            dlg.Hide();
        }
    }

    private static DependencyObject? Find(DependencyObject root, string name)
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
        {
            var c = VisualTreeHelper.GetChild(root, i);
            if (c is FrameworkElement { Name: var n } && n == name) return c;
            if (Find(c, name) is { } hit) return hit;
        }
        return null;
    }
}
