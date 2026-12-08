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

package dev.vitruvian.remote.media

import android.accessibilityservice.AccessibilityService
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Base64
import dev.vitruvian.remote.bridge.BridgeAccessibilityService
import dev.vitruvian.remote.bridge.BridgeNotificationListener
import dev.vitruvian.remote.bridge.BridgePermissions
import dev.vitruvian.remote.bridge.PhoneTool
import dev.vitruvian.remote.bridge.ToolResult
import dev.vitruvian.remote.bridge.tool
import dev.vitruvian.remote.comms.CommsEventBus
import dev.vitruvian.remote.state.Slice3Policy
import dev.vitruvian.remote.state.ToolTier
import java.io.ByteArrayOutputStream
import java.util.concurrent.CopyOnWriteArrayList
import org.json.JSONArray
import org.json.JSONObject

/**
 * Slice 3 Android Phone Bridge tools:
 * - `phone.media.state` (read)
 * - `phone.media.control` (act)
 * - `phone.volume.get` (read)
 * - `phone.volume.set` (act)
 * - `phone.lock` (act)
 */
public object PhoneMediaAndVolumeTools {

  public fun all(context: Context): List<PhoneTool> =
      listOf(
          mediaState(context),
          mediaControl(context),
          volumeGet(context),
          volumeSet(context),
          lockPhone(context),
      )

  // --- phone.media.state ------------------------------------------------

  private fun mediaState(context: Context): PhoneTool =
      tool(
          name = "phone.media.state",
          tier = ToolTier.Read,
          description =
              "Active media sessions playing or paused on this phone, with track metadata, " +
                  "position, duration, and whether seeking is supported.",
      ) {
        requireNotificationAccess(context) ?: ToolResult(buildMediaStateJson(context).toString())
      }

  // --- phone.media.control ----------------------------------------------

