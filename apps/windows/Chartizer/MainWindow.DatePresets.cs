using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Quick dates beside a date field (DateField's presets on the Mac): start of this year, 1, 3, 5 and 10 years
/// ago, in this device's calendar.</summary>
public sealed partial class MainWindow
{
    private static IEnumerable<(string Title, DateTimeOffset Date)> DatePresetList()
    {
        var now = DateTimeOffset.Now;
        foreach (var p in Call(new { fn = "datePresets", now = now.ToUnixTimeSeconds(), offset = (int)now.Offset.TotalSeconds })?.AsArray() ?? new JsonArray())
        {
            // The core gives midnight at today's offset; the day itself, in this device's zone on that date.
            var day = DateTimeOffset.FromUnixTimeSeconds((long)(double)p!["date"]!).ToOffset(now.Offset).Date;
            yield return ((string?)p["title"] ?? "", new DateTimeOffset(DateTime.SpecifyKind(day, DateTimeKind.Local)));
        }
    }

    /// <summary>The picker with a quick-dates button after it; picking one sets the picker's date (its DateChanged runs).</summary>
    private static Grid WithDatePresets(CalendarDatePicker picker)
    {
        var g = new Grid { ColumnSpacing = 4 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        g.HorizontalAlignment = picker.HorizontalAlignment;
        picker.HorizontalAlignment = HorizontalAlignment.Stretch;
        g.Children.Add(picker);
        var menu = new MenuFlyout();
        foreach (var (title, date) in DatePresetList())
        {
            var item = new MenuFlyoutItem { Text = title };
            item.Click += (_, _) => picker.Date = date;
            menu.Items.Add(item);
        }
        var b = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 }, Flyout = menu, Padding = new Thickness(8, 6, 8, 6), VerticalAlignment = VerticalAlignment.Bottom };
        ToolTipService.SetToolTip(b, W("quickDates"));
        Grid.SetColumn(b, 1);
        g.Children.Add(b);
        if (Environment.GetEnvironmentVariable("CHARTIZER_DATE_PRESETS") is { Length: > 0 })
            b.Loaded += async (_, _) => { await Ci.Delay(600); menu.ShowAt(b); };
        return g;
    }
}
