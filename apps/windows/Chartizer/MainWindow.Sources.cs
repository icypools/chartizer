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
/// are read at start and handed to the core in memory, and what it changes is written back (StoreSecrets).
/// Never in settings files, the sync folder, logs or MCP. Sign-ins open the broker's page in the default browser; nothing
/// here shows a web view.
/// Debug hook: CHARTIZER_POPUP=data-sources. With CHARTIZER_DEMO the Credential Manager is neither read nor written;
/// CHARTIZER_FAKE_ENDED=&lt;broker id&gt; with CHARTIZER_DEMO shows a sign-in the broker ended, for a capture of the
/// bar.</summary>
public sealed partial class MainWindow
{
    private bool pendingDataSources;
    private string? openBroker;

    private static readonly JsonNode? Stores = Call(new { fn = "brokerStores" });
    private static string VaultResource => (string?)Stores?["service"] ?? "";

    private static PasswordCredential? VaultItem(string account)
    {
        try { return new PasswordVault().Retrieve(VaultResource, account); }
        catch (Exception) { return null; } // not stored
    }

    /// <summary>Writes the secrets the core changed (null deletes the item); it is told of one that couldn't be kept.</summary>
    private static void StoreSecrets(JsonNode? secrets)
    {
        foreach (var s in Arr(secrets))
        {
            var account = Text(s, "account");
            try
            {
                if (VaultItem(account) is { } old) new PasswordVault().Remove(old);
                if ((string?)s?["secret"] is { } secret) new PasswordVault().Add(new PasswordCredential(VaultResource, account, secret));
            }
            catch (Exception e) { Call(new { fn = "secretFailed", account, reason = e.Message }); }
        }
    }

    /// <summary>Runs one "brokerDo" step off the UI thread and does what its answer says: `say` shows a text, `paste` the
    /// field for what the broker's page gives back (with its label), `done` takes the changed list. `button` is off
    /// meanwhile.</summary>
    private async Task BrokerStep(string act, string broker, JsonObject? values, string? code, Button button, Action<string> say, Action<string> paste, Action<JsonNode?> done)
    {
        say(DataWord(act == "test" ? "testing" : "working"));
        button.IsEnabled = false;
        var v = await Ci.Run(() => Call(new { fn = "brokerDo", act, broker, values, code }));
        button.IsEnabled = true;
        say((string?)v?["message"] ?? "");
        if ((string?)v?["open"] is { } u && !await Windows.System.Launcher.LaunchUriAsync(new Uri(u))) say(DataWord("noPage"));
        if ((bool?)v?["paste"] == true) paste((string?)v?["codeLabel"] ?? "");
        if ((bool?)v?["done"] == true) done(v?["list"]);
        // Already open: the form is on it.
        if ((bool?)v?["form"] == true && dataSourcesDialog == null) await OpenDataSources();
    }

    private static JsonNode? settingsWords;
    /// <summary>One of the core's words for a Settings page ("data", "sync" or "ai", settings_ui.rs).</summary>
    private static string SettingsWord(string page, string key)
    {
        settingsWords ??= Call(new { fn = "settingsUi", platform = "windows", prefs = new { } });
        return (string?)settingsWords?[page]?[key] ?? key;
    }
    private static string DataWord(string key) => SettingsWord("data", key);

