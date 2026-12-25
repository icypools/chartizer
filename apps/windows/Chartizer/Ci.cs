using System.Diagnostics;

namespace Chartizer;

/// <summary>When the app has settled, for CI captures: background work
/// (<see cref="Run(Action)"/>, the shell's Task.Run) and the debug hooks' delays (<see cref="Delay"/>) are counted, and
/// the app is settled once the main window's first chart has its data (<see cref="MarkLoaded"/>) and nothing counted
/// has been pending for a while. Debug hook CHARTIZER_READY=&lt;file&gt;: written once settled (the desktop captures in
/// windows.yml wait for it); CHARTIZER_SCREENSHOT waits for the same (MainWindow.Load).</summary>
internal static class Ci
{
    private static int busy;
    private static volatile bool loaded;

    public static Task Run(Action f) => Track(Task.Run(f));
    public static Task<T> Run<T>(Func<T> f) => Track(Task.Run(f));
    public static Task Run(Func<Task?> f) => Track(Task.Run(f));
    public static Task<T> Run<T>(Func<Task<T>?> f) => Track(Task.Run(f));
    public static Task Delay(int ms) => Track(Task.Delay(ms));

    private static T Track<T>(T t) where T : Task
    {
        Interlocked.Increment(ref busy);
        t.ContinueWith(_ => Interlocked.Decrement(ref busy), TaskScheduler.Default);
        return t;
    }

    public static void MarkLoaded() => loaded = true;

    /// <summary>Counted until disposed (once): work that starts later, on an event.</summary>
    public static IDisposable Hold()
    {
        Interlocked.Increment(ref busy);
        return new Release();
    }

    private sealed class Release : IDisposable
    {
        private int done;
        public void Dispose() { if (Interlocked.Exchange(ref done, 1) == 0) Interlocked.Decrement(ref busy); }
    }

    /// <summary>Completes once settled: loaded and nothing counted pending for <paramref name="quietMs"/>, or after
    /// <paramref name="limitMs"/> regardless.</summary>
    public static async Task Settled(int quietMs, int limitMs)
    {
        var clock = Stopwatch.StartNew();
        long? since = null;
        while (clock.ElapsedMilliseconds < limitMs)
        {
            var idle = loaded && Volatile.Read(ref busy) == 0;
            since = idle ? since ?? clock.ElapsedMilliseconds : null;
            if (since is long s && clock.ElapsedMilliseconds - s >= quietMs) return;
            await Task.Delay(100);
        }
        Console.Error.WriteLine($"not settled after {limitMs / 1000} s: going on");
    }

    /// <summary>Debug hook CHARTIZER_READY (see above).</summary>
    public static async void ReadyHook()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_READY") is not { Length: > 0 } path) return;
        await Settled(1500, 45000);
        try { File.WriteAllText(path, "ready\n"); } catch (Exception ex) { Console.Error.WriteLine($"ready file {path}: {ex.Message}"); }
    }
}
