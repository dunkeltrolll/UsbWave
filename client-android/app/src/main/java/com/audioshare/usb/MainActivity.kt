package com.audioshare.usb

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.ViewGroup
import android.widget.Button
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import java.util.Locale

class MainActivity : Activity() {

    private lateinit var statusPill: TextView
    private lateinit var statusDotBg: GradientDrawable
    private lateinit var detailsView: TextView
    private val handler = Handler(Looper.getMainLooper())
    private val isPt by lazy { Locale.getDefault().language.equals("pt", ignoreCase = true) }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private val uiUpdater = object : Runnable {
        override fun run() {
            val state = NativeAudioClient.nativeGetState()
            if (state == NativeAudioClient.STATE_CONNECTED) {
                statusPill.text = if (isPt) "●  Conectado" else "●  Connected"
                statusPill.setTextColor(Color.parseColor("#22C55E"))
                statusDotBg.setColor(Color.parseColor("#102B19"))
                statusDotBg.setStroke(dp(1), Color.parseColor("#228848"))

                val bufMs = NativeAudioClient.nativeGetBufferFillMs()
                val outMs = NativeAudioClient.nativeGetOutputLatencyMs()
                val underruns = NativeAudioClient.nativeGetUnderruns()
                val drops = NativeAudioClient.nativeGetDrops()
                detailsView.text = if (isPt) {
                    String.format(
                        Locale.US,
                        "Buffer: %.1f ms   ·   Oboe: %.1f ms\nUnderruns: %d   ·   Descartes: %d",
                        bufMs, outMs, underruns, drops
                    )
                } else {
                    String.format(
                        Locale.US,
                        "Buffer: %.1f ms   ·   Oboe: %.1f ms\nUnderruns: %d   ·   Drops: %d",
                        bufMs, outMs, underruns, drops
                    )
                }
            } else {
                statusPill.text = if (isPt) "●  Aguardando PC" else "●  Waiting for PC"
                statusPill.setTextColor(Color.parseColor("#F5B73B"))
                statusDotBg.setColor(Color.parseColor("#2A2112"))
                statusDotBg.setStroke(dp(1), Color.parseColor("#6E5320"))
                detailsView.text = if (isPt) {
                    "Conecte o cabo USB e clique em Conectar no UsbWave do PC."
                } else {
                    "Plug in the USB cable and click Connect in UsbWave on your PC."
                }
            }
            handler.postDelayed(this, 400L)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        window.statusBarColor = Color.parseColor("#0E0C15")
        window.navigationBarColor = Color.parseColor("#0E0C15")

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.parseColor("#0E0C15"))
            setPadding(dp(24), dp(32), dp(24), dp(32))
        }

        val iconView = ImageView(this).apply {
            setImageResource(R.mipmap.ic_launcher)
            layoutParams = LinearLayout.LayoutParams(dp(72), dp(72)).apply {
                bottomMargin = dp(12)
            }
        }

        val titleView = TextView(this).apply {
            text = "UsbWave"
            textSize = 26f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.parseColor("#F3F4F6"))
            gravity = Gravity.CENTER
        }

        val subtitleView = TextView(this).apply {
            text = if (isPt) "Áudio USB de baixa latência" else "Low-latency USB audio"
            textSize = 13f
            setTextColor(Color.parseColor("#A1A1AA"))
            gravity = Gravity.CENTER
            setPadding(0, dp(2), 0, dp(24))
        }

        // Card container matching Windows dark+purple aesthetic
        val cardBg = GradientDrawable().apply {
            setColor(Color.parseColor("#16141F"))
            cornerRadius = dp(14).toFloat()
            setStroke(dp(1), Color.parseColor("#252236"))
        }
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            background = cardBg
            setPadding(dp(20), dp(20), dp(20), dp(20))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = dp(20)
            }
        }

        statusDotBg = GradientDrawable().apply {
            setColor(Color.parseColor("#2A2112"))
            cornerRadius = dp(20).toFloat()
            setStroke(dp(1), Color.parseColor("#6E5320"))
        }
        statusPill = TextView(this).apply {
            text = if (isPt) "●  Aguardando PC" else "●  Waiting for PC"
            textSize = 15f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.parseColor("#F5B73B"))
            background = statusDotBg
            setPadding(dp(18), dp(8), dp(18), dp(8))
            gravity = Gravity.CENTER
        }

        detailsView = TextView(this).apply {
            text = ""
            textSize = 13.5f
            setTextColor(Color.parseColor("#A1A1AA"))
            gravity = Gravity.CENTER
            setLineSpacing(dp(4).toFloat(), 1.0f)
            setPadding(0, dp(16), 0, 0)
        }

        card.addView(statusPill)
        card.addView(detailsView)

        val stopBtnBg = GradientDrawable().apply {
            setColor(Color.parseColor("#D63B43"))
            cornerRadius = dp(10).toFloat()
        }
        val stopBtn = Button(this).apply {
            text = if (isPt) "Parar serviço" else "Stop service"
            isAllCaps = false
            textSize = 15f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.WHITE)
            background = stopBtnBg
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                dp(46)
            )
            setOnClickListener {
                val stopIntent = Intent(this@MainActivity, AudioStreamService::class.java).apply {
                    action = AudioStreamService.ACTION_STOP
                }
                startService(stopIntent)
                finish()
            }
        }

        val footerView = TextView(this).apply {
            text = "UsbWave v1.3 · dunkeltrolll"
            textSize = 11.5f
            setTextColor(Color.parseColor("#71717A"))
            gravity = Gravity.CENTER
            setPadding(0, dp(24), 0, 0)
        }

        root.addView(iconView)
        root.addView(titleView)
        root.addView(subtitleView)
        root.addView(card)
        root.addView(stopBtn)
        root.addView(footerView)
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
