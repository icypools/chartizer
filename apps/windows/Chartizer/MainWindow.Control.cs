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

/// <summary>AI control (MCP): serves the core's command layer (core/chartizer-ffi control module) to the chartizer-mcp
/// bridge over the named pipe \\.\pipe\chartizer-control-&lt;user&gt; (only this user can open it), only while
/// Settings > "Allow AI Control (MCP)" is on (off by default; saved as "aiControl" in prefs.json). Chart commands run
/// on the UI thread, network reads off it. Each change an agent makes shows a notice with Undo.
/// Debug hook: CHARTIZER_MCP=1 turns the server on without saving the setting; CHARTIZER_SOCKET overrides the pipe.</summary>
public sealed partial class MainWindow
{
    private CancellationTokenSource? controlCts;
    private InfoBar? agentBar;
    private int agentBarToken;

    private static string PipeName
    {
        get
        {
            if (Environment.GetEnvironmentVariable("CHARTIZER_SOCKET") is { Length: > 0 } o)
                return o.StartsWith(@"\\.\pipe\", StringComparison.OrdinalIgnoreCase) ? o[9..] : o;
            return "chartizer-control-" + (Environment.GetEnvironmentVariable("USERNAME") is { Length: > 0 } u ? u : Environment.UserName);
        }
    }

    private bool AIControlSaved()
    {
        try { return File.Exists(PrefsPath) && JsonNode.Parse(ReadUser(PrefsPath) ?? "null") is JsonObject p && (bool?)p["aiControl"] == true; }
        catch (Exception) { return false; }
    }

    /// <summary>At start: the server runs when the setting (or CHARTIZER_MCP) is on.</summary>
    private void InitControl()
    {
        if (AIControlSaved() || Environment.GetEnvironmentVariable("CHARTIZER_MCP") is { Length: > 0 }) StartControl();
    }

    /// <summary>The Settings switch: saved in prefs.json, then the server starts or stops.</summary>
    private void SetAIControl(bool on)
    {
        JsonObject file;
        try { file = File.Exists(PrefsPath) ? JsonNode.Parse(ReadUser(PrefsPath) ?? "null") as JsonObject ?? new() : new JsonObject(); }
        catch (JsonException) { file = new JsonObject(); }
        file["aiControl"] = on;
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PrefsPath, file.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        if (on) StartControl(); else StopControl();
    }

    /// <summary>The switch in the Settings dialog.</summary>
    private void AddAIControlSection(StackPanel panel)
    {
        panel.Children.Add(new TextBlock { Text = SettingsWord("ai", "title"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
        var t = new ToggleSwitch { Header = SettingsWord("ai", "on"), IsOn = controlCts != null };
        t.Toggled += (_, _) => SetAIControl(t.IsOn);
        panel.Children.Add(t);
        panel.Children.Add(new TextBlock
        {
            Text = SettingsWord("ai", "footer"),
            TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        });
    }

    private void StartControl()
    {
        if (controlCts != null) return;
        var cts = new CancellationTokenSource();
        controlCts = cts;
        _ = Task.Run(() => AcceptLoop(cts.Token));
    }

    private void StopControl()
    {
        controlCts?.Cancel();
        controlCts = null;
    }

    private async Task AcceptLoop(CancellationToken ct)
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
    private async Task Serve(NamedPipeServerStream pipe, CancellationToken ct)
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
                    try { answer = await Dispatch(JsonNode.Parse(line) as JsonObject); }
                    catch (Exception ex) { answer = new JsonObject { ["ok"] = false, ["error"] = ex.Message }; }
                    var output = (bool?)answer["ok"] == true
                        ? new JsonObject { ["ok"] = true, ["result"] = answer["result"]?.DeepClone() }
                        : new JsonObject { ["ok"] = false, ["error"] = answer["error"]?.DeepClone() ?? W("failed") };
                    await writer.WriteLineAsync(output.ToJsonString());
                }
            }
            catch (Exception) { }
        }
    }

    private Task<T> OnUi<T>(Func<T> f)
    {
        var tcs = new TaskCompletionSource<T>();
        if (!DispatcherQueue.TryEnqueue(() => { try { tcs.SetResult(f()); } catch (Exception ex) { tcs.SetException(ex); } }))
            tcs.SetException(new InvalidOperationException(W("appNotReady")));
        return tcs.Task;
    }

