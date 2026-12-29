package com.boostervpn.app

object TunnelBridge {
    init {
        System.loadLibrary("tun_bridge")
    }

    external fun startTun(tunFd: Int, socksPort: Int): Boolean
    external fun stopTun()
}
