using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace Chartizer;

/// <summary>The window on the core (chartizer-ffi: windows.rs, docs_call.rs, pages.rs). `view` is the core's last word on
/// this window and its charts; what the person does goes to the core (`Does`, `Cmd`, a call), which saves, loads and notes
/// it, and `Listen` brings everything that reads otherwise from then on, whoever changed it.</summary>
public sealed partial class MainWindow
{
    private static JsonObject Body(object o) => o as JsonObject ?? (JsonObject)JsonSerializer.SerializeToNode(o)!;

    private static JsonNode? Call(object o) => JsonNode.Parse(Native.Call(Body(o).ToJsonString()));

    /// <summary>A call about this window: a page of its own ("desk"), or something done on it.</summary>
    private JsonNode? Here(object o)
    {
        var q = Body(o);
        q["window"] = windowId;
        q["desk"] = windowId;
        return Call(q);
    }

    /// <summary>An edit of the window by its "op" (`windowDo`). Answers the new view, with a name to ask for ("ask") or a
    /// "result"; or {"error"}.</summary>
    private JsonNode Does(object op)
    {
        var q = Body(op);
        q["fn"] = "windowDo";
        var r = (JsonObject)Here(q)!;
        if (r["error"] == null) Show(r);
        return r;
    }

    private JsonNode? Reads(object op)
    {
        var q = Body(op);
        q["fn"] = "windowRead";
        return Here(q)?["result"];
    }

    private static JsonNode? CommandOn(ulong chart, object o) => JsonNode.Parse(Native.Command(chart, Body(o).ToJsonString()));

    /// <summary>A command for the active chart.</summary>
    private JsonNode? Cmd(object o) => CommandOn(chart, o);

    private static readonly JsonNode? Words = Call(new { fn = "words" });

    /// <summary>A label, tooltip or prompt from the core's table (words.rs), the same words in every app.</summary>
    internal static string W(string key) => Text(Words, key);

    /// <summary>A text with a name in it.</summary>
    internal static string W(string key, string? name) => W(key).Replace("{name}", name ?? "");

    // MARK: Preferences

    /// <summary>A key of prefs.json: what the person chose, else the default.</summary>
    private static JsonNode? Pref(string key) => Call(new { fn = "prefsValues", keys = new[] { key } })?[key];

    /// <summary>Changes keys of prefs.json (null: back to the default); every window shows it once the core tells.</summary>
    private static void SetPrefs(JsonObject set) => Call(new JsonObject { ["fn"] = "prefsEdit", ["set"] = set });

    private static void SetPref(string key, JsonNode? value) => SetPrefs(new JsonObject { [key] = value });

    // MARK: Start

    /// <summary>The core reads the person's files, before anything is asked of it. A capture's chart shows generated bars
    /// where the network gives none.</summary>
    internal static void OpenCore()
    {
        if (Debug("SCREENSHOT") != null) Environment.SetEnvironmentVariable("CHARTIZER_DEMO_FALLBACK", "1");
        Native.SetTextMeasure();
        Call(new
        {
            fn = "open", dir = Folder(Environment.SpecialFolder.ApplicationData), cacheDir = Folder(Environment.SpecialFolder.LocalApplicationData), demo,
            clock12 = CultureInfo.CurrentCulture.DateTimeFormat.ShortTimePattern.Contains('t'),
        });
        TellSystemDark();
        system.ColorValuesChanged += (_, _) => TellSystemDark();
        static string Folder(Environment.SpecialFolder at) => Path.Combine(Environment.GetFolderPath(at), "Chartizer");
    }

    private static readonly Windows.UI.ViewManagement.UISettings system = new();

    /// <summary>Windows' light or dark mode, which the core goes by while Settings says "System". Debug hook: CHARTIZER_DARK=1.</summary>
    private static void TellSystemDark() =>
        Call(new { fn = "systemDark", on = Debug("DARK") != null || system.GetColorValue(Windows.UI.ViewManagement.UIColorType.Background).R < 128 });

    /// <summary>A debug hook's value (CHARTIZER_…), null when it isn't set.</summary>
    internal static string? Debug(string name) => Environment.GetEnvironmentVariable("CHARTIZER_" + name) is { Length: > 0 } v ? v : null;

    private static readonly bool demo = Debug("DEMO") != null;

    // MARK: The window's view

    private JsonNode view = new JsonObject();
    /// <summary>The window's charts as the core numbers them, and of the active one what it shows.</summary>
    private List<ulong> cells = new();
    private int active;
    private ulong chart;
    private string symbol = "", interval = "";

    private void Show(JsonNode v)
    {
        var was = cells;
        view = v;
        var charts = Arr(v["charts"]);
        cells = charts.Select(c => (ulong)c!["chart"]!).ToList();
        active = (int)v["active"]!;
        chart = cells[active];
        (symbol, interval) = (Text(charts[active], "symbol"), Text(charts[active], "interval"));
        foreach (var h in was.Except(cells)) { cellOps.Remove(h); cellSourceBottom.Remove(h); cellLegends.Remove(h); keptClear.Remove(h); }
        AppWindow.Title = Text(v, "title");
        // Why the active chart's bars didn't come, over the ones it still shows.
        Error.Message = Text(charts[active], "failed");
        Error.IsOpen = Error.Message.Length > 0;
        ShowWatchlistPanel();
        SyncHeader();
        ShowCard();
        if (charts.All(c => !On(c, "loading"))) Loaded();
    }

