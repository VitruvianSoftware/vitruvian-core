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

import java.security.MessageDigest
import kotlin.math.abs

/**
 * Pure JVM-testable rules for Slice 1 Core Daily Continuity: SHA-256 echo-loop suppression, strict
 * `http`/`https` share URL validation, safe download filename sanitization, and
 * battery/connectivity telemetry change thresholds.
 */
public object ContinuityPolicy {
  public const val MAX_SHARE_FILE_BYTES: Long = 256L * 1024L * 1024L
  public const val MAX_URL_BYTES: Int = 2048
  public const val MAX_CLIPBOARD_BYTES: Int = 64 * 1024
  public const val MAX_CLIPBOARD_IMAGE_BYTES: Int = 10 * 1024 * 1024
  public const val BATTERY_DELTA_THRESHOLD: Int = 5
  public const val RING_TIMEOUT_MS: Long = 60_000L

  /**
   * Validates raw image bytes against PNG/JPEG (or GIF/WebP when [allowGifWebp] is true) magic
   * headers and an optional declared MIME type, returning the canonical MIME string.
   */
  public fun validateImageBytes(
      mime: String?,
      bytes: ByteArray,
      allowGifWebp: Boolean = false,
  ): Result<String> {
    if (bytes.isEmpty()) return Result.failure(IllegalArgumentException("Image payload is empty."))
    val detected =
        when {
          bytes.size >= 8 &&
              bytes[0] == 0x89.toByte() &&
              bytes[1] == 'P'.code.toByte() &&
              bytes[2] == 'N'.code.toByte() &&
              bytes[3] == 'G'.code.toByte() &&
              bytes[4] == 0x0d.toByte() &&
              bytes[5] == 0x0a.toByte() &&
              bytes[6] == 0x1a.toByte() &&
              bytes[7] == 0x0a.toByte() -> "image/png"
          bytes.size >= 3 &&
              bytes[0] == 0xff.toByte() &&
              bytes[1] == 0xd8.toByte() &&
              bytes[2] == 0xff.toByte() -> "image/jpeg"
          allowGifWebp &&
              bytes.size >= 6 &&
              (bytes.sliceArray(0 until 6).contentEquals("GIF87a".toByteArray()) ||
                  bytes.sliceArray(0 until 6).contentEquals("GIF89a".toByteArray())) -> "image/gif"
          allowGifWebp &&
              bytes.size >= 12 &&
              bytes.sliceArray(0 until 4).contentEquals("RIFF".toByteArray()) &&
              bytes.sliceArray(8 until 12).contentEquals("WEBP".toByteArray()) -> "image/webp"
          else -> null
        }
            ?: return Result.failure(
                IllegalArgumentException(
                    if (allowGifWebp) "Image payload must be PNG, JPEG, GIF, or WebP."
                    else "Image payload must be PNG or JPEG."))
    val rawMime = mime?.trim()?.lowercase().orEmpty()
    if (rawMime.isNotEmpty()) {
      val normalized =
          when (rawMime) {
            "image/png" -> "image/png"
            "image/jpeg",
            "image/jpg" -> "image/jpeg"
            "image/gif" -> if (allowGifWebp) "image/gif" else null
            "image/webp" -> if (allowGifWebp) "image/webp" else null
            else -> null
          } ?: return Result.failure(IllegalArgumentException("Unsupported image MIME '$rawMime'."))
      if (normalized != detected) {
        return Result.failure(
            IllegalArgumentException(
                "Declared MIME $normalized does not match image header ($detected)."))
      }
    }
    return Result.success(detected)
  }

  public fun sha256Hex(text: String): String = sha256Hex(text.toByteArray(Charsets.UTF_8))

