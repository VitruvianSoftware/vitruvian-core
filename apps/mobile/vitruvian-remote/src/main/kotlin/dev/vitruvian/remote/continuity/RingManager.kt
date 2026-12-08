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

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.core.app.NotificationCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Coordinates the "Find My Phone" loud alarm ringtone, volume override, notification, and 60s
 * auto-stop timer. Thread-safe and safe across repeated start/stop calls.
 */
public object RingManager {
  private const val CHANNEL_ID = "vitruvian-ring"
  private const val CHANNEL_NAME = "Find my phone"
  private const val NOTIFICATION_ID = 7401
  private const val AUTO_STOP_DELAY_MS = 60_000L
  internal const val ACTION_STOP = "dev.vitruvian.remote.continuity.ACTION_STOP_RING"

  private val lock = Any()
  private val mainHandler = Handler(Looper.getMainLooper())
  private val _isRinging = MutableStateFlow(false)
  public val isRinging: StateFlow<Boolean> = _isRinging.asStateFlow()

  private var player: MediaPlayer? = null
  private var previousAlarmVolume: Int? = null
  private var autoStopRunnable: Runnable? = null

  /** Starts looping alarm audio and raises the Stop UI / notification. */
  public fun start(context: Context, reason: String = "Mac requested Find My Phone"): Boolean {
    val appContext = context.applicationContext
    synchronized(lock) {
      stopLocked(appContext)
      val startedAudio = startAlarmPlayerLocked(appContext)
      postNotification(appContext, reason)
      launchFullScreenUi(appContext, reason)
      _isRinging.value = true

      val stopTask = Runnable { stop(appContext) }
      autoStopRunnable = stopTask
      mainHandler.postDelayed(stopTask, AUTO_STOP_DELAY_MS)
      return startedAudio
    }
  }

  /** Stops any active alarm audio, restores previous alarm volume, and cancels notifications. */
  public fun stop(context: Context) {
    val appContext = context.applicationContext
    synchronized(lock) { stopLocked(appContext) }
  }

  private fun stopLocked(appContext: Context) {
    autoStopRunnable?.let { mainHandler.removeCallbacks(it) }
    autoStopRunnable = null

    runCatching {
      player?.apply {
        if (isPlaying) stop()
        release()
      }
    }
    player = null

    previousAlarmVolume?.let { savedVolume ->
      runCatching {
        val audio = appContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
        if (audio != null && !audio.isVolumeFixed) {
          audio.setStreamVolume(AudioManager.STREAM_ALARM, savedVolume, 0)
        }
      }
    }
    previousAlarmVolume = null

    val manager = appContext.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
    manager?.cancel(NOTIFICATION_ID)
    _isRinging.value = false
  }

  private fun startAlarmPlayerLocked(appContext: Context): Boolean {
    val audio = appContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
    if (audio != null && !audio.isVolumeFixed) {
      runCatching {
        previousAlarmVolume = audio.getStreamVolume(AudioManager.STREAM_ALARM)
        val maxVol = audio.getStreamMaxVolume(AudioManager.STREAM_ALARM)
        // Override silent/low alarm volume briefly while ringing so a lost phone is audible.
        audio.setStreamVolume(AudioManager.STREAM_ALARM, maxVol, 0)
      }
    }

    val uri = resolveAlarmUri() ?: return false
    return runCatching {
          val mediaPlayer = MediaPlayer()
          mediaPlayer.setAudioAttributes(
              AudioAttributes.Builder()
                  .setUsage(AudioAttributes.USAGE_ALARM)
                  .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                  .build())
          mediaPlayer.setDataSource(appContext, uri)
          mediaPlayer.isLooping = true
          mediaPlayer.prepare()
          mediaPlayer.start()
          player = mediaPlayer
          true
        }
        .getOrElse {
          previousAlarmVolume = null
          false
        }
  }

  private fun resolveAlarmUri(): Uri? =
      RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
          ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
          ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)

  private fun postNotification(appContext: Context, reason: String) {
    val manager =
        appContext.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
        manager.getNotificationChannel(CHANNEL_ID) == null) {
      val channel =
          NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_HIGH).apply {
            description = "Loud alert triggered from your paired Mac to help locate this phone."
            setSound(null, null)
            enableVibration(true)
          }
      manager.createNotificationChannel(channel)
    }

    val openIntent =
        Intent(appContext, RingActivity::class.java).apply {
          flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
          putExtra(RingActivity.EXTRA_REASON, reason)
        }
    val openPending =
        PendingIntent.getActivity(
            appContext,
            1,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    val stopIntent = Intent(appContext, RingStopReceiver::class.java).apply { action = ACTION_STOP }
    val stopPending =
        PendingIntent.getBroadcast(
            appContext,
            2,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    val notification =
        NotificationCompat.Builder(appContext, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle("Finding this phone")
            .setContentText(reason)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setOngoing(true)
            .setAutoCancel(false)
            .setContentIntent(openPending)
            .setFullScreenIntent(openPending, true)
            .addAction(0, "Stop ringing", stopPending)
            .build()

    runCatching { manager.notify(NOTIFICATION_ID, notification) }
  }

  private fun launchFullScreenUi(appContext: Context, reason: String) {
    val intent =
        Intent(appContext, RingActivity::class.java).apply {
          flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
          putExtra(RingActivity.EXTRA_REASON, reason)
        }
    runCatching { appContext.startActivity(intent) }
  }
}

/** Receives the "Stop ringing" notification action and silences [RingManager]. */
public class RingStopReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == RingManager.ACTION_STOP) {
      RingManager.stop(context)
    }
  }
}