    private void ShowNow() => Show(Here(new { fn = "windowView" })!);

    /// <summary>The charts drawn again, with what is read off them.</summary>
    private void Redraw()
    {
        ShowLegend();
        ShowSource();
        ShowTopQuote();
        Canvas.Invalidate();
    }

    // MARK: What changes by itself

    /// <summary>The watchlists' rows by symbol as they read now (pages.rs `rows`).</summary>
    private static readonly Dictionary<string, JsonObject> quotes = new();

    /// <summary>Who shows a file ("prefs", "themes", …), a page ("financials", "options/&lt;window&gt;") or a logo
    /// ("logo/&lt;key&gt;"), to read it again when it changed.</summary>
    private static readonly List<(string Name, Action Read)> readers = new();
    /// <summary>How often each name was told, for what isn't on the screen yet.</summary>
    private static readonly Dictionary<string, int> told = new();

    /// <summary><paramref name="read"/> runs when <paramref name="name"/> changed, for as long as <paramref name="on"/> is
    /// on the screen, and as it comes there when it changed before.</summary>
    private static void Follow(FrameworkElement on, string name, Action read)
    {
        var entry = (name, read);
        var seen = told.GetValueOrDefault(name);
        void Add()
        {
            if (!readers.Contains(entry)) readers.Add(entry);
            if (seen == (seen = told.GetValueOrDefault(name))) return;
            read();
        }
        if (on.IsLoaded) Add();
        on.Loaded += (_, _) => Add();
        on.Unloaded += (_, _) =>
        {
            // (What a dialog shows is moved as it opens: "unloaded" can come after "loaded".)
            if (on.IsLoaded) return;
            readers.Remove(entry);
            seen = told.GetValueOrDefault(name);
        };
    }

    private static void Changed(string name)
    {
        told[name] = told.GetValueOrDefault(name) + 1;
        foreach (var (n, read) in readers.ToList()) if (n == name) read();
    }

    /// <summary>Waits for the core's news (off the UI thread) for as long as the app runs.</summary>
    private static async void Listen()
    {
        for (var anew = true; OpenWindows.Count > 0; anew = false)
        {
            var first = anew;
            if (await Task.Run(() => Call(new { fn = "wait", ms = 60000, anew = first })) is JsonObject news) Take(news);
        }
    }

    private static void Take(JsonObject news)
    {
        var files = Arr(news["files"]).Select(f => (string?)f ?? "").ToList();
        var ids = Arr(news["windows"]).Select(w => (string?)w).ToHashSet();
        var charts = Arr(news["charts"]).Select(c => (ulong)c!).ToHashSet();
        var pages = Arr(news["pages"]).Select(p => (string)p!).ToList();
        var looks = pages.Contains("theme");
        var rows = news["rows"] as JsonObject ?? new();
        foreach (var (s, row) in rows) quotes[s] = (JsonObject)row!;
        if (news["open"]?["windows"] is JsonArray open) Arrange(open);
        foreach (var w in OpenWindows.ToList())
        {
            if (looks) w.ApplyAppearance();
            if (files.Contains("prefs")) w.ShowPrefs();
            else if (files.Contains("watchlists")) w.ShowWatchlist();
            if (looks || rows.Count > 0) w.FillRows(looks ? null : rows.Select(r => r.Key).ToHashSet());
            if (ids.Contains(w.windowId)) w.ShowNow();
            else if (looks || rows.ContainsKey(w.symbol) || w.cells.Any(charts.Contains)) w.Redraw();
        }
        Flash(news);
        if (charts.Count > 0) Changed("charts");
        foreach (var f in files) Changed(f);
        foreach (var p in pages) Changed(p);
        foreach (var k in Arr(news["logos"])) { logoImages.Remove((string)k!); Changed("logo/" + (string)k!); }
        if (news["notice"] is { } notice) Front?.ShowAgentNotice(Text(notice, "text"), (double?)notice["seconds"] ?? 0);
        Front?.ShowFileNotices(Arr(news["notices"]).Select(n => (string?)n ?? "").ToList());
        if (news["brokers"] is { } brokers) foreach (var w in OpenWindows) w.ShowBrokers(brokers);
        // What only the app can do: decode images, keep secrets, serve AI control's pipe and show what a command asks for.
        foreach (var i in Arr(news["images"])) KeepLogo(i!);
        if (!demo) StoreSecrets(news["secrets"]);
        if (news["control"] is { } control) ServeControl(On(control, "on"), Text(control, "pipe"));
        foreach (var ask in Arr(news["asks"])) DoAsked(ask!);
    }

    /// <summary>The window as the preferences have it now.</summary>
    private void ShowPrefs()
    {
        ShowWatchlist();
        ShowToolRail();
        SyncHeader();
    }
}
