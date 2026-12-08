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
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.ContactsContract
import android.util.Log
import androidx.core.content.ContextCompat
import dev.vitruvian.remote.state.AgentClient
import dev.vitruvian.remote.state.CommsPolicy
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/**
 * Process-wide dispatcher sending real-time Slice 2 Comms events (`notification.posted`,
 * `notification.removed`, `telephony.state`, `sms.received`) over `POST /v1/phone/events` while
 * [dev.vitruvian.remote.bridge.PhoneBridgeService] holds an open link.
 */
public object CommsEventBus {
  private const val LOG_TAG = "VitruvianComms"

  @Volatile private var activeClient: AgentClient? = null
  @Volatile private var activeScope: CoroutineScope? = null

  public fun attach(client: AgentClient, scope: CoroutineScope) {
    activeClient = client
    activeScope = scope
  }

  public fun detach() {
    activeClient = null
    activeScope = null
  }

  public fun isAttached(): Boolean = activeClient != null && activeScope != null

  /** Emits a single event to `macagent` if linked; never logs notification or SMS contents. */
  public fun emitEvent(type: String, payload: JSONObject, logContext: String = type) {
    val client = activeClient ?: return
    val scope = activeScope ?: return
    val event =
        JSONObject()
            .put("type", type)
            .put("timestamp", java.time.Instant.now().toString())
            .put("payload", payload)
    val batch = JSONArray().put(event)
    scope.launch {
      runCatching { client.pushPhoneEvents(batch) }
          .onFailure { err ->
            Log.d(LOG_TAG, "event drop ($logContext): ${err.javaClass.simpleName}")
          }
    }
  }

  /** Emits a batch of events (e.g. initial active notifications snapshot on link open). */
  public fun emitBatch(events: List<Pair<String, JSONObject>>) {
    if (events.isEmpty()) return
    val client = activeClient ?: return
    val scope = activeScope ?: return
    val now = java.time.Instant.now().toString()
    val batch = JSONArray()
    events.take(64).forEach { (type, payload) ->
      batch.put(JSONObject().put("type", type).put("timestamp", now).put("payload", payload))
    }
    scope.launch {
      runCatching { client.pushPhoneEvents(batch) }
          .onFailure { err -> Log.d(LOG_TAG, "batch drop: ${err.javaClass.simpleName}") }
    }
  }
}

/** Shared Contact display-name resolver for incoming calls and SMS threads. */
public object ContactsLookup {
  public fun resolveName(context: Context, rawNumber: String): String? {
    val number = rawNumber.trim()
    if (number.isEmpty()) return null
    val hasContacts =
        ContextCompat.checkSelfPermission(context, Manifest.permission.READ_CONTACTS) ==
            PackageManager.PERMISSION_GRANTED
    if (!hasContacts) return null
    val normalized = CommsPolicy.normalizePhoneNumber(number).ifEmpty { number }
    return runCatching {
          val uri =
              Uri.withAppendedPath(
                  ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(normalized))
          context.contentResolver
              .query(
                  uri,
                  arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME),
                  null,
                  null,
                  null,
              )
              ?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0)?.trim()?.ifBlank { null } else null
              }
        }
        .getOrNull()
  }
}