    private Task<T> OnUiAsync<T>(Func<Task<T>> f)
    {
        var tcs = new TaskCompletionSource<T>();
        if (!DispatcherQueue.TryEnqueue(async () => { try { tcs.SetResult(await f()); } catch (Exception ex) { tcs.SetException(ex); } }))
            tcs.SetException(new InvalidOperationException(W("appNotReady")));
        return tcs.Task;
    }

    private static JsonNode ControlError(string message) => new JsonObject { ["ok"] = false, ["error"] = message };

    private async Task<JsonNode> Dispatch(JsonObject? req)
    {
        if (req?["command"] is not JsonValue cv || !cv.TryGetValue<string>(out var name)) return ControlError(W("badRequest"));
        var args = req["args"] as JsonObject ?? new JsonObject();
        if (name == "list") return JsonNode.Parse(Native.Control(IntPtr.Zero, """{"command":"list"}"""))!;
        var kind = (string?)Call(new { fn = "controlInfo", command = name })?["kind"] ?? "";
        // The agent's undo: its latest window or grid change first, else the core's chart step.
        if (name == "undo") return await OnUi(() => AgentUndo(args));
        // Window and grid commands: what they changed in the windows is a step of the agent's undo.
        if (kind is "session" or "shell")
        {
            var (before, depth0) = await OnUi(() => (GridsNow(), CoreUndoDepth()));
            var r = await RunWindowCommand(req, name, kind, args);
            await OnUi(() => { NoteWindowSteps(before, depth0); return true; });
            return r;
        }
        return await RunWindowCommand(req, name, kind, args);
    }

    private async Task<JsonNode> RunWindowCommand(JsonObject req, string name, string kind, JsonObject args)
    {
        switch (kind)
        {
            case "data":
            {
                // Network reads: the chart's defaults from the UI thread, the call itself here; what it changed
                // (saved strategies, the options panel, a forgotten sign-in) back on the UI thread.
                var state = await OnUi(() => ControlState());
                var q = new JsonObject { ["command"] = name, ["args"] = args.DeepClone(), ["state"] = state };
                var r = JsonNode.Parse(await Task.Run(() => Native.Control(IntPtr.Zero, q.ToJsonString())))!;
                if (r["changes"] is JsonObject ch && (ch.Count > 0 || (bool?)r["mutates"] == true))
                {
                    var changes = (JsonObject)ch.DeepClone();
                    var mutates = (bool?)r["mutates"] == true;
                    await OnUi(() =>
                    {
                        if ((string?)changes["deleteCredential"]?["account"] is string acct && acct.StartsWith("broker.")) VaultDelete(acct["broker.".Length..]);
                        ApplyControlChanges(changes);
                        if (mutates) ShowAgentNotice(name);
                        return true;
                    });
                }
                return r;
            }
            case "shell":
            {
                // The core checks the arguments (the Mac's rules) and hands them back; the shell answers.
                var check = JsonNode.Parse(Native.Control(IntPtr.Zero, new JsonObject { ["command"] = name, ["args"] = args.DeepClone() }.ToJsonString()));
                if ((bool?)check?["shell"] != true) return check ?? ControlError(W("noAnswer"));
                var checkedArgs = check["args"] as JsonObject ?? new JsonObject();
                return await OnUiAsync(() => TargetWindow(checkedArgs).RunShellCommand(name, checkedArgs));
            }
            case "session":
                // Window N's active chart (the core checked N against window_count), else the window in front.
                return await OnUi(() =>
                {
                    var w = TargetWindow(args);
                    return w.CellCommand(name, args) is { } k ? w.RunOnCell(k, name, args) : w.RunSession(name, args, true);
                });
            default:
                return JsonNode.Parse(Native.Control(IntPtr.Zero, req.ToJsonString()))!;
        }
    }

    /// <summary>What the core needs from the shell: the files it edits, the chart's defaults, the settings folder (sync
    /// tools) and the window's grid (grid tools).</summary>
    private JsonObject ControlState() => new()
    {
        ["watchlists"] = watchlistJson,
        ["layouts"] = layoutsFile,
        ["portfolios"] = ReadPortfolios(),
        ["demo"] = demo,
        ["symbol"] = Native.Symbol(chart),
        ["interval"] = Native.Interval(chart),
        ["localDir"] = ConfigDir,
        ["strategies"] = ReadUser(StrategiesPath) ?? "",
        // The active chart (0-based) and how many: the core answers `chart` for the active one only.
        ["grid"] = new JsonObject { ["preset"] = gridPreset.DeepClone(), ["sync"] = gridSync.DeepClone(), ["active"] = active, ["cells"] = cells.Count },
        // Several windows: a command's `window` N up to this.
        ["window_count"] = OpenWindows.Count,
    };