    /// <summary>FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key.</summary>
    private static StackPanel FredPanel()
    {
        var st = Call(new { fn = "fredStatus" });
        var p = new StackPanel { Spacing = 6, Margin = new Thickness(0, 16, 0, 0) };
        p.Children.Add(new TextBlock { Text = DataWord("fred"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        p.Children.Add(Caption((string?)st?["blurb"]));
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
            Show(Call(new { fn = "fredSetKey", key }));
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

    /// <summary>At start: the secrets from the Credential Manager into the core.</summary>
    internal static void InitDataSources()
    {
        if (demo) { Call(new { fn = "brokerLoad", fakeEnded = Debug("FAKE_ENDED") }); return; }
        _ = Ci.Run(() =>
        {
            var stored = new JsonObject();
            foreach (var a in Arr(Stores?["accounts"]))
            {
                if ((string?)a is not { } account || VaultItem(account) is not { } c) continue;
                c.RetrievePassword();
                stored[account] = c.Password;
            }
            return Call(new { fn = "brokerLoad", stored });
        });
    }

    private string reconnectBroker = "";
    /// <summary>Shows what the core says of the brokers: the bar's "prompt", and the "warning" beside the source.</summary>
    private Action<JsonNode> ShowBrokers = _ => { };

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
        ShowBrokers = r =>
        {
            var warning = Text(r, "warning");
            sourceWarning.Content = "\u26A0 " + warning;
            sourceWarning.Visibility = warning.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            ShowSourceBadge();
            var p = r["prompt"];
            var id = Text(p, "broker");
            if (id != reconnectBroker && id.Length > 0)
            {
                bar.Message = Text(p, "text");
                go.Content = Text(p, "button");
                go.Visibility = Visibility.Visible;
                code.Visibility = finish.Visibility = Visibility.Collapsed;
            }
            reconnectBroker = id;
            bar.IsOpen = id.Length > 0;
        };
        bar.CloseButtonClick += (_, _) => Call(new { fn = "brokerDismissPrompt", broker = reconnectBroker });
        void Step(string act, Button b) => _ = BrokerStep(act, reconnectBroker, null, code.Text, b, s => bar.Message = s, label =>
        {
            go.Visibility = Visibility.Collapsed;
            code.PlaceholderText = label;
            code.Visibility = finish.Visibility = Visibility.Visible;
            code.Focus(FocusState.Programmatic);
        }, _ => code.Text = "");
        go.Click += (_, _) => Step("reconnect", go);
        finish.Click += (_, _) => Step("finish", finish);
        ShowBrokers(Call(new { fn = "brokerPrompt" })!);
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
        void Show() => size.Text = Text(Call(new { fn = "cacheStatus" }), "text");
        Show();
        var clear = new Button { Content = DataWord("clearCache") };
        ToolTipService.SetToolTip(clear, DataWord("clearCacheTip"));
        clear.Click += (_, _) =>
        {
            Call(new { fn = "cacheClear" });
            logoImages.Clear();
            Show();
        };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 12, 0, 0) };
        row.Children.Add(new TextBlock { Text = DataWord("cache"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
        row.Children.Add(size);
        row.Children.Add(clear);
        panel.Children.Add(row);
        panel.Children.Add(Caption(DataWord("cacheFooter")));
        AddDamagedFilesRow(panel);
    }

    /// <summary>Damaged copies of the user's files kept aside in the settings folder (chartizer_core::userfile: only the
    /// newest per file, gone after 30 days): a line while any is left, and Remove after a confirmation (a flyout: the
    /// page is already a ContentDialog). "Clear Cache" doesn't touch them; AI control can't remove them.</summary>
    private static void AddDamagedFilesRow(StackPanel panel)
    {
        var text = new TextBlock { Foreground = Res("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 8, 0, 0) };
        void Show(JsonNode? r) => (text.Text, row.Visibility) = (Text(r, "text"), Text(r, "text").Length > 0 ? Visibility.Visible : Visibility.Collapsed);
        var aside = Call(new { fn = "userFilesAside" });
        Show(aside);
        var remove = new Button { Content = DataWord("asideRemove"), Flyout = AskFlyout(aside?["ask"], () => Show(Call(new { fn = "userFilesAsideRemove" }))) };
        ToolTipService.SetToolTip(remove, DataWord("asideTip"));
        row.Children.Add(text);
        row.Children.Add(remove);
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
            panel.Children.Add(Caption(DataWord("footer")));
            var rows = list["sources"]?.AsArray() ?? new JsonArray();
            foreach (var r in rows)
            {
                if (r == null) continue;
                if ((string?)r["heading"] is { } heading)
                    panel.Children.Add(new TextBlock { Text = heading, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
                panel.Children.Add(BrokerRow(r, list, Fill));
            }
            panel.Children.Add(new TextBlock { Text = DataWord("freeTitle"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 16, 0, 0) });
            panel.Children.Add(Caption(DataWord("free")));
            panel.Children.Add(FredPanel());
            AddCachePanel(panel);
        }
        void Ask() => Fill(Call(new { fn = "brokerList" }));
        Ask();
        Follow(panel, "sources", Ask);
        dlg.SecondaryButtonClick += (_, a) => { a.Cancel = true; Fill(Call(new { fn = "brokerResetOrder" })); };
        dataSourcesDialog = dlg;
        try { await dlg.ShowAsync(); }
        finally { if (dataSourcesDialog == dlg) dataSourcesDialog = null; }
    }

    private static Brush StatusBrush(string? tone) => tone switch
    {
        "good" => Of("up"),
        "bad" => Of("down"),
        _ => Res("TextFillColorSecondaryBrush"),
    };

    /// <summary>One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.</summary>
    private FrameworkElement BrokerRow(JsonNode r, JsonNode list, Action<JsonNode?> fill)
    {
        var id = (string?)r["id"] ?? "";
        if ((bool?)r["refused"] == true) openBroker = id;
        string Text(string k) => (string?)r["texts"]?[k] ?? "";
        var st = r["status"];

        var header = new Grid { ColumnSpacing = 8, HorizontalAlignment = HorizontalAlignment.Stretch };
        foreach (var w in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
        var switchable = (bool?)r["switchable"] == true;
        var on = new ToggleSwitch { IsOn = (bool?)r["enabled"] == true, IsEnabled = switchable, OnContent = "", OffContent = "", MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
        ToolTipService.SetToolTip(on, Text(switchable ? "use" : "connectFirst"));
        on.Toggled += (_, _) => fill(Call(new { fn = "brokerSetEnabled", broker = id, enabled = on.IsOn }));
        var names = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        names.Children.Add(new TextBlock { Text = (string?)r["name"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        var statusText = new TextBlock { Text = (string?)st?["label"] ?? "", Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = StatusBrush((string?)st?["tone"]) };
        names.Children.Add(statusText);
        var help = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 }, Flyout = HelpFlyout(r, list) };
        ToolTipService.SetToolTip(help, Text("helpTip"));
        AutomationNameOf(help, Text("helpLabel"));
        var up = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = (bool?)r["canUp"] == true };
        ToolTipService.SetToolTip(up, DataWord("up"));
        up.Click += (_, _) => fill(Call(new { fn = "brokerMove", broker = id, delta = -1 }));
        var down = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = (bool?)r["canDown"] == true };
        // Only the "Connected" section is ranked: the others have no arrows.
        if (r["position"] is null) up.Visibility = down.Visibility = Visibility.Collapsed;
        ToolTipService.SetToolTip(down, DataWord("down"));
        down.Click += (_, _) => fill(Call(new { fn = "brokerMove", broker = id, delta = 1 }));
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
        Say((string?)r["message"] ?? "");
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
        p.Children.Add(Caption(DataWord("helpFooter")));
        return new Flyout { Content = p };
    }
}
