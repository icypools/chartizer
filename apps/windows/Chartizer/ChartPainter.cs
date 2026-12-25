using System.Numerics;
using System.Text;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Brushes;
using Microsoft.Graphics.Canvas.Geometry;
using Microsoft.Graphics.Canvas.Text;
using Windows.Foundation;
using Windows.UI;

namespace Chartizer;

/// <summary>Paints the core's draw list (draw_list.rs has its layout) with Win2D.</summary>
internal static class ChartPainter
{
    /// <summary>The list's numbers, one after the other.</summary>
    private ref struct Reader(ReadOnlySpan<double> all)
    {
        private readonly ReadOnlySpan<double> numbers = all;
        private int at = 0;

        public readonly bool More => at < numbers.Length;
        public float Next() => (float)numbers[at++];
        public int Int() => (int)numbers[at++];
        public Vector2 Point() => new(Next(), Next());
        public Rect Box() => new(numbers[at++], numbers[at++], Math.Max(0, numbers[at++]), Math.Max(0, numbers[at++]));

        public Color Color()
        {
            byte r = Part(), g = Part(), b = Part(), a = Part();
            return Windows.UI.Color.FromArgb(a, r, g, b);
        }

        private byte Part() => (byte)Math.Round(numbers[at++] * 255);
    }

    private static CanvasGeometry Path(ICanvasResourceCreator rc, ref Reader n)
    {
        const float half = MathF.PI, quarter = MathF.PI / 2;
        using var path = new CanvasPathBuilder(rc);
        path.SetFilledRegionDetermination(CanvasFilledRegionDetermination.Winding);
        var open = false;
        void Start(Vector2 at) { End(CanvasFigureLoop.Open); path.BeginFigure(at); open = true; }
        void End(CanvasFigureLoop loop) { if (open) path.EndFigure(loop); open = false; }
        for (var left = n.Int(); left > 0; left--)
        {
            switch (n.Int())
            {
                case 1: Start(n.Point()); break;
                case 2:
                    var to = n.Point();
                    if (open) path.AddLine(to); else Start(to);
                    break;
                case 3:
                    var (x, y, r, b) = Edges(n.Box());
                    Start(new(x, y));
                    path.AddLine(r, y); path.AddLine(r, b); path.AddLine(x, b);
                    End(CanvasFigureLoop.Closed);
                    break;
                case 4:
                    var e = n.Box();
                    Vector2 middle = new((float)(e.X + e.Width / 2), (float)(e.Y + e.Height / 2));
                    float rx = (float)e.Width / 2, ry = (float)e.Height / 2;
                    Start(middle with { X = middle.X + rx });
                    path.AddArc(middle, rx, ry, 0, half); path.AddArc(middle, rx, ry, half, half);
                    End(CanvasFigureLoop.Closed);
                    break;
                case 6:
                    (x, y, r, b) = Edges(n.Box());
                    var k = n.Next();
                    Start(new(x + k, y));
                    path.AddArc(new(r - k, y + k), k, k, -quarter, quarter); path.AddArc(new(r - k, b - k), k, k, 0, quarter);
                    path.AddArc(new(x + k, b - k), k, k, quarter, quarter); path.AddArc(new(x + k, y + k), k, k, half, quarter);
                    End(CanvasFigureLoop.Closed);
                    break;
                default: End(CanvasFigureLoop.Closed); break;
            }
        }
        End(CanvasFigureLoop.Open);
        return CanvasGeometry.CreatePath(path);
    }

    private static (float Left, float Top, float Right, float Bottom) Edges(Rect r) => ((float)r.Left, (float)r.Top, (float)r.Right, (float)r.Bottom);

    // A chart uses a handful of text styles: each format is made once, not for every label of every frame.
    private static readonly Dictionary<(bool Mono, float Size, bool Bold, float Across, float Down), CanvasTextFormat> formats = new();

