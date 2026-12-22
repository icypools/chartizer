using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;

namespace Chartizer;

/// <summary>The price scale (ScaleControls.swift): the % log invert ETH auto capsule in the chart's corner. The switches are the
/// core's (setScale), saved with the chart settings; ETH is a pref. Debug hook: CHARTIZER_SCALE=invert,log,percent,noauto,stretch,pane.</summary>
public sealed partial class MainWindow
{
    /// <summary>Brings the capsule in step with the active chart (after loads, gestures, layouts, agent changes): the
    /// core's chips, each named by its setScale key.</summary>
    private void SyncScaleButtons()
    {
        var chips = Cmd(new { cmd = "scale" })?["chips"]?.AsArray().OfType<JsonObject>().ToList() ?? new();
        if (!ScaleChips.Children.OfType<ToggleButton>().Select(b => (string)b.Tag).SequenceEqual(chips.Select(c => (string?)c["key"] ?? "")))
        {
            ScaleChips.Children.Clear();
            foreach (var c in chips)
            {
                var b = new ToggleButton { Content = (string?)c["label"], Tag = (string?)c["key"] ?? "", Padding = new Thickness(8, 1, 8, 1), MinHeight = 0, MinWidth = 0, FontSize = 12, CornerRadius = new CornerRadius(10) };
                ToolTipService.SetToolTip(b, (string?)c["tip"]);
                b.Click += Scale_Click;
                ScaleChips.Children.Add(b);
            }
        }
        foreach (var (b, c) in ScaleChips.Children.OfType<ToggleButton>().Zip(chips)) b.IsChecked = (bool?)c["on"] == true;
    }

    private void Scale_Click(object sender, RoutedEventArgs e)
    {
        var chip = (ToggleButton)sender;
        var on = chip.IsChecked == true;
        var r = Cmd(new JsonObject { ["cmd"] = "setScale", [(string)chip.Tag] = on });
        SaveChartSettings();
        if ((bool?)r?["prefs"] == true)
        {
            // ETH is a pref: every chart takes it.
            ApplyPrefsAll(new JsonObject { ["chart.eth"] = on });
            SavePrefs();
        }
        SyncScaleButtons();
        if ((bool?)r?["reload"] == true) Load(null, null);
        Canvas.Invalidate();
    }

    /// <summary>Debug hook: CHARTIZER_SCALE=invert,log,percent,noauto (switches) or stretch (the axis dragged 120 px
    /// down from its middle), applied after the first load; not saved.</summary>
    private void ScaleDebug()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_SCALE") is not { Length: > 0 } hook) return;
        foreach (var part in hook.Split(',').Select(x => x.Trim().ToLowerInvariant()))
        {
            switch (part)
            {
                case "invert": Cmd(new { cmd = "setScale", inverted = true }); break;
                case "log": Cmd(new { cmd = "setScale", log = true }); break;
                case "percent": Cmd(new { cmd = "setScale", percent = true }); break;
                case "noauto": Cmd(new { cmd = "setScale", autoScale = false }); break;
                case "stretch":
                    double w = Canvas.ActualWidth, h = Canvas.ActualHeight;
                    Drag(w, h, h / 2, 120);
                    break;
                case "pane":
                    // The first indicator pane's axis dragged 120 px up (stretched); saved like a real drag.
                    double pw = Canvas.ActualWidth, ph = Canvas.ActualHeight;
                    Drag(pw, ph, ph - 40, -120);
                    SaveChartSettings();
                    break;
            }
        }
        SyncScaleButtons();
        Canvas.Invalidate();

        void Drag(double w, double h, double y, double dy)
        {
            // The core takes the axis's place from the size it last drew at.
            lock (chartLock) Native.Render(chart, w, h);
            Cmd(new { cmd = "pointerDown", x = w - 20, y });
            Cmd(new { cmd = "pointerMove", x = w - 20, y = y + dy });
            Cmd(new { cmd = "pointerUp" });
        }
    }
}
