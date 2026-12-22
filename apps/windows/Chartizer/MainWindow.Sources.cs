using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Security.Credentials;

namespace Chartizer;

/// <summary>Settings > Data sources: brokerage accounts as read-only market-data sources (DataSourcesView.swift). The
/// brokers, their order and on / off, status, help, Connect / Sign in / Disconnect come from the core (cz_call broker*,
/// chartizer-ffi/src/broker_call.rs), which also routes quotes, charts and option chains to them.
///
/// Secrets: each broker's credential is one item in the Windows Credential Manager (PasswordVault, resource
/// "Chartizer", user "broker.&lt;id&gt;"). It is read at start and handed to the core in memory, and written when a
/// connect or sign-in returns a new one. Never in settings files, the sync folder, logs or MCP. Sign-ins open the
/// broker's page in the default browser; nothing here shows a web view.
/// The optional FRED API key (FRED's series need it here: FRED's free download doesn't answer this app) is one more
/// item, user "fred.key", handed to the core (cz_call fredSetKey, chartizer-ffi/src/fred_call.rs) the same way.
/// Sign-ins that end (chartizer-data broker/reconnect.rs decides; this renders): a keep-alive loop (brokerTick), a
/// "Reconnect &lt;broker&gt;" bar at the top of the main window while the core has a prompt, and Reconnect in the
/// broker's row. Credentials the core changes (a renewal's last use, an ended sign-in, a dismissed prompt) come back as
/// "saves" and go to the Credential Manager.
/// Debug hook: CHARTIZER_POPUP=data-sources. With CHARTIZER_DEMO the Credential Manager is not read;
/// CHARTIZER_FAKE_ENDED=&lt;broker id&gt; with CHARTIZER_DEMO hands the core a dummy credential (never stored) whose
/// sign-in the broker ended, for a capture of the bar.</summary>
public sealed partial class MainWindow
{
    private const string VaultResource = "Chartizer";
    private static readonly string[] BrokerIds = { "etrade", "tastytrade", "schwab", "tradier", "alpaca", "ibkr", "public", "webull", "tradestation", "moomoo" };
    private bool pendingDataSources;
    private string? openBroker;

    private static JsonNode? BrokerCall(JsonObject req)
    {
        req["localDir"] = ConfigDir;
        return JsonNode.Parse(Native.Call(req.ToJsonString()));
    }

    private static string? VaultGet(string id)
    {
        try
        {
            var c = new PasswordVault().Retrieve(VaultResource, "broker." + id);
            c.RetrievePassword();
            return string.IsNullOrEmpty(c.Password) ? null : c.Password;
        }
        catch (Exception) { return null; } // not stored
    }

    private static void VaultSet(string id, string secret)
    {
        VaultDelete(id);
        new PasswordVault().Add(new PasswordCredential(VaultResource, "broker." + id, secret));
    }

    private static void VaultDelete(string id)
    {
        try
        {
            var v = new PasswordVault();
            v.Remove(v.Retrieve(VaultResource, "broker." + id));
        }
        catch (Exception) { } // nothing stored
    }

    private const string FredUser = "fred.key";

    private static string? FredVaultGet()
    {
        try
        {
            var c = new PasswordVault().Retrieve(VaultResource, FredUser);
            c.RetrievePassword();
            return string.IsNullOrEmpty(c.Password) ? null : c.Password;
        }
        catch (Exception) { return null; } // not stored
    }

