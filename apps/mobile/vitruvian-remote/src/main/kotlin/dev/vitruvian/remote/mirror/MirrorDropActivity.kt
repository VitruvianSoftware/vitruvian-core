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

import android.app.Activity
import android.os.Bundle
import android.view.DragEvent
import kotlin.concurrent.thread

/**
 * Reads what a handed-off drag dropped on a [MirrorBridgeService] strip and streams it to the Mac
 * (docs/phone-mirror.md, step 4).
 *
 * Android grants a drop's content only to an activity, through
 * [Activity.requestDragAndDropPermissions], so the strip hands the drop here. It has no UI of its
 * own, runs on the hidden screen, and finishes as soon as it has read the items. Not exported.
 */
public class MirrorDropActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val event = pending
    pending = null
    val bridge = MirrorBridgeService.current
    if (event == null || bridge == null) {
      finish()
      return
    }
    val permissions = runCatching { requestDragAndDropPermissions(event) }.getOrNull()
    val clip = event.clipData
    if (clip == null) {
      bridge.send(MirrorBridgeWire.error(null, "The drop carried nothing."))
      finish()
      return
    }
    val sources =
        (0 until clip.itemCount).map { i ->
          val item = clip.getItemAt(i)
          MirrorItems.Source(
              item.uri, if (item.uri == null) item.coerceToText(this)?.toString() else null)
        }
    thread(name = "mirror-drop-read") {
      try {
        MirrorItems.send(this, bridge, sources, offer = false)
      } finally {
        permissions?.release()
        runOnUiThread { finish() }
      }
    }
  }

  public companion object {
    /** The drop to read, set by the bridge just before it starts this activity. */
    @Volatile public var pending: DragEvent? = null
  }
}
