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

/// <summary>Ticker logos. Which one a symbol gets, its image and the disc behind it are the core's (pages.rs `logo`: a
/// company or coin image, a country flag (bundled images, `Flag`), an icon on a tinted circle, a metal's symbol, the first
/// letter; a formula shows two legs); this draws them, and decodes and scales the images the core fetched (`KeepLogo`).</summary>
public sealed partial class MainWindow
{
    /// <summary>The logo of a symbol, size × size device-independent pixels; an image that comes later replaces the letter.</summary>
    private FrameworkElement Logo(string symbol, double size = 18)
    {
        var host = new Grid { Width = size, Height = size };
        void Fill()
        {
            var k = Call(new { fn = "logo", symbol })!;
            var images = new[] { k, k["a"], k["b"] }.Where(part => Text(part, "kind") == "remote").ToList();
            if (host.Children.Count == 0) foreach (var i in images) Follow(host, "logo/" + Text(i, "key"), Fill);
            host.Children.Clear();
            host.Children.Add(LogoOf(k, size));
        }
        Fill();
        host.ActualThemeChanged += (_, _) => Fill();
        return host;
    }

    private FrameworkElement LogoOf(JsonNode k, double size)
    {
        switch (Text(k, "kind"))
        {
            case "pair":
            {
                // Two smaller logos overlapping diagonally in the space of one, so spreads line up with other rows.
                var g = new Grid { Width = size, Height = size };
                var a = LogoOf(k["a"]!, size * 0.68);
                var b = LogoOf(k["b"]!, size * 0.68);
                a.HorizontalAlignment = HorizontalAlignment.Left; a.VerticalAlignment = VerticalAlignment.Top;
                b.HorizontalAlignment = HorizontalAlignment.Left; b.VerticalAlignment = VerticalAlignment.Top;
                b.Margin = new Thickness(size * 0.32, size * 0.32, 0, 0);
                g.Children.Add(a);
                g.Children.Add(b);
                return g;
            }
            case "remote" when k["png"] != null:
                return RemoteLogo(k, size);
            case "flag":
                return Flag((string?)k["code"] ?? "", size);
            case "symbol":
                return Disc(size, HexBrush((string?)k["color"]), Glyph((string?)k["icon"] ?? "", size * 0.52));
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

    private FrameworkElement RemoteLogo(JsonNode k, double size)
    {
        var host = new Grid { Width = size, Height = size };
        host.Children.Add(Letter(Text(k, "text"), size));
        Windows.UI.Color disc = k[IsDark ? "dark" : "light"] is JsonArray { Count: 4 } c ? Windows.UI.Color.FromArgb((byte)(int)c[3]!, (byte)(int)c[0]!, (byte)(int)c[1]!, (byte)(int)c[2]!) : Microsoft.UI.Colors.White;
        async void Show()
        {
            var key = Text(k, "key");
            if (!logoImages.TryGetValue(key, out var bmp))
                // (The letter stays when the cached file is gone, or doesn't decode.)
                try { logoImages[key] = bmp = await Bitmap(await File.ReadAllBytesAsync(Text(k, "png"))); }
                catch (Exception) { return; }
            host.Children.Clear();
            // A disc the logo's ink shows on; clipped round like the Mac's.
            host.Children.Add(new Ellipse { Fill = new SolidColorBrush(disc) });
            host.Children.Add(new Ellipse { Fill = new ImageBrush { ImageSource = bmp, Stretch = Stretch.Uniform } });
        }
        Show();
        return host;
    }

    /// <summary>Key → its logo decoded once, shared by every row and window that shows it (all on the UI thread).</summary>
    private static readonly Dictionary<string, BitmapImage> logoImages = new();

    /// <summary>An image the core fetched ({"key", "data", "px", "dots"}), scaled to "px" on its long side and handed back to
    /// keep, with its pixels at "dots" × "dots" for the disc behind it; back without them when it doesn't decode (the core
    /// tries the next source).</summary>
    private static async void KeepLogo(JsonNode image)
    {
        string? png = null, px = null;
        try
        {
            var (side, dots) = ((double)image["px"]!, (int)image["dots"]!);
            using var input = new InMemoryRandomAccessStream();
            await input.WriteAsync(Convert.FromBase64String(Text(image, "data")).AsBuffer());
            input.Seek(0);
            var dec = await BitmapDecoder.CreateAsync(input);
            var scale = side / Math.Max(dec.PixelWidth, dec.PixelHeight);
            Task<SoftwareBitmap> At(double w, double h) => dec.GetSoftwareBitmapAsync(BitmapPixelFormat.Rgba8, BitmapAlphaMode.Premultiplied,
                new BitmapTransform { ScaledWidth = (uint)Math.Max(1, Math.Round(w)), ScaledHeight = (uint)Math.Max(1, Math.Round(h)), InterpolationMode = BitmapInterpolationMode.Fant },
                ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage).AsTask();
            using var bmp = await At(dec.PixelWidth * scale, dec.PixelHeight * scale);
            using var output = new InMemoryRandomAccessStream();
            var enc = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
            enc.SetSoftwareBitmap(bmp);
            await enc.FlushAsync();
            var bytes = new byte[output.Size];
            output.Seek(0);
            using (var read = output.AsStreamForRead()) await read.ReadExactlyAsync(bytes);
            using var small = await At(dots, dots);
            var pixels = new byte[dots * dots * 4];
            small.CopyToBuffer(pixels.AsBuffer());
            (png, px) = (Convert.ToBase64String(bytes), Convert.ToBase64String(pixels));
        }
        catch (Exception) { }
        Call(new { fn = "logoKeep", key = Text(image, "key"), png, px, premultiplied = true });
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
