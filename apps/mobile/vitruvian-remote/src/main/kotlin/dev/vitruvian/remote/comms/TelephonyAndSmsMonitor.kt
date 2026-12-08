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

package dev.vitruvian.remote.comms

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Telephony
import android.telephony.PhoneStateListener
import android.telephony.TelephonyCallback
import android.telephony.TelephonyManager
import androidx.core.content.ContextCompat
import dev.vitruvian.remote.state.CommsPolicy
import dev.vitruvian.remote.state.readSmsMirrorEnabled
import dev.vitruvian.remote.state.readTelephonyMirrorEnabled
import java.time.Instant
import org.json.JSONObject

/**
 * Observes live phone call state transitions (`idle`, `ringing`, `offhook`) and incoming SMS
 * broadcasts (`SMS_RECEIVED`) when opted in and permitted, emitting `telephony.state` and
 * `sms.received` events to `macagent` over [CommsEventBus].
 */
public class TelephonyAndSmsMonitor(private val context: Context) {
  private val appContext = context.applicationContext
  private var phoneStateReceiver: BroadcastReceiver? = null
  private var telephonyCallback: Any? = null
  @Suppress("DEPRECATION") private var legacyListener: PhoneStateListener? = null
  private var smsReceiver: BroadcastReceiver? = null

  @Volatile private var lastCallState: String = ""
  @Volatile private var lastCallNumber: String = ""

  public fun start() {
    stop()
    registerTelephony()
    registerSmsReceiver()
  }

  public fun stop() {
    phoneStateReceiver?.let { runCatching { appContext.unregisterReceiver(it) } }
    phoneStateReceiver = null

    smsReceiver?.let { runCatching { appContext.unregisterReceiver(it) } }
    smsReceiver = null

    val tm = appContext.getSystemService(TelephonyManager::class.java)
    if (tm != null) {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        val cb = telephonyCallback as? TelephonyCallback
        if (cb != null) runCatching { tm.unregisterTelephonyCallback(cb) }
      }
      @Suppress("DEPRECATION")
      legacyListener?.let { l -> runCatching { tm.listen(l, PhoneStateListener.LISTEN_NONE) } }
    }
    telephonyCallback = null
    legacyListener = null
    lastCallState = ""
    lastCallNumber = ""
  }

  private fun registerTelephony() {
    val hasPhoneState =
        ContextCompat.checkSelfPermission(appContext, Manifest.permission.READ_PHONE_STATE) ==
            PackageManager.PERMISSION_GRANTED
    if (!hasPhoneState) return

    // Broadcast receiver captures EXTRA_INCOMING_NUMBER when READ_CALL_LOG is also granted.
    val receiver =
        object : BroadcastReceiver() {
          override fun onReceive(ctx: Context?, intent: Intent?) {
            if (intent?.action != TelephonyManager.ACTION_PHONE_STATE_CHANGED) return
            if (!readTelephonyMirrorEnabled(appContext)) return
            val stateStr = intent.getStringExtra(TelephonyManager.EXTRA_STATE).orEmpty()
            val mapped =
                when (stateStr) {
                  TelephonyManager.EXTRA_STATE_RINGING -> "ringing"
                  TelephonyManager.EXTRA_STATE_OFFHOOK -> "offhook"
                  TelephonyManager.EXTRA_STATE_IDLE -> "idle"
                  else -> return
                }
            @Suppress("DEPRECATION")
            val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER).orEmpty()
            emitCallState(mapped, number)
          }
        }
    runCatching {
      appContext.registerReceiver(
          receiver, IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED))
      phoneStateReceiver = receiver
    }

    val tm = appContext.getSystemService(TelephonyManager::class.java) ?: return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      val cb =
          object : TelephonyCallback(), TelephonyCallback.CallStateListener {
            override fun onCallStateChanged(state: Int) {
              if (!readTelephonyMirrorEnabled(appContext)) return
              emitCallState(mapCallStateInt(state), "")
            }
          }
      runCatching {
        tm.registerTelephonyCallback(appContext.mainExecutor, cb)
        telephonyCallback = cb
      }
    } else {
      @Suppress("DEPRECATION")
      val listener =
          object : PhoneStateListener() {
            @Deprecated("Deprecated in Java")
            override fun onCallStateChanged(state: Int, phoneNumber: String?) {
              if (!readTelephonyMirrorEnabled(appContext)) return
              emitCallState(mapCallStateInt(state), phoneNumber.orEmpty())
            }
          }
      @Suppress("DEPRECATION")
      runCatching {
        tm.listen(listener, PhoneStateListener.LISTEN_CALL_STATE)
        legacyListener = listener
      }
    }
  }

  private fun mapCallStateInt(state: Int): String =
      when (state) {
        TelephonyManager.CALL_STATE_RINGING -> "ringing"
        TelephonyManager.CALL_STATE_OFFHOOK -> "offhook"
        else -> "idle"
      }

  private fun emitCallState(state: String, rawNumber: String) {
    if (!CommsPolicy.isValidCallState(state)) return
    val number = rawNumber.trim()
    val effectiveNumber =
        when {
          state == "idle" -> ""
          number.isNotEmpty() -> number
          else -> lastCallNumber
        }
    if (state == lastCallState && effectiveNumber == lastCallNumber) return
    lastCallState = state
    lastCallNumber = effectiveNumber

    val callerName =
        if (effectiveNumber.isNotEmpty() && state != "idle") {
          ContactsLookup.resolveName(appContext, effectiveNumber).orEmpty()
        } else {
          ""
        }
    val payload =
        JSONObject().put("state", state).apply {
          if (effectiveNumber.isNotEmpty()) put("number", effectiveNumber)
          if (callerName.isNotEmpty()) put("name", callerName)
        }
    CommsEventBus.emitEvent("telephony.state", payload, logContext = "telephony:$state")
  }

  private fun registerSmsReceiver() {
    val hasReceiveSms =
        ContextCompat.checkSelfPermission(appContext, Manifest.permission.RECEIVE_SMS) ==
            PackageManager.PERMISSION_GRANTED
    if (!hasReceiveSms) return

    val receiver =
        object : BroadcastReceiver() {
          override fun onReceive(ctx: Context?, intent: Intent?) {
            if (intent?.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
            if (!readSmsMirrorEnabled(appContext)) return
            val msgs = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
            if (msgs.isEmpty()) return
            val sender = msgs.firstOrNull()?.displayOriginatingAddress.orEmpty().trim()
            val body = msgs.joinToString("") { it.displayMessageBody.orEmpty() }
            val timestampMs = msgs.firstOrNull()?.timestampMillis ?: System.currentTimeMillis()
            val contactName = ContactsLookup.resolveName(appContext, sender).orEmpty()
            val payload =
                JSONObject()
                    .put("address", sender)
                    .put("from", sender)
                    .put("contact_name", contactName)
                    .put("body", CommsPolicy.clipField(body, CommsPolicy.MAX_SMS_TEXT_CHARS))
                    .put("at", Instant.ofEpochMilli(timestampMs).toString())
            CommsEventBus.emitEvent("sms.received", payload, logContext = "sms.received")
          }
        }
    runCatching {
      appContext.registerReceiver(receiver, IntentFilter(Telephony.Sms.Intents.SMS_RECEIVED_ACTION))
      smsReceiver = receiver
    }
  }
}
