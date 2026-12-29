package com.boostervpn.app

import android.content.Intent
import android.content.SharedPreferences
import android.net.VpnService
import android.os.Bundle
import android.text.method.ScrollingMovementMethod
import android.widget.Button
import android.widget.EditText
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import com.google.android.material.chip.ChipGroup
import kotlinx.coroutines.*

class MainActivity : AppCompatActivity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var monitorJob: Job? = null
    private lateinit var prefs: SharedPreferences

    private lateinit var etHost: EditText
    private lateinit var etPort: EditText
    private lateinit var etSni: EditText
    private lateinit var etPayload: EditText
    private lateinit var cgMode: ChipGroup
    private lateinit var tvPing: TextView
    private lateinit var tvStatus: TextView
    private lateinit var tvDown: TextView
    private lateinit var tvUp: TextView
    private lateinit var tvLog: TextView
    private lateinit var btnConnect: Button

    private var lastRx = 0L
    private var lastTx = 0L

    private val vpnLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { res ->
        if (res.resultCode == RESULT_OK) startVpnService()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        prefs = getSharedPreferences("booster_cfg", MODE_PRIVATE)

        etHost = findViewById(R.id.etHost)
        etPort = findViewById(R.id.etPort)
        etSni = findViewById(R.id.etSni)
        etPayload = findViewById(R.id.etPayload)
        cgMode = findViewById(R.id.cgMode)
        tvPing = findViewById(R.id.tvPing)
        tvStatus = findViewById(R.id.tvStatus)
        tvDown = findViewById(R.id.tvDown)
        tvUp = findViewById(R.id.tvUp)
        tvLog = findViewById(R.id.tvLog)
        btnConnect = findViewById(R.id.btnConnect)
        tvLog.movementMethod = ScrollingMovementMethod()

        loadConfig()

        findViewById<Button>(R.id.btnTagHost).setOnClickListener { insertTag("[host]") }
        findViewById<Button>(R.id.btnTagCrlf).setOnClickListener { insertTag("[crlf]") }
        findViewById<Button>(R.id.btnTagUa).setOnClickListener { insertTag("[ua]") }
        findViewById<Button>(R.id.btnTagSplit).setOnClickListener { insertTag("[split]") }

        btnConnect.setOnClickListener {
            saveConfig()
            if (!BoosterVpnService.isRunning) {
                val prep = VpnService.prepare(this)
                if (prep != null) vpnLauncher.launch(prep) else startVpnService()
            } else {
                stopVpnService()
            }
        }

        startMonitorLoop()
    }

    private fun selectedMode(): String = when (cgMode.checkedChipId) {
        R.id.chipWsSsl -> "WS+SSL"
        R.id.chipPayload -> "PAYLOAD"
        R.id.chipDirect -> "DIRECT"
        R.id.chipSocks -> "SOCKS5"
        else -> "SSL"
    }

    private fun insertTag(tag: String) {
        val pos = etPayload.selectionStart.coerceAtLeast(0)
        etPayload.text.insert(pos, tag)
    }

    private fun saveConfig() {
        prefs.edit()
            .putString("host", etHost.text.toString().trim())
            .putString("port", etPort.text.toString().trim())
            .putString("sni", etSni.text.toString().trim())
            .putString("payload", etPayload.text.toString())
            .putInt("mode_id", cgMode.checkedChipId)
            .apply()
    }

    private fun loadConfig() {
        etHost.setText(prefs.getString("host", ""))
        etPort.setText(prefs.getString("port", "443"))
        etSni.setText(prefs.getString("sni", ""))
        etPayload.setText(prefs.getString("payload", ""))
        val modeId = prefs.getInt("mode_id", R.id.chipSsl)
        cgMode.check(modeId)
    }

    private fun startVpnService() {
        val intent = Intent(this, BoosterVpnService::class.java).apply {
            putExtra("host", etHost.text.toString().trim())
            putExtra("port", etPort.text.toString().toIntOrNull() ?: 443)
            putExtra("sni", etSni.text.toString().trim())
            putExtra("payload", etPayload.text.toString())
            putExtra("mode", selectedMode())
        }
        ContextCompat.startForegroundService(this, intent)
        lastRx = 0L
        lastTx = 0L
        updateUiState(true)
    }

    private fun stopVpnService() {
        startService(Intent(this, BoosterVpnService::class.java).setAction(BoosterVpnService.ACTION_STOP))
        updateUiState(false)
    }

    private fun updateUiState(running: Boolean) {
        btnConnect.text = if (running) "DISCONNECT" else "CONNECT"
        btnConnect.backgroundTintList = ContextCompat.getColorStateList(
            this, if (running) R.color.accent_red else R.color.accent_cyan
        )
        tvStatus.text = if (running) "Connected • ${selectedMode()}" else "Disconnected"
        tvStatus.setTextColor(
            ContextCompat.getColor(this, if (running) R.color.accent_green else R.color.text_secondary)
        )
    }

    private fun fmtSpeed(bytesPerSec: Long): String = when {
        bytesPerSec >= 1_048_576 -> String.format("%.1f MB/s", bytesPerSec / 1_048_576.0)
        bytesPerSec >= 1024 -> String.format("%.1f KB/s", bytesPerSec / 1024.0)
        else -> "$bytesPerSec B/s"
    }

    private fun startMonitorLoop() {
        monitorJob?.cancel()
        monitorJob = scope.launch {
            while (isActive) {
                val host = etHost.text.toString().trim()
                val port = etPort.text.toString().toIntOrNull() ?: 443

                if (host.isNotEmpty()) {
                    val ms = withContext(Dispatchers.IO) {
                        NativeBridge.tcpPing(host, port, 1500)
                    }
                    tvPing.text = if (ms >= 0) "$ms ms" else "Timeout"
                    tvPing.setTextColor(
                        ContextCompat.getColor(
                            this@MainActivity,
                            when {
                                ms in 0..90 -> R.color.accent_green
                                ms in 91..220 -> R.color.accent_cyan
                                else -> R.color.accent_red
                            }
                        )
                    )
                } else {
                    tvPing.text = "-- ms"
                }

                val rx = NativeBridge.getRxBytes()
                val tx = NativeBridge.getTxBytes()
                tvDown.text = fmtSpeed((rx - lastRx).coerceAtLeast(0))
                tvUp.text = fmtSpeed((tx - lastTx).coerceAtLeast(0))
                lastRx = rx
                lastTx = tx

                val newLogs = NativeBridge.drainLogs()
                if (newLogs.isNotEmpty()) {
                    val combined = (tvLog.text.toString() + "\n" + newLogs).lines().takeLast(12).joinToString("\n")
                    tvLog.text = combined
                }

                updateUiState(BoosterVpnService.isRunning)
                delay(1000)
            }
        }
    }

    override fun onDestroy() {
        monitorJob?.cancel()
        scope.cancel()
        super.onDestroy()
    }
}
