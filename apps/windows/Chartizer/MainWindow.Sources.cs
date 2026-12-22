using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Security.Credentials;

namespace Chartizer;

/// <summary>Settings > Data Sources: brokerage accounts as read-only market-data sources. The page, its rows and texts,
/// what each step of a sign-in does next and the keep-alive are the core's (chartizer-ffi/src/broker_call.rs).
///
/// Secrets: the core names them (brokerStores); each is one item in the Windows Credential Manager (PasswordVault). They
/// are read at start and handed to the core in memory, and what an answer lists as "saves" is written back (BrokerCall).
/// Never in settings files, the sync folder, logs or MCP. Sign-ins open the broker's page in the default browser; nothing
/// here shows a web view.
/// Debug hook: CHARTIZER_POPUP=data-sources. With CHARTIZER_DEMO the Credential Manager is neither read nor written;
/// CHARTIZER_FAKE_ENDED=&lt;broker id&gt; with CHARTIZER_DEMO shows a sign-in the broker ended, for a capture of the
/// bar.</summary>
public sealed partial class MainWindow
{
    private bool pendingDataSources;
    private string? openBroker;
    /// <summary>Why the switch just flipped went back, for the row drawn next.</summary>
    private (string? Broker, string? Why) brokerProblem;

    /// <summary>A core call whose changed secrets go to the Credential Manager. A failed save becomes the answer.</summary>
    private static JsonNode? BrokerCall(JsonObject req)
    {
        req["localDir"] = ConfigDir;
        var r = Call(req);
        try { StoreSecrets(r?["saves"]); }
        catch (Exception e) { return Call(new JsonObject { ["fn"] = "brokerSaveFailed", ["broker"] = req["broker"]?.DeepClone(), ["reason"] = e.Message }); }
        return r;
    }

    private static readonly JsonNode? Stores = Call(new JsonObject { ["fn"] = "brokerStores" });
    private static string VaultResource => (string?)Stores?["service"] ?? "";

    private static PasswordCredential? VaultItem(string account)
    {
        try { return new PasswordVault().Retrieve(VaultResource, account); }
        catch (Exception) { return null; } // not stored
    }

