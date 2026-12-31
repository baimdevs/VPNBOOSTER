use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jlong, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use once_cell::sync::Lazy;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio_rustls::TlsConnector;

static RT: Lazy<Runtime> = Lazy::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(512 * 1024)
        .enable_all()
        .build()
        .expect("tokio rt")
});

static RUNNING: AtomicBool = AtomicBool::new(false);
static RX_BYTES: AtomicU64 = AtomicU64::new(0);
static TX_BYTES: AtomicU64 = AtomicU64::new(0);
static LOGS: Lazy<Mutex<VecDeque<String>>> = Lazy::new(|| Mutex::new(VecDeque::with_capacity(64)));

fn push_log(msg: impl Into<String>) {
    if let Ok(mut q) = LOGS.lock() {
        if q.len() >= 60 {
            q.pop_front();
        }
        q.push_back(msg.into());
    }
}

fn build_payload(raw: &str, host: &str, port: i32) -> Vec<Vec<u8>> {
    let hp = format!("{host}:{port}");
    let normalized = raw
        .replace("[host_port]", &hp)
        .replace("[host]", host)
        .replace("[port]", &port.to_string())
        .replace("[protocol]", "HTTP/1.1")
        .replace("[ua]", "Mozilla/5.0 (Linux; Android 14) BoosterVPN/1.0")
        .replace("[crlf]", "\r\n")
        .replace("[cr]", "\r")
        .replace("[lf]", "\n");

    normalized
        .split("[split]")
        .map(|part| part.as_bytes().to_vec())
        .filter(|b| !b.is_empty())
        .collect()
}

fn tls_connector() -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(cfg))
}

async fn send_payload_chunks<S>(stream: &mut S, chunks: &[Vec<u8>]) -> std::io::Result<()>
where
    S: AsyncWriteExt + AsyncReadExt + Unpin,
{
    for (i, chunk) in chunks.iter().enumerate() {
        stream.write_all(chunk).await?;
        stream.flush().await?;
        TX_BYTES.fetch_add(chunk.len() as u64, Ordering::Relaxed);
        if i + 1 < chunks.len() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
    if !chunks.is_empty() {
        let mut resp = [0u8; 2048];
        if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_secs(3), stream.read(&mut resp)).await {
            if n > 0 {
                RX_BYTES.fetch_add(n as u64, Ordering::Relaxed);
                if let Some(first_line) = String::from_utf8_lossy(&resp[..n]).lines().next() {
                    push_log(format!("RSP: {first_line}"));
                }
            }
        }
    }
    Ok(())
}

async fn relay_socks5_or_raw<C, S>(mut client: C, mut remote: S)
where
    C: AsyncReadExt + AsyncWriteExt + Unpin,
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    // Jika client menggunakan SOCKS5 handshake minimal (0x05), selesaikan secara lokal
    let mut peek = [0u8; 2];
    if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_millis(80), client.read(&mut peek)).await {
        if n == 2 && peek[0] == 0x05 {
            let nmethods = peek[1] as usize;
            let mut methods = vec![0u8; nmethods];
            let _ = client.read_exact(&mut methods).await;
            let _ = client.write_all(&[0x05, 0x00]).await;

            // Read SOCKS5 CONNECT header
            let mut hdr = [0u8; 4];
            if client.read_exact(&mut hdr).await.is_ok() && hdr[1] == 0x01 {
                let mut skip_len = 0usize;
                match hdr[3] {
                    0x01 => skip_len = 4 + 2,
                    0x04 => skip_len = 16 + 2,
                    0x03 => {
                        let mut l = [0u8; 1];
                        if client.read_exact(&mut l).await.is_ok() {
                            skip_len = l[0] as usize + 2;
                        }
                    }
                    _ => {}
                }
                if skip_len > 0 {
                    let mut addr_buf = vec![0u8; skip_len];
                    let _ = client.read_exact(&mut addr_buf).await;
                }
                let _ = client
                    .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                    .await;
            }
        } else if n > 0 {
            let _ = remote.write_all(&peek[..n]).await;
            TX_BYTES.fetch_add(n as u64, Ordering::Relaxed);
        }
    }

    if let Ok((up, down)) = tokio::io::copy_bidirectional(&mut client, &mut remote).await {
        TX_BYTES.fetch_add(up, Ordering::Relaxed);
        RX_BYTES.fetch_add(down, Ordering::Relaxed);
    }
}

