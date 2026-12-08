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

package dev.vitruvian.remote.state

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

public class ContinuityPolicyTest {
  @Test
  public fun `sha256 matches FIPS 180-4 vectors`() {
    assertEquals(
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ContinuityPolicy.sha256Hex(""),
    )
    assertEquals(
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ContinuityPolicy.sha256Hex("abc"),
    )
  }

  @Test
  public fun `share URL validation allows only http and https`() {
    assertTrue(ContinuityPolicy.isShareableHttpUrl("https://vitruviansoftware.dev/docs"))
    assertTrue(ContinuityPolicy.isShareableHttpUrl("http://100.64.0.12:7411/pair"))
    assertFalse(ContinuityPolicy.isShareableHttpUrl(""))
    assertFalse(ContinuityPolicy.isShareableHttpUrl("file:///etc/passwd"))
    assertFalse(ContinuityPolicy.isShareableHttpUrl("javascript:alert(1)"))
    assertFalse(ContinuityPolicy.isShareableHttpUrl("https://user:pass@example.com"))
    assertFalse(ContinuityPolicy.isShareableHttpUrl("https://example.com/a b"))
    assertEquals(
        "https://example.com",
        ContinuityPolicy.extractShareUrl("  https://example.com  "),
    )
    assertNull(ContinuityPolicy.extractShareUrl("hello world"))
  }

  @Test
  public fun `download filename sanitization prevents traversal and hidden dotfiles`() {
    assertEquals("report.pdf", ContinuityPolicy.sanitizeDownloadFilename("../../evil/report.pdf"))
    assertEquals("_bashrc", ContinuityPolicy.sanitizeDownloadFilename(".bashrc"))
    assertEquals("shared_file", ContinuityPolicy.sanitizeDownloadFilename(".."))
    assertEquals("shared_file", ContinuityPolicy.sanitizeDownloadFilename("   "))
    assertEquals("a.txt", ContinuityPolicy.sanitizeDownloadFilename("dir\\a\u0000.txt"))
  }

  @Test
  public fun `clipboard echo suppressor prevents bounce loops`() {
    val sup = ClipboardEchoSuppressor()
    // Mac pushes "from-mac" -> phone accepts it, then foreground sync must NOT echo it back.
    assertTrue(sup.shouldAcceptFromMac("from-mac", ContinuityPolicy.sha256Hex("from-mac")))
    assertFalse(sup.shouldPushForeground("from-mac"))

    // User copies something new on phone -> foreground sync pushes it once.
    assertTrue(sup.shouldPushForeground("from-phone"))
    assertFalse(sup.shouldPushForeground("from-phone"))
    // If Mac echoes the same text back, phone ignores it.
    assertFalse(sup.shouldAcceptFromMac("from-phone"))
  }

  @Test
  public fun `telemetry change threshold ignores small battery jitter`() {
    val base =
        ContinuityPolicy.TelemetrySnapshot(
            batteryPercent = 80,
            charging = false,
            networkType = "wifi",
            signalLevel = 4,
        )
    assertTrue(ContinuityPolicy.shouldEmitTelemetry(null, base))
    assertFalse(ContinuityPolicy.shouldEmitTelemetry(base, base.copy(batteryPercent = 78)))
    assertTrue(ContinuityPolicy.shouldEmitTelemetry(base, base.copy(batteryPercent = 75)))
    assertTrue(ContinuityPolicy.shouldEmitTelemetry(base, base.copy(charging = true)))
    assertTrue(ContinuityPolicy.shouldEmitTelemetry(base, base.copy(networkType = "cellular")))
  }

  @Test
  public fun `resolveStagedSharePath accepts valid ids and rejects traversal or queries`() {
    assertEquals(
        "/v1/share/staged/abc_123-XYZ",
        ContinuityPolicy.resolveStagedSharePath("/v1/share/staged/abc_123-XYZ", ""),
    )
    assertEquals(
        "/v1/share/pending/share1",
        ContinuityPolicy.resolveStagedSharePath("/v1/share/pending/share1", ""),
    )
    assertEquals(
        "/v1/share/staged/share_42",
        ContinuityPolicy.resolveStagedSharePath("", "share_42"),
    )
    assertNull(ContinuityPolicy.resolveStagedSharePath("/v1/share/staged/../secrets", ""))
    assertNull(ContinuityPolicy.resolveStagedSharePath("/v1/share/staged/abc?token=x", ""))
    assertNull(ContinuityPolicy.resolveStagedSharePath("/v1/share/staged/abc#frag", ""))
    assertNull(ContinuityPolicy.resolveStagedSharePath("/v1/share/staged/abc/extra", ""))
    assertNull(ContinuityPolicy.resolveStagedSharePath("/v1/share/staged/", ""))
    assertNull(ContinuityPolicy.resolveStagedSharePath("", "ab"))
  }

  @Test
  public fun `validateImageBytes checks magic bytes and declared mime`() {
    val png = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00)
    val jpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte())
    val gif = "GIF89a...".toByteArray()
    val webp = "RIFF\u0000\u0000\u0000\u0000WEBP".toByteArray()

    assertEquals("image/png", ContinuityPolicy.validateImageBytes(null, png).getOrNull())
    assertEquals("image/png", ContinuityPolicy.validateImageBytes("image/png", png).getOrNull())
    assertEquals("image/jpeg", ContinuityPolicy.validateImageBytes("image/jpg", jpeg).getOrNull())
    assertTrue(ContinuityPolicy.validateImageBytes("image/jpeg", png).isFailure)
    assertTrue(
        ContinuityPolicy.validateImageBytes("image/gif", gif, allowGifWebp = false).isFailure)
    assertEquals(
        "image/gif",
        ContinuityPolicy.validateImageBytes("image/gif", gif, allowGifWebp = true).getOrNull())
    assertEquals(
        "image/webp",
        ContinuityPolicy.validateImageBytes("image/webp", webp, allowGifWebp = true).getOrNull())
    assertTrue(ContinuityPolicy.validateImageBytes(null, "plain".toByteArray()).isFailure)
  }

  @Test
  public fun `clipboard echo suppressor suppresses image bounce loops and enforces 10 MiB cap`() {
    val sup = ClipboardEchoSuppressor()
    val png = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x01)
    val sha = ContinuityPolicy.sha256Hex(png)
    assertTrue(sup.shouldAcceptFromMacBytes(png, sha))
    assertFalse(sup.shouldPushForegroundBytes(png))

    val jpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte(), 0x02)
    assertTrue(sup.shouldPushForegroundBytes(jpeg))
    assertFalse(sup.shouldPushForegroundBytes(jpeg))
    assertFalse(sup.shouldAcceptFromMacBytes(jpeg))

    val tooBig = ByteArray(ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES + 1)
    assertFalse(sup.shouldPushForegroundBytes(tooBig))
    assertFalse(sup.shouldAcceptFromMacBytes(tooBig))
  }
}
