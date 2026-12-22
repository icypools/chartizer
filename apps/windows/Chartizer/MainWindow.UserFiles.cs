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
    private InfoBar? fileBar;

    /// <summary>The file's text; null when it is missing, or didn't read and was moved aside.</summary>
    private static string? ReadUser(string path) =>
        (string?)Call(new { fn = "swift.userFileRead", path })?["text"];

    /// <summary>Saves the file whole; a failure is told through the notices.</summary>
    private static void WriteUser(string path, string text)
    {
        Call(new { fn = "swift.userFileSave", path, text });
        UserFileSaved(path);
    }

    /// <summary>Shows the notices (a damaged file moved aside, a save that failed; userFileWait takes them) in a bar that
    /// stays until closed.</summary>
    private void ShowFileNotices(List<string> notices)
    {
        if (notices.Count == 0) return;
        var text = string.Join("\n\n", notices);
        var bar = fileBar;
        if (bar == null)
        {
            bar = new InfoBar
            {
                Title = W("yourFiles"),
                Severity = InfoBarSeverity.Warning,
                IsClosable = true,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, 56, 0, 0),
            };
            bar.Closed += (_, _) => bar.Message = "";
            Grid.SetRowSpan(bar, Root.RowDefinitions.Count);
            Grid.SetColumnSpan(bar, 2);
            Root.Children.Add(bar);
            fileBar = bar;
        }
        bar.Message = string.IsNullOrEmpty(bar.Message) || !bar.IsOpen ? text : bar.Message + "\n\n" + text;
        bar.IsOpen = true;
    }
}
