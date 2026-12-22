# JNA finds its own classes, and the core's functions, by name.
-keep class com.sun.jna.** { *; }
-keep interface io.github.chartizer.CoreLib { *; }
-dontwarn java.awt.**
