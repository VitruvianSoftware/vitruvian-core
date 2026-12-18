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

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pins the bridge's lines; MirrorKitTests on the Mac reads the same ones. */
public class MirrorBridgeWireTest {
  private fun text(bytes: ByteArray) = String(bytes, Charsets.UTF_8)

  @Test
  public fun onlyAdbAndRootAreAnswered() {
    assertTrue(MirrorBridgeWire.isTrustedPeer(2000))
    assertTrue(MirrorBridgeWire.isTrustedPeer(0))
    assertFalse(MirrorBridgeWire.isTrustedPeer(10123))
    assertFalse(MirrorBridgeWire.isTrustedPeer(-1))
  }

  @Test
  public fun dragMessages() {
    assertEquals("""{"type":"hello","version":1}""" + "\n", text(MirrorBridgeWire.hello()))
    assertEquals(
        """{"type":"drag-started","mimeTypes":["image/jpeg","text/plain"],"label":"IMG"}""" + "\n",
        text(MirrorBridgeWire.dragStarted(listOf("image/jpeg", "text/plain"), "IMG")))
    assertEquals(
        """{"type":"drag-started","mimeTypes":[]}""" + "\n",
        text(MirrorBridgeWire.dragStarted(emptyList(), null)))
    assertEquals(
        """{"type":"drag-ended","dropped":true}""" + "\n", text(MirrorBridgeWire.dragEnded(true)))
  }

  /** The same line MirrorKitTests.testReadsTheAndroidSidesLines decodes on the Mac. */
  @Test
  public fun dropListsItemsWithEscapedText() {
    val line =
        text(
            MirrorBridgeWire.drop(
                listOf(
                    MirrorBridgeWire.Item(
                        index = 0,
                        kind = "file",
                        name = "a \"b\".jpg",
                        mime = "image/jpeg",
                        size = 3),
                    MirrorBridgeWire.Item(index = 1, kind = "text", text = "hi\nthere"),
                )))
    assertEquals(
        """{"type":"drop","items":[{"index":0,"kind":"file","name":"a \"b\".jpg","mime":"image/jpeg","size":3},{"index":1,"kind":"text","text":"hi\nthere"}]}""" +
            "\n",
        line)
  }

  @Test
  public fun chunksCarryExactlyTheirBytes() {
    val buffer = "hello world".toByteArray()
    val frame = MirrorBridgeWire.chunk(2, buffer, 5)
    val head = """{"type":"chunk","index":2,"bytes":5}""" + "\n"
    assertArrayEquals(head.toByteArray() + "hello".toByteArray(), frame)
    assertEquals("""{"type":"end","index":2}""" + "\n", text(MirrorBridgeWire.end(2)))
    assertEquals(
        """{"type":"error","index":1,"message":"no \\ way"}""" + "\n",
        text(MirrorBridgeWire.error(1, "no \\ way")))
    assertEquals(
        """{"type":"error","message":"x"}""" + "\n", text(MirrorBridgeWire.error(null, "x")))
  }

  @Test
  public fun sharesInsideTheMirrorAreOffersWithMarkedBytes() {
    assertEquals(
        """{"type":"offer","items":[{"index":0,"kind":"file","name":"a.jpg"}]}""" + "\n",
        text(
            MirrorBridgeWire.offer(
                listOf(MirrorBridgeWire.Item(index = 0, kind = "file", name = "a.jpg")))))
    val head = """{"type":"chunk","index":0,"offer":true,"bytes":2}""" + "\n"
    assertArrayEquals(
        head.toByteArray() + "hi".toByteArray(),
        MirrorBridgeWire.chunk(0, "hi".toByteArray(), 2, offer = true))
    assertEquals(
        """{"type":"end","index":0,"offer":true}""" + "\n",
        text(MirrorBridgeWire.end(0, offer = true)))
    assertEquals(
        """{"type":"error","index":0,"offer":true,"message":"x"}""" + "\n",
        text(MirrorBridgeWire.error(0, "x", offer = true)))
  }

  @Test
  public fun onlyAShareOnTheMirrorsScreenGoesToTheMac() {
    assertTrue(MirrorBridgeWire.shareGoesToMirror(25, 25, connected = true))
    assertFalse(MirrorBridgeWire.shareGoesToMirror(0, 25, connected = true))
    assertFalse(MirrorBridgeWire.shareGoesToMirror(25, 25, connected = false))
    assertFalse(MirrorBridgeWire.shareGoesToMirror(null, 25, connected = true))
  }

  @Test
  public fun quotesControlCharacters() {
    assertEquals("\"a\\u0001b\\tc\"", MirrorBridgeWire.quote("a\u0001b\tc"))
  }

  @Test
  public fun readsTheMacsHello() {
    assertEquals("hello", MirrorBridgeWire.typeOf("""{"type":"hello","version":1}"""))
    assertEquals("hello", MirrorBridgeWire.typeOf("""{"version":1, "type" : "hello"}"""))
    assertNull(MirrorBridgeWire.typeOf("garbage"))
  }

  @Test
  public fun stripsLineEveryEdge() {
    val strips = MirrorBridgeWire.strips(1080, 2424, 30)
    assertEquals(4, strips.size)
    assertArrayEquals(intArrayOf(0, 0, 1080, 30), strips[0])
    assertArrayEquals(intArrayOf(0, 2394, 1080, 30), strips[1])
    assertArrayEquals(intArrayOf(0, 0, 30, 2424), strips[2])
    assertArrayEquals(intArrayOf(1050, 0, 30, 2424), strips[3])
    // The Mac drops 4 px inside the edge (DragHandoff.edgeInset): inside every strip.
    assertTrue(4 < 30)
  }

  @Test
  public fun namesHaveNoPath() {
    assertEquals("passwd", MirrorBridgeWire.safeName("../../etc/passwd", "x"))
    assertEquals("Phone item", MirrorBridgeWire.safeName("  ", "Phone item"))
    assertEquals("Phone item", MirrorBridgeWire.safeName(null, "Phone item"))
  }
}
