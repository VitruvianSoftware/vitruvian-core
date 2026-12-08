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
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pure JVM tests for Slice 3 media, volume scaling, duration formatting, and presenter math. */
public class Slice3PolicyTest {

  @Test
  public fun streamScalingRoundTripsWithinBounds() {
    assertEquals(0, Slice3Policy.streamRawFromPercent(-10, 0, 15))
    assertEquals(15, Slice3Policy.streamRawFromPercent(150, 0, 15))
    assertEquals(8, Slice3Policy.streamRawFromPercent(50, 0, 15))
    assertEquals(53, Slice3Policy.streamPercentFromRaw(8, 0, 15))
    assertEquals(100, Slice3Policy.streamPercentFromRaw(20, 0, 15))
    assertEquals(0, Slice3Policy.streamPercentFromRaw(1, 1, 15))
    assertEquals(1, Slice3Policy.streamRawFromPercent(0, 1, 15))
  }

  @Test
  public fun durationFormattingAndProgressFraction() {
    assertEquals("0:00", Slice3Policy.formatMediaDurationMs(0L))
    assertEquals("0:00", Slice3Policy.formatMediaDurationMs(-500L))
    assertEquals("2:41", Slice3Policy.formatMediaDurationMs(161_000L))
    assertEquals("1:02:05", Slice3Policy.formatMediaDurationMs(3_725_000L))
    assertEquals(0f, Slice3Policy.mediaProgressFraction(500L, 0L), 0.0001f)
    assertEquals(0.5f, Slice3Policy.mediaProgressFraction(1000L, 2000L), 0.0001f)
    assertEquals(1f, Slice3Policy.mediaProgressFraction(5000L, 2000L), 0.0001f)
  }

  @Test
  public fun gyroDeadzoneAndClampingPreventDriftAndSpikes() {
    val (dx0, dy0) = Slice3Policy.gyroDeltaToPointerDelta(0.01f, -0.02f, 0.05f, 1.0f)
    assertEquals(0f, dx0, 0.0001f)
    assertEquals(0f, dy0, 0.0001f)

    // Turning right (negative Z) moves laser right (+dx); tilting up (positive X) moves laser up
    // (-dy).
    val (dx, dy) = Slice3Policy.gyroDeltaToPointerDelta(1.0f, -1.0f, 0.05f, 1.0f)
    assertTrue(dx > 0f)
    assertTrue(dy < 0f)

    // Extreme angular velocity is clamped per sample.
    val (dxMax, dyMax) = Slice3Policy.gyroDeltaToPointerDelta(-100f, -100f, 1.0f, 5.0f)
    assertEquals(Slice3Policy.MAX_GYRO_DELTA_PER_SAMPLE, dxMax, 0.0001f)
    assertEquals(Slice3Policy.MAX_GYRO_DELTA_PER_SAMPLE, dyMax, 0.0001f)
  }

  @Test
  public fun touchPadDeltaRespectsDimensionsAndSensitivity() {
    val (dx, dy) = Slice3Policy.touchPadToPointerDelta(100f, -50f, 400f, 200f, 1.0f)
    assertEquals(0.25f, dx, 0.0001f)
    assertEquals(-0.25f, dy, 0.0001f)

    val (badX, badY) = Slice3Policy.touchPadToPointerDelta(10f, 10f, 0f, 200f, 1.0f)
    assertEquals(0f, badX, 0.0001f)
    assertEquals(0f, badY, 0.0001f)
  }

  @Test
  public fun artworkScalingAndBoundsEnforceMaxDimAndSize() {
    assertEquals(192 to 108, Slice3Policy.computeArtworkScaledDimensions(1920, 1080))
    assertEquals(96 to 192, Slice3Policy.computeArtworkScaledDimensions(500, 1000))
    assertEquals(128 to 128, Slice3Policy.computeArtworkScaledDimensions(128, 128))
    assertEquals(0 to 0, Slice3Policy.computeArtworkScaledDimensions(0, 100))

    assertEquals("AAAA" to "image/png", Slice3Policy.sanitizeArtwork("AAAA", "image/png"))
    assertEquals("BBBB" to "image/jpeg", Slice3Policy.sanitizeArtwork(" BBBB ", "IMAGE/JPEG"))
    assertEquals(null to null, Slice3Policy.sanitizeArtwork("AAAA", "image/webp"))
    assertEquals(
        null to null,
        Slice3Policy.sanitizeArtwork(
            "A".repeat(Slice3Policy.MAX_MEDIA_ARTWORK_BASE64_LEN + 1), "image/png"))
  }
}
