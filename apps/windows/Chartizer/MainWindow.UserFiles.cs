using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>The window's notices: why something wasn't done, and what the core says of the person's files (a damaged one
/// moved aside, a save that failed).</summary>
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

    /// <summary>Shows the notices (a damaged file moved aside, a save that failed) in a bar that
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
