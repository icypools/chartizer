using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>A dialog's chart: the core's draw list painted at the element's size. It paints an image itself, because a
/// CanvasControl inside a ContentDialog draws once and then ignores Invalidate (seen with Win2D 1.3), so hover shading
/// and new periods never showed.</summary>
public sealed partial class OpsChart : Grid
{
    private readonly Image image = new() { Stretch = Stretch.Fill };
    private CanvasImageSource? source;
    private string ops = "[]";

    /// <summary>After each paint.</summary>
    public event Action? Painted;

    public OpsChart(double height)
    {
        Height = height;
        HorizontalAlignment = HorizontalAlignment.Stretch;
        // Transparent rather than none: the pointer is over it between the lines too.
        Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        Children.Add(image);
        SizeChanged += (_, _) => Paint();
        Loaded += (_, _) => Paint();
    }

    public void Show(string drawList)
    {
        ops = drawList;
        Paint();
    }

    private void Paint()
    {
        if (ActualWidth <= 0 || ActualHeight <= 0 || XamlRoot == null) return;
        var dpi = (float)(96 * XamlRoot.RasterizationScale);
        try
        {
            var device = CanvasDevice.GetSharedDevice();
            if (source == null || source.Device != device || source.Dpi != dpi || Math.Abs(source.Size.Width - ActualWidth) > 0.5 || Math.Abs(source.Size.Height - ActualHeight) > 0.5)
            {
                source = new CanvasImageSource(device, (float)ActualWidth, (float)ActualHeight, dpi);
                image.Source = source;
            }
            using var ds = source.CreateDrawingSession(Microsoft.UI.Colors.Transparent);
            ChartPainter.Paint(ds, source, ops);
        }
        catch (System.Runtime.InteropServices.COMException)
        {
            // The graphics device was lost: the next paint starts on a new one.
            source = null;
        }
        Painted?.Invoke();
    }
}
