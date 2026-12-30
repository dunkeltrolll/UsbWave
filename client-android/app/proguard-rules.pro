# Keep JNI native bridge methods and class names for libaudioshare_native.so
-keep class com.audioshare.usb.NativeAudioClient { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}