/// Auto-ping TCP RTT asli (ms). Return -1 jika gagal/timeout.
#[no_mangle]
pub extern "system" fn Java_com_boostervpn_app_NativeBridge_tcpPing(
    mut env: JNIEnv,
    _cls: JClass,
    host: JString,
    port: jint,
    timeout_ms: jint,
) -> jint {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let host_str: String = env.get_string(&host).map(|s| s.into()).unwrap_or_default();
        if host_str.is_empty() || port <= 0 || port > 65535 {
            return -1;
        }
        let target = format!("{host_str}:{port}");
        let timeout = Duration::from_millis(timeout_ms.max(200) as u64);

        RT.block_on(async move {
            let start = Instant::now();
            match tokio::time::timeout(timeout, TcpStream::connect(&target)).await {
                Ok(Ok(stream)) => {
                    let _ = stream.set_nodelay(true);
                    start.elapsed().as_millis() as jint
                }
                _ => -1,
            }
        })
    }));
    res.unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_boostervpn_app_NativeBridge_startTunnel(
    mut env: JNIEnv,
    _cls: JClass,
    server_host: JString,
    server_port: jint,
    sni: JString,
    payload: JString,
    mode: JString,
    local_port: jint,
) -> jboolean {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return JNI_TRUE;
        }
        RX_BYTES.store(0, Ordering::Relaxed);
        TX_BYTES.store(0, Ordering::Relaxed);

        let srv_host: String = env.get_string(&server_host).map(|s| s.into()).unwrap_or_default();
        let sni_host: String = env.get_string(&sni).map(|s| s.into()).unwrap_or_default();
        let raw_payload: String = env.get_string(&payload).map(|s| s.into()).unwrap_or_default();
        let mode_str: String = env.get_string(&mode).map(|s| s.into()).unwrap_or_else(|_| "SSL".into());

        let bind_addr: SocketAddr = match format!("127.0.0.1:{local_port}").parse() {
            Ok(a) => a,
            Err(_) => {
                RUNNING.store(false, Ordering::SeqCst);
                return JNI_FALSE;
            }
        };

        let use_ssl = mode_str.eq_ignore_ascii_case("SSL") || mode_str.eq_ignore_ascii_case("WS+SSL");
        let use_payload = !raw_payload.trim().is_empty() && !mode_str.eq_ignore_ascii_case("DIRECT");

        push_log(format!("Starting {mode_str} -> {srv_host}:{server_port}"));

        RT.spawn(async move {
            let listener = match TcpListener::bind(bind_addr).await {
                Ok(l) => l,
                Err(e) => {
                    push_log(format!("ERR bind: {e}"));
                    RUNNING.store(false, Ordering::SeqCst);
                    return;
                }
            };
            push_log(format!("Local proxy ready at {bind_addr}"));
            let connector = if use_ssl { Some(tls_connector()) } else { None };
            let target = format!("{srv_host}:{server_port}");

            while RUNNING.load(Ordering::SeqCst) {
                let accept_res = tokio::time::timeout(Duration::from_millis(400), listener.accept()).await;
                let Ok(Ok((client, _))) = accept_res else {
                    continue;
                };
                let _ = client.set_nodelay(true);
                let target_c = target.clone();
                let sni_c = if sni_host.is_empty() { srv_host.clone() } else { sni_host.clone() };
                let chunks = if use_payload {
                    build_payload(&raw_payload, &srv_host, server_port)
                } else {
                    Vec::new()
                };
                let conn_opt = connector.clone();

                tokio::spawn(async move {
                    let Ok(mut tcp) = tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(&target_c)).await.unwrap_or_else(|_| Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"))) else {
                        push_log("ERR connect server");
                        return;
                    };
                    let _ = tcp.set_nodelay(true);

                    if let Some(tls) = conn_opt {
                        let Ok(name) = ServerName::try_from(sni_c) else {
                            push_log("ERR invalid SNI");
                            return;
                        };
                        let Ok(mut tls_stream) = tls.connect(name, tcp).await else {
                            push_log("ERR TLS handshake");
                            return;
                        };
                        if !chunks.is_empty() {
                            let _ = send_payload_chunks(&mut tls_stream, &chunks).await;
                        }
                        relay_socks5_or_raw(client, tls_stream).await;
                    } else {
                        if !chunks.is_empty() {
                            let _ = send_payload_chunks(&mut tcp, &chunks).await;
                        }
                        relay_socks5_or_raw(client, tcp).await;
                    }
                });
            }
            push_log("Tunnel stopped");
        });
        JNI_TRUE
    }));
    res.unwrap_or(JNI_FALSE)
}

#[no_mangle]
pub extern "system" fn Java_com_boostervpn_app_NativeBridge_stopTunnel(
    _env: JNIEnv,
    _cls: JClass,
) {
    RUNNING.store(false, Ordering::SeqCst);
}

#[no_mangle]
pub extern "system" fn Java_com_boostervpn_app_NativeBridge_getRxBytes(
    _env: JNIEnv,
    _cls: JClass,
) -> jlong {
    RX_BYTES.load(Ordering::Relaxed) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_boostervpn_app_NativeBridge_getTxBytes(
    _env: JNIEnv,
    _cls: JClass,
) -> jlong {
    TX_BYTES.load(Ordering::Relaxed) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_boostervpn_app_NativeBridge_drainLogs(
    env: JNIEnv,
    _cls: JClass,
) -> jni::sys::jstring {
    let text = LOGS
        .lock()
        .map(|mut q| q.drain(..).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    env.new_string(text).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}
