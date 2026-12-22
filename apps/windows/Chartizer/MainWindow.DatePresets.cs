using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>A date field (DateField on the Mac): typed in any common form (the core's dateParse), picked from a calendar,
/// or one of the core's quick dates (start of this year, 1, 3, 5 and 10 years ago), on this device's clock.</summary>
public sealed partial class MainWindow
{
    private static IEnumerable<(string Title, DateTime Date)> DatePresetList()
    {
        var now = DateTimeOffset.Now;
        TimeZoneInfo.TryConvertWindowsIdToIanaId(TimeZoneInfo.Local.Id, out var zone);
        foreach (var p in Call(new { fn = "datePresets", zone, now = now.ToUnixTimeSeconds(), offset = (int)now.Offset.TotalSeconds })?.AsArray() ?? new JsonArray())
            yield return ((string?)p!["title"] ?? "", DateTimeOffset.FromUnixTimeSeconds((long)(double)p["date"]!).LocalDateTime);
    }

    /// <summary>The field, showing <paramref name="at"/>, with its time of day when it takes one; <paramref name="picked"/>
    /// gets each new date, kept between <paramref name="min"/> and <paramref name="max"/>.</summary>
    private static Grid DateField(string? header, DateTime? at, bool time, Action<DateTime> picked, DateTime? min = null, DateTime? max = null)
    {
        string Show() => at?.ToString(time ? "yyyy-MM-dd HH:mm" : "yyyy-MM-dd", CultureInfo.InvariantCulture) ?? "";
        var box = new TextBox { Header = header, Text = Show(), PlaceholderText = W(time ? "dateTimeHint" : "dateHint") };
        void Take(DateTime d)
        {
            var was = Show();
            if (d < min) d = min.Value;
            if (d > max) d = max.Value;
            at = time ? d : d.Date;
            box.Description = null;
            box.Text = Show();
            if (box.Text != was) picked(at.Value);
        }
        void Typed()
        {
            if (box.Text == Show()) { box.Description = null; return; }
            // 3/4/2026 as this device's region writes it.
            var dayFirst = CultureInfo.CurrentCulture.DateTimeFormat.ShortDatePattern.TrimStart().StartsWith('d');
            if (Call(new { fn = "dateParse", text = box.Text, dayFirst }) is { } d)
                Take(new DateTime((int)d["y"]!, (int)d["m"]!, (int)d["d"]!).AddMinutes((int)d["minutes"]!));
            else box.Description = new TextBlock { Text = W("notADate"), TextWrapping = TextWrapping.Wrap };
        }
        box.LostFocus += (_, _) => Typed();
        box.KeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Enter) return;
            Typed();
            e.Handled = true;
        };

        var calendar = new Flyout();
        calendar.Opening += (_, _) =>
        {
            var days = new CalendarView { SelectionMode = CalendarViewSelectionMode.Single };
            if (min is { } from) days.MinDate = new DateTimeOffset(from);
            if (max is { } to) days.MaxDate = new DateTimeOffset(to);
            if (at is { } shown)
            {
                days.SelectedDates.Add(new DateTimeOffset(shown));
                days.SetDisplayDate(new DateTimeOffset(shown));
            }
            days.SelectedDatesChanged += (_, e) =>
            {
                if (e.AddedDates.Count == 0) return;
                Take(e.AddedDates[0].LocalDateTime.Date + (at?.TimeOfDay ?? TimeSpan.Zero));
                calendar.Hide();
            };
            calendar.Content = days;
        };
        var menu = new MenuFlyout();
        foreach (var (title, date) in DatePresetList())
        {
            var item = new MenuFlyoutItem { Text = title };
            item.Click += (_, _) => Take(date);
            menu.Items.Add(item);
        }

        var g = new Grid { ColumnSpacing = 4 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.Children.Add(box);
        void Add(string glyph, string tip, Microsoft.UI.Xaml.Controls.Primitives.FlyoutBase flyout)
        {
            // Level with the text box, whose header is above it and whose message is under it.
            var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 14 }, Flyout = flyout, Padding = new Thickness(8, 6, 8, 6), VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, header == null ? 0 : 27, 0, 0) };
            ToolTipService.SetToolTip(b, tip);
            AutomationNameOf(b, tip);
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            Grid.SetColumn(b, g.ColumnDefinitions.Count - 1);
            g.Children.Add(b);
        }
        Add("\uE787", W("pickDate"), calendar);
        Add("\uE81C", W("quickDates"), menu);
        if (Environment.GetEnvironmentVariable("CHARTIZER_DATE_PRESETS") is { Length: > 0 })
            g.Loaded += async (_, _) => { await Ci.Delay(600); menu.ShowAt(g); };
        return g;
    }
}