    private static void FredVaultSet(string key)
    {
        try
        {
            var v = new PasswordVault();
            v.Remove(v.Retrieve(VaultResource, FredUser));
        }
        catch (Exception) { } // nothing stored
        if (key.Length > 0) new PasswordVault().Add(new PasswordCredential(VaultResource, FredUser, key));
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
        var box = new PasswordBox { Header = (string?)st?["title"] ?? W("fredKey"), PlaceholderText = (string?)st?["placeholder"] ?? "" };
        var note = new TextBlock { Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
        var save = new Button { Content = DataWord("save") };
        var remove = new Button { Content = DataWord("remove") };
        void Show(JsonNode? s)
        {
            var has = (bool?)s?["hasKey"] ?? false;
            note.Text = DataWord(has ? "fredSaved" : "fredNone");
            remove.Visibility = has ? Visibility.Visible : Visibility.Collapsed;
        }
        void Set(string key)
        {
            box.Password = "";
            Show(BrokerCall(new JsonObject { ["fn"] = "fredSetKey", ["key"] = key }));
            _ = Ci.Run(() => FredVaultSet(key));
        }
        save.Click += (_, _) => { var k = box.Password.Trim(); if (k.Length > 0) Set(k); };
        remove.Click += (_, _) => Set("");
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        buttons.Children.Add(save);
        buttons.Children.Add(remove);
        buttons.Children.Add(new HyperlinkButton { Content = DataWord("fredGet"), NavigateUri = new Uri((string?)st?["keyPage"] ?? "https://fredaccount.stlouisfed.org/apikeys") });
        p.Children.Add(box);
        p.Children.Add(buttons);
        p.Children.Add(note);
        Show(st);
        return p;
    }

    /// <summary>At start: the order from prefs.json, and each broker's credential from the Credential Manager.</summary>
    private void InitDataSources()
    {
        InitReconnectBar();
        if (demo)
        {
            var fake = new JsonObject();
            if (Environment.GetEnvironmentVariable("CHARTIZER_FAKE_ENDED") is { } id && BrokerIds.Contains(id))
                fake[id] = new JsonObject
                {
                    ["consumerKey"] = "dummy", ["consumerSecret"] = "dummy", ["token"] = "dummy", ["tokenSecret"] = "dummy", ["appKey"] = "dummy",
                    ["appSecret"] = "dummy", ["refreshToken"] = "dummy", ["clientSecret"] = "dummy", ["keyID"] = "dummy", ["secret"] = "dummy",
                    ["gateway"] = "https://localhost:5000", ["signInEnded"] = "1",
                }.ToJsonString();
            BrokerCall(new JsonObject { ["fn"] = "brokerLoad", ["credentials"] = fake });
            return;
        }
        _ = Ci.Run(() =>
        {
            var creds = new JsonObject();
            foreach (var id in BrokerIds) if (VaultGet(id) is { } s) creds[id] = s;
            BrokerCall(new JsonObject { ["fn"] = "brokerLoad", ["credentials"] = creds });
            if (FredVaultGet() is { } k) BrokerCall(new JsonObject { ["fn"] = "fredSetKey", ["key"] = k });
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
            StoreSaves(r);
            // Asleep until then, or until TickNow (no wake-ups in between).
            await tickNow.WaitAsync(TimeSpan.FromSeconds(Math.Clamp((double?)r?["nextTick"] ?? 60, 1, 600)));
        }
    }

    /// <summary>The credentials the core changed ("saves"), into the Credential Manager.</summary>
    private void StoreSavesHere(JsonNode? r) { if (!demo) StoreSaves(r); }

    private static void StoreSaves(JsonNode? r)
    {
        foreach (var s in r?["saves"]?.AsArray() ?? new JsonArray())
        {
            if ((string?)s?["broker"] is { } id && (string?)s?["credential"] is { } c)
            {
                try { VaultSet(id, c); } catch (Exception) { } // the next save tries again
            }
        }
    }

    private InfoBar? reconnectBar;
    private string reconnectBroker = "";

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
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 56, 0, 0),
        };
        Grid.SetRowSpan(bar, Root.RowDefinitions.Count);
        Grid.SetColumnSpan(bar, 2);
        Root.Children.Add(bar);
        reconnectBar = bar;
        void Poll()
        {
            var r = BrokerCall(new JsonObject { ["fn"] = "brokerPrompt" });
            if (r?["saves"]?.AsArray().Count > 0) { var copy = r; _ = Ci.Run(() => StoreSavesHere(copy)); }
            var warning = (string?)r?["warning"];
            sourceWarning.Content = "\u26A0 " + warning;
            sourceWarning.Visibility = warning is { Length: > 0 } ? Visibility.Visible : Visibility.Collapsed;
            if (sourceBadge != null) sourceBadge.IsHitTestVisible = sourceWarning.Visibility == Visibility.Visible;
            var p = r?["prompt"];
            var id = (string?)p?["broker"] ?? "";
            if (id.Length == 0) { bar.IsOpen = false; reconnectBroker = ""; return; }
            if (id != reconnectBroker)
            {
                reconnectBroker = id;
                bar.Message = (string?)p?["text"] ?? "";
                go.Content = (string?)p?["button"] ?? W("reconnect");
                go.Visibility = Visibility.Visible;
                code.Visibility = finish.Visibility = Visibility.Collapsed;
            }
            bar.IsOpen = true;
        }
        bar.CloseButtonClick += (_, _) =>
        {
            var r = BrokerCall(new JsonObject { ["fn"] = "brokerDismissPrompt", ["broker"] = reconnectBroker });
            _ = Ci.Run(() => StoreSavesHere(r));
            reconnectBroker = "";
        };
        go.Click += (_, _) =>
        {
            go.IsEnabled = false;
            var json = new JsonObject { ["fn"] = "brokerReconnect", ["broker"] = reconnectBroker, ["localDir"] = ConfigDir }.ToJsonString();
            _ = Ci.Run(() => Native.Call(json)).ContinueWith(t => DispatcherQueue.TryEnqueue(async () =>
            {
                go.IsEnabled = true;
                JsonNode? v = null;
                try { v = JsonNode.Parse(t.Result); } catch (Exception) { }
                if ((string?)v?["error"] is { } e) { bar.Message = e; return; }
                if ((string?)v?["authorizeUrl"] is { } u) await Windows.System.Launcher.LaunchUriAsync(new Uri(u));
                bar.Message = (string?)v?["prompt"] ?? "";
                switch ((string?)v?["finish"])
                {
                    case "paste":
                        go.Visibility = Visibility.Collapsed;
                        code.PlaceholderText = (string?)v?["codeLabel"] ?? W("signInCode");
                        code.Visibility = finish.Visibility = Visibility.Visible;
                        code.Focus(FocusState.Programmatic);
                        break;
                    case "auto": TickNow(); break;
                    default: _ = OpenDataSources(); break;
                }
            }));
        };
        finish.Click += (_, _) =>
        {
            finish.IsEnabled = false;
            var id = reconnectBroker;
            var json = new JsonObject { ["fn"] = "brokerFinishOAuth", ["broker"] = id, ["code"] = code.Text, ["localDir"] = ConfigDir }.ToJsonString();
            _ = Ci.Run(() => Native.Call(json)).ContinueWith(t => DispatcherQueue.TryEnqueue(() =>
            {
                finish.IsEnabled = true;
                JsonNode? v = null;
                try { v = JsonNode.Parse(t.Result); } catch (Exception) { }
                if ((string?)v?["error"] is { } e) { bar.Message = e; return; }
                if ((string?)v?["credential"] is { } c && !demo) { try { VaultSet(id, c); } catch (Exception ex) { bar.Message = DataWord("saveFailed") + ": " + ex.Message; return; } }
                code.Text = "";
                Poll();
            }));
        };
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3) };
        timer.Tick += (_, _) => Poll();
        timer.Start();
        Poll();
    }

    /// <summary>Reset to defaults: the shipped order, every broker off (connections are kept).</summary>
    private void ResetDataSources() => BrokerCall(new JsonObject { ["fn"] = "brokerResetOrder" });

    /// <summary>The Settings dialog's way in: closes it, then opens Data sources (one dialog at a time).</summary>
    private void AddDataSourcesEntry(StackPanel panel)
    {
        var b = new Button { Content = "Data Sources (Brokers, FRED Key)…", Margin = new Thickness(0, 8, 0, 0) };
        b.Click += (_, _) => { pendingDataSources = true; prefsDialog?.Hide(); };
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
        clear.Click += (_, _) => { Native.Call(new JsonObject { ["fn"] = "cacheClear" }.ToJsonString()); Show(); };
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
    /// Settings dialog is already a ContentDialog). "Clear Cache" doesn't touch them; AI control can't remove them.</summary>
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
            // Two sections: "Connected" (set up, ranked 1 … ranked) and "Not connected" (no rank).
            var ranked = (int?)list["ranked"] ?? 0;
            foreach (var r in rows)
            {
                if (r == null) continue;
                if ((string?)r["heading"] is { } heading)
                    panel.Children.Add(new TextBlock { Text = heading, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
                panel.Children.Add(BrokerRow(r, list, ranked, Fill));
            }
            panel.Children.Add(new TextBlock { Text = DataWord("freeTitle"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 16, 0, 0) });
            panel.Children.Add(SettingsCaption(DataWord("free")));
            panel.Children.Add(FredPanel());
        }
        Fill(BrokerCall(new JsonObject { ["fn"] = "brokerList" }));
        dlg.SecondaryButtonClick += (_, a) => { a.Cancel = true; Fill(BrokerCall(new JsonObject { ["fn"] = "brokerResetOrder" })); };
        await dlg.ShowAsync();
    }

    private static Brush StatusBrush(string? state) => state switch
    {
        "connected" => new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(255, 0x08, 0x99, 0x81)),
        "notSetUp" => Res("TextFillColorSecondaryBrush"),
        _ => new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(255, 0xF2, 0x36, 0x45)),
    };

    /// <summary>One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.</summary>
    private FrameworkElement BrokerRow(JsonNode r, JsonNode list, int count, Action<JsonNode?> fill)
    {
        var id = (string?)r["id"] ?? "";
        var title = (string?)r["title"] ?? "";
        // Its rank in "Connected"; 0 in "Not connected" (no number, no arrows).
        string Text(string k) => (string?)r["texts"]?[k] ?? "";
        var pos = (int?)r["position"] ?? 0;
        var st = r["status"];

        var header = new Grid { ColumnSpacing = 8, HorizontalAlignment = HorizontalAlignment.Stretch };
        foreach (var w in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
        var switchable = (bool?)r["switchable"] == true;
        var on = new ToggleSwitch { IsOn = (bool?)r["enabled"] == true, IsEnabled = switchable, OnContent = "", OffContent = "", MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
        ToolTipService.SetToolTip(on, Text(switchable ? "use" : "connectFirst"));
        on.Toggled += (_, _) => fill(BrokerCall(new JsonObject { ["fn"] = "brokerSetEnabled", ["broker"] = id, ["enabled"] = on.IsOn }));
        var names = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        names.Children.Add(new TextBlock { Text = pos > 0 ? $"{pos}. {title}" : title, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        var statusText = new TextBlock { Text = (string?)st?["label"] ?? "", Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = StatusBrush((string?)st?["state"]) };
        names.Children.Add(statusText);
        var help = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 }, Flyout = HelpFlyout(r, list) };
        ToolTipService.SetToolTip(help, Text("helpTip"));
        AutomationNameOf(help, Text("helpLabel"));
        var up = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = pos > 1 };
        ToolTipService.SetToolTip(up, DataWord("up"));
        up.Click += (_, _) => fill(BrokerCall(new JsonObject { ["fn"] = "brokerMove", ["broker"] = id, ["delta"] = -1 }));
        var down = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = pos < count };
        if (pos == 0) up.Visibility = down.Visibility = Visibility.Collapsed;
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
            warn.Children.Add(new TextBlock { Text = DataWord("untested"), VerticalAlignment = VerticalAlignment.Center, Foreground = new SolidColorBrush(Microsoft.UI.Colors.Orange) });
            warn.Children.Add(new HyperlinkButton { Content = DataWord("reportIssues"), NavigateUri = new Uri((string?)list["issuesUrl"] ?? "https://github.com") });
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
        var code = new TextBox { Header = (string?)r["codeLabel"] ?? W("signInCode"), Visibility = (bool?)r["signingIn"] == true ? Visibility.Visible : Visibility.Collapsed };
        var finish = new Button { Content = DataWord("finish"), Visibility = code.Visibility, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var connect = new Button { Content = (string?)r["connectLabel"] ?? W("connect"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var connected = (string?)st?["state"] != "notSetUp";
        var test = new Button { Content = DataWord("test"), Visibility = connected ? Visibility.Visible : Visibility.Collapsed };
        var disconnect = new Button { Content = Text("disconnect"), Visibility = test.Visibility };
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        buttons.Children.Add(connect); buttons.Children.Add(test); buttons.Children.Add(disconnect);
        // Connected before, the broker ended the sign-in: Reconnect with the keys already saved (no form to fill).
        var again = new Button
        {
            Content = (string?)r["reconnectLabel"] ?? W("reconnect"), Style = (Style)Application.Current.Resources["AccentButtonStyle"],
            Visibility = (string?)r["signIn"] == "needsReconnect" ? Visibility.Visible : Visibility.Collapsed,
        };
        buttons.Children.Insert(0, again);
        var oauth = (string?)r["flow"] is "oauth1" or "oauth2";

        // A blocking core call off the UI thread, then the answer back on it.
        void Run(JsonObject req, Action<JsonNode?> done)
        {
            req["localDir"] = ConfigDir;
            var json = req.ToJsonString();
            _ = Ci.Run(() => Native.Call(json)).ContinueWith(t => DispatcherQueue.TryEnqueue(() =>
            {
                JsonNode? v = null;
                try { v = JsonNode.Parse(t.Result); } catch (Exception) { }
                done(v);
            }));
        }
        void Saved(JsonNode? v)
        {
            if ((string?)v?["credential"] is { } c)
            {
                try { VaultSet(id, c); }
                catch (Exception e) { Say(DataWord("saveFailed") + ": " + e.Message); return; }
            }
            Say((string?)v?["message"] ?? W("connected"));
            openBroker = id;
            fill(BrokerCall(new JsonObject { ["fn"] = "brokerList" }));
        }
        connect.Click += (_, _) =>
        {
            connect.IsEnabled = false;
            Say(DataWord("working"));
            Run(new JsonObject { ["fn"] = oauth ? "brokerBeginOAuth" : "brokerConnect", ["broker"] = id, ["values"] = Values() }, async v =>
            {
                connect.IsEnabled = true;
                if ((string?)v?["error"] is { } e) { Say(e); return; }
                if (!oauth) { Saved(v); return; }
                if ((string?)v?["authorizeUrl"] is { } u) await Windows.System.Launcher.LaunchUriAsync(new Uri(u));
                code.Visibility = Visibility.Visible;
                finish.Visibility = Visibility.Visible;
                Say((string?)v?["prompt"] ?? "");
            });
        };
        again.Click += (_, _) =>
        {
            again.IsEnabled = false;
            Say(DataWord("working"));
            Run(new JsonObject { ["fn"] = "brokerReconnect", ["broker"] = id }, async v =>
            {
                again.IsEnabled = true;
                if ((string?)v?["error"] is { } e) { Say(e); return; }
                if ((string?)v?["authorizeUrl"] is { } u) await Windows.System.Launcher.LaunchUriAsync(new Uri(u));
                if ((string?)v?["finish"] == "paste") { code.Visibility = Visibility.Visible; finish.Visibility = Visibility.Visible; }
                if ((string?)v?["finish"] == "auto") TickNow();
                Say((string?)v?["prompt"] ?? "");
            });
        };
        finish.Click += (_, _) =>
        {
            finish.IsEnabled = false;
            Run(new JsonObject { ["fn"] = "brokerFinishOAuth", ["broker"] = id, ["code"] = code.Text }, v =>
            {
                finish.IsEnabled = true;
                if ((string?)v?["error"] is { } e) { Say(e); return; }
                Saved(v);
            });
        };
        test.Click += (_, _) =>
        {
            Say(DataWord("testing"));
            Run(new JsonObject { ["fn"] = "brokerTest", ["broker"] = id }, v =>
            {
                Say((string?)v?["message"] ?? (string?)v?["error"] ?? "");
                statusText.Text = (string?)v?["status"]?["label"] ?? statusText.Text;
                statusText.Foreground = StatusBrush((string?)v?["status"]?["state"]);
            });
        };
        disconnect.Click += (_, _) =>
        {
            var v = BrokerCall(new JsonObject { ["fn"] = "brokerDisconnect", ["broker"] = id });
            if ((bool?)v?["deleteCredential"] == true) VaultDelete(id);
            openBroker = id;
            fill(BrokerCall(new JsonObject { ["fn"] = "brokerList" }));
        };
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
        var k = 1;
        foreach (var s in r["steps"]?.AsArray() ?? new JsonArray())
            p.Children.Add(new TextBlock { Text = $"{k++}. {(string?)s}", TextWrapping = TextWrapping.Wrap });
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