    /// <summary>A chart command on the UI thread, then what it changed applied.</summary>
    private JsonNode RunSession(string name, JsonObject args, bool toast)
    {
        // An undo or redo of another chart of the grid: that one is shown, and puts it back.
        if (name is "undo_edit" or "redo_edit")
        {
            var peek = JsonNode.Parse(Native.Control(IntPtr.Zero, new JsonObject { ["command"] = "edit_peek", ["args"] = new JsonObject { ["redo"] = name == "redo_edit" } }.ToJsonString()));
            if ((int?)peek?["result"]?["cell"] is { } of && of < cells.Count) Activate(of);
        }
        var q = new JsonObject { ["command"] = name, ["args"] = args.DeepClone(), ["state"] = ControlState() };
        if (name == "save_layout" && cells.Count > 1) q["state"]!["grid"]!["snapshot"] = Snapshot();
        string raw;
        lock (chartLock) raw = Native.Control(chart, q.ToJsonString());
        var r = JsonNode.Parse(raw) as JsonObject ?? new JsonObject { ["ok"] = false, ["error"] = W("noAnswer") };
        if (r["changes"] is JsonObject ch)
        {
            // An agent's change has its own undo (the notice, the undo tool): not a step of yours.
            var was = restoring;
            restoring = true;
            try { ApplyControlChanges(ch); }
            finally { restoring = was; }
            if (!was) ResetUndoBase();
        }
        if (toast && (bool?)r["mutates"] == true) ShowAgentNotice(name);
        return r;
    }

    /// <summary>The chart (0-based) a zoom or price-scale command names with `chart`, when it is in the grid and isn't
    /// the active one (the active one is RunSession's; a number outside the grid is the core's error).</summary>
    private int? CellCommand(string name, JsonObject args)
    {
        if (name is not ("get_zoom" or "set_zoom" or "get_price_scale" or "set_price_scale")) return null;
        if (args["chart"] is not JsonValue v || !v.TryGetValue<double>(out var n)) return null;
        var k = (int)n - 1;
        return k >= 0 && k < cells.Count && k != active ? k : null;
    }

    /// <summary>A zoom or price-scale command on a chart of the grid other than the active one: it runs on that chart's
    /// own session, and its change is a step of the agent's undo here (the core's undo stack is the active chart's).</summary>
    private JsonNode RunOnCell(int k, string name, JsonObject args)
    {
        var state = ControlState();
        state["grid"]!["active"] = k;
        state["shellUndo"] = true;
        state["withSnapshot"] = true;
        var q = new JsonObject { ["command"] = name, ["args"] = args.DeepClone(), ["state"] = state };
        string raw;
        lock (chartLock) raw = Native.Control(cells[k], q.ToJsonString());
        var r = JsonNode.Parse(raw) as JsonObject ?? new JsonObject { ["ok"] = false, ["error"] = W("noAnswer") };
        var before = r["before"]?.DeepClone();
        r.Remove("before");
        r.Remove("snapshot");
        if ((bool?)r["mutates"] == true)
        {
            WindowUndo.Add((CoreUndoDepth(), false, ++agentCommandNo, new WindowStep("cell", windowId, new JsonObject { ["cell"] = k, ["before"] = before })));
            Canvas.Invalidate();
            ShowAgentNotice(name);
        }
        return r;
    }

