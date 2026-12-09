// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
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

/**
 * Pure JVM-testable rules for Slice 4: Tailscale/LAN input fallback transport selection, input
 * payload bounds, SAF path canonicalization and root ID hashing, and allow-listed phone command
 * shortcuts.
 */
public enum class InputTransportMode(public val wire: String, public val label: String) {
  Auto("auto", "Auto (HID -> Agent)"),
  HidOnly("hid", "Bluetooth HID only"),
  AgentOnly("agent", "Mac Agent fallback");

  public companion object {
    public fun fromWire(raw: String?): InputTransportMode =
        entries.firstOrNull { it.wire.equals(raw?.trim(), ignoreCase = true) } ?: Auto
  }
}

public enum class ResolvedInputTransport {
  Hid,
  Agent,
  Unavailable,
}

public data class MacKeySpec(
    val key: String,
    val modifiers: List<String> = emptyList(),
)

public data class PhoneShortcutSpec(
    val id: String,
    val name: String,
    val description: String,
)

public data class SafRootSummary(
    val rootId: String,
    val displayName: String,
    val treeUriHash: String,
    val writable: Boolean,
)

public data class KeyboardInputRequest(
    val text: String?,
    val key: String?,
    val clear: Boolean,
)

public object Slice4Policy {
  public const val MAX_INPUT_TEXT_BYTES: Int = 4096
  public const val MAX_POINTER_DELTA: Float = 4096f
  public const val MAX_SCROLL_DELTA: Float = 2000f
  public const val MAX_SAF_READ_CHUNK_BYTES: Int = 1024 * 1024
  public const val MAX_SAF_TRANSFER_BYTES: Long = 256L * 1024L * 1024L

  public val PHONE_SHORTCUTS: List<PhoneShortcutSpec> =
      listOf(
          PhoneShortcutSpec(
              id = "flashlight_toggle",
              name = "Toggle flashlight",
              description = "Toggle the rear camera torch on or off.",
          ),
          PhoneShortcutSpec(
              id = "flashlight_on",
              name = "Flashlight on",
              description = "Turn on the rear camera torch.",
          ),
          PhoneShortcutSpec(
              id = "flashlight_off",
              name = "Flashlight off",
              description = "Turn off the rear camera torch.",
          ),
          PhoneShortcutSpec(
              id = "dnd_toggle",
              name = "Toggle Do Not Disturb",
              description = "Switch between priority-only Do Not Disturb and normal notifications.",
          ),
          PhoneShortcutSpec(
              id = "ringer_vibrate",
              name = "Ringer vibrate",
              description = "Set phone ringer mode to vibrate.",
          ),
          PhoneShortcutSpec(
              id = "ringer_normal",
              name = "Ringer normal",
              description = "Set phone ringer mode to normal.",
          ),
          PhoneShortcutSpec(
              id = "open_settings",
              name = "Open Settings",
              description = "Open Android system Settings.",
          ),
      )

  public fun isAllowedPhoneShortcut(id: String): Boolean =
      PHONE_SHORTCUTS.any { it.id == id.trim() }

  public fun resolveInputTransport(
      mode: InputTransportMode,
      hidConnected: Boolean,
      agentPaired: Boolean,
  ): ResolvedInputTransport =
      when (mode) {
        InputTransportMode.HidOnly ->
            if (hidConnected) ResolvedInputTransport.Hid else ResolvedInputTransport.Unavailable
        InputTransportMode.AgentOnly ->
            if (agentPaired) ResolvedInputTransport.Agent else ResolvedInputTransport.Unavailable
        InputTransportMode.Auto ->
            when {
              hidConnected -> ResolvedInputTransport.Hid
              agentPaired -> ResolvedInputTransport.Agent
              else -> ResolvedInputTransport.Unavailable
            }
      }

  public fun clampPointerDelta(delta: Float): Float =
      if (delta.isFinite()) delta.coerceIn(-MAX_POINTER_DELTA, MAX_POINTER_DELTA) else 0f

  public fun clampScrollDelta(delta: Float): Float =
      if (delta.isFinite()) delta.coerceIn(-MAX_SCROLL_DELTA, MAX_SCROLL_DELTA) else 0f

  public fun validateInputText(text: String): String? {
    if (text.isEmpty()) return null
    val bytes = text.toByteArray(Charsets.UTF_8)
    if (bytes.size <= MAX_INPUT_TEXT_BYTES) return text
    // Trim cleanly on UTF-8 byte boundary
    var end = text.length
    while (end > 0 &&
        text.substring(0, end).toByteArray(Charsets.UTF_8).size > MAX_INPUT_TEXT_BYTES) {
      end--
    }
    return text.substring(0, end).takeIf { it.isNotEmpty() }
  }

