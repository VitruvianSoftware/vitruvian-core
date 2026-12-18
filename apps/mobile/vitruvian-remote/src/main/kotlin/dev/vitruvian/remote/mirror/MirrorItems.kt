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

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log

/**
 * Reads items (content URIs or text) and streams them to the Mac over the mirror bridge: the
 * contents of a drop handed to the Mac, or of a share made inside the mirror
 * (docs/phone-mirror.md).
 */
internal object MirrorItems {
  /** One thing to send: a file behind [uri], or [text]. */
  data class Source(val uri: Uri?, val text: String?)

  /** Describes every item, then streams each file's bytes. Call off the main thread. */
  fun send(context: Context, bridge: MirrorBridgeService, sources: List<Source>, offer: Boolean) {
    val items = mutableListOf<MirrorBridgeWire.Item>()
    val uris = mutableMapOf<Int, Uri>()
    sources.forEachIndexed { i, source ->
      val uri = source.uri
      if (uri != null) {
        uris[i] = uri
        items += describe(context, i, uri)
      } else {
        items += MirrorBridgeWire.Item(index = i, kind = "text", text = source.text.orEmpty())
      }
    }
    bridge.send(if (offer) MirrorBridgeWire.offer(items) else MirrorBridgeWire.drop(items))
    for ((i, uri) in uris) stream(context, bridge, i, uri, offer)
  }

  private fun describe(context: Context, index: Int, uri: Uri): MirrorBridgeWire.Item {
    var name: String? = null
    var size: Long? = null
    runCatching {
      context.contentResolver
          .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)
          ?.use { c ->
            if (c.moveToFirst()) {
              val n = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
              if (n >= 0) name = c.getString(n)
              val s = c.getColumnIndex(OpenableColumns.SIZE)
              if (s >= 0 && !c.isNull(s)) size = c.getLong(s)
            }
          }
    }
    val mime = runCatching { context.contentResolver.getType(uri) }.getOrNull()
    return MirrorBridgeWire.Item(
        index = index,
        kind = "file",
        name = MirrorBridgeWire.safeName(name ?: uri.lastPathSegment, "Phone item"),
        mime = mime,
        size = size,
    )
  }

  private fun stream(
      context: Context,
      bridge: MirrorBridgeService,
      index: Int,
      uri: Uri,
      offer: Boolean
  ) {
    try {
      val input = context.contentResolver.openInputStream(uri) ?: error("no stream")
      input.use {
        val buffer = ByteArray(MirrorBridgeWire.CHUNK)
        while (true) {
          val n = it.read(buffer)
          if (n < 0) break
          if (n > 0 && !bridge.send(MirrorBridgeWire.chunk(index, buffer, n, offer))) return
        }
      }
      bridge.send(MirrorBridgeWire.end(index, offer))
    } catch (e: Exception) {
      Log.w("MirrorItems", "could not read item $index", e)
      bridge.send(
          MirrorBridgeWire.error(
              index, "The phone could not read it (${e.javaClass.simpleName}).", offer))
    }
  }
}
