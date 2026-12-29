#include <jni.h>
#include <android/log.h>
#include <atomic>
#include <thread>
#include <unistd.h>
#include <sys/socket.h>
#include <arpa/inet.h>
#include <cstring>

#define LOG_TAG "BoosterTun"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)

static std::atomic<bool> g_tun_running{false};
static int g_tun_fd = -1;
static std::thread g_worker;

static void run_tun_loop(int fd, int socks_port) {
    LOGI("TUN bridge started fd=%d -> 127.0.0.1:%d", fd, socks_port);
    // Buffer ringan untuk membaca paket IP dari TUN interface.
    // Untuk full TCP/UDP state-machine, tautkan hev-socks5-tunnel di sini.
    unsigned char buf[1600];
    while (g_tun_running.load()) {
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n <= 0) {
            if (!g_tun_running.load()) break;
            usleep(2000);
            continue;
        }
        // Catatan produksi: ganti blok ini dengan hev_socks5_tunnel_main(config, fd)
        // atau tun2proxy agar seluruh koneksi TCP/UDP diteruskan ke SOCKS5 127.0.0.1:socks_port.
    }
    LOGI("TUN bridge stopped");
}

extern "C" JNIEXPORT jboolean JNICALL
Java_com_boostervpn_app_TunnelBridge_startTun(
    JNIEnv*,
    jclass,
    jint tun_fd,
    jint socks_port
) {
    if (g_tun_running.exchange(true)) {
        return JNI_TRUE;
    }
    g_tun_fd = tun_fd;
    g_worker = std::thread(run_tun_loop, g_tun_fd, socks_port);
    g_worker.detach();
    return JNI_TRUE;
}

extern "C" JNIEXPORT void JNICALL
Java_com_boostervpn_app_TunnelBridge_stopTun(
    JNIEnv*,
    jclass
) {
    g_tun_running.store(false);
    g_tun_fd = -1;
}
