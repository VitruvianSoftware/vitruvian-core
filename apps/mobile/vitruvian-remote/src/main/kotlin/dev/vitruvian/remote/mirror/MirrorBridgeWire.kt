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

/**
 * The mirror bridge's wire format and the pure decisions around it (docs/phone-mirror.md, "Dragging
 * files out of the phone"). No Android imports, so the JVM test pins it.
 *
 * One JSON object per line; a message with `bytes` is followed by exactly that many raw bytes. Must
 * match `MirrorBridgeWire.swift` on the Mac.
 */
public object MirrorBridgeWire {
  /** The socket, in the abstract namespace; the Mac reaches it with `adb forward`. */
  public const val SOCKET_NAME: String = "vitruvian_remote_mirror"
  public const val VERSION: Int = 1
  /** The largest payload sent at once; the Mac refuses more. */
  public const val CHUNK: Int = 256 * 1024

  /** ADB's shell user and root: the only peers the bridge answers. */
  public fun isTrustedPeer(uid: Int): Boolean = uid == 2000 || uid == 0

  public fun hello(): ByteArray = line("""{"type":"hello","version":$VERSION}""")

  public fun dragStarted(mimeTypes: List<String>, label: String?): ByteArray =
      line(
          buildString {
            append("""{"type":"drag-started","mimeTypes":[""")
            append(mimeTypes.joinToString(",") { quote(it) })
            append("]")
            if (label != null) append(""","label":""").append(quote(label))
            append("}")
          })

  public fun dragEnded(dropped: Boolean): ByteArray =
      line("""{"type":"drag-ended","dropped":$dropped}""")

  /** One dropped item: a file whose bytes follow, or text. */
  public data class Item(
      val index: Int,
      val kind: String,
      val name: String? = null,
      val mime: String? = null,
      val size: Long? = null,
      val text: String? = null,
  )

  public fun drop(items: List<Item>): ByteArray = itemsMessage("drop", items)

  /** Items shared to the Mac from inside the mirror, for the window's shelf. */
  public fun offer(items: List<Item>): ByteArray = itemsMessage("offer", items)

  private fun itemsMessage(type: String, items: List<Item>): ByteArray =
      line(
          buildString {
            append("""{"type":"$type","items":[""")
            append(
                items.joinToString(",") { item ->
                  buildString {
                    append("""{"index":${item.index},"kind":""").append(quote(item.kind))
                    item.name?.let { append(""","name":""").append(quote(it)) }
                    item.mime?.let { append(""","mime":""").append(quote(it)) }
                    item.size?.let { append(""","size":$it""") }
                    item.text?.let { append(""","text":""").append(quote(it)) }
                    append("}")
                  }
                })
            append("]}")
          })

  /**
   * A piece of item [index]'s bytes: the header line, then the bytes. [offer] marks the bytes of a
   * shared item rather than a dropped one.
   */
  public fun chunk(
      index: Int,
      bytes: ByteArray,
      length: Int = bytes.size,
      offer: Boolean = false
  ): ByteArray {
    val head = """{"type":"chunk","index":$index,${offerField(offer)}"bytes":$length}""" + "\n"
    val headBytes = head.toByteArray(Charsets.UTF_8)
    return headBytes + bytes.copyOf(length)
  }

  public fun end(index: Int, offer: Boolean = false): ByteArray {
    val flag = if (offer) ",\"offer\":true" else ""
    return line("""{"type":"end","index":$index$flag}""")
  }

  public fun error(index: Int?, message: String, offer: Boolean = false): ByteArray =
      line(
          buildString {
            append("""{"type":"error",""")
            if (index != null) append("\"index\":$index,")
            if (offer) append("\"offer\":true,")
            append("\"message\":").append(quote(message)).append("}")
          })

  private fun offerField(offer: Boolean): String = if (offer) "\"offer\":true," else ""

  /**
   * Whether a share should go to the Mac's mirror window: it was made on the mirror's hidden
   * screen, while the Mac's window is connected.
   */
  public fun shareGoesToMirror(
      shareDisplayId: Int?,
      mirrorDisplayId: Int?,
      connected: Boolean
  ): Boolean = connected && shareDisplayId != null && shareDisplayId == mirrorDisplayId

  /** The type of a line the Mac sent (it sends only `hello`), or null. */
  public fun typeOf(line: String): String? =
      Regex(""""type"\s*:\s*"([a-z-]+)"""").find(line)?.groupValues?.get(1)

  /**
   * The drop strips: four rectangles along the hidden screen's edges, `thickness` pixels deep, as
   * (left, top, width, height). The Mac drops a handed-off drag a few pixels inside the edge, so
   * every edge needs one.
   */
  public fun strips(width: Int, height: Int, thickness: Int): List<IntArray> =
      listOf(
          intArrayOf(0, 0, width, thickness),
          intArrayOf(0, height - thickness, width, thickness),
          intArrayOf(0, 0, thickness, height),
          intArrayOf(width - thickness, 0, thickness, height),
      )

  /** A file name safe to hand on: no path, never empty. */
  public fun safeName(raw: String?, fallback: String): String {
    val name = raw.orEmpty().substringAfterLast('/').trim()
    return name.ifEmpty { fallback }
  }

  private fun line(json: String): ByteArray = (json + "\n").toByteArray(Charsets.UTF_8)

  /** A JSON string literal. */
  public fun quote(s: String): String = buildString {
    append('"')
    for (c in s) {
      when (c) {
        '"' -> append("\\\"")
        '\\' -> append("\\\\")
        '\n' -> append("\\n")
        '\r' -> append("\\r")
        '\t' -> append("\\t")
        '\b' -> append("\\b")
        '\u000C' -> append("\\f")
        else ->
            if (c < ' ' || c == ' ' || c == ' ') {
              append(String.format("\\u%04x", c.code))
            } else {
              append(c)
            }
      }
    }
    append('"')
  }
}
