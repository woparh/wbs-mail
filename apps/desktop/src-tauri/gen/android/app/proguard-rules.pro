# Release builds run R8 optimization. ApkUpdateBridge is called from Rust through JNI by
# exact class and method names, so neither the class nor its static methods may be renamed,
# inlined or removed (MainActivity calls resumePending directly, which lets R8 inline it away).
-keep class ru.wopblockstudio.mail.ApkUpdateBridge {
    public static <methods>;
}

# SecretStoreBridge.setSecret/getSecret/deleteSecret are also called from Rust through JNI by
# exact names. Without this keep R8 renames the @JvmStatic methods in release builds and every
# password/token save fails with "Android Keystore: Java exception was thrown".
-keep class ru.wopblockstudio.mail.SecretStoreBridge {
    public static <methods>;
}

# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile