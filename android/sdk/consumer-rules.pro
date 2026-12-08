# JNA resolves native callbacks and structure fields through reflection.
-keep class com.papo.sdk.generated.** { *; }
# The one final native image calls these exact JVM symbols through JNI.
-keep class com.papo.sdk.NativeVideo { native <methods>; }
