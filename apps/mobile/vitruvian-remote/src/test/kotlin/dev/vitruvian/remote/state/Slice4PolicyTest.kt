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

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pure JVM tests for Slice 4 transport resolution, input clamping, SAF paths, and shortcuts. */
public class Slice4PolicyTest {

  @Test
  public fun resolveInputTransportRespectsModeAndAvailability() {
    assertEquals(
        ResolvedInputTransport.Hid,
        Slice4Policy.resolveInputTransport(
            mode = InputTransportMode.Auto,
            hidConnected = true,
            agentPaired = true,
        ),
    )
    assertEquals(
        ResolvedInputTransport.Agent,
        Slice4Policy.resolveInputTransport(
            mode = InputTransportMode.Auto,
            hidConnected = false,
            agentPaired = true,
        ),
    )
    assertEquals(
        ResolvedInputTransport.Unavailable,
        Slice4Policy.resolveInputTransport(
            mode = InputTransportMode.Auto,
            hidConnected = false,
            agentPaired = false,
        ),
    )
    assertEquals(
        ResolvedInputTransport.Unavailable,
        Slice4Policy.resolveInputTransport(
            mode = InputTransportMode.HidOnly,
            hidConnected = false,
            agentPaired = true,
        ),
    )
    assertEquals(
        ResolvedInputTransport.Agent,
        Slice4Policy.resolveInputTransport(
            mode = InputTransportMode.AgentOnly,
            hidConnected = true,
            agentPaired = true,
        ),
    )
  }

  @Test
  public fun inputValidationClampsPointerScrollAndText() {
    assertEquals(4096f, Slice4Policy.clampPointerDelta(9999f), 0.001f)
    assertEquals(-4096f, Slice4Policy.clampPointerDelta(-9999f), 0.001f)
    assertEquals(0f, Slice4Policy.clampPointerDelta(Float.NaN), 0.001f)
    assertEquals(2000f, Slice4Policy.clampScrollDelta(5000f), 0.001f)
    assertEquals(-2000f, Slice4Policy.clampScrollDelta(-5000f), 0.001f)

    assertNull(Slice4Policy.validateInputText(""))
    val exact = "a".repeat(Slice4Policy.MAX_INPUT_TEXT_BYTES)
    assertEquals(exact, Slice4Policy.validateInputText(exact))
    val oversized = "€".repeat(2000) // 6000 UTF-8 bytes
    val trimmed = Slice4Policy.validateInputText(oversized)!!
    assertTrue(trimmed.toByteArray(Charsets.UTF_8).size <= Slice4Policy.MAX_INPUT_TEXT_BYTES)
  }

  @Test
  public fun canonicalizeRelativePathRejectsTraversalAndControlChars() {
    assertEquals("", Slice4Policy.canonicalizeRelativePath("", requireNonEmpty = false))
    assertEquals("", Slice4Policy.canonicalizeRelativePath(" / ", requireNonEmpty = false))
    assertNull(Slice4Policy.canonicalizeRelativePath("", requireNonEmpty = true))
    assertEquals(
        "Camera/2026/photo.jpg",
        Slice4Policy.canonicalizeRelativePath("/Camera/2026/photo.jpg/", requireNonEmpty = true),
    )
    assertNull(Slice4Policy.canonicalizeRelativePath("../secret", requireNonEmpty = false))
    assertNull(Slice4Policy.canonicalizeRelativePath("a/../b", requireNonEmpty = true))
    assertNull(Slice4Policy.canonicalizeRelativePath("a/./b", requireNonEmpty = true))
    assertNull(Slice4Policy.canonicalizeRelativePath("a\\b", requireNonEmpty = true))
    assertNull(Slice4Policy.canonicalizeRelativePath("a\u0000b", requireNonEmpty = true))

    assertEquals("report.pdf", Slice4Policy.sanitizeFilename(" report.pdf "))
    assertNull(Slice4Policy.sanitizeFilename("../report.pdf"))
    assertNull(Slice4Policy.sanitizeFilename("sub/report.pdf"))
    assertNull(Slice4Policy.sanitizeFilename("."))
  }

  @Test
  public fun phoneShortcutsAndSafRootIdsAreDeterministic() {
    assertTrue(Slice4Policy.isAllowedPhoneShortcut("flashlight_toggle"))
    assertFalse(Slice4Policy.isAllowedPhoneShortcut("rm -rf /"))

    val id1 =
        Slice4Policy.rootIdForTreeUri(
            "content://com.android.externalstorage.documents/tree/primary%3ADownload")
    val id2 =
        Slice4Policy.rootIdForTreeUri(
            "content://com.android.externalstorage.documents/tree/primary%3ADownload")
    assertTrue(id1.startsWith("saf_"))
    assertEquals(id1, id2)
  }

  @Test
  public fun macKeyForHidUsageTranslatesChordsAndBareKeys() {
    assertEquals(MacKeySpec("space", listOf("cmd")), Slice4Policy.macKeyForHidUsage(0x08, 0x2C))
    assertEquals(MacKeySpec("up", listOf("ctrl")), Slice4Policy.macKeyForHidUsage(0x01, 0x52))
    assertEquals(
        MacKeySpec("3", listOf("cmd", "shift")), Slice4Policy.macKeyForHidUsage(0x0A, 0x20))
    assertEquals(MacKeySpec("f11", emptyList()), Slice4Policy.macKeyForHidUsage(0x00, 0x44))
    assertNull(Slice4Policy.macKeyForHidUsage(0x00, 0xFF))
  }

  @Test
  public fun keyboardInputParsesTextKeysAndClearSafely() {
    assertEquals(
        KeyboardInputRequest(text = "hello", key = null, clear = false),
        Slice4Policy.parseKeyboardInput(rawText = "hello", rawKey = null, clear = false),
    )
    assertEquals(
        KeyboardInputRequest(text = null, key = "enter", clear = false),
        Slice4Policy.parseKeyboardInput(rawText = null, rawKey = " Return ", clear = false),
    )
    assertEquals(
        KeyboardInputRequest(text = "next", key = "tab", clear = true),
        Slice4Policy.parseKeyboardInput(rawText = "next", rawKey = "TAB", clear = true),
    )
    assertEquals(
        KeyboardInputRequest(text = null, key = "backspace", clear = false),
        Slice4Policy.parseKeyboardInput(rawText = "", rawKey = "del", clear = false),
    )
    assertEquals(
        KeyboardInputRequest(text = null, key = null, clear = true),
        Slice4Policy.parseKeyboardInput(rawText = null, rawKey = null, clear = true),
    )
    assertNull(Slice4Policy.parseKeyboardInput(rawText = "", rawKey = "", clear = false))
    assertNull(
        Slice4Policy.parseKeyboardInput(rawText = "hi", rawKey = "unknown_key", clear = false))
  }
}
