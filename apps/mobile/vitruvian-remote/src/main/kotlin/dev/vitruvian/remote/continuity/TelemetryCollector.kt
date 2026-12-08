// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package dev.vitruvian.remote.continuity

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.telephony.TelephonyManager
import dev.vitruvian.remote.state.AgentClient
import dev.vitruvian.remote.state.ContinuityPolicy
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Collects live battery and connectivity telemetry from Android system services and pushes it to
 * `macagent` (`POST /v1/phone/telemetry`) on link open, on significant change, and periodically.
 */
public class TelemetryCollector(
    private val context: Context,
    private val scope: CoroutineScope,
) {
  private var lastSent: ContinuityPolicy.TelemetrySnapshot? = null
  private var activeJob: Job? = null
  private var registeredReceiver: BroadcastReceiver? = null
  private var registeredNetworkCallback: ConnectivityManager.NetworkCallback? = null

  /** Starts periodic and event-driven telemetry reporting to [client]. */
  public fun start(client: AgentClient) {
    stop()
    lastSent = null

    val appContext = context.applicationContext
    val pushIfChanged: (Boolean) -> Unit = { force ->
      scope.launch {
        val snapshot = readSnapshot(appContext)
        if (force || ContinuityPolicy.shouldEmitTelemetry(lastSent, snapshot)) {
          val ok = runCatching { client.pushTelemetry(snapshot) }.isSuccess
          if (ok) lastSent = snapshot
        }
      }
    }

    val batteryReceiver =
        object : BroadcastReceiver() {
          override fun onReceive(ctx: Context, intent: Intent) {
            pushIfChanged(false)
          }
        }
    runCatching {
      appContext.registerReceiver(batteryReceiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
      registeredReceiver = batteryReceiver
    }

    val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
    if (cm != null) {
      val callback =
          object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = pushIfChanged(false)

            override fun onLost(network: Network) = pushIfChanged(false)

            override fun onCapabilitiesChanged(
                network: Network,
                networkCapabilities: NetworkCapabilities,
            ) = pushIfChanged(false)
          }
      runCatching {
        cm.registerDefaultNetworkCallback(callback)
        registeredNetworkCallback = callback
      }
    }

    activeJob =
        scope.launch {
          pushIfChanged(true)
          while (isActive) {
            delay(PERIODIC_REFRESH_MS)
            val snapshot = readSnapshot(appContext)
            val ok = runCatching { client.pushTelemetry(snapshot) }.isSuccess
            if (ok) lastSent = snapshot
          }
        }
  }

  /** Stops callbacks and periodic reporting. */
  public fun stop() {
    activeJob?.cancel()
    activeJob = null
    val appContext = context.applicationContext
    registeredReceiver?.let { runCatching { appContext.unregisterReceiver(it) } }
    registeredReceiver = null
    registeredNetworkCallback?.let { cb ->
      val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
      runCatching { cm?.unregisterNetworkCallback(cb) }
    }
    registeredNetworkCallback = null
    lastSent = null
  }

  private fun readSnapshot(appContext: Context): ContinuityPolicy.TelemetrySnapshot {
    val batteryStatus =
        runCatching {
              appContext.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            }
            .getOrNull()
    val level = batteryStatus?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
    val scale = batteryStatus?.getIntExtra(BatteryManager.EXTRA_SCALE, -1) ?: -1
    val plugged = batteryStatus?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0
    val batteryPercent =
        if (level >= 0 && scale > 0) ((level * 100) / scale).coerceIn(0, 100) else null
    val charging = plugged != 0

    val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
    val active = cm?.activeNetwork
    val caps = active?.let { cm.getNetworkCapabilities(it) }
    if (caps == null) {
      return ContinuityPolicy.TelemetrySnapshot(
          batteryPercent = batteryPercent,
          charging = charging,
          networkType = "offline",
          networkName = "",
          signalLevel = null,
          metered = null,
      )
    }

    val networkType =
        when {
          caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
          caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
          caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
          caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) -> "vpn"
          else -> "other"
        }
    val metered = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    val signalLevel = readSignalBars(appContext, caps, networkType)
    val networkName = readNetworkName(appContext, networkType)

    return ContinuityPolicy.TelemetrySnapshot(
        batteryPercent = batteryPercent,
        charging = charging,
        networkType = networkType,
        networkName = networkName,
        signalLevel = signalLevel,
        metered = metered,
    )
  }

  private fun readSignalBars(
      appContext: Context,
      caps: NetworkCapabilities,
      networkType: String,
  ): Int? {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      val strength = caps.signalStrength
      if (strength != NetworkCapabilities.SIGNAL_STRENGTH_UNSPECIFIED) {
        if (networkType == "wifi" && strength < 0) {
          return rssiToBars(appContext, strength)
        }
        if (strength in 0..4) return strength
      }
    }
    return when (networkType) {
      "wifi" ->
          runCatching {
                @Suppress("DEPRECATION")
                val wm =
                    appContext.applicationContext.getSystemService(Context.WIFI_SERVICE)
                        as? WifiManager
                @Suppress("DEPRECATION") val rssi = wm?.connectionInfo?.rssi
                if (rssi != null && rssi < 0) rssiToBars(appContext, rssi) else null
              }
              .getOrNull()
      "cellular" ->
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            runCatching {
                  val tm =
                      appContext.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager
                  tm?.signalStrength?.level?.coerceIn(0, 4)
                }
                .getOrNull()
          } else {
            null
          }
      else -> null
    }
  }

  private fun rssiToBars(appContext: Context, rssi: Int): Int {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      val wm = appContext.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
      if (wm != null) {
        val max = wm.maxSignalLevel.coerceAtLeast(1)
        return ((wm.calculateSignalLevel(rssi) * 4) / max).coerceIn(0, 4)
      }
    }
    return ((rssi + 100).coerceIn(0, 50) * 4) / 50
  }

  private fun readNetworkName(appContext: Context, networkType: String): String =
      when (networkType) {
        "cellular" ->
            runCatching {
                  val tm =
                      appContext.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager
                  tm?.networkOperatorName?.trim().orEmpty()
                }
                .getOrDefault("")
        else -> ""
      }

  private companion object {
    const val PERIODIC_REFRESH_MS = 60_000L
  }
}
