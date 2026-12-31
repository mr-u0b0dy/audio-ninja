# The page calls these by name.
-keepclassmembers class io.github.mr_u0b0dy.audioninja.Bridge {
    @android.webkit.JavascriptInterface <methods>;
}

# crates/android/src/kotlin.rs has these functions, by name.
-keep class io.github.mr_u0b0dy.audioninja.SpeakerCore {
    native <methods>;
}
