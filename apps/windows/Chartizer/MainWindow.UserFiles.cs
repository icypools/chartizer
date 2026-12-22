using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>The user's own files (watchlists, layouts, chart.json, prefs.json, portfolios, strategies, themes, the
/// grid) go through the core's one rule (chartizer_core::userfile): a file that doesn't read is moved aside next to
/// itself (<c>&lt;name&gt;-damaged-&lt;date and time&gt;.json</c>), never written over, and the user is told; saves
/// are whole (a temporary file renamed over the old one). The same rule runs on the Mac, iPhone, Linux and Android.</summary>
public sealed partial class MainWindow
{
    private InfoBar? fileBar, notice;
    private DispatcherTimer? noticeEnd;

    /// <summary>The window's notices at its top, one under the other.</summary>
    private readonly StackPanel notices = new() { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 56, 0, 0) };

    private void InitNotices()
    {
        Grid.SetRowSpan(notices, Root.RowDefinitions.Count);
        Grid.SetColumnSpan(notices, 2);
        Root.Children.Add(notices);
    }

    /// <summary>A line that goes away by itself: why something wasn't done.</summary>
    private void Notice(string? text)
    {
        if (string.IsNullOrEmpty(text)) return;
        if (notice == null)
        {
            notice = new InfoBar { Severity = InfoBarSeverity.Informational, IsClosable = true };
            notices.Children.Add(notice);
            noticeEnd = new DispatcherTimer { Interval = TimeSpan.FromSeconds(4) };
            noticeEnd.Tick += (_, _) => { noticeEnd.Stop(); notice.IsOpen = false; };
        }
        notice.Message = text;
        notice.IsOpen = true;
        noticeEnd!.Stop();
        noticeEnd.Start();
    }

    /// <summary>The file's text; null when it is missing, or didn't read and was moved aside.</summary>
    private static string? ReadUser(string path) =>
        (string?)Call(new { fn = "swift.userFileRead", path })?["text"];

    /// <summary>Saves the file whole; a failure is told through the notices.</summary>
    private static void WriteUser(string path, string text)
    {
        Call(new { fn = "swift.userFileSave", path, text });
        UserFileSaved();
    }

    /// <summary>Shows the notices (a damaged file moved aside, a save that failed; syncWait brings them) in a bar that
    /// stays until closed.</summary>
    private void ShowFileNotices(List<string> texts)
    {
        if (texts.Count == 0) return;
        var text = string.Join("\n\n", texts);
        var bar = fileBar;
        if (bar == null)
        {
            bar = new InfoBar
            {
                Title = W("yourFiles"),
                Severity = InfoBarSeverity.Warning,
                IsClosable = true,
            };
            bar.Closed += (_, _) => bar.Message = "";
            notices.Children.Add(bar);
            fileBar = bar;
        }
        bar.Message = string.IsNullOrEmpty(bar.Message) || !bar.IsOpen ? text : bar.Message + "\n\n" + text;
        bar.IsOpen = true;
    }
}
