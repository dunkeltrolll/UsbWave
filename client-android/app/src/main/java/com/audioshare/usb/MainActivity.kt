package com.audioshare.usb

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.TextView
import java.util.Locale

class MainActivity : Activity() {

    private lateinit var statusView: TextView
    private lateinit var detailsView: TextView
    private val handler = Handler(Looper.getMainLooper())

    private val uiUpdater = object : Runnable {
        override fun run() {
            val state = NativeAudioClient.nativeGetState()
            if (state == NativeAudioClient.STATE_CONNECTED) {
                statusView.text = "Conectado"
                statusView.setTextColor(Color.parseColor("#5ADC78"))
                val bufMs = NativeAudioClient.nativeGetBufferFillMs()
                val outMs = NativeAudioClient.nativeGetOutputLatencyMs()
                val underruns = NativeAudioClient.nativeGetUnderruns()
                val drops = NativeAudioClient.nativeGetDrops()
                detailsView.text = String.format(
                    Locale.US,
                    "Buffer: %.1f ms  |  Oboe: %.1f ms\nUnderruns: %d  |  Descartes: %d",
                    bufMs, outMs, underruns, drops
                )
            } else {
                statusView.text = "Aguardando PC"
                statusView.setTextColor(Color.parseColor("#F0C850"))
                detailsView.text = "Conecte via USB e clique em Conectar no PC"
            }
            handler.postDelayed(this, 400L)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.parseColor("#121212"))
            setPadding(48, 48, 48, 48)
        }

        val titleView = TextView(this).apply {
            text = "AudioShare USB"
            textSize = 20f
            setTextColor(Color.parseColor("#AAAAAA"))
            gravity = Gravity.CENTER
        }

        statusView = TextView(this).apply {
            text = "Aguardando PC"
            textSize = 30f
            setTextColor(Color.parseColor("#F0C850"))
            gravity = Gravity.CENTER
            setPadding(0, 24, 0, 16)
        }

        detailsView = TextView(this).apply {
            text = ""
            textSize = 14f
            setTextColor(Color.parseColor("#888888"))
            gravity = Gravity.CENTER
        }

        root.addView(titleView)
        root.addView(statusView)
        root.addView(detailsView)
        setContentView(root)

        val port = intent?.getIntExtra(AudioStreamService.EXTRA_PORT, AudioStreamService.DEFAULT_PORT)
            ?: AudioStreamService.DEFAULT_PORT
        startForegroundService(
            Intent(this, AudioStreamService::class.java).putExtra(AudioStreamService.EXTRA_PORT, port)
        )
    }

    override fun onResume() {
        super.onResume()
        handler.post(uiUpdater)
    }

    override fun onPause() {
        handler.removeCallbacks(uiUpdater)
        super.onPause()
    }
}