  private fun mediaControl(context: Context): PhoneTool =
      tool(
          name = "phone.media.control",
          tier = ToolTier.Act,
          description =
              "Controls media playback on this phone (play, pause, play_pause, next, prev, stop, " +
                  "or seek to position_ms).",
          inputSchema =
              """
              {"type":"object","required":["action"],"properties":{
                "session_id":{"type":"string","description":"Optional target session_id from phone.media.state"},
                "action":{"type":"string","enum":["play","pause","play_pause","next","prev","stop","seek"]},
                "position_ms":{"type":"integer","description":"Target position in milliseconds when action is seek"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val action = args.optString("action").trim().lowercase()
        if (action !in Slice3Policy.VALID_MEDIA_ACTIONS) {
          return@tool ToolResult(
              "Unknown media action '$action'; expected play, pause, play_pause, next, prev, stop, or seek.",
              isError = true,
          )
        }
        if (action == "seek" && !args.has("position_ms")) {
          return@tool ToolResult("\"position_ms\" is required for seek.", isError = true)
        }
        val posMs = args.optLong("position_ms", 0L).coerceAtLeast(0L)
        requireNotificationAccess(context)
            ?: run {
              val controllers = activeControllers(context)
              if (controllers.isEmpty()) {
                return@run ToolResult("No active media sessions on the phone.", isError = true)
              }
              val requestedId = args.optString("session_id").trim()
              val target =
                  if (requestedId.isNotEmpty()) {
                    controllers.firstOrNull { sessionIdFor(it) == requestedId }
                        ?: return@run ToolResult(
                            "No media session matched '$requestedId'.", isError = true)
                  } else {
                    controllers.firstOrNull { isPlaying(it) } ?: controllers.first()
                  }
              val tc = target.transportControls
              val playingNow = isPlaying(target)
              when (action) {
                "play" -> tc.play()
                "pause" -> tc.pause()
                "play_pause" -> if (playingNow) tc.pause() else tc.play()
                "next" -> tc.skipToNext()
                "prev" -> tc.skipToPrevious()
                "stop" -> tc.stop()
                "seek" -> tc.seekTo(posMs)
              }
              ToolResult(buildMediaStateJson(context).toString())
            }
      }

  // --- phone.volume.get -------------------------------------------------

  private fun volumeGet(context: Context): PhoneTool =
      tool(
          name = "phone.volume.get",
          tier = ToolTier.Read,
          description =
              "Reads current Android audio stream volumes (music, ring, notification, alarm, " +
                  "voice_call) with percentage, raw steps, max, and mute state.",
      ) {
        ToolResult(buildVolumeStateJson(context).toString())
      }

  // --- phone.volume.set -------------------------------------------------

  private fun volumeSet(context: Context): PhoneTool =
      tool(
          name = "phone.volume.set",
          tier = ToolTier.Act,
          description =
              "Sets an Android audio stream's volume percentage (0-100) and/or mute state.",
          inputSchema =
              """
              {"type":"object","required":["stream"],"properties":{
                "stream":{"type":"string","enum":["music","ring","notification","alarm","voice_call"]},
                "percent":{"type":"integer","minimum":0,"maximum":100},
                "muted":{"type":"boolean"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val streamName = args.optString("stream").trim().lowercase()
        val spec =
            STREAM_SPECS.firstOrNull { it.wire == streamName }
                ?: return@tool ToolResult(
                    "Unknown stream '$streamName'; expected music, ring, notification, alarm, or voice_call.",
                    isError = true,
                )
        val hasPercent = args.has("percent") && !args.isNull("percent")
        val hasMuted = args.has("muted") && !args.isNull("muted")
        if (!hasPercent && !hasMuted) {
          return@tool ToolResult("Either \"percent\" or \"muted\" is required.", isError = true)
        }
        val audio =
            context.getSystemService(AudioManager::class.java)
                ?: return@tool ToolResult("AudioManager unavailable on this phone.", isError = true)

        if ((spec.androidStream == AudioManager.STREAM_RING ||
            spec.androidStream == AudioManager.STREAM_NOTIFICATION) &&
            hasMuted &&
            !args.optBoolean("muted")) {
          val nm = context.getSystemService(NotificationManager::class.java)
          if (nm != null &&
              nm.currentInterruptionFilter != NotificationManager.INTERRUPTION_FILTER_ALL &&
              !nm.isNotificationPolicyAccessGranted) {
            return@tool ToolResult(
                "Do Not Disturb is active; grant Do Not Disturb access in Settings to unmute $streamName.",
                isError = true,
            )
          }
        }

        return@tool runCatching {
              val minRaw =
                  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    runCatching { audio.getStreamMinVolume(spec.androidStream) }.getOrDefault(0)
                  } else {
                    0
                  }
              val maxRaw = audio.getStreamMaxVolume(spec.androidStream).coerceAtLeast(minRaw)
              if (hasPercent) {
                val targetRaw =
                    Slice3Policy.streamRawFromPercent(args.optInt("percent"), minRaw, maxRaw)
                audio.setStreamVolume(spec.androidStream, targetRaw, 0)
              }
              if (hasMuted) {
                val dir =
                    if (args.optBoolean("muted")) AudioManager.ADJUST_MUTE
                    else AudioManager.ADJUST_UNMUTE
                audio.adjustStreamVolume(spec.androidStream, dir, 0)
              }
              ToolResult(buildVolumeStateJson(context).toString())
            }
            .getOrElse { err ->
              val msg = err.message.orEmpty()
              if (err is SecurityException || msg.contains("Do Not Disturb", ignoreCase = true)) {
                ToolResult(
                    "Do Not Disturb blocked changing $streamName volume; grant Do Not Disturb access in Settings.",
                    isError = true,
                )
              } else {
                ToolResult("Could not set $streamName volume: $msg", isError = true)
              }
            }
      }

  // --- phone.lock -------------------------------------------------------

  private fun lockPhone(context: Context): PhoneTool =
      tool(
          name = "phone.lock",
          tier = ToolTier.Act,
          description = "Locks the phone screen immediately via Accessibility Service.",
      ) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
          return@tool ToolResult(
              "Locking the screen requires Android 9 (API 28) or newer.", isError = true)
        }
        if (!BridgeAccessibilityService.enabled(context)) {
          val row = BridgePermissions.byId(BridgePermissions.ACCESSIBILITY)
          return@tool ToolResult(
              row?.let { BridgePermissions.missing(it) }
                  ?: "Turn on Accessibility service: Settings → Accessibility → Vitruvian Remote → turn on.",
              isError = true,
          )
        }
        val service =
            BridgeAccessibilityService.instance
                ?: return@tool ToolResult(
                    "Accessibility service is on but Android has not connected it yet. Give it a few seconds.",
                    isError = true,
                )
        val ok =
            runCatching {
                  service.performGlobalAction(AccessibilityService.GLOBAL_ACTION_LOCK_SCREEN)
                }
                .getOrDefault(false)
        if (ok) {
          ToolResult(JSONObject().put("ok", true).put("locked", true).toString())
        } else {
          ToolResult("The phone refused to lock the screen.", isError = true)
        }
      }

  // --- Helpers ----------------------------------------------------------

