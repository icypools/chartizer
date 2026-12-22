using System.Numerics;
using System.Text.Json;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Brushes;
using Microsoft.Graphics.Canvas.Geometry;
using Microsoft.Graphics.Canvas.Text;
using Windows.Foundation;
using Windows.UI;

namespace Chartizer;

/// <summary>Paints the core's draw list (session::ops_json) with Win2D.</summary>
internal static class ChartPainter
{
    private static Color C(JsonElement a) => Color.FromArgb(
        (byte)Math.Round(a[3].GetDouble() * 255), (byte)Math.Round(a[0].GetDouble() * 255),
        (byte)Math.Round(a[1].GetDouble() * 255), (byte)Math.Round(a[2].GetDouble() * 255));

    private static float F(JsonElement e) => (float)e.GetDouble();

    private static CanvasGeometry? Path(ICanvasResourceCreator rc, JsonElement p)
    {
        var v = new List<float>();
        foreach (var x in p.EnumerateArray()) v.Add(F(x));
        var open = false;
        // Lines and moves go into one path builder; rectangles and ellipses are separate geometries.
        var segments = new List<CanvasGeometry>();
        int i = 0;
        var builder = new CanvasPathBuilder(rc);
        var any = false;
        while (i < v.Count)
        {
            switch ((int)v[i])
            {
                case 0:
                    if (open) builder.EndFigure(CanvasFigureLoop.Open);
                    builder.BeginFigure(v[i + 1], v[i + 2]);
                    open = true; any = true; i += 3; break;
                case 1:
                    if (!open) { builder.BeginFigure(v[i + 1], v[i + 2]); open = true; any = true; }
                    else builder.AddLine(v[i + 1], v[i + 2]);
                    i += 3; break;
                case 2:
                    segments.Add(CanvasGeometry.CreateRectangle(rc, v[i + 1], v[i + 2], Math.Max(0, v[i + 3]), Math.Max(0, v[i + 4])));
                    i += 5; break;
                case 3:
                    segments.Add(CanvasGeometry.CreateEllipse(rc, v[i + 1] + v[i + 3] / 2, v[i + 2] + v[i + 4] / 2, v[i + 3] / 2, v[i + 4] / 2));
                    i += 5; break;
                case 4:
                    if (open) { builder.EndFigure(CanvasFigureLoop.Closed); open = false; }
                    i += 1; break;
                default:
                    i = v.Count; break;
            }
        }
        if (open) builder.EndFigure(CanvasFigureLoop.Open);
        if (any) segments.Insert(0, CanvasGeometry.CreatePath(builder));
        else builder.Dispose();
        if (segments.Count == 0) return null;
        if (segments.Count == 1) return segments[0];
        return CanvasGeometry.CreateGroup(rc, segments.ToArray(), CanvasFilledRegionDetermination.Winding);
    }

    // A chart uses a handful of text styles: each format is made once, not for every label of every frame.
    private static readonly Dictionary<(bool Mono, float Size, bool Bold, bool Center), CanvasTextFormat> formats = new();

    private static CanvasTextFormat Format(bool mono, float size, bool bold, bool center)
    {
        lock (formats)
        {
            if (formats.TryGetValue((mono, size, bold, center), out var f)) return f;
            f = new CanvasTextFormat
            {
                FontFamily = mono ? "Cascadia Mono, Consolas" : "Segoe UI Variable Text, Segoe UI",
                FontSize = size,
                FontWeight = bold ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
                HorizontalAlignment = center ? CanvasHorizontalAlignment.Center : CanvasHorizontalAlignment.Left,
                VerticalAlignment = CanvasVerticalAlignment.Center,
                WordWrapping = CanvasWordWrapping.NoWrap,
            };
            formats[(mono, size, bold, center)] = f;
            return f;
        }
    }

    private static readonly System.Collections.Concurrent.ConcurrentDictionary<(string, float, bool, bool), (double, double)> sizes = new();

    /// <summary>A text's width and height as Paint draws it.</summary>
    public static (double Width, double Height) Measure(string text, float size, bool bold, bool mono)
    {
        if (sizes.TryGetValue((text, size, bold, mono), out var known)) return known;
        using var layout = new CanvasTextLayout(CanvasDevice.GetSharedDevice(), text, Format(mono, size, bold, false), 0, 0);
        // Prices change all day: start again now and then.
        if (sizes.Count > 4000) sizes.Clear();
        return sizes[(text, size, bold, mono)] = (layout.LayoutBoundsIncludingTrailingWhitespace.Width, layout.LayoutBounds.Height);
    }

    public static void Paint(CanvasDrawingSession ds, ICanvasResourceCreator rc, string json)
    {
        using var doc = JsonDocument.Parse(json);
        var layers = new Stack<CanvasActiveLayer>();
        foreach (var op in doc.RootElement.EnumerateArray())
        {
            switch (op.GetProperty("k").GetString())
            {
                case "f":
                {
                    using var g = Path(rc, op.GetProperty("p"));
                    if (g != null) ds.FillGeometry(g, C(op.GetProperty("c")));
                    break;
                }
                case "s":
                {
                    using var g = Path(rc, op.GetProperty("p"));
                    if (g == null) break;
                    var dash = op.GetProperty("d");
                    var width = F(op.GetProperty("w"));
                    if (dash.GetArrayLength() > 0)
                    {
                        // Win2D dash lengths are in multiples of the stroke width.
                        var w = Math.Max(width, 0.01f);
                        using var style = new CanvasStrokeStyle { CustomDashStyle = dash.EnumerateArray().Select(d => F(d) / w).ToArray() };
                        ds.DrawGeometry(g, C(op.GetProperty("c")), width, style);
                    }
                    else ds.DrawGeometry(g, C(op.GetProperty("c")), width);
                    break;
                }
                case "g":
                {
                    using var g = Path(rc, op.GetProperty("p"));
                    if (g == null) break;
                    var stops = new[]
                    {
                        new CanvasGradientStop { Position = 0, Color = C(op.GetProperty("t")) },
                        new CanvasGradientStop { Position = 1, Color = C(op.GetProperty("b")) },
                    };
                    using var brush = new CanvasLinearGradientBrush(rc, stops)
                    {
                        StartPoint = new Vector2(0, F(op.GetProperty("y0"))),
                        EndPoint = new Vector2(0, F(op.GetProperty("y1"))),
                    };
                    ds.FillGeometry(g, brush);
                    break;
                }
                case "t":
                {
                    var fmt = Format(op.GetProperty("m").GetBoolean(), F(op.GetProperty("z")), op.GetProperty("B").GetBoolean(), op.GetProperty("a").GetInt32() == 1);
                    // The anchor is the left edge or the center, vertically centered on y.
                    var x = op.GetProperty("x").GetDouble();
                    var y = op.GetProperty("y").GetDouble();
                    var box = fmt.HorizontalAlignment == CanvasHorizontalAlignment.Center
                        ? new Rect(x - 2000, y - 50, 4000, 100)
                        : new Rect(x, y - 50, 4000, 100);
                    ds.DrawText(op.GetProperty("s").GetString() ?? "", box, C(op.GetProperty("c")), fmt);
                    break;
                }
                case "c":
                {
                    var r = op.GetProperty("r");
                    layers.Push(ds.CreateLayer(1f, new Rect(r[1].GetDouble(), r[2].GetDouble(), Math.Max(0, r[3].GetDouble()), Math.Max(0, r[4].GetDouble()))));
                    break;
                }
                case "u":
                    if (layers.Count > 0) layers.Pop().Dispose();
                    break;
            }
        }
        while (layers.Count > 0) layers.Pop().Dispose();
    }
}