  public fun sha256Hex(bytes: ByteArray): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
    val sb = StringBuilder(digest.size * 2)
    for (b in digest) {
      val v = b.toInt() and 0xff
      if (v < 0x10) sb.append('0')
      sb.append(v.toString(16))
    }
    return sb.toString()
  }

  /**
   * Strict `http://` or `https://` URL check matching `macagent/rs/src/continuity.rs`. Rejects
   * `file://`, `javascript:`, `smb://`, userinfo (`@`), whitespace, and > 2 KiB URLs.
   */
  public fun isShareableHttpUrl(raw: String): Boolean {
    val trimmed = raw.trim()
    if (trimmed.isEmpty() || trimmed.toByteArray(Charsets.UTF_8).size > MAX_URL_BYTES) return false
    if (trimmed.any { it.isISOControl() || it.isWhitespace() }) return false
    val rest =
        when {
          trimmed.startsWith("https://") -> trimmed.removePrefix("https://")
          trimmed.startsWith("http://") -> trimmed.removePrefix("http://")
          else -> return false
        }
    val authority = rest.substringBefore('/').substringBefore('?').substringBefore('#')
    if (authority.isEmpty() || '@' in authority) return false
    val host =
        if (authority.startsWith('[')) {
          authority.substringAfter('[').substringBefore(']', "")
        } else {
          authority.substringBefore(':')
        }
    return host.isNotEmpty() &&
        host.all { c ->
          c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c == '.' || c == '-' || c == ':'
        }
  }

  /** Extracts a standalone `http://` or `https://` URL when a shared text snippet is a link. */
  public fun extractShareUrl(raw: String): String? {
    val trimmed = raw.trim()
    if (isShareableHttpUrl(trimmed)) return trimmed
    return null
  }

  /** Sanitizes a received filename so it cannot escape Downloads or create hidden dotfiles. */
  public fun sanitizeDownloadFilename(raw: String): String {
    val last = raw.trim().substringAfterLast('/').substringAfterLast('\\')
    val cleaned =
        last.filter { ch -> ch != '\u0000' && !ch.isISOControl() && ch != '/' && ch != '\\' }.trim()
    if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") return "shared_file"
    val noDot = if (cleaned.startsWith('.')) "_" + cleaned.trimStart('.') else cleaned
    val result = if (noDot.isEmpty() || noDot == "_") "shared_file" else noDot
    return if (result.length > 180) result.take(180) else result
  }

  private val STAGED_SHARE_PATH_REGEX = Regex("^/v1/share/(staged|pending)/[A-Za-z0-9_-]{1,128}$")
  private val SHARE_ID_REGEX = Regex("^[A-Za-z0-9_-]{4,128}$")

  /**
   * Validates a staged-share download path (`^/v1/share/(staged|pending)/[A-Za-z0-9_-]{1,128}$`) or
   * falls back to constructing `/v1/share/staged/<id>` from a validated [shareId].
   */
  public fun resolveStagedSharePath(downloadPath: String, shareId: String): String? {
    val cleanPath = downloadPath.trim()
    if (cleanPath.isNotEmpty()) {
      return if (STAGED_SHARE_PATH_REGEX.matches(cleanPath)) cleanPath else null
    }
    val cleanId = shareId.trim()
    return if (SHARE_ID_REGEX.matches(cleanId)) "/v1/share/staged/$cleanId" else null
  }

  public data class TelemetrySnapshot(
      val batteryPercent: Int?,
      val charging: Boolean,
      val networkType: String,
      val networkName: String = "",
      val signalLevel: Int? = null,
      val metered: Boolean? = null,
  )

  public fun shouldEmitTelemetry(prev: TelemetrySnapshot?, next: TelemetrySnapshot): Boolean {
    if (prev == null) return true
    if (prev.charging != next.charging) return true
    if (prev.networkType != next.networkType) return true
    if (prev.networkName != next.networkName) return true
    if (prev.signalLevel != next.signalLevel) return true
    if (prev.metered != next.metered) return true
    val pBat = prev.batteryPercent
    val nBat = next.batteryPercent
    if (pBat != nBat) {
      if (pBat == null || nBat == null) return true
      if (abs(pBat - nBat) >= BATTERY_DELTA_THRESHOLD) return true
    }
    return false
  }
}

/**
 * Thread-safe SHA-256 clipboard echo-loop suppressor shared across foreground sync, manual
 * push/pull, and `phone.clipboard.set`.
 */
public class ClipboardEchoSuppressor {
  private val lock = Any()
  private var lastPushedHash: String? = null
  private var lastReceivedHash: String? = null

  public fun recordReceivedFromMac(text: String) {
    recordReceivedFromMacHash(ContinuityPolicy.sha256Hex(text))
  }

  public fun recordReceivedFromMacHash(hash: String) {
    val norm = hash.trim().lowercase()
    if (norm.isEmpty()) return
    synchronized(lock) {
      lastReceivedHash = norm
      lastPushedHash = norm
    }
  }

  public fun recordPushedToMac(text: String) {
    recordPushedToMacHash(ContinuityPolicy.sha256Hex(text))
  }

  public fun recordPushedToMacHash(hash: String) {
    val norm = hash.trim().lowercase()
    if (norm.isEmpty()) return
    synchronized(lock) { lastPushedHash = norm }
  }

  public fun shouldPushForeground(text: String): Boolean {
    if (text.isEmpty() ||
        text.toByteArray(Charsets.UTF_8).size > ContinuityPolicy.MAX_CLIPBOARD_BYTES) {
      return false
    }
    return shouldPushForegroundHash(ContinuityPolicy.sha256Hex(text))
  }

  public fun shouldPushForegroundBytes(
      bytes: ByteArray,
      maxBytes: Int = ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES,
  ): Boolean {
    if (bytes.isEmpty() || bytes.size > maxBytes) return false
    return shouldPushForegroundHash(ContinuityPolicy.sha256Hex(bytes))
  }

  private fun shouldPushForegroundHash(hash: String): Boolean {
    synchronized(lock) {
      if (hash == lastReceivedHash || hash == lastPushedHash) return false
      lastPushedHash = hash
      return true
    }
  }

  public fun shouldAcceptFromMac(text: String, hash: String? = null): Boolean {
    if (text.isEmpty() ||
        text.toByteArray(Charsets.UTF_8).size > ContinuityPolicy.MAX_CLIPBOARD_BYTES) {
      return false
    }
    return shouldAcceptFromMacBytes(
        text.toByteArray(Charsets.UTF_8), hash, ContinuityPolicy.MAX_CLIPBOARD_BYTES)
  }

  public fun shouldAcceptFromMacBytes(
      bytes: ByteArray,
      hash: String? = null,
      maxBytes: Int = ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES,
  ): Boolean {
    if (bytes.isEmpty() || bytes.size > maxBytes) return false
    val computed = ContinuityPolicy.sha256Hex(bytes)
    if (!hash.isNullOrBlank() && !hash.equals(computed, ignoreCase = true)) {
      return false
    }
    synchronized(lock) {
      if (computed == lastPushedHash) return false
      lastReceivedHash = computed
      lastPushedHash = computed
      return true
    }
  }
}

/**
 * Shared process-wide echo suppressor coordinating foreground [RemoteState] sync and background
 * `ContinuityBridgeTools` clipboard writes so neither bounces the same text back across the link.
 */
public object SharedClipboardEchoSuppressor {
  public val instance: ClipboardEchoSuppressor = ClipboardEchoSuppressor()
}
