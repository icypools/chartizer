using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Chartizer;

/// <summary>A date field, one of the core's date rows (date_presets.rs `row`): typed in any common form, picked from a
/// calendar, or one of the quick dates (start of this year, 1, 3, 5 and 10 years ago).</summary>
public sealed partial class MainWindow
{
    /// <summary><paramref name="changed"/> gets each new date (Unix seconds, within the row's range).</summary>
    private static Grid DateField(JsonNode of, Action<JsonNode?> changed, bool header = false)
    {
        var row = (JsonObject)of.DeepClone();
        var box = new TextBox { Header = header ? Text(row, "label") : null, Text = Text(row, "text"), PlaceholderText = W(On(row, "time") ? "dateTimeHint" : "dateHint") };
        AutomationNameOf(box, Text(row, "label"));
        void Set(JsonObject to)
        {
            (to["fn"], to["row"]) = ("dateChange", row.DeepClone());
            var now = Call(to);
            box.Description = now == null ? new TextBlock { Text = W("notADate"), TextWrapping = TextWrapping.Wrap } : null;
            if (now == null) return;
            var same = now["value"]?.ToJsonString() == row["value"]?.ToJsonString();
            (row["value"], row["text"]) = (now["value"]?.DeepClone(), Text(now, "text"));
            box.Text = Text(now, "text");
            if (!same) changed(now["value"]?.DeepClone());
        }
        void Typed()
        {
            // 3/4/2026 as this device's region writes it.
            var dayFirst = CultureInfo.CurrentCulture.DateTimeFormat.ShortDatePattern.TrimStart().StartsWith('d');
            if (box.Text != Text(row, "text") || box.Description != null) Set(new JsonObject { ["text"] = box.Text, ["dayFirst"] = dayFirst });
        }
        box.LostFocus += (_, _) => Typed();
        box.KeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Enter) return;
            Typed();
            e.Handled = true;
        };

        DateTimeOffset? At(string k) => row[k] is { } t ? DateTimeOffset.FromUnixTimeSeconds((long)(double)t).ToLocalTime() : null;
        var calendar = new Flyout();
        calendar.Opening += (_, _) =>
        {
            var days = new CalendarView { SelectionMode = CalendarViewSelectionMode.Single };
            if (At("min") is { } from) days.MinDate = from;
            if (At("max") is { } to) days.MaxDate = to;
            if (At("value") is { } shown)
            {
                days.SelectedDates.Add(shown);
                days.SetDisplayDate(shown);
            }
            days.SelectedDatesChanged += (_, e) =>
            {
                if (e.AddedDates.Count == 0) return;
                Set(new JsonObject { ["text"] = e.AddedDates[0].ToString("yyyy-MM-dd", CultureInfo.InvariantCulture) });
                calendar.Hide();
            };
            calendar.Content = days;
        };
        var menu = new MenuFlyout();
        foreach (var p in Arr(Call(new { fn = "datePresets" })))
        {
            var item = new MenuFlyoutItem { Text = Text(p, "title") };
            item.Click += (_, _) => Set(new JsonObject { ["to"] = p!["date"]!.DeepClone() });
            menu.Items.Add(item);
        }

        var g = new Grid { ColumnSpacing = 4 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.Children.Add(box);
        void Add(string glyph, string tip, FlyoutBase flyout)
        {
            var b = IconButton(glyph, tip);
            // Level with the text box, whose header is above it and whose message is under it.
            (b.Flyout, b.VerticalAlignment, b.Margin) = (flyout, VerticalAlignment.Top, new Thickness(0, header ? 27 : 0, 0, 0));
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            Grid.SetColumn(b, g.ColumnDefinitions.Count - 1);
            g.Children.Add(b);
        }
        Add("\uE787", W("pickDate"), calendar);
        Add("\uE81C", W("quickDates"), menu);
        if (Debug("DATE_PRESETS") != null)
            g.Loaded += async (_, _) => { await Ci.Delay(600); menu.ShowAt(g); };
        return g;
    }
}
