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
    private string? openBroker;
    private ContentDialog? dataSourcesDialog;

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

    /// <summary>Runs one "brokerDo" step off the UI thread and does what its answer leaves to the app: the broker's page in the
    /// browser, or the form here. What it says shows with the broker's next answer.</summary>
    private async void BrokerStep(string act, string broker, JsonObject? values = null, string? code = null)
    {
        var v = await Ci.Run(() => Call(new { fn = "brokerDo", act, broker, values, code }));
        if ((string?)v?["open"] is { } page && !await Windows.System.Launcher.LaunchUriAsync(new Uri(page))) _ = Ci.Run(() => Call(new { fn = "brokerDo", act = "noPage", broker }));
        // (Already open: the form is on it.)
        if (On(v, "form") && dataSourcesDialog == null) _ = Open("data");
    }

    /// <summary>FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key.</summary>
    private static StackPanel FredPanel()
    {
        var st = Call(new { fn = "fredStatus" });
        var p = new StackPanel { Spacing = 6, Margin = new Thickness(0, 16, 0, 0) };
        p.Children.Add(Strong(W("data.fred")));
        p.Children.Add(Caption((string?)st?["blurb"]));
        var box = new PasswordBox { Header = (string?)st?["title"] ?? "" };
        var note = Caption();
        var save = new Button { Content = W("save") };
        var remove = new Button { Content = W("remove") };
        void Show(JsonNode? s)
        {
            note.Text = (string?)s?["message"] ?? "";
            box.PlaceholderText = (string?)s?["placeholder"] ?? "";
            remove.Visibility = Shown(On(s, "hasKey"));
        }
        void Set(string? key)
        {
            box.Password = "";
            Show(Call(new { fn = "fredSetKey", key }));
        }
        save.Click += (_, _) => Set(box.Password);
        remove.Click += (_, _) => Set(null);
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        buttons.Children.Add(save);
        buttons.Children.Add(remove);
        buttons.Children.Add(new HyperlinkButton { Content = W("data.fredGet"), NavigateUri = new Uri((string)st!["keyPage"]!) });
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

    /// <summary>The "Reconnect &lt;broker&gt;" bar while the core has a prompt: its text, Reconnect or the field for what the
    /// broker's page gives back. Closing it is the core's dismissal; the warning beside the source stays.</summary>
    private void InitReconnectBar()
    {
        var code = new TextBox { MinWidth = 220 };
        var finish = new Button { Content = W("data.finish") };
        var go = new Button { Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var bar = new InfoBar
        {
            Severity = InfoBarSeverity.Warning, IsClosable = true, ActionButton = go,
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { code, finish } },
        };
        notices.Children.Add(bar);
        var asked = false;
        ShowBrokers = r =>
        {
            var warning = Text(r, "warning");
            sourceWarning.Content = "\u26A0 " + warning;
            sourceWarning.Visibility = Shown(warning.Length > 0);
            ShowSourceBadge();
            var p = r["prompt"];
            reconnectBroker = Text(p, "broker");
            bar.IsOpen = p != null;
            bar.Message = Text(p, "text");
            ToolTipService.SetToolTip(bar, (string?)p?["detail"]);
            go.Content = Text(p, "button");
            go.Visibility = Shown(p?["button"] != null);
            // What was typed for one sign-in isn't for the next.
            if (asked != (asked = p?["code"] != null)) code.Text = "";
            code.PlaceholderText = Text(p, "code");
            code.Visibility = finish.Visibility = Shown(asked);
            go.IsEnabled = finish.IsEnabled = !On(p, "busy");
        };
        bar.CloseButtonClick += (_, _) => Call(new { fn = "brokerDismissPrompt", broker = reconnectBroker });
        go.Click += (_, _) => BrokerStep("reconnect", reconnectBroker);
        finish.Click += (_, _) => BrokerStep("finish", reconnectBroker, code: code.Text);
        ShowBrokers(Call(new { fn = "brokerPrompt" })!);
    }

    /// <summary>The cache (financials, chart events, SEC filings, market lists): its size and Clear cache. Settings,
    /// layouts and watchlists aren't in it.</summary>
    private static void AddCachePanel(StackPanel panel)
    {
        var size = new TextBlock { Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center };
        void Show() => size.Text = Text(Call(new { fn = "cacheStatus" }), "text");
        Show();
        var clear = new Button { Content = W("data.clearCache") };
        ToolTipService.SetToolTip(clear, W("data.clearCacheTip"));
        clear.Click += (_, _) =>
        {
            Call(new { fn = "cacheClear" });
            Show();
        };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 12, 0, 0) };
        var title = Strong(W("data.cache"));
        title.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(title);
        row.Children.Add(size);
        row.Children.Add(clear);
        panel.Children.Add(row);
        panel.Children.Add(Caption(W("data.cacheFooter")));
        AddDamagedFilesRow(panel);
    }

    /// <summary>Damaged copies of the user's files kept aside in the settings folder (chartizer_core::userfile: only the
    /// newest per file, gone after 30 days): a line while any is left, and Remove after a confirmation (a flyout: the
    /// page is already a ContentDialog). "Clear Cache" doesn't touch them; AI control can't remove them.</summary>
    private static void AddDamagedFilesRow(StackPanel panel)
    {
        var text = new TextBlock { Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 8, 0, 0) };
        void Show(JsonNode? r) => (text.Text, row.Visibility) = (Text(r, "text"), Shown(Text(r, "text").Length > 0));
        var aside = Call(new { fn = "userFilesAside" });
        Show(aside);
        var remove = new Button { Content = W("data.asideRemove"), Flyout = AskFlyout(aside?["ask"], () => Show(Call(new { fn = "userFilesAsideRemove" }))) };
        ToolTipService.SetToolTip(remove, W("data.asideTip"));
        row.Children.Add(text);
        row.Children.Add(remove);
        panel.Children.Add(row);
    }

    private async Task OpenDataSources()
    {
        // The brokers' rows, drawn again when the list changed; the rest stays, with what is typed in it.
        var brokers = new StackPanel { Spacing = 8 };
        var panel = new StackPanel { Spacing = 8, MinWidth = 480, Children = { Caption(W("data.footer")), brokers } };
        var free = Strong(W("data.freeTitle"));
        free.Margin = new Thickness(0, 16, 0, 0);
        panel.Children.Add(free);
        panel.Children.Add(Caption(W("data.free")));
        panel.Children.Add(FredPanel());
        AddCachePanel(panel);
        void Fill()
        {
            var list = Call(new { fn = "brokerList" })!;
            brokers.Children.Clear();
            foreach (var r in Arr(list["sources"]))
            {
                if ((string?)r?["heading"] is { } heading)
                {
                    var head = Strong(heading);
                    head.Margin = new Thickness(0, 8, 0, 0);
                    brokers.Children.Add(head);
                }
                brokers.Children.Add(BrokerRow(r!, list));
            }
        }
        Fill();
        Follow(brokers, "sources", Fill);
        var dlg = new ContentDialog
        {
            Title = W("data.title"), Content = new ScrollViewer { Content = panel, MaxHeight = 600, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = W("done"), SecondaryButtonText = W("resetOrder"), DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 640.0;
        dlg.SecondaryButtonClick += (_, a) => { a.Cancel = true; Call(new { fn = "brokerResetOrder" }); };
        dataSourcesDialog = dlg;
        try { await dlg.ShowAsync(); }
        finally { if (dataSourcesDialog == dlg) dataSourcesDialog = null; }
    }

    private static Brush StatusBrush(string? tone) => tone switch
    {
        "good" => Of("up"),
        "bad" => Of("down"),
        _ => Secondary,
    };

    /// <summary>One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.</summary>
    private Expander BrokerRow(JsonNode r, JsonNode list)
    {
        var id = Text(r, "id");
        if (On(r, "opens")) openBroker = id;
        string Of(string k) => Text(r["texts"], k);

        var header = new Grid { ColumnSpacing = 8, HorizontalAlignment = HorizontalAlignment.Stretch };
        void Put(FrameworkElement e, bool wide = false)
        {
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = wide ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            Grid.SetColumn(e, header.Children.Count);
            header.Children.Add(e);
        }
        // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
        var switchable = On(r, "switchable");
        var on = new ToggleSwitch { IsOn = On(r, "enabled"), IsEnabled = switchable, OnContent = "", OffContent = "", MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
        ToolTipService.SetToolTip(on, Of(switchable ? "use" : "connectFirst"));
        AutomationNameOf(on, Of("use"));
        on.Toggled += (_, _) => Call(new { fn = "brokerSetEnabled", broker = id, enabled = on.IsOn });
        Put(on);
        var status = Caption(Text(r["status"], "label"));
        status.Foreground = StatusBrush((string?)r["status"]?["tone"]);
        Put(new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { Strong(Text(r, "name")), status } }, wide: true);
        var help = IconButton("\uE897", Of("helpTip"));
        help.Flyout = HelpFlyout(r);
        AutomationNameOf(help, Of("helpLabel"));
        Put(help);
        // Only the "Connected" section is ranked: the others have no arrows.
        void Arrow(string glyph, string tip, int delta, bool can)
        {
            var b = IconButton(glyph, tip, size: 12);
            b.IsEnabled = can;
            b.Click += (_, _) => Call(new { fn = "brokerMove", broker = id, delta });
            Put(b);
        }
        if (r["position"] != null)
        {
            Arrow("\uE70E", W("data.up"), -1, On(r, "canUp"));
            Arrow("\uE70D", W("data.down"), 1, On(r, "canDown"));
        }

        var body = new StackPanel { Spacing = 8 };
        body.Children.Add(new TextBlock { Text = Text(r, "blurb"), TextWrapping = TextWrapping.Wrap, Foreground = Secondary });
        body.Children.Add(Caption(Of("serves")));
        if (!On(r, "testedLive"))
        {
            var warn = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            warn.Children.Add(new TextBlock { Text = W("data.untested"), VerticalAlignment = VerticalAlignment.Center, Foreground = MainWindow.Of("warn") });
            warn.Children.Add(new HyperlinkButton { Content = W("data.reportIssues"), NavigateUri = new Uri((string)list["issuesUrl"]!) });
            body.Children.Add(warn);
        }

        // Inputs: plain, masked (never filled back in: the core gets only what the Credential Manager returns) or check boxes.
        var inputs = new List<(string key, Control box)>();
        foreach (var f in Arr(r["fields"]))
        {
            var (key, label) = (Text(f, "key"), Text(f, "label"));
            Control box = Text(f, "kind") switch
            {
                "secret" => new PasswordBox { Header = label },
                "toggle" => new CheckBox { Content = label },
                _ => new TextBox { Header = label, Text = Text(f, "placeholder") },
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

        // Where the sign-in stands: what the broker said last, the field for what its page gives back, the buttons. Drawn again
        // by itself, so what is typed above stays.
        var accent = (Style)Application.Current.Resources["AccentButtonStyle"];
        var code = new TextBox();
        var finish = new Button { Content = W("data.finish"), Style = accent };
        finish.Click += (_, _) => BrokerStep("finish", id, code: code.Text);
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        var message = Caption();
        body.Children.Add(code);
        body.Children.Add(finish);
        body.Children.Add(buttons);
        body.Children.Add(message);
        var ex = new Expander
        {
            Header = header, Content = body, IsExpanded = openBroker == id,
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        void ShowStep(JsonNode? s)
        {
            message.Text = Text(s, "message");
            message.Visibility = Shown(message.Text.Length > 0);
            code.Header = Text(s, "code");
            code.Visibility = finish.Visibility = Shown(s?["code"] != null);
            finish.IsEnabled = !On(s, "busy");
            buttons.Children.Clear();
            foreach (var step in Arr(s?["buttons"]))
            {
                var act = Text(step, "id");
                var b = new Button { Content = Text(step, "label"), IsEnabled = !On(s, "busy") };
                if (Text(step, "look") == "main") b.Style = accent;
                b.Click += (_, _) => BrokerStep(act, id, Values());
                buttons.Children.Add(b);
            }
            // Something to read or to fill in: the row unfolds.
            if (message.Visibility == Visibility.Visible || code.Visibility == Visibility.Visible) ex.IsExpanded = true;
        }
        ShowStep(r["step"]);
        Follow(message, "broker/" + id, () => ShowStep(Call(new { fn = "brokerStep", broker = id })));
        ex.Expanding += (_, _) => openBroker = id;
        ex.Collapsed += (_, _) => { if (openBroker == id) openBroker = null; };
        return ex;
    }

    /// <summary>The help flyout: how to get API access, step by step.</summary>
    private static Flyout HelpFlyout(JsonNode r)
    {
        var p = new StackPanel { Spacing = 8, MaxWidth = 360, Children = { Strong(Text(r["texts"], "helpTitle")) } };
        foreach (var s in Arr(r["steps"]))
            p.Children.Add(new TextBlock { Text = (string?)s, TextWrapping = TextWrapping.Wrap });
        p.Children.Add(new HyperlinkButton { Content = Text(r["texts"], "devPage"), NavigateUri = new Uri(Text(r, "setupUrl")) });
        p.Children.Add(Caption(W("data.helpFooter")));
        return new Flyout { Content = p };
    }
}
