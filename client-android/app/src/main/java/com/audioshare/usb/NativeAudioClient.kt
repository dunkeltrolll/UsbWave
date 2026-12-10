package com.audioshare.usb

object NativeAudioClient {
    const val STATE_DISCONNECTED = 0
    const val STATE_CONNECTING = 1
    const val STATE_CONNECTED = 2

    const val MODE_ADB_TCP = 0
    const val MODE_TETHER_TCP = 1
    const val MODE_TETHER_UDP = 2

    init {
        System.loadLibrary("oboe")
        System.loadLibrary("audioshare_native")
    }

    external fun nativeStart(port: Int, mode: Int)
    external fun nativeProbeOboe()
    external fun nativeStop()
    external fun nativeGetState(): Int
    external fun nativeGetBufferFillMs(): Float
    external fun nativeGetOutputLatencyMs(): Float
    external fun nativeGetUnderruns(): Long
    external fun nativeGetDrops(): Long
}