    /// <summary>Writes the core's "saves"; null deletes the item.</summary>
    private static void StoreSecrets(JsonNode? saves)
    {
        if (saves is not JsonArray a || Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 }) return;
        foreach (var s in a)
        {
            var account = (string?)s?["account"] ?? "";
            if (VaultItem(account) is { } old) new PasswordVault().Remove(old);
            if ((string?)s?["secret"] is { } secret) new PasswordVault().Add(new PasswordCredential(VaultResource, account, secret));
        }
    }

    /// <summary>Runs one "brokerDo" step off the UI thread and does what its answer says: `say` shows a text, `paste` the
    /// field for what the broker's page gives back (with its label), `done` takes the changed list. `button` is off
    /// meanwhile.</summary>
    private async Task BrokerStep(string act, string broker, JsonObject? values, string? code, Button button, Action<string> say, Action<string> paste, Action<JsonNode?> done)
    {
        say(DataWord(act == "test" ? "testing" : "working"));
        button.IsEnabled = false;
        var v = await Ci.Run(() => BrokerCall(new JsonObject { ["fn"] = "brokerDo", ["act"] = act, ["broker"] = broker, ["values"] = values, ["code"] = code }));
        button.IsEnabled = true;
        say((string?)v?["message"] ?? "");
        if ((string?)v?["open"] is { } u && !await Windows.System.Launcher.LaunchUriAsync(new Uri(u))) say(DataWord("noPage"));
        if ((bool?)v?["paste"] == true) paste((string?)v?["codeLabel"] ?? "");
        if ((bool?)v?["tick"] == true) TickNow();
        if ((bool?)v?["done"] == true) done(v?["list"]);
        // Already open: the form is on it.
        if ((bool?)v?["form"] == true && dataSourcesDialog == null) await OpenDataSources();
    }

    private static JsonNode? settingsWords;
    /// <summary>One of the core's words for a Settings page ("data", "sync" or "ai", settings_ui.rs).</summary>
    private static string SettingsWord(string page, string key)
    {
        settingsWords ??= JsonNode.Parse(Native.Call("{\"fn\":\"settingsUi\",\"platform\":\"windows\",\"prefs\":{}}"));
        return (string?)settingsWords?[page]?[key] ?? key;
    }
    private static string DataWord(string key) => SettingsWord("data", key);

    /// <summary>FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key.</summary>
    private static StackPanel FredPanel()
    {
        var st = BrokerCall(new JsonObject { ["fn"] = "fredStatus" });
        var p = new StackPanel { Spacing = 6, Margin = new Thickness(0, 16, 0, 0) };
        p.Children.Add(new TextBlock { Text = DataWord("fred"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        p.Children.Add(new TextBlock
        {
            Text = (string?)st?["blurb"] ?? "", TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Res("TextFillColorSecondaryBrush"),
        });
        var box = new PasswordBox { Header = (string?)st?["title"] ?? "" };
        var note = new TextBlock { Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
        var save = new Button { Content = DataWord("save") };
        var remove = new Button { Content = DataWord("remove") };
        void Show(JsonNode? s)
        {
            note.Text = (string?)s?["message"] ?? "";
            box.PlaceholderText = (string?)s?["placeholder"] ?? "";
            remove.Visibility = (bool?)s?["hasKey"] == true ? Visibility.Visible : Visibility.Collapsed;
        }
        void Set(string key)
        {
            box.Password = "";
            Show(BrokerCall(new JsonObject { ["fn"] = "fredSetKey", ["key"] = key }));
        }
        save.Click += (_, _) => { var k = box.Password.Trim(); if (k.Length > 0) Set(k); };
        remove.Click += (_, _) => Set("");
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        buttons.Children.Add(save);
        buttons.Children.Add(remove);
        buttons.Children.Add(new HyperlinkButton { Content = DataWord("fredGet"), NavigateUri = new Uri((string)st!["keyPage"]!) });
        p.Children.Add(box);
        p.Children.Add(buttons);
        p.Children.Add(note);
        Show(st);
        return p;
    }

    /// <summary>At start: the order from prefs.json and the secrets from the Credential Manager.</summary>
    private static void InitDataSources()
    {
        if (demo)
        {
            BrokerCall(new JsonObject { ["fn"] = "brokerLoad", ["fakeEnded"] = Environment.GetEnvironmentVariable("CHARTIZER_FAKE_ENDED") });
            return;
        }
        _ = Ci.Run(() =>
        {
            var stored = new JsonObject();
            foreach (var a in Stores?["accounts"]?.AsArray() ?? new JsonArray())
            {
                if ((string?)a is not { } account || VaultItem(account) is not { } c) continue;
                c.RetrievePassword();
                stored[account] = c.Password;
            }
            BrokerCall(new JsonObject { ["fn"] = "brokerLoad", ["stored"] = stored });
        }).ContinueWith(_ => Task.Run(KeepAlive));
    }

    /// <summary>Released to run the keep-alive's next tick at once (a gateway reconnect just started).</summary>
    private static readonly SemaphoreSlim tickNow = new(0, 1);

    private static void TickNow()
    {
        try { tickNow.Release(); } catch (SemaphoreFullException) { }
    }

    /// <summary>The keep-alive (E*TRADE's renewal, IBKR's tickle, a gateway reconnect noticed): at start, then as often
    /// as the core says. Off the UI thread: it may wait for the network.</summary>
    private static async Task KeepAlive()
    {
        while (true)
        {
            var r = BrokerCall(new JsonObject { ["fn"] = "brokerTick" });
            // Asleep until then, or until TickNow (no wake-ups in between).
            await tickNow.WaitAsync(TimeSpan.FromSeconds((double?)r?["nextTick"] ?? 60));
        }
    }

    private string reconnectBroker = "";
    private DispatcherTimer? reconnectPoll;

    /// <summary>The "Reconnect &lt;broker&gt;" bar: shown while the core has a prompt (a broker ended a sign-in and
    /// the person hasn't closed it for that end). Reconnect opens the broker's page in the browser, then one paste field,
    /// a wait for the IBKR gateway, or Data sources for a new key. Closing it is the core's dismissal.</summary>
    private void InitReconnectBar()
    {
        var code = new TextBox { MinWidth = 220, Visibility = Visibility.Collapsed };
        var finish = new Button { Content = DataWord("finish"), Visibility = Visibility.Collapsed };
        var go = new Button { Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        row.Children.Add(code); row.Children.Add(finish);
        var bar = new InfoBar
        {
            Severity = InfoBarSeverity.Warning, IsClosable = true, ActionButton = go, Content = row,
        };
        notices.Children.Add(bar);
        JsonNode? Poll()
        {
            var r = BrokerCall(new JsonObject { ["fn"] = "brokerPrompt" });
            var warning = (string?)r?["warning"];
            sourceWarning.Content = "\u26A0 " + warning;
            sourceWarning.Visibility = warning is { Length: > 0 } ? Visibility.Visible : Visibility.Collapsed;
            ShowSourceBadge();
            var p = r?["prompt"];
            var id = (string?)p?["broker"] ?? "";
            if (id.Length == 0) { bar.IsOpen = false; reconnectBroker = ""; return r; }
            if (id != reconnectBroker)
            {
                reconnectBroker = id;
                bar.Message = (string?)p?["text"] ?? "";
                go.Content = (string?)p?["button"] ?? "";
                go.Visibility = Visibility.Visible;
                code.Visibility = finish.Visibility = Visibility.Collapsed;
            }
            bar.IsOpen = true;
            return r;
        }
        bar.CloseButtonClick += (_, _) =>
        {
            BrokerCall(new JsonObject { ["fn"] = "brokerDismissPrompt", ["broker"] = reconnectBroker });
            reconnectBroker = "";
        };
        void Step(string act, Button b) => _ = BrokerStep(act, reconnectBroker, null, code.Text, b, s => bar.Message = s, label =>
        {
            go.Visibility = Visibility.Collapsed;
            code.PlaceholderText = label;
            code.Visibility = finish.Visibility = Visibility.Visible;
            code.Focus(FocusState.Programmatic);
        }, _ => { code.Text = ""; Poll(); });
        go.Click += (_, _) => Step("reconnect", go);
        finish.Click += (_, _) => Step("finish", finish);
        reconnectPoll = new DispatcherTimer();
        void Next() => reconnectPoll!.Interval = TimeSpan.FromSeconds((double?)Poll()?["nextPoll"] ?? 3);
        Next();
        reconnectPoll.Tick += (_, _) => Next();
        reconnectPoll.Start();
    }

    /// <summary>The Settings dialog's way in: closes it, then opens Data sources (one dialog at a time).</summary>
    private void AddDataSourcesEntry(StackPanel panel)
    {
        var b = new Button { Content = DataWord("title") + "…", Margin = new Thickness(0, 8, 0, 0) };
        b.Click += (_, _) => { pendingDataSources = true; prefsDialog?.Hide(); };
        ToolTipService.SetToolTip(b, DataWord("entry"));
        panel.Children.Add(b);
    }

    /// <summary>The cache (financials, chart events, SEC filings, market lists): its size and Clear cache. Settings,
    /// layouts and watchlists aren't in it.</summary>
    private static void AddCachePanel(StackPanel panel)
    {
        var size = new TextBlock { Foreground = Res("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center };
        void Show() => size.Text = (string?)JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "cacheStatus" }.ToJsonString()))?["text"] ?? "";
        Show();
        var clear = new Button { Content = DataWord("clearCache") };
        ToolTipService.SetToolTip(clear, DataWord("clearCacheTip"));
        clear.Click += (_, _) =>
        {
            Native.Call(new JsonObject { ["fn"] = "cacheClear" }.ToJsonString());
            // The logos kept here too: one that failed is asked for again.
            logoBytes.Clear();
            logoLoads.Clear();
            Show();
        };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 12, 0, 0) };
        row.Children.Add(new TextBlock { Text = DataWord("cache"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
        row.Children.Add(size);
        row.Children.Add(clear);
        panel.Children.Add(row);
        panel.Children.Add(SettingsCaption(DataWord("cacheFooter")));
        AddDamagedFilesRow(panel);
    }

    /// <summary>Damaged copies of the user's files kept aside in the settings folder (chartizer_core::userfile: only the
    /// newest per file, gone after 30 days): a line while any is left, and Remove after a confirmation (a flyout: the
    /// page is already a ContentDialog). "Clear Cache" doesn't touch them; AI control can't remove them.</summary>
    private static void AddDamagedFilesRow(StackPanel panel)
    {
        string Ask(string fn) => (string?)JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = fn, ["dir"] = ConfigDir }.ToJsonString()))?["text"] ?? "";
        var text = new TextBlock { Text = Ask("swift.userFilesAside"), Foreground = Res("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center };
        var confirm = new Button { Content = DataWord("remove") };
        var flyout = new Flyout
        {
            Content = new StackPanel
            {
                Spacing = 8,
                MaxWidth = 320,
                Children =
                {
                    new TextBlock { Text = DataWord("asideAsk") + " " + DataWord("asideDetail"), TextWrapping = TextWrapping.Wrap },
                    confirm,
                },
            },
        };
        var remove = new Button { Content = DataWord("asideRemove"), Flyout = flyout };
        ToolTipService.SetToolTip(remove, DataWord("asideTip"));
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 8, 0, 0) };
        row.Children.Add(text);
        row.Children.Add(remove);
        row.Visibility = text.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        confirm.Click += (_, _) =>
        {
            flyout.Hide();
            text.Text = Ask("swift.userFilesAsideRemove");
            row.Visibility = text.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        };
        panel.Children.Add(row);
    }

    private async Task<bool> RunPendingDataSources()
    {
        if (!pendingDataSources) return false;
        pendingDataSources = false;
        await OpenDataSources();
        return true;
    }

    private static Brush Res(string key) => (Brush)Application.Current.Resources[key];

    private ContentDialog? dataSourcesDialog;

    private async Task OpenDataSources()
    {
        var panel = new StackPanel { Spacing = 8, MinWidth = 480 };
        var dlg = new ContentDialog
        {
            Title = DataWord("title"),
            Content = new ScrollViewer { Content = panel, MaxHeight = 600, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = DataWord("done"),
            SecondaryButtonText = DataWord("resetOrder"),
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = Root.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 640.0;
        void Fill(JsonNode? list)
        {
            panel.Children.Clear();
            if (list == null) return;
            panel.Children.Add(new TextBlock
            {
                Text = DataWord("footer"), TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Res("TextFillColorSecondaryBrush"),
            });
            var rows = list["sources"]?.AsArray() ?? new JsonArray();
            foreach (var r in rows)
            {
                if (r == null) continue;
                if ((string?)r["heading"] is { } heading)
                    panel.Children.Add(new TextBlock { Text = heading, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
                panel.Children.Add(BrokerRow(r, list, Fill));
            }
            panel.Children.Add(new TextBlock { Text = DataWord("freeTitle"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 16, 0, 0) });
            panel.Children.Add(SettingsCaption(DataWord("free")));
            panel.Children.Add(FredPanel());
            AddCachePanel(panel);
        }
        Fill(BrokerCall(new JsonObject { ["fn"] = "brokerList" }));
        dlg.SecondaryButtonClick += (_, a) => { a.Cancel = true; Fill(BrokerCall(new JsonObject { ["fn"] = "brokerResetOrder" })); };
        dataSourcesDialog = dlg;
        try { await dlg.ShowAsync(); }
        finally { if (dataSourcesDialog == dlg) dataSourcesDialog = null; }
    }

    private static Brush StatusBrush(string? tone) => tone switch
    {
        "good" => new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(255, 0x08, 0x99, 0x81)),
        "bad" => new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(255, 0xF2, 0x36, 0x45)),
        _ => Res("TextFillColorSecondaryBrush"),
    };

    /// <summary>One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.</summary>
    private FrameworkElement BrokerRow(JsonNode r, JsonNode list, Action<JsonNode?> fill)
    {
        var id = (string?)r["id"] ?? "";
        string Text(string k) => (string?)r["texts"]?[k] ?? "";
        var st = r["status"];

        var header = new Grid { ColumnSpacing = 8, HorizontalAlignment = HorizontalAlignment.Stretch };
        foreach (var w in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
        var switchable = (bool?)r["switchable"] == true;
        var on = new ToggleSwitch { IsOn = (bool?)r["enabled"] == true, IsEnabled = switchable, OnContent = "", OffContent = "", MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
        ToolTipService.SetToolTip(on, Text(switchable ? "use" : "connectFirst"));
        on.Toggled += (_, _) =>
        {
            var next = BrokerCall(new JsonObject { ["fn"] = "brokerSetEnabled", ["broker"] = id, ["enabled"] = on.IsOn });
            // Refused or not saved: the row again, open on why.
            brokerProblem = (string?)next?["problem"] is { } why ? (id, why) : default;
            if (brokerProblem.Why != null) openBroker = id;
            fill(next);
        };
        var names = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        names.Children.Add(new TextBlock { Text = (string?)r["name"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        var statusText = new TextBlock { Text = (string?)st?["label"] ?? "", Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = StatusBrush((string?)st?["tone"]) };
        names.Children.Add(statusText);
        var help = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 }, Flyout = HelpFlyout(r, list) };
        ToolTipService.SetToolTip(help, Text("helpTip"));
        AutomationNameOf(help, Text("helpLabel"));
        var up = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = (bool?)r["canUp"] == true };
        ToolTipService.SetToolTip(up, DataWord("up"));
        up.Click += (_, _) => fill(BrokerCall(new JsonObject { ["fn"] = "brokerMove", ["broker"] = id, ["delta"] = -1 }));
        var down = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = (bool?)r["canDown"] == true };
        // Only the "Connected" section is ranked: the others have no arrows.
        if (r["position"] is null) up.Visibility = down.Visibility = Visibility.Collapsed;
        ToolTipService.SetToolTip(down, DataWord("down"));
        down.Click += (_, _) => fill(BrokerCall(new JsonObject { ["fn"] = "brokerMove", ["broker"] = id, ["delta"] = 1 }));
        Grid.SetColumn(names, 1); Grid.SetColumn(help, 2); Grid.SetColumn(up, 3); Grid.SetColumn(down, 4);
        header.Children.Add(on); header.Children.Add(names); header.Children.Add(help); header.Children.Add(up); header.Children.Add(down);

        var body = new StackPanel { Spacing = 8 };
        body.Children.Add(new TextBlock { Text = (string?)r["blurb"] ?? "", TextWrapping = TextWrapping.Wrap, Foreground = Res("TextFillColorSecondaryBrush") });
        body.Children.Add(new TextBlock { Text = Text("serves"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] });
        if ((bool?)r["testedLive"] != true)
        {
            var warn = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            warn.Children.Add(new TextBlock { Text = DataWord("untested"), VerticalAlignment = VerticalAlignment.Center, Foreground = Of("warn") });
            warn.Children.Add(new HyperlinkButton { Content = DataWord("reportIssues"), NavigateUri = new Uri((string)list["issuesUrl"]!) });
            body.Children.Add(warn);
        }

        // Inputs: plain, masked (never filled back in: the core gets only what the Credential Manager returns) or check boxes.
        var inputs = new List<(string key, Control box)>();
        foreach (var f in r["fields"]?.AsArray() ?? new JsonArray())
        {
            var key = (string?)f?["key"] ?? "";
            var label = (string?)f?["label"] ?? "";
            Control box = (string?)f?["kind"] switch
            {
                "secret" => new PasswordBox { Header = label },
                "toggle" => new CheckBox { Content = label },
                _ => new TextBox { Header = label, Text = (string?)f?["placeholder"] ?? "" },
            };
            inputs.Add((key, box));
            body.Children.Add(box);
        }
        JsonObject Values()
        {
            var o = new JsonObject();
            foreach (var (k, box) in inputs)
            {
                switch (box)
                {
                    case PasswordBox p: o[k] = p.Password; break;
                    case CheckBox c: o[k] = c.IsChecked == true; break;
                    case TextBox t: o[k] = t.Text; break;
                }
            }
            return o;
        }

        var message = new TextBlock { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
        void Say(string s) { message.Text = s; message.Visibility = s.Length > 0 ? Visibility.Visible : Visibility.Collapsed; }
        Say(brokerProblem.Broker == id ? brokerProblem.Why ?? "" : (string?)r["message"] ?? "");
        if (brokerProblem.Broker == id) brokerProblem = default;
        static Visibility Shown(bool on) => on ? Visibility.Visible : Visibility.Collapsed;
        var accent = (Style)Application.Current.Resources["AccentButtonStyle"];
        var code = new TextBox { Header = (string?)r["codeLabel"] ?? "", Visibility = Shown((bool?)r["signingIn"] == true) };
        var finish = new Button { Content = DataWord("finish"), Visibility = code.Visibility, Style = accent };
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        void Step(string act, Button b) => _ = BrokerStep(act, id, act == "connect" ? Values() : null, code.Text, b, Say,
            _ => code.Visibility = finish.Visibility = Visibility.Visible, l => { openBroker = id; fill(l); });
        void Add(string act, string label, bool shows, Style? style)
        {
            var b = new Button { Content = label, Visibility = Shown(shows) };
            if (style != null) b.Style = style;
            b.Click += (_, _) => Step(act, b);
            buttons.Children.Add(b);
        }
        var setUp = (bool?)r["setUp"] == true;
        // Connected before, the broker ended the sign-in: Reconnect with the keys already saved (no form to fill).
        Add("reconnect", (string?)r["reconnectLabel"] ?? "", (bool?)r["reconnect"] == true, accent);
        Add("connect", (string?)r["connectLabel"] ?? "", true, accent);
        Add("test", DataWord("test"), setUp, null);
        Add("disconnect", Text("disconnect"), setUp, null);
        finish.Click += (_, _) => Step("finish", finish);
        body.Children.Add(code);
        body.Children.Add(finish);
        body.Children.Add(buttons);
        body.Children.Add(message);

        var ex = new Expander
        {
            Header = header, Content = body, IsExpanded = openBroker == id,
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        ex.Expanding += (_, _) => openBroker = id;
        ex.Collapsed += (_, _) => { if (openBroker == id) openBroker = null; };
        return ex;
    }

    private static void AutomationNameOf(UIElement e, string name) => Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(e, name);

    /// <summary>The help flyout: how to get API access, step by step.</summary>
    private static Flyout HelpFlyout(JsonNode r, JsonNode list)
    {
        var p = new StackPanel { Spacing = 8, MaxWidth = 360 };
        p.Children.Add(new TextBlock { Text = (string?)r["texts"]?["helpTitle"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        foreach (var s in r["steps"]?.AsArray() ?? new JsonArray())
            p.Children.Add(new TextBlock { Text = (string?)s ?? "", TextWrapping = TextWrapping.Wrap });
        var url = (string?)r["setupUrl"] ?? "";
        var go = new Button { Content = (string?)r["texts"]?["devPage"] ?? "" };
        go.Click += async (_, _) => await Windows.System.Launcher.LaunchUriAsync(new Uri(url));
        p.Children.Add(go);
        p.Children.Add(new TextBlock
        {
            Text = DataWord("helpFooter"), TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Res("TextFillColorSecondaryBrush"),
        });
        return new Flyout { Content = p };
    }
}
