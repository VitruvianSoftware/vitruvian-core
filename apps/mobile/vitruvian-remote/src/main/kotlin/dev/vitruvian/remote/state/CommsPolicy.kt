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

/**
 * Pure JVM-testable rules for Slice 2 Comms (`notifications`, `telephony`, `contacts`, `sms`):
 * per-app notification filtering, sensitive/ongoing exclusions, bounded field clipping, and log
 * redaction helpers.
 */
public enum class NotificationFilterMode(public val wire: String, public val label: String) {
  All("all", "All apps"),
  Allowlist("allowlist", "Only allowed apps"),
  Blocklist("blocklist", "All except blocked apps"),
  ;

  public companion object {
    public fun parse(raw: String?): NotificationFilterMode {
      val trimmed = raw?.trim()?.lowercase().orEmpty()
      return entries.firstOrNull { it.wire == trimmed } ?: All
    }
  }
}

public object CommsPolicy {
  public const val MAX_NOTIFICATION_TITLE_CHARS: Int = 256
  public const val MAX_NOTIFICATION_TEXT_CHARS: Int = 2048
  public const val MAX_SMS_TEXT_CHARS: Int = 4096
  public const val MAX_FILTER_PACKAGES: Int = 200

  private val SKIPPED_NOTIFICATION_CATEGORIES = setOf("progress", "service", "sys", "transport")
  private val VALID_CALL_STATES = setOf("idle", "ringing", "offhook")

  /**
   * Decides whether an Android notification may be mirrored to the paired Mac.
   *
   * Rejects notifications when mirroring is off, when the notification belongs to this app, when it
   * is ongoing or a progress/system indicator, when its visibility is `SECRET`, or when excluded by
   * the user's local allowlist/blocklist.
   */
  public fun shouldMirrorNotification(
      mirrorEnabled: Boolean,
      filterMode: NotificationFilterMode,
      filteredPackages: Set<String>,
      packageName: String,
      selfPackageName: String,
      isOngoing: Boolean,
      isSecretVisibility: Boolean,
      category: String?,
  ): Boolean {
    if (!mirrorEnabled) return false
    val pkg = packageName.trim()
    if (pkg.isEmpty() || pkg == selfPackageName.trim()) return false
    if (isOngoing || isSecretVisibility) return false
    val cat = category?.trim()?.lowercase().orEmpty()
    if (cat in SKIPPED_NOTIFICATION_CATEGORIES) return false

    val normalizedSet = filteredPackages.asSequence().map { it.trim().lowercase() }.toSet()
    val pkgLower = pkg.lowercase()
    return when (filterMode) {
      NotificationFilterMode.All -> true
      NotificationFilterMode.Allowlist -> pkgLower in normalizedSet
      NotificationFilterMode.Blocklist -> pkgLower !in normalizedSet
    }
  }

  public fun clipField(raw: String, maxChars: Int): String {
    val trimmed = raw.trim()
    return if (trimmed.length <= maxChars) trimmed else trimmed.take(maxChars - 1) + "…"
  }

  public fun isValidCallState(state: String): Boolean =
      state.trim().lowercase() in VALID_CALL_STATES

  public fun normalizePhoneNumber(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return ""
    val sb = StringBuilder(trimmed.length)
    for ((idx, ch) in trimmed.withIndex()) {
      if (ch.isDigit() || (ch == '+' && idx == 0)) {
        sb.append(ch)
      }
    }
    return sb.toString()
  }

  public fun parsePackageToken(raw: String): String? {
    val cleaned = raw.trim().lowercase()
    if (cleaned.isEmpty() || cleaned.length > 128) return null
    if (!cleaned.all { it in 'a'..'z' || it in '0'..'9' || it == '.' || it == '_' || it == '-' }) {
      return null
    }
    if (!cleaned.contains('.')) return null
    return cleaned
  }

  public fun encodePackageSet(packages: Set<String>): String =
      packages
          .asSequence()
          .mapNotNull(::parsePackageToken)
          .distinct()
          .sorted()
          .take(MAX_FILTER_PACKAGES)
          .joinToString("\n")

  public fun decodePackageSet(raw: String): Set<String> =
      raw.split('\n', ',', ';')
          .asSequence()
          .mapNotNull(::parsePackageToken)
          .take(MAX_FILTER_PACKAGES)
          .toSet()

  /** Strips message/notification contents before writing any diagnostic log line. */
  public fun redactNotificationLogSummary(packageName: String, action: String): String =
      "notif $action pkg=${packageName.trim().ifBlank { "unknown" }}"
}
