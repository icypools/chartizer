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

/// <summary>AI control (MCP): serves the core's command layer (agent.rs `control`) to the chartizer-mcp bridge over the named pipe \\.\pipe\chartizer-control-&lt;user&gt; (only this user can open it), only while
/// Settings > "Allow AI Control (MCP)" is on (off by default; saved as "aiControl" in prefs.json). The core does what a command says and shows it
/// in the window it is for; the app adds what needs its own windows. Each change an agent makes shows a notice with Undo.
/// Debug hook: CHARTIZER_MCP=1 turns the server on without saving the setting; CHARTIZER_SOCKET overrides the pipe.</summary>
public sealed partial class MainWindow
{
    private static CancellationTokenSource? controlCts;
    private InfoBar? agentBar;
    private int agentBarToken;

    private static string PipeName
    {
        get
        {
            if (Debug("SOCKET") is { } o)
                return o.StartsWith(@"\\.\pipe\", StringComparison.OrdinalIgnoreCase) ? o[9..] : o;
            return "chartizer-control-" + (Environment.GetEnvironmentVariable("USERNAME") is { Length: > 0 } u ? u : Environment.UserName);
        }
    }

    /// <summary>At start: the server runs when the setting (or CHARTIZER_MCP) is on.</summary>
    private static void InitControl()
    {
        if ((bool?)Pref("aiControl") == true || Debug("MCP") != null) StartControl();
    }

    /// <summary>The Settings switch: saved in prefs.json, then the server starts or stops.</summary>
    private static void SetAIControl(bool on)
    {
        SetPref("aiControl", on);
        if (on) StartControl(); else StopControl();
    }

    /// <summary>The switch in the Settings dialog.</summary>
    private void AddAIControlSection(StackPanel panel)
    {
        panel.Children.Add(new TextBlock { Text = SettingsWord("ai", "title"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
        var t = new ToggleSwitch { Header = SettingsWord("ai", "on"), IsOn = controlCts != null };
        t.Toggled += (_, _) => SetAIControl(t.IsOn);
        panel.Children.Add(t);
        panel.Children.Add(Caption(SettingsWord("ai", "footer")));
    }

    private static void StartControl()
    {
        if (controlCts != null) return;
        var cts = new CancellationTokenSource();
        controlCts = cts;
        _ = Task.Run(() => AcceptLoop(cts.Token));
    }

    private static void StopControl()
    {
        if (controlCts == null) return;
        controlCts.Cancel();
        controlCts = null;
        // An agent's undo steps go with it.
        Call(new { fn = "controlStopped" });
    }

    private static async Task AcceptLoop(CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            NamedPipeServerStream pipe;
            try
            {
                pipe = new NamedPipeServerStream(PipeName, PipeDirection.InOut, NamedPipeServerStream.MaxAllowedServerInstances,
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
                    JsonNode answer;
                    try
                    {
                        var ask = JsonNode.Parse(line);
                        answer = await Dispatch(Text(ask, "command"), ask?["args"] as JsonObject ?? new());
                    }
                    catch (Exception ex) { answer = ControlError(ex.Message); }
                    await writer.WriteLineAsync(answer.ToJsonString());
                }
            }
            catch (Exception) { }
        }
    }

    private static Task<T> OnUiAsync<T>(Func<Task<T>> f)
    {
        var tcs = new TaskCompletionSource<T>();
        if (!UiQueue.TryEnqueue(async () => { try { tcs.SetResult(await f()); } catch (Exception ex) { tcs.SetException(ex); } }))
            tcs.SetException(new InvalidOperationException(W("appNotReady")));
        return tcs.Task;
    }

    private static JsonNode ControlError(string message) => new JsonObject { ["ok"] = false, ["error"] = message };

    /// <summary>One command (agent.rs `control`), off the UI thread, then what it leaves to the app.</summary>
    private static async Task<JsonNode> Dispatch(string command, JsonObject args)
    {
        var r = (JsonObject)(await Task.Run(() => Call(new { fn = "control", command, args })))!;
        if (!r.Remove("app", out var app) || app == null) return r;
        return await OnUiAsync(() => RunAppCommand(app, r));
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
            undo.Click += (_, _) =>
            {
                b.IsOpen = false;
                Undo();
            };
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

    /// <summary>What the window shows as a PNG: the dialog open over it (a panel, Settings), which isn't in the window's own
    /// tree, else the window.</summary>
    private async Task<byte[]?> WindowPng()
    {
        try
        {
            var rtb = new RenderTargetBitmap();
            await rtb.RenderAsync(OpenDialogs().LastOrDefault() as UIElement ?? Root);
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
        catch (Exception) { return null; }
    }
}