  public val ALLOWED_KEYBOARD_KEYS: Set<String> =
      setOf(
          "enter",
          "backspace",
          "forward_delete",
          "tab",
          "space",
          "escape",
          "up",
          "down",
          "left",
          "right",
          "home",
          "end",
      )

  public fun normalizeKeyboardKey(raw: String?): String? {
    val trimmed = raw?.trim()?.lowercase()?.takeIf { it.isNotEmpty() } ?: return null
    val canonical =
        when (trimmed) {
          "return" -> "enter"
          "del",
          "delete" -> "backspace"
          "esc" -> "escape"
          else -> trimmed
        }
    return canonical.takeIf { it in ALLOWED_KEYBOARD_KEYS }
  }

  public fun parseKeyboardInput(
      rawText: String?,
      rawKey: String?,
      clear: Boolean,
  ): KeyboardInputRequest? {
    val text = rawText?.takeIf { it.isNotEmpty() }?.let(::validateInputText)
    val keyTrimmed = rawKey?.trim().orEmpty()
    val key = if (keyTrimmed.isEmpty()) null else (normalizeKeyboardKey(keyTrimmed) ?: return null)
    if (text == null && key == null && !clear) return null
    return KeyboardInputRequest(text = text, key = key, clear = clear)
  }

  /**
   * Canonicalizes a relative path inside a granted SAF tree root (`""` for root, or
   * `"sub/file.txt"`), rejecting `..`, `.`, backslashes, NUL, and control characters.
   */
  public fun canonicalizeRelativePath(raw: String, requireNonEmpty: Boolean): String? {
    if (raw.contains('\u0000') || raw.contains('\\') || raw.any { it.isISOControl() }) {
      return null
    }
    val trimmed = raw.trim().trim('/')
    if (trimmed.isEmpty()) {
      return if (requireNonEmpty) null else ""
    }
    val segments = mutableListOf<String>()
    for (seg in trimmed.split('/')) {
      val s = seg.trim()
      if (s.isEmpty() || s == "." || s == "..") return null
      segments.add(s)
    }
    val joined = segments.joinToString("/")
    return if (joined.length <= 1024) joined else null
  }

  public fun sanitizeFilename(raw: String): String? {
    val trimmed = raw.trim()
    if (trimmed.isEmpty() || trimmed == "." || trimmed == "..") return null
    if (trimmed.any { it == '/' || it == '\\' || it == '\u0000' || it.isISOControl() }) {
      return null
    }
    return trimmed.take(255)
  }

  public fun sha256Hex(raw: String): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(raw.toByteArray(Charsets.UTF_8))
    return digest.joinToString("") { "%02x".format(it) }
  }

  public fun rootIdForTreeUri(treeUriString: String): String =
      "saf_${sha256Hex(treeUriString).take(12)}"

  /**
   * Translates a USB HID modifier bitmask + usage (page 0x07) into a Mac `/v1/input/key` spec.
   * Modifier bits follow `HidCodes`: `1=ctrl`, `2=shift`, `4=alt`, `8=cmd`.
   */
  public fun macKeyForHidUsage(modifiers: Int, usage: Int): MacKeySpec? {
    val keyName =
        when (usage) {
          in 0x04..0x1D -> ('a' + (usage - 0x04)).toString()
          in 0x1E..0x26 -> ('1' + (usage - 0x1E)).toString()
          0x27 -> "0"
          0x28 -> "return"
          0x29 -> "escape"
          0x2A -> "backspace"
          0x2B -> "tab"
          0x2C -> "space"
          0x2D -> "minus"
          0x2E -> "equal"
          0x2F -> "left_bracket"
          0x30 -> "right_bracket"
          0x31 -> "backslash"
          0x33 -> "semicolon"
          0x34 -> "quote"
          0x35 -> "grave"
          0x36 -> "comma"
          0x37 -> "period"
          0x38 -> "slash"
          in 0x3A..0x45 -> "f${usage - 0x3A + 1}"
          0x4A -> "home"
          0x4B -> "page_up"
          0x4C -> "forward_delete"
          0x4D -> "end"
          0x4E -> "page_down"
          0x4F -> "right"
          0x50 -> "left"
          0x51 -> "down"
          0x52 -> "up"
          else -> return null
        }
    val mods = buildList {
      if ((modifiers and 0x08) != 0) add("cmd")
      if ((modifiers and 0x01) != 0) add("ctrl")
      if ((modifiers and 0x04) != 0) add("alt")
      if ((modifiers and 0x02) != 0) add("shift")
    }
    return MacKeySpec(key = keyName, modifiers = mods)
  }
}
