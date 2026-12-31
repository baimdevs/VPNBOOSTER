package com.boostervpn.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat

class BoosterVpnService : VpnService() {
    private var tunInterface: ParcelFileDescriptor? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopVpn()
            return START_NOT_STICKY
        }

        val host = intent?.getStringExtra("host").orEmpty()
        val port = intent?.getIntExtra("port", 443) ?: 443
        val sni = intent?.getStringExtra("sni").orEmpty()
        val payload = intent?.getStringExtra("payload").orEmpty()
        val mode = intent?.getStringExtra("mode").orEmpty().ifEmpty { "SSL" }

        startForegroundNotif("$mode • $host:$port")
        NativeBridge.startTunnel(host, port, sni, payload, mode, LOCAL_SOCKS_PORT)

        val builder = Builder()
            .setSession("BoosterVPN")
            .setMtu(1400)
            .addAddress("10.0.0.2", 32)
            .addDnsServer("1.1.1.1")
            .addDnsServer("8.8.8.8")
            .addRoute("0.0.0.0", 0)

        runCatching { builder.addDisallowedApplication(packageName) }
        tunInterface = builder.establish()
        tunInterface?.fd?.let { fd ->
            TunnelBridge.startTun(fd, LOCAL_SOCKS_PORT)
        }

        isRunning = true
        return START_STICKY
    }

    private fun stopVpn() {
        isRunning = false
        TunnelBridge.stopTun()
        NativeBridge.stopTunnel()
        runCatching { tunInterface?.close() }
        tunInterface = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        stopVpn()
        super.onDestroy()
    }

    private fun startForegroundNotif(text: String) {
        val chId = "booster_vpn_ch"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(chId, "BoosterVPN", NotificationManager.IMPORTANCE_LOW)
            )
        }
        val stopIntent = Intent(this, BoosterVpnService::class.java).setAction(ACTION_STOP)
        val stopPending = PendingIntent.getService(
            this, 0, stopIntent, PendingIntent.FLAG_IMMUTABLE
        )
        val notif = NotificationCompat.Builder(this, chId)
            .setContentTitle("BoosterVPN Active")
            .setContentText(text)
            .setSmallIcon(android.R.drawable.stat_sys_upload_done)
            .setOngoing(true)
            .addAction(0, "STOP", stopPending)
            .build()
        startForeground(1, notif)
    }

    companion object {
        const val ACTION_STOP = "com.boostervpn.app.STOP"
        const val LOCAL_SOCKS_PORT = 1080
        @Volatile var isRunning = false
    }
}
