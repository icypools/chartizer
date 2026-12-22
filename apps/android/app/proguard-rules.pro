# JNA finds its own classes, and the core's functions, by name.
-keep class com.sun.jna.** { *; }
-keep interface io.github.chartizer.CoreLib { *; }
-keep class * implements com.sun.jna.Callback { *; }
-keep interface io.github.chartizer.TextMeasure { *; }
-dontwarn java.awt.**
