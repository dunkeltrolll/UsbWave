package com.audioshare.usb

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager

class AudioStreamService : Service() {

    companion object {
        const val ACTION_STOP = "com.audioshare.usb.ACTION_STOP"
        const val ACTION_PROBE = "com.audioshare.usb.ACTION_PROBE"
        const val EXTRA_PORT = "port"
        const val EXTRA_TETHER = "tether"
        const val EXTRA_MODE = "mode"
        const val DEFAULT_PORT = 50505

        private const val CHANNEL_ID = "audioshare_usb_playback"
        private const val NOTIFICATION_ID = 1001
    }

    private var wakeLock: PowerManager.WakeLock? = null
    private val handler = Handler(Looper.getMainLooper())
    private var lastNotifiedState = -1

    private val statusUpdater = object : Runnable {
        override fun run() {
            val state = NativeAudioClient.nativeGetState()
            if (state != lastNotifiedState) {
                lastNotifiedState = state
                val nm = getSystemService(NotificationManager::class.java)
                nm?.notify(NOTIFICATION_ID, buildNotification(state))
            }
            handler.postDelayed(this, 1000L)
        }
    }

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "UsbWave::PlaybackLock").apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            NativeAudioClient.nativeStop()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        if (intent?.action == ACTION_PROBE) {
            val notification = buildNotification(NativeAudioClient.STATE_DISCONNECTED)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
            } else {
                startForeground(NOTIFICATION_ID, notification)
            }
            NativeAudioClient.nativeProbeOboe()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        val port = intent?.getIntExtra(EXTRA_PORT, DEFAULT_PORT) ?: DEFAULT_PORT
        val mode = if (intent?.hasExtra(EXTRA_MODE) == true) {
            intent.getIntExtra(EXTRA_MODE, NativeAudioClient.MODE_ADB_TCP)
        } else if (intent?.getBooleanExtra(EXTRA_TETHER, false) == true) {
            NativeAudioClient.MODE_TETHER_TCP
        } else {
            NativeAudioClient.MODE_ADB_TCP
        }
        val notification = buildNotification(NativeAudioClient.STATE_CONNECTING)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }

        NativeAudioClient.nativeStart(port, mode)
        handler.removeCallbacks(statusUpdater)
        handler.post(statusUpdater)

        return START_STICKY
    }

    override fun onDestroy() {
        handler.removeCallbacks(statusUpdater)
        NativeAudioClient.nativeStop()
        wakeLock?.let {
            if (it.isHeld) it.release()
        }
        wakeLock = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun createNotificationChannel() {
        val channel = NotificationChannel(
            CHANNEL_ID,
            "UsbWave",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "Recepção de áudio do PC via USB"
            setShowBadge(false)
        }
        val nm = getSystemService(NotificationManager::class.java)
        nm?.createNotificationChannel(channel)
    }

    private fun buildNotification(state: Int): Notification {
        val statusText = when (state) {
            NativeAudioClient.STATE_CONNECTED -> "Conectado ao PC (USB)"
            else -> "Aguardando PC..."
        }
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        val pendingIntent = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val stopIntent = Intent(this, AudioStreamService::class.java).apply {
            action = ACTION_STOP
        }
        val stopPendingIntent = PendingIntent.getService(
            this,
            1,
            stopIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stopLabel = if (java.util.Locale.getDefault().language.equals("pt", ignoreCase = true)) {
            "Parar"
        } else {
            "Stop"
        }
        val stopAction = Notification.Action.Builder(
            null,
            stopLabel,
            stopPendingIntent
        ).build()

        return Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("UsbWave")
            .setContentText(statusText)
            .setSmallIcon(android.R.drawable.ic_lock_silent_mode_off)
            .setOngoing(true)
            .setContentIntent(pendingIntent)
            .addAction(stopAction)
            .build()
    }
}
