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

package dev.vitruvian.remote.mirror

import android.app.ActivityOptions
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.net.LocalServerSocket
import android.net.LocalSocket
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Parcel
import android.util.Log
import android.view.DragEvent
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import dev.vitruvian.remote.R
import java.io.IOException
import java.io.OutputStream
import kotlin.concurrent.thread

/**
 * The phone half of dragging files out of the mirror (docs/phone-mirror.md, "Dragging files out of
 * the phone").
 *
 * The Mac starts it over ADB for a mirror session's hidden screen. It puts four transparent drop
 * strips along that screen's edges, tells the Mac when an Android drag starts and ends there, and
 * when the Mac drops a handed-off drag on a strip, passes the drop to [MirrorDropActivity], which
 * reads the items and streams them back through [send].
 *
 * Its socket answers only ADB's shell user (or root), so only a computer already allowed to debug
 * the phone can reach it. The service itself can only be started by the shell or the system: the
 * manifest guards it with DUMP, which apps cannot hold.
 */
public class MirrorBridgeService : Service() {
  private val main = Handler(Looper.getMainLooper())
  private var server: LocalServerSocket? = null
  private val clientLock = Any()
  private var client: LocalSocket? = null
  private var output: OutputStream? = null
  private var displayId: Int = -1
  private var windowManager: WindowManager? = null
  private val strips = mutableListOf<View>()
  private var dragLive = false
  private var displayListener: DisplayManager.DisplayListener? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (!startInForeground()) {
      stopSelf()
      return START_NOT_STICKY
    }
    current = this
    val id = intent?.getIntExtra(EXTRA_DISPLAY_ID, -1) ?: -1
    if (id >= 0 && id != displayId) {
      removeStrips()
      displayId = id
      addStrips(id)
      watchDisplay(id)
    }
    if (server == null) startServer()
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    current = null
    removeStrips()
    displayListener?.let {
      getSystemService(DisplayManager::class.java)?.unregisterDisplayListener(it)
    }
    runCatching { server?.close() }
    server = null
    synchronized(clientLock) {
      runCatching { client?.close() }
      client = null
      output = null
    }
    super.onDestroy()
  }

  // --- foreground -------------------------------------------------------

  private fun startInForeground(): Boolean {
    val manager = getSystemService(NotificationManager::class.java)
    manager?.createNotificationChannel(
        NotificationChannel(CHANNEL, "Phone mirroring", NotificationManager.IMPORTANCE_LOW).apply {
          description = "Shown while a Mac mirrors this phone."
        })
    val notification: Notification =
        NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("Mirroring to your Mac")
            .setContentText("Drag items out of the Mac's window to copy them there.")
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .build()
    val type =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
          ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
        } else {
          0
        }
    return try {
      ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, type)
      true
    } catch (e: RuntimeException) {
      Log.w(TAG, "could not start in the foreground", e)
      false
    }
  }

  // --- the socket -------------------------------------------------------

  private fun startServer() {
    val socket =
        try {
          LocalServerSocket(MirrorBridgeWire.SOCKET_NAME)
        } catch (e: IOException) {
          Log.w(TAG, "could not open the bridge socket", e)
          return
        }
    server = socket
    thread(name = "mirror-bridge-accept", isDaemon = true) {
      while (true) {
        val accepted = runCatching { socket.accept() }.getOrNull() ?: break
        val uid = runCatching { accepted.peerCredentials.uid }.getOrDefault(-1)
        if (!MirrorBridgeWire.isTrustedPeer(uid)) {
          Log.w(TAG, "refused a bridge connection from uid $uid")
          runCatching { accepted.close() }
          continue
        }
        serve(accepted)
      }
    }
  }

  private fun serve(socket: LocalSocket) {
    synchronized(clientLock) {
      runCatching { client?.close() }
      client = socket
      output = socket.outputStream
    }
    thread(name = "mirror-bridge-read", isDaemon = true) {
      val reader = socket.inputStream.bufferedReader()
      while (true) {
        val line = runCatching { reader.readLine() }.getOrNull() ?: break
        if (MirrorBridgeWire.typeOf(line) == "hello") send(MirrorBridgeWire.hello())
      }
      val wasCurrent =
          synchronized(clientLock) {
            if (client === socket) {
              client = null
              output = null
              true
            } else {
              false
            }
          }
      // The Mac's window closed: nothing is left to drag to.
      if (wasCurrent) main.post { stopSelf() }
    }
  }

  /** Whether the Mac's window is connected. */
  public val connected: Boolean
    get() = synchronized(clientLock) { output != null }

  /** The hidden screen this session's strips are on, or -1. */
  public val mirrorDisplayId: Int
    get() = displayId

  /** Sends bytes to the Mac, if one is connected. Safe from any thread. */
  public fun send(bytes: ByteArray): Boolean =
      synchronized(clientLock) {
        val out = output ?: return false
        try {
          out.write(bytes)
          out.flush()
          true
        } catch (e: IOException) {
          Log.w(TAG, "the Mac went away", e)
          false
        }
      }

  // --- the drop strips --------------------------------------------------

  private fun addStrips(id: Int) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
    val display = getSystemService(DisplayManager::class.java)?.getDisplay(id) ?: return
    val context: Context =
        createDisplayContext(display)
            .createWindowContext(WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, null)
    val wm = context.getSystemService(WindowManager::class.java) ?: return
    windowManager = wm
    val bounds = wm.currentWindowMetrics.bounds
    val thickness = (STRIP_DP * context.resources.displayMetrics.density).toInt().coerceAtLeast(8)
    for (rect in MirrorBridgeWire.strips(bounds.width(), bounds.height(), thickness)) {
      val view = View(context)
      view.setOnDragListener { _, event -> onDrag(event) }
      val params =
          WindowManager.LayoutParams(
                  rect[2],
                  rect[3],
                  WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                  IDLE_FLAGS,
                  PixelFormat.TRANSLUCENT,
              )
              .apply {
                gravity = Gravity.TOP or Gravity.START
                x = rect[0]
                y = rect[1]
                layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                title = "Vitruvian Remote drop strip"
              }
      try {
        wm.addView(view, params)
        strips += view
      } catch (e: RuntimeException) {
        // No overlay permission: the Mac grants it with appops at the start of a session.
        Log.w(TAG, "could not add a drop strip", e)
        return
      }
    }
  }

  private fun removeStrips() {
    val wm = windowManager
    for (view in strips) runCatching { wm?.removeView(view) }
    strips.clear()
    windowManager = null
    dragLive = false
  }

  /** Strips take touches (and so drops) only while a drag is live, so taps near the edge pass. */
  private fun setStripsTouchable(touchable: Boolean) {
    val wm = windowManager ?: return
    for (view in strips) {
      val params = view.layoutParams as? WindowManager.LayoutParams ?: continue
      params.flags = if (touchable) LIVE_FLAGS else IDLE_FLAGS
      runCatching { wm.updateViewLayout(view, params) }
    }
  }

  private fun watchDisplay(id: Int) {
    val dm = getSystemService(DisplayManager::class.java) ?: return
    displayListener?.let { dm.unregisterDisplayListener(it) }
    val listener =
        object : DisplayManager.DisplayListener {
          override fun onDisplayAdded(displayId: Int) {}

          override fun onDisplayChanged(displayId: Int) {}

          override fun onDisplayRemoved(displayId: Int) {
            if (displayId == id) stopSelf()
          }
        }
    dm.registerDisplayListener(listener, main)
    displayListener = listener
  }

  private fun onDrag(event: DragEvent): Boolean {
    when (event.action) {
      DragEvent.ACTION_DRAG_STARTED -> {
        // Every strip hears the start; tell the Mac once.
        if (!dragLive) {
          dragLive = true
          val description = event.clipDescription
          val mimes =
              (0 until (description?.mimeTypeCount ?: 0)).map { description!!.getMimeType(it) }
          send(MirrorBridgeWire.dragStarted(mimes, description?.label?.toString()))
          setStripsTouchable(true)
        }
        return true
      }
      DragEvent.ACTION_DROP -> {
        // The event is recycled once this returns; a parcel copy keeps its permission grant.
        MirrorDropActivity.pending = copyOf(event)
        val intent =
            Intent(this, MirrorDropActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
        val options = ActivityOptions.makeBasic().setLaunchDisplayId(displayId)
        runCatching { startActivity(intent, options.toBundle()) }
            .onFailure {
              Log.w(TAG, "could not open the drop reader", it)
              send(MirrorBridgeWire.error(null, "The phone could not read the dropped item."))
            }
        return true
      }
      DragEvent.ACTION_DRAG_ENDED -> {
        if (dragLive) {
          dragLive = false
          send(MirrorBridgeWire.dragEnded(event.result))
          setStripsTouchable(false)
        }
        return true
      }
      else -> return true
    }
  }

  private fun copyOf(event: DragEvent): DragEvent {
    val parcel = Parcel.obtain()
    return try {
      event.writeToParcel(parcel, 0)
      parcel.setDataPosition(0)
      DragEvent.CREATOR.createFromParcel(parcel)
    } finally {
      parcel.recycle()
    }
  }

  public companion object {
    private const val TAG = "MirrorBridge"
    public const val EXTRA_DISPLAY_ID: String = "display_id"
    private const val CHANNEL = "vitruvian-mirror"
    private const val NOTIFICATION_ID = 4711
    private const val STRIP_DP = 12f

    private const val IDLE_FLAGS =
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
    private const val LIVE_FLAGS =
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS

    /** The running bridge, for [MirrorDropActivity] to stream through. */
    @Volatile
    public var current: MirrorBridgeService? = null
      private set
  }
}
