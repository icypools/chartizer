using System.IO.Pipes;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Chartizer;

/// <summary>AI control (MCP): the core does what a command says (chartizer-ffi's serve.rs) and says when the chartizer-mcp
/// bridge may reach it. On Windows it does over a named pipe, which only the app can make for this user alone: a line it
/// reads is a call of `control`. Each change an agent makes shows a notice with Undo.</summary>
public sealed partial class MainWindow
{
    private static CancellationTokenSource? controlCts;
    private InfoBar? agentBar;
    private int agentBarToken;

    /// <summary>Opens the pipe, or closes it.</summary>
    private static void ServeControl(bool on, string pipe)
    {
        controlCts?.Cancel();
        controlCts = on ? new CancellationTokenSource() : null;
        const string local = @"\\.\pipe\";
        if (controlCts is { } cts) _ = Task.Run(() => AcceptLoop(pipe.StartsWith(local) ? pipe[local.Length..] : pipe, cts.Token));
    }

    private static async Task AcceptLoop(string name, CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            NamedPipeServerStream pipe;
            try
            {
                pipe = new NamedPipeServerStream(name, PipeDirection.InOut, NamedPipeServerStream.MaxAllowedServerInstances,
                    PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            }
            catch (Exception)
            {
                try { await Task.Delay(1000, ct); } catch (OperationCanceledException) { return; }
                continue;
            }
            try { await pipe.WaitForConnectionAsync(ct); }
            catch (Exception) { pipe.Dispose(); continue; }
            _ = Task.Run(() => Serve(pipe, ct));
        }
    }

    /// <summary>One connection: a JSON line in, a JSON line out, until it closes.</summary>
    private static async Task Serve(NamedPipeServerStream pipe, CancellationToken ct)
    {
        using (pipe)
        {
            var utf8 = new UTF8Encoding(false);
            using var reader = new StreamReader(pipe, utf8, false, 4096, leaveOpen: true);
            using var writer = new StreamWriter(pipe, utf8, 4096, leaveOpen: true) { AutoFlush = true, NewLine = "\n" };
            try
            {
                while (!ct.IsCancellationRequested && pipe.IsConnected)
                {
                    var line = await reader.ReadLineAsync(ct);
                    if (line == null) break;
                    if (line.Trim().Length == 0) continue;
                    JsonObject ask;
                    try { ask = JsonNode.Parse(line) as JsonObject ?? new(); } catch (JsonException) { ask = new(); }
                    ask["fn"] = "control";
                    await writer.WriteLineAsync(await Task.Run(() => Native.Call(ask.ToJsonString())));
                }
            }
            catch (Exception) { }
        }
    }

    /// <summary>The notice after an agent's change, with Undo.</summary>
    private void ShowAgentNotice(string text, double seconds)
    {
        var bar = agentBar;
        if (bar == null)
        {
            bar = new InfoBar
            {
                Severity = InfoBarSeverity.Informational,
                IsClosable = true,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Bottom,
                Margin = new Thickness(0, 0, 0, 96),
            };
            var undo = new Button { Content = W("undo") };
            var b = bar;
            undo.Click += (_, _) => { b.IsOpen = false; Run("undo"); };
            bar.ActionButton = undo;
            Grid.SetRowSpan(bar, Root.RowDefinitions.Count);
            Grid.SetColumnSpan(bar, 2);
            Root.Children.Add(bar);
            agentBar = bar;
        }
        bar.Message = text;
        bar.IsOpen = true;
        var token = ++agentBarToken;
        _ = Task.Delay(TimeSpan.FromSeconds(seconds)).ContinueWith(_ => UiQueue.TryEnqueue(() => { if (token == agentBarToken) bar.IsOpen = false; }));
    }

    /// <summary>What an element shows, as a PNG.</summary>
    private static async Task<byte[]> Png(UIElement of)
    {
        var rtb = new RenderTargetBitmap();
        await rtb.RenderAsync(of);
        var pixels = await rtb.GetPixelsAsync();
        using var stream = new InMemoryRandomAccessStream();
        var enc = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
        enc.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, (uint)rtb.PixelWidth, (uint)rtb.PixelHeight, 96, 96, pixels.ToArray());
        await enc.FlushAsync();
        stream.Seek(0);
        var bytes = new byte[stream.Size];
        await stream.AsStream().ReadAsync(bytes);
        return bytes;
    }
}