  private fun requireNotificationAccess(context: Context): ToolResult? {
    if (!BridgeNotificationListener.enabled(context)) {
      val row = BridgePermissions.byId(BridgePermissions.NOTIFICATIONS)
      return ToolResult(
          row?.let { BridgePermissions.missing(it) }
              ?: "Turn on notification access: Settings → Notifications → Device & app notifications → Vitruvian Remote.",
          isError = true,
      )
    }
    return null
  }

  internal fun activeControllers(context: Context): List<MediaController> {
    val mgr = context.getSystemService(MediaSessionManager::class.java) ?: return emptyList()
    val component = ComponentName(context, BridgeNotificationListener::class.java)
    return runCatching { mgr.getActiveSessions(component) }.getOrDefault(emptyList())
  }

  internal fun buildMediaStateJson(context: Context): JSONObject {
    val controllers = activeControllers(context)
    val sessions = JSONArray()
    var activeId = ""
    for (ctrl in controllers) {
      val sid = sessionIdFor(ctrl)
      val playing = isPlaying(ctrl)
      if (activeId.isEmpty() || (playing && activeId == sessionIdFor(controllers.first()))) {
        if (playing) activeId = sid
      }
      val meta = ctrl.metadata
      val pb = ctrl.playbackState
      val title = meta?.getString(MediaMetadata.METADATA_KEY_TITLE).orEmpty()
      val artist = meta?.getString(MediaMetadata.METADATA_KEY_ARTIST).orEmpty()
      val album = meta?.getString(MediaMetadata.METADATA_KEY_ALBUM).orEmpty()
      val duration = (meta?.getLong(MediaMetadata.METADATA_KEY_DURATION) ?: 0L).coerceAtLeast(0L)
      val position = (pb?.position ?: 0L).coerceAtLeast(0L)
      val actions = pb?.actions ?: 0L
      val canSeek = (actions and PlaybackState.ACTION_SEEK_TO) != 0L
      val appName = appLabel(context, ctrl.packageName)
      val sessionObj =
          JSONObject()
              .put("session_id", sid)
              .put("package", ctrl.packageName)
              .put("app", appName)
              .put("playing", playing)
              .put("title", title)
              .put("artist", artist)
              .put("album", album)
              .put("duration_ms", duration)
              .put("position_ms", if (duration > 0L) position.coerceAtMost(duration) else position)
              .put("can_seek", canSeek)
      extractBoundedArtwork(meta)?.let { (b64, mime) ->
        sessionObj.put("artwork_base64", b64)
        sessionObj.put("artwork_mime", mime)
      }
      sessions.put(sessionObj)
    }
    if (activeId.isEmpty() && controllers.isNotEmpty()) {
      activeId = sessionIdFor(controllers.first())
    }
    return JSONObject()
        .put("available", controllers.isNotEmpty())
        .put("reason", if (controllers.isEmpty()) "no active media session" else "")
        .put("active_session_id", activeId)
        .put("sessions", sessions)
  }

  private fun buildVolumeStateJson(context: Context): JSONObject {
    val audio = context.getSystemService(AudioManager::class.java)
    val streams = JSONArray()
    if (audio != null) {
      for (spec in STREAM_SPECS) {
        val minRaw =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
              runCatching { audio.getStreamMinVolume(spec.androidStream) }.getOrDefault(0)
            } else {
              0
            }
        val maxRaw = audio.getStreamMaxVolume(spec.androidStream).coerceAtLeast(minRaw)
        val raw = audio.getStreamVolume(spec.androidStream)
        val muted = runCatching { audio.isStreamMute(spec.androidStream) }.getOrDefault(raw == 0)
        val percent = Slice3Policy.streamPercentFromRaw(raw, minRaw, maxRaw)
        streams.put(
            JSONObject()
                .put("stream", spec.wire)
                .put("label", spec.label)
                .put("percent", percent)
                .put("raw", raw)
                .put("max", maxRaw)
                .put("muted", muted))
      }
    }
    return JSONObject().put("streams", streams)
  }

  private fun extractBoundedArtwork(meta: MediaMetadata?): Pair<String, String>? {
    if (meta == null) return null
    val rawBitmap =
        meta.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
            ?: meta.getBitmap(MediaMetadata.METADATA_KEY_ART)
            ?: meta.getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)
            ?: return null
    val (targetW, targetH) =
        Slice3Policy.computeArtworkScaledDimensions(rawBitmap.width, rawBitmap.height)
    if (targetW <= 0 || targetH <= 0) return null
    val scaled =
        if (targetW != rawBitmap.width || targetH != rawBitmap.height) {
          Bitmap.createScaledBitmap(rawBitmap, targetW, targetH, true)
        } else {
          rawBitmap
        }
    return try {
      encodeScaledArtwork(scaled)
    } finally {
      if (scaled !== rawBitmap) {
        scaled.recycle()
      }
    }
  }

  private fun encodeScaledArtwork(bitmap: Bitmap): Pair<String, String>? {
    for (quality in intArrayOf(82, 65, 45)) {
      val out = ByteArrayOutputStream()
      if (bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)) {
        val bytes = out.toByteArray()
        if (bytes.isNotEmpty() && bytes.size <= Slice3Policy.MAX_MEDIA_ARTWORK_RAW_BYTES) {
          val b64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
          val (safeB64, safeMime) = Slice3Policy.sanitizeArtwork(b64, "image/jpeg")
          if (safeB64 != null && safeMime != null) {
            return safeB64 to safeMime
          }
        }
      }
    }
    return null
  }

  private fun sessionIdFor(ctrl: MediaController): String =
      "${ctrl.packageName}:${ctrl.sessionToken.hashCode()}"

  private fun isPlaying(ctrl: MediaController): Boolean =
      ctrl.playbackState?.state == PlaybackState.STATE_PLAYING

  private fun appLabel(context: Context, packageName: String): String =
      runCatching {
            val pm = context.packageManager
            pm.getApplicationLabel(pm.getApplicationInfo(packageName, 0)).toString()
          }
          .getOrDefault(packageName)

  private data class StreamSpec(val wire: String, val label: String, val androidStream: Int)

  private val STREAM_SPECS =
      listOf(
          StreamSpec("music", "Media", AudioManager.STREAM_MUSIC),
          StreamSpec("ring", "Ring", AudioManager.STREAM_RING),
          StreamSpec("notification", "Notifications", AudioManager.STREAM_NOTIFICATION),
          StreamSpec("alarm", "Alarm", AudioManager.STREAM_ALARM),
          StreamSpec("voice_call", "Call", AudioManager.STREAM_VOICE_CALL),
      )
}

