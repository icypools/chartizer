using Microsoft.UI.Xaml;

namespace Chartizer;

public partial class App : Application
{
    public App()
    {
        // Crashes go next to the screenshot (debug hook) or into %TEMP%, so a CI run or a user can report them.
        AppDomain.CurrentDomain.UnhandledException += (_, e) => Report(e.ExceptionObject);
        UnhandledException += (_, e) => Report(e.Exception);
        InitializeComponent();
        if (Environment.GetEnvironmentVariable("CHARTIZER_DARK") is { Length: > 0 })
            RequestedTheme = ApplicationTheme.Dark;
        // Settings > Appearance set to Light or Dark: the whole app in that theme from the start (backdrop, frame, the
        // brushes read from the app's resources), not only the window's content (MainWindow.ApplyWindowTheme).
        else if (MainWindow.SavedAppTheme() is ApplicationTheme t)
            RequestedTheme = t;
    }

    internal static void Report(object? e)
    {
        var shot = Environment.GetEnvironmentVariable("CHARTIZER_SCREENSHOT");
        var path = shot is { Length: > 0 } ? shot + ".crash.txt" : Path.Combine(Path.GetTempPath(), "chartizer-crash.txt");
        try { File.WriteAllText(path, e?.ToString() ?? "unknown error"); } catch { }
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool AllowSetForegroundWindow(uint process);

    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            // Two copies would write over each other's files: a second start brings the first one forward and ends. A copy
            // with a CHARTIZER_ variable (its own data folder, a check) starts beside it.
            if (!Environment.GetEnvironmentVariables().Keys.Cast<string>().Any(k => k.StartsWith("CHARTIZER_")))
            {
                var first = Microsoft.Windows.AppLifecycle.AppInstance.FindOrRegisterForKey("main");
                if (!first.IsCurrent)
                {
                    AllowSetForegroundWindow(first.ProcessId);
                    await first.RedirectActivationToAsync(Microsoft.Windows.AppLifecycle.AppInstance.GetCurrent().GetActivatedEventArgs());
                    Exit();
                    return;
                }
                first.Activated += (_, _) => MainWindow.ComeForward();
            }
            Native.SetTextMeasure();
            MainWindow.OpenSaved();
        }
        catch (Exception e)
        {
            Report(e);
            throw;
        }
    }
}