    private void ApplyControlChanges(JsonObject ch)
    {
        if (ch["watchlists"] is JsonValue w && w.TryGetValue<string>(out var wl))
        {
            watchlistJson = wl;
            SaveWatchlist();
            ShowWatchlist();
            RefreshQuotes();
        }
        if (ch["layouts"] is JsonValue l && l.TryGetValue<string>(out var lf))
        {
            ShareLayouts(lf);
            Directory.CreateDirectory(ConfigDir);
            WriteUser(LayoutsPath, JsonNode.Parse(lf)!.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        }
        if (ch["portfolios"] is JsonValue p && p.TryGetValue<string>(out var pf))
        {
            Directory.CreateDirectory(ConfigDir);
            WriteUser(PortfoliosPath, pf);
            Native.Call(new JsonObject { ["fn"] = "setPortfolios", ["file"] = pf }.ToJsonString());
        }
        // update_indicator's save_as_default / reset write the saved indicator defaults to prefs.json.
        if (ch["prefsFile"] is JsonValue) { LoadStudyDefaults(); ApplyFlags(); }
        if ((bool?)ch["prefs"] == true && Cmd(new { cmd = "prefs" }) is JsonObject prefs)
        {
            prefs.Remove("dark");
            prefs.Remove("timeZoneTitle");
            SetPref(prefs);
            // prefs.json keys the shell reads itself (collapsed watchlist sections).
            ShowWatchlist();
            // add_timeframe / remove_timeframe and stars: the chips follow.
            BuildIntervalChips();
        }
        // set_preferences drawing_tools_folded: the strip is the shell's.
        if (ch["toolRailCollapsed"] is JsonValue tr && tr.TryGetValue<bool>(out var folded)) SetToolRailFolded(folded);
        if (ch["legendFolded"] is JsonValue legendFold && legendFold.TryGetValue<bool>(out var rowsFolded)) SetLegendFolded(rowsFolded);
        if (ch["strategies"] is JsonValue sv && sv.TryGetValue<string>(out var strategies))
        {
            Directory.CreateDirectory(ConfigDir);
            WriteUser(StrategiesPath, strategies);
        }
        // The options builder's commands show the Options dialog, as on the Mac.
        // An open Options dialog shows the strategy the agent built or loaded.
        if ((string?)ch["panel"] == "options")
        {
            if (optionsFromBuilder != null) optionsFromBuilder();
            else if (OpenDialogs().Count == 0)
                _ = OpenOptions(fromBuilder: true).ContinueWith(t => { _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
        }
        var layout = ch["applyLayout"] as JsonObject;
        if (layout != null) ApplyLayout((JsonObject)layout.DeepClone());
        if ((bool?)ch["chart"] == true)
        {
            // set_zoom (and undo of it): remembered like a zoom by hand, so the next timeframe keeps it.
            NoteZoom(active);
            SaveChartSettings();
            SyncHeader();
        }
        if ((bool?)ch["reload"] == true && layout == null) Load(null, null);
        // Volume profiles / net dollar volume need data beside the bars (a reload fetches it with them).
        if ((bool?)ch["extras"] == true && (bool?)ch["reload"] != true) LoadExtras();
        if (ch["themes"] is JsonValue th && th.TryGetValue<string>(out var themes))
        {
            try { Directory.CreateDirectory(ConfigDir); WriteUser(ThemesPath, themes); } catch (IOException) { }
            ApplyPrefsAll(new JsonObject());
            Canvas.Invalidate();
        }
        if (ch["sync"] is JsonObject sync)
        {
            if (sync["reload"] is JsonArray files)
            {
                ReloadSynced(files.Select(f => (string?)f ?? "").Where(f => f.Length > 0).ToHashSet());
                var (done, notices) = UserFileWait(null, 0);
                syncPassDone = done;
                ShowFileNotices(notices);
            }
            syncShow?.Invoke(SyncCall(new JsonObject { ["fn"] = "syncStatus" }));
        }
        if (ch["grid"] is JsonObject grid)
        {
            if (grid["preset"] is JsonObject preset) SetPreset(preset);
            if (grid["select"] is JsonValue sel && sel.TryGetValue<int>(out var index) && index >= 0 && index < cells.Count)
            {
                Activate(index);
                PlaceLegend();
            }
            if (grid["sync"] is JsonObject gs)
            {
                gridSync = (JsonObject)gs.DeepClone();
                FollowActive();
                SaveGrid();
                Canvas.Invalidate();
            }
        }
    }

    /// <summary>The notice after an agent's change, with Undo.</summary>
    private void ShowAgentNotice(string name)
    {
        var bar = agentBar;
        if (bar == null)
        {
            bar = new InfoBar
            {
                Title = "AI Agent",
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
                AgentUndo(new JsonObject());
            };
            bar.ActionButton = undo;
            Grid.SetRowSpan(bar, Root.RowDefinitions.Count);
            Grid.SetColumnSpan(bar, 2);
            Root.Children.Add(bar);
            agentBar = bar;
        }
        bar.Message = name.Replace('_', ' ');
        bar.IsOpen = true;
        var token = ++agentBarToken;
        _ = Task.Delay(6000).ContinueWith(_ => DispatcherQueue.TryEnqueue(() => { if (token == agentBarToken) bar.IsOpen = false; }));
    }

    private async Task<byte[]?> WindowPng()
    {
        try
        {
            var rtb = new RenderTargetBitmap();
            await rtb.RenderAsync(Root);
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