/**
 * Watches `MediaSessionManager` active sessions and pushes `media.changed` events over
 * [CommsEventBus] while Phone Bridge is linked and Notification access is granted.
 */
public class PhoneMediaMonitor(private val context: Context) {
  private val handler = Handler(Looper.getMainLooper())
  private var sessionsListener: MediaSessionManager.OnActiveSessionsChangedListener? = null
  private val registeredCallbacks =
      CopyOnWriteArrayList<Pair<MediaController, MediaController.Callback>>()
  private var lastPayloadHash: Int = 0

  public fun start() {
    stop()
    val appCtx = context.applicationContext
    if (!BridgeNotificationListener.enabled(appCtx)) return
    val mgr = appCtx.getSystemService(MediaSessionManager::class.java) ?: return
    val component = ComponentName(appCtx, BridgeNotificationListener::class.java)
    val listener =
        MediaSessionManager.OnActiveSessionsChangedListener { controllers ->
          rebindCallbacks(appCtx, controllers.orEmpty())
          emitSnapshot(appCtx)
        }
    sessionsListener = listener
    runCatching {
      mgr.addOnActiveSessionsChangedListener(listener, component, handler)
      rebindCallbacks(appCtx, mgr.getActiveSessions(component))
      emitSnapshot(appCtx)
    }
  }

  public fun stop() {
    val appCtx = context.applicationContext
    sessionsListener?.let { listener ->
      val mgr = appCtx.getSystemService(MediaSessionManager::class.java)
      runCatching { mgr?.removeOnActiveSessionsChangedListener(listener) }
    }
    sessionsListener = null
    clearCallbacks()
    lastPayloadHash = 0
  }

  private fun clearCallbacks() {
    for ((ctrl, cb) in registeredCallbacks) {
      runCatching { ctrl.unregisterCallback(cb) }
    }
    registeredCallbacks.clear()
  }

  private fun rebindCallbacks(appCtx: Context, controllers: List<MediaController>) {
    clearCallbacks()
    for (ctrl in controllers) {
      val cb =
          object : MediaController.Callback() {
            override fun onPlaybackStateChanged(state: PlaybackState?) = emitSnapshot(appCtx)

            override fun onMetadataChanged(metadata: MediaMetadata?) = emitSnapshot(appCtx)
          }
      runCatching {
        ctrl.registerCallback(cb, handler)
        registeredCallbacks.add(ctrl to cb)
      }
    }
  }

  private fun emitSnapshot(appCtx: Context) {
    if (!CommsEventBus.isAttached()) return
    val payload = PhoneMediaAndVolumeTools.buildMediaStateJson(appCtx)
    val hash = payload.toString().hashCode()
    if (hash == lastPayloadHash) return
    lastPayloadHash = hash
    CommsEventBus.emitEvent("media.changed", payload, "media.changed")
  }
}
