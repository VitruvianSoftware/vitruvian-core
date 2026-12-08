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

import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Pure JVM-testable rules for Slice 3 (Media, Presenter, Volume, Keep Awake, Lock): stream scaling,
 * media duration formatting, presenter touch/gyro pointer deltas, and inhibit TTL bounds.
 */
public object Slice3Policy {
  public const val MAX_INHIBIT_TTL_SECONDS: Int = 28_800
  public const val DEFAULT_INHIBIT_TTL_SECONDS: Int = 3_600
  public const val GYRO_DEADZONE_RAD_PER_SEC: Float = 0.03f
  public const val MAX_GYRO_DELTA_PER_SAMPLE: Float = 0.25f

  public const val MAX_MEDIA_ARTWORK_DIM_PX: Int = 192
  public const val MAX_MEDIA_ARTWORK_RAW_BYTES: Int = 96 * 1024
  public const val MAX_MEDIA_ARTWORK_BASE64_LEN: Int = 128 * 1024

  public val VALID_ARTWORK_MIMES: Set<String> = setOf("image/png", "image/jpeg")

  /** Computes aspect-preserving target dimensions bounded by [maxDim] on the longest side. */
  public fun computeArtworkScaledDimensions(
      width: Int,
      height: Int,
      maxDim: Int = MAX_MEDIA_ARTWORK_DIM_PX,
  ): Pair<Int, Int> {
    if (width <= 0 || height <= 0 || maxDim <= 0) return 0 to 0
    val longest = maxOf(width, height)
    if (longest <= maxDim) return width to height
    val scale = maxDim.toDouble() / longest.toDouble()
    val w = (width * scale).roundToInt().coerceAtLeast(1)
    val h = (height * scale).roundToInt().coerceAtLeast(1)
    return w to h
  }

  public fun isValidArtworkMime(mime: String?): Boolean =
      mime?.trim()?.lowercase() in VALID_ARTWORK_MIMES

  public fun sanitizeArtwork(base64: String?, mime: String?): Pair<String?, String?> {
    val cleanB64 = base64?.trim()?.takeIf { it.isNotEmpty() } ?: return null to null
    if (cleanB64.length > MAX_MEDIA_ARTWORK_BASE64_LEN) return null to null
    val cleanMime =
        mime?.trim()?.lowercase()?.takeIf { isValidArtworkMime(it) } ?: return null to null
    return cleanB64 to cleanMime
  }

  public val VALID_VOLUME_STREAMS: Set<String> =
      setOf("music", "ring", "notification", "alarm", "voice_call")

  public val VALID_MEDIA_ACTIONS: Set<String> =
      setOf("play", "pause", "play_pause", "next", "prev", "stop", "seek")

  public val VALID_PRESENTER_ACTIONS: Set<String> =
      setOf("pointer_move", "pointer_hide", "next", "prev", "blank", "start", "stop")

  public fun clampVolumePercent(percent: Int): Int = percent.coerceIn(0, 100)

  public fun streamRawFromPercent(percent: Int, minRaw: Int, maxRaw: Int): Int {
    if (maxRaw <= minRaw) return minRaw
    val clamped = clampVolumePercent(percent)
    return (minRaw + (clamped / 100.0) * (maxRaw - minRaw)).roundToInt().coerceIn(minRaw, maxRaw)
  }

  public fun streamPercentFromRaw(raw: Int, minRaw: Int, maxRaw: Int): Int {
    if (maxRaw <= minRaw) return 0
    val clamped = raw.coerceIn(minRaw, maxRaw)
    return (((clamped - minRaw).toDouble() / (maxRaw - minRaw).toDouble()) * 100.0)
        .roundToInt()
        .coerceIn(0, 100)
  }

  public fun formatMediaDurationMs(ms: Long): String {
    if (ms <= 0L) return "0:00"
    val totalSeconds = ms / 1000L
    val hours = totalSeconds / 3600L
    val minutes = (totalSeconds % 3600L) / 60L
    val seconds = totalSeconds % 60L
    return if (hours > 0L) {
      "%d:%02d:%02d".format(hours, minutes, seconds)
    } else {
      "%d:%02d".format(minutes, seconds)
    }
  }

  public fun mediaProgressFraction(positionMs: Long, durationMs: Long): Float {
    if (durationMs <= 0L) return 0f
    return (positionMs.toFloat() / durationMs.toFloat()).coerceIn(0f, 1f)
  }

  /**
   * Converts gyroscope angular velocity (rad/s around X pitch and Z yaw) over [dtSec] into
   * normalized `[0..1]` presenter pointer deltas `(dx, dy)`.
   */
  public fun gyroDeltaToPointerDelta(
      gyroXRadPerSec: Float,
      gyroZRadPerSec: Float,
      dtSec: Float,
      sensitivity: Float,
  ): Pair<Float, Float> {
    if (dtSec <= 0f || !dtSec.isFinite() || !sensitivity.isFinite()) return 0f to 0f
    val clampedDt = dtSec.coerceIn(0f, 0.25f)
    val clampedSens = sensitivity.coerceIn(0.25f, 3.0f)
    val yaw = if (abs(gyroZRadPerSec) < GYRO_DEADZONE_RAD_PER_SEC) 0f else gyroZRadPerSec
    val pitch = if (abs(gyroXRadPerSec) < GYRO_DEADZONE_RAD_PER_SEC) 0f else gyroXRadPerSec
    // Turning right yields negative Z angular velocity on standard Android portrait sensors;
    // tilting up yields positive X angular velocity (up decreases screen Y).
    val scale = 0.65f * clampedSens * clampedDt
    val dx = (-yaw * scale).coerceIn(-MAX_GYRO_DELTA_PER_SAMPLE, MAX_GYRO_DELTA_PER_SAMPLE)
    val dy = (-pitch * scale).coerceIn(-MAX_GYRO_DELTA_PER_SAMPLE, MAX_GYRO_DELTA_PER_SAMPLE)
    return dx to dy
  }

  /** Converts a touch drag delta in pixels on a presenter pad into normalized `[0..1]` deltas. */
  public fun touchPadToPointerDelta(
      dxPx: Float,
      dyPx: Float,
      widthPx: Float,
      heightPx: Float,
      sensitivity: Float,
  ): Pair<Float, Float> {
    if (widthPx <= 0f || heightPx <= 0f || !sensitivity.isFinite()) return 0f to 0f
    val s = sensitivity.coerceIn(0.25f, 3.0f)
    return ((dxPx / widthPx) * s) to ((dyPx / heightPx) * s)
  }
}
