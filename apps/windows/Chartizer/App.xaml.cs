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
        // Two copies would write over each other's files: a second start brings the first one forward and ends (OnLaunched).
        // A copy with a CHARTIZER_ variable (its own data folder, a check) starts beside it.
        if (!Environment.GetEnvironmentVariables().Keys.Cast<string>().Any(k => k.StartsWith("CHARTIZER_")))
            running = Microsoft.Windows.AppLifecycle.AppInstance.FindOrRegisterForKey("main");
        if (running?.IsCurrent == false) return;
        MainWindow.OpenCore();
        MainWindow.InitDataSources();
        if (MainWindow.Debug("DARK") != null)
            RequestedTheme = ApplicationTheme.Dark;
        // Settings > Appearance set to Light or Dark: the whole app in that theme from the start (backdrop, frame, the
        // brushes read from the app's resources), not only the window's content (MainWindow.ApplyWindowTheme).
        else if (MainWindow.SavedAppTheme() is ApplicationTheme t)
            RequestedTheme = t;
    }

    /// <summary>The app's one running copy, this or another; null: a copy beside it.</summary>
    private readonly Microsoft.Windows.AppLifecycle.AppInstance? running;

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
            if (running?.IsCurrent == false)
            {
                AllowSetForegroundWindow(running.ProcessId);
                await running.RedirectActivationToAsync(Microsoft.Windows.AppLifecycle.AppInstance.GetCurrent().GetActivatedEventArgs());
                Exit();
                return;
            }
            if (running != null) running.Activated += (_, _) => MainWindow.ComeForward();
            MainWindow.OpenSaved();
        }
        catch (Exception e)
        {
            Report(e);
            throw;
        }
    }
}
