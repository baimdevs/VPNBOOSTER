package com.boostervpn.app

object NativeBridge {
    init {
        System.loadLibrary("booster_core")
    }

    external fun tcpPing(host: String, port: Int, timeoutMs: Int): Int
    external fun startTunnel(
        serverHost: String,
        serverPort: Int,
        sni: String,
        payload: String,
        mode: String,
        localPort: Int
    ): Boolean
    external fun stopTunnel()
    external fun getRxBytes(): Long
    external fun getTxBytes(): Long
    external fun drainLogs(): String
}