    /// <summary>A text style, at a point that is <paramref name="across"/> and <paramref name="down"/> its box (0, 0.5
    /// or 1).</summary>
    private static CanvasTextFormat Format(bool mono, float size, bool bold, float across, float down)
    {
        lock (formats)
        {
            if (formats.TryGetValue((mono, size, bold, across, down), out var f)) return f;
            return formats[(mono, size, bold, across, down)] = new CanvasTextFormat
            {
                FontFamily = mono ? "Cascadia Mono, Consolas" : "Segoe UI Variable Text, Segoe UI",
                FontSize = size,
                FontWeight = bold ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
                HorizontalAlignment = across switch { 0 => CanvasHorizontalAlignment.Left, 1 => CanvasHorizontalAlignment.Right, _ => CanvasHorizontalAlignment.Center },
                VerticalAlignment = down switch { 0 => CanvasVerticalAlignment.Top, 1 => CanvasVerticalAlignment.Bottom, _ => CanvasVerticalAlignment.Center },
                WordWrapping = CanvasWordWrapping.NoWrap,
            };
        }
    }

    private static readonly System.Collections.Concurrent.ConcurrentDictionary<(string, float, bool, bool), (double, double)> sizes = new();

    /// <summary>A text's width and height as Paint draws it.</summary>
    public static (double Width, double Height) Measure(string text, float size, bool bold, bool mono)
    {
        if (sizes.TryGetValue((text, size, bold, mono), out var known)) return known;
        using var layout = new CanvasTextLayout(CanvasDevice.GetSharedDevice(), text, Format(mono, size, bold, 0, 0.5f), 0, 0);
        // Prices change all day: start again now and then.
        if (sizes.Count > 4000) sizes.Clear();
        return sizes[(text, size, bold, mono)] = (layout.LayoutBoundsIncludingTrailingWhitespace.Width, layout.LayoutBounds.Height);
    }

    public static void Paint(CanvasDrawingSession ds, ICanvasResourceCreator rc, Native.DrawList list)
    {
        var n = new Reader(list.Numbers);
        var layers = new Stack<CanvasActiveLayer>();
        while (n.More)
        {
            switch (n.Int())
            {
                case 1:
                {
                    var color = n.Color();
                    using var g = Path(rc, ref n);
                    ds.FillGeometry(g, color);
                    break;
                }
                case 2:
                {
                    var color = n.Color();
                    var width = n.Next();
                    // Win2D dash lengths are in multiples of the stroke width.
                    var dash = new float[n.Int()];
                    for (var i = 0; i < dash.Length; i++) dash[i] = n.Next() / Math.Max(width, 0.01f);
                    using var style = dash.Length > 0 ? new CanvasStrokeStyle { CustomDashStyle = dash } : null;
                    using var g = Path(rc, ref n);
                    if (style != null) ds.DrawGeometry(g, color, width, style); else ds.DrawGeometry(g, color, width);
                    break;
                }
                case 3:
                {
                    CanvasGradientStop[] stops = [new() { Position = 0, Color = n.Color() }, new() { Position = 1, Color = n.Color() }];
                    using var brush = new CanvasLinearGradientBrush(rc, stops) { StartPoint = new(0, n.Next()), EndPoint = new(0, n.Next()) };
                    using var g = Path(rc, ref n);
                    ds.FillGeometry(g, brush);
                    break;
                }
                case 4:
                {
                    var color = n.Color();
                    var at = n.Point();
                    float across = n.Next(), down = n.Next(), size = n.Next();
                    int weight = n.Int(), face = n.Int(), start = n.Int(), length = n.Int();
                    // (A box around the point, wide enough for any label.)
                    ds.DrawText(Encoding.UTF8.GetString(list.Text.Slice(start, length)), new Rect(at.X - 4000 * across, at.Y - 100 * down, 4000, 100), color,
                        Format(face == 2, size, weight >= 2, across, down));
                    break;
                }
                case 5: layers.Push(ds.CreateLayer(1f, n.Box())); break;
                default:
                    if (layers.Count > 0) layers.Pop().Dispose();
                    break;
            }
        }
        while (layers.Count > 0) layers.Pop().Dispose();
    }
}
