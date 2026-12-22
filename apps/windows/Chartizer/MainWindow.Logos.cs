using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Chartizer;

/// <summary>Ticker logos (Logos.swift): which one a symbol gets is the core's (logoKind: a company or coin image, a
/// country flag (bundled images, `Flag`), an icon on a tinted circle, a metal's symbol, the first letter; formulas show two legs). Images come
/// through the core's disk cache (logoLookup / logoFetch / logoStore / logoMiss: it fetches and re-checks them weekly);
/// this downsamples them to 36 px. At most four downloads at a time; a symbol with no logo shows its letter.</summary>
public sealed partial class MainWindow
{
    private static readonly Dictionary<string, JsonObject> logoKinds = new();
    /// <summary>Key → the 36 px PNG's bytes (null: no source has one).</summary>
    private static readonly Dictionary<string, byte[]?> logoBytes = new();
    private static readonly Dictionary<string, Task<byte[]?>> logoLoads = new();
    private static readonly SemaphoreSlim logoGate = new(4);

    private static JsonObject LogoKind(string symbol)
    {
        if (logoKinds.TryGetValue(symbol, out var k)) return k;
        k = JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "logoKind", ["symbol"] = symbol }.ToJsonString())) as JsonObject ?? new JsonObject { ["kind"] = "letter", ["text"] = "?" };
        logoKinds[symbol] = k;
        return k;
    }

    /// <summary>The logo of a symbol, size × size device-independent pixels.</summary>
    private FrameworkElement Logo(string symbol, double size = 18) => LogoOf(LogoKind(symbol), size);

    private FrameworkElement LogoOf(JsonObject k, double size)
    {
        switch ((string?)k["kind"])
        {
            case "pair":
            {
                // Two smaller logos overlapping diagonally in the space of one, so spreads line up with other rows.
                var g = new Grid { Width = size, Height = size };
                var a = LogoOf(k["a"] as JsonObject ?? new JsonObject(), size * 0.68);
                var b = LogoOf(k["b"] as JsonObject ?? new JsonObject(), size * 0.68);
                a.HorizontalAlignment = HorizontalAlignment.Left; a.VerticalAlignment = VerticalAlignment.Top;
                b.HorizontalAlignment = HorizontalAlignment.Left; b.VerticalAlignment = VerticalAlignment.Top;
                b.Margin = new Thickness(size * 0.32, size * 0.32, 0, 0);
                g.Children.Add(a);
                g.Children.Add(b);
                return g;
            }
            case "remote":
                return RemoteLogo((string?)k["key"] ?? "", (string?)k["text"] ?? "", k["urls"]?.AsArray().Select(u => (string?)u ?? "").ToList() ?? new(), size);
            case "flag":
                return Flag(FlagCode((string?)k["text"]) ?? "", size);
            case "symbol":
                return Disc(size, new SolidColorBrush(ParseColor((string?)k["color"])), Glyph((string?)k["icon"] ?? "", size * 0.52));
            case "metal":
            {
                var c = ParseColor((string?)k["color"]);
                var fill = new LinearGradientBrush { StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(1, 1) };
                fill.GradientStops.Add(new GradientStop { Color = Windows.UI.Color.FromArgb(191, c.R, c.G, c.B), Offset = 0 });
                fill.GradientStops.Add(new GradientStop { Color = c, Offset = 1 });
                return Disc(size, fill, Text((string?)k["text"] ?? "", size * 0.42, new SolidColorBrush(Microsoft.UI.Colors.White)));
            }
            default:
                return Letter((string?)k["text"] ?? "?", size);
        }
    }

    private static TextBlock Text(string t, double fontSize, Brush fg) => new()
    {
        Text = t, FontSize = Math.Max(6, fontSize), FontWeight = Microsoft.UI.Text.FontWeights.Bold, Foreground = fg,
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, TextLineBounds = TextLineBounds.Tight,
    };

    /// <summary>The core's icon names as monochrome symbols from Segoe UI Symbol (white on the tinted circle).</summary>
    private static TextBlock Glyph(string icon, double fontSize) => new()
    {
        Text = icon switch
        {
            "volatility" => "∿", "globe" => "\U0001F310", "oil" => "\U0001F4A7", "gas" => "\U0001F525", "grain" => "\U0001F33E",
            "coffee" => "☕", "cocoa" => "\U0001F36B", "sugar" => "▣", "cotton" => "☁", "livestock" => "\U0001F43E",
            _ => "\U0001F4E6",
        },
        FontFamily = new FontFamily("Segoe UI Symbol"), FontSize = Math.Max(6, fontSize), Foreground = new SolidColorBrush(Microsoft.UI.Colors.White),
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, TextLineBounds = TextLineBounds.Tight,
    };

    private static Grid Disc(double size, Brush fill, UIElement content)
    {
        var g = new Grid { Width = size, Height = size };
        g.Children.Add(new Ellipse { Fill = fill });
        g.Children.Add(content);
        return g;
    }

    private Grid Letter(string letter, double size) =>
        Disc(size, new SolidColorBrush(Windows.UI.Color.FromArgb(77, 128, 128, 128)), Text(letter.ToUpperInvariant(), size * 0.5, new SolidColorBrush(Microsoft.UI.Colors.White)));

    private FrameworkElement RemoteLogo(string key, string letter, List<string> urls, double size)
    {
        var host = new Grid { Width = size, Height = size };
        host.Children.Add(Letter(letter, size));
        async void Show()
        {
            BitmapImage bmp;
            (Windows.UI.Color Light, Windows.UI.Color Dark) discs;
            try
            {
                byte[]? png;
                if (!logoBytes.TryGetValue(key, out png))
                {
                    if (!logoLoads.TryGetValue(key, out var t)) logoLoads[key] = t = Ci.Run(() => LoadLogo(key, urls));
                    try { png = await t; }
                    finally { logoLoads.Remove(key); }
                    logoBytes[key] = png;
                }
                if (png == null) return;
                bmp = await Decoded(key, png);
                discs = await Discs(key, png);
            }
            catch (Exception) { return; } // (the letter stays: a cache file gone mid-read, a logo that doesn't decode)
            host.Children.Clear();
            // A disc the logo's ink shows on; clipped round like the Mac's.
            host.Children.Add(new Ellipse { Fill = new SolidColorBrush(IsDark ? discs.Dark : discs.Light) });
            host.Children.Add(new Ellipse { Fill = new ImageBrush { ImageSource = bmp, Stretch = Stretch.Uniform } });
        }
        Show();
        return host;
    }

    /// <summary>Key → its logo decoded once, shared by every row and window that shows it (all on the UI thread).</summary>
    private static readonly Dictionary<string, BitmapImage> logoImages = new();

    private static async Task<BitmapImage> Decoded(string key, byte[] png)
    {
        if (logoImages.TryGetValue(key, out var bmp)) return bmp;
        bmp = await Bitmap(png);
        logoImages[key] = bmp;
        return bmp;
    }

    /// <summary>Key → the discs behind its logo on light and dark themes, from its pixels on a 24 × 24 copy (the core's
    /// logo.rs `discs`; all on the UI thread).</summary>
    private static readonly Dictionary<string, (Windows.UI.Color, Windows.UI.Color)> logoDiscs = new();

    private static async Task<(Windows.UI.Color Light, Windows.UI.Color Dark)> Discs(string key, byte[] png)
    {
        if (logoDiscs.TryGetValue(key, out var known)) return known;
        var px = Array.Empty<byte>();
        try
        {
            using var input = new InMemoryRandomAccessStream();
            await input.WriteAsync(png.AsBuffer());
            input.Seek(0);
            var dec = await BitmapDecoder.CreateAsync(input);
            var t = new BitmapTransform { ScaledWidth = 24, ScaledHeight = 24, InterpolationMode = BitmapInterpolationMode.Fant };
            var data = await dec.GetPixelDataAsync(BitmapPixelFormat.Rgba8, BitmapAlphaMode.Premultiplied, t, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            px = data.DetachPixelData();
        }
        catch (Exception) { } // (unreadable: the core's disc for an opaque logo)
        var r = LogoCall(new JsonObject { ["fn"] = "logoDiscs", ["px"] = Convert.ToBase64String(px), ["premultiplied"] = true });
        Windows.UI.Color Of(string k) => r?[k]?.AsArray().Select(x => (byte)(int)x!).ToArray() is { Length: 4 } c ? Windows.UI.Color.FromArgb(c[3], c[0], c[1], c[2]) : Microsoft.UI.Colors.White;
        return logoDiscs[key] = (Of("light"), Of("dark"));
    }

    private static async Task<BitmapImage> Bitmap(byte[] png)
    {
        var bmp = new BitmapImage();
        using var ms = new InMemoryRandomAccessStream();
        await ms.WriteAsync(png.AsBuffer());
        ms.Seek(0);
        await bmp.SetSourceAsync(ms);
        return bmp;
    }

    /// <summary>Country code → the bundled flag's PNG (null: none bundled).</summary>
    private static readonly Dictionary<string, byte[]?> flagBytes = new();

    /// <summary>"US" for a flag emoji (two regional indicator letters) at the start of the text, else null.</summary>
    private static string? FlagCode(string? text)
    {
        var r = (text ?? "").EnumerateRunes().Take(2).ToArray();
        return r.Length == 2 && r.All(x => x.Value is >= 0x1F1E6 and <= 0x1F1FF) ? new string(r.Select(x => (char)('A' + x.Value - 0x1F1E6)).ToArray()) : null;
    }

    /// <summary>A country's flag on a disc. Windows draws flag emoji as their two letters, so the flags the core can
    /// name (logo.rs, search.rs) are bundled as 48 px PNGs (Assets/Flags, from flag-icons, MIT: THIRD_PARTY.md); a
    /// code without one shows its letters.</summary>
    private FrameworkElement Flag(string cc, double size)
    {
        if (!flagBytes.TryGetValue(cc, out var png))
        {
            var path = System.IO.Path.Combine(AppContext.BaseDirectory, "Assets", "Flags", cc.ToLowerInvariant() + ".png");
            flagBytes[cc] = png = cc.Length == 2 && File.Exists(path) ? File.ReadAllBytes(path) : null;
        }
        var soft = new SolidColorBrush(Windows.UI.Color.FromArgb(40, 128, 128, 128));
        if (png == null) return Disc(size, soft, Text(cc, size * 0.4, Secondary));
        var host = new Grid { Width = size, Height = size };
        host.Children.Add(new Ellipse { Fill = soft });
        async void Show()
        {
            var bmp = await Bitmap(png);
            host.Children.Add(new Ellipse { Fill = new ImageBrush { ImageSource = bmp, Stretch = Stretch.UniformToFill } });
            // A faint rim, so white fields (Japan, Korea) keep their round edge on a white list.
            host.Children.Add(new Ellipse { Stroke = soft, StrokeThickness = 1 });
        }
        Show();
        return host;
    }

    private static JsonObject? LogoCall(JsonObject req) => JsonNode.Parse(Native.Call(req.ToJsonString())) as JsonObject;

    /// <summary>Off the UI thread: the cached PNG (a due one re-checked in the background), else a fetch.</summary>
    private static async Task<byte[]?> LoadLogo(string key, List<string> urls)
    {
        if (key.Length == 0) return null;
        var l = LogoCall(new JsonObject { ["fn"] = "logoLookup", ["key"] = key });
        if ((string?)l?["png"] is { Length: > 0 } path && File.Exists(path))
        {
            if ((bool?)l!["due"] == true) _ = Ci.Run(() => FetchLogo(key, urls, true));
            return await File.ReadAllBytesAsync(path);
        }
        if ((bool?)l?["miss"] == true) return null;
        return await FetchLogo(key, urls, false);
    }

    /// <summary>The core fetches (from `start`, the next source when an image doesn't decode) and decides; this
    /// downsamples and hands the image back to keep.</summary>
    private static async Task<byte[]?> FetchLogo(string key, List<string> urls, bool check)
    {
        await logoGate.WaitAsync();
        try
        {
            var start = 0;
            while (start < urls.Count)
            {
                var r = LogoCall(new JsonObject { ["fn"] = "logoFetch", ["key"] = key, ["urls"] = new JsonArray(urls.Select(u => (JsonNode?)u).ToArray()), ["start"] = start, ["check"] = check });
                if (r == null || r["unchanged"] != null) return null;
                if ((string?)r["new"] is not { } b64 || (int?)r["index"] is not { } i || i >= urls.Count) break;
                if (await Downsample(Convert.FromBase64String(b64), 36) is { } small)
                {
                    LogoCall(new JsonObject { ["fn"] = "logoStore", ["key"] = key, ["png"] = Convert.ToBase64String(small), ["hash"] = (string?)r["hash"] ?? "", ["url"] = urls[i] });
                    return small;
                }
                start = i + 1;
            }
            if (!check) LogoCall(new JsonObject { ["fn"] = "logoMiss", ["key"] = key });
            return null;
        }
        catch { return null; }
        finally { logoGate.Release(); }
    }

    /// <summary>The image scaled to fit px × px, as PNG; null when it doesn't decode.</summary>
    private static async Task<byte[]?> Downsample(byte[] raw, uint px)
    {
        try
        {
            using var input = new InMemoryRandomAccessStream();
            await input.WriteAsync(raw.AsBuffer());
            input.Seek(0);
            var dec = await BitmapDecoder.CreateAsync(input);
            var scale = Math.Min(1.0, (double)px / Math.Max(dec.PixelWidth, dec.PixelHeight));
            var t = new BitmapTransform
            {
                ScaledWidth = (uint)Math.Max(1, Math.Round(dec.PixelWidth * scale)), ScaledHeight = (uint)Math.Max(1, Math.Round(dec.PixelHeight * scale)),
                InterpolationMode = BitmapInterpolationMode.Fant,
            };
            using var bmp = await dec.GetSoftwareBitmapAsync(BitmapPixelFormat.Rgba8, BitmapAlphaMode.Premultiplied, t, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            using var output = new InMemoryRandomAccessStream();
            var enc = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
            enc.SetSoftwareBitmap(bmp);
            await enc.FlushAsync();
            var bytes = new byte[output.Size];
            output.Seek(0);
            using (var read = output.AsStreamForRead()) await read.ReadExactlyAsync(bytes);
            return bytes;
        }
        catch { return null; }
    }

    /// <summary>A panel title with the symbol's logo before it (Financials, Options, futures curve).</summary>
    private StackPanel LogoTitle(string symbol, string text, out TextBlock label)
    {
        var p = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        var logo = Logo(symbol, 26);
        logo.VerticalAlignment = VerticalAlignment.Center;
        p.Children.Add(logo);
        label = new TextBlock { Text = text, VerticalAlignment = VerticalAlignment.Center };
        p.Children.Add(label);
        return p;
    }
}
