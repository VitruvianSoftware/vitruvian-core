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

package com.vitruviansoftware.wand.ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Buttons that share a line must be able to wrap.
 *
 * Button labels are one line and ellipsise, so two or three buttons in a plain `Row` get squeezed
 * on a phone: a folded Fold showed "SCAN & PA…" and "ADB PERMISSIO…". A `FlowRow` moves the button
 * that does not fit to the next line instead. This reads WandScreens.kt and fails if any `Row` lays
 * two or more buttons side by side.
 *
 * A source check, because Compose layout cannot be measured on the JVM here. It counts buttons the
 * row places itself; a `Column` or `FlowRow` nested inside is one item to the row and is skipped.
 */
class ButtonRowsWrapTest {

  @Test
  fun noPlainRowInWandScreensHoldsTwoButtons() {
    val src = resolvePath(SCREENS).readText()
    val offenders = rowsWithSideBySideButtons(src)
    assertTrue(
        "Use FlowRow (Space.s3 both ways, as the design-system Banner does) for these rows, " +
            "so a button that does not fit wraps instead of truncating:\n" +
            offenders.joinToString("\n") { "  line ${it.first}: ${it.second} buttons" },
        offenders.isEmpty(),
    )
  }

  @Test
  fun theCheckCatchesTheRowsThatTruncatedOnAFoldedFold() {
    // The controller card's buttons as they were: three VButtons, one behind an if/else.
    val before =
        """
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(Space.s3),
        ) {
          if (connected) {
            VButton(label = "Disconnect", onClick = {})
          } else {
            VButton(label = "Connect", onClick = {})
          }
          VButton(label = "Recalibrate", onClick = {})
          VButton(label = "Scan & Pair", onClick = {})
        }
        """
            .trimIndent()
    assertEquals(listOf(1 to 4), rowsWithSideBySideButtons(before))
    assertEquals(emptyList<Pair<Int, Int>>(), rowsWithSideBySideButtons("Flow$before"))
  }

  @Test
  fun aNestedColumnOrFlowRowIsOneItemAndAOneButtonRowIsFine() {
    val src =
        """
        Row(modifier = Modifier.fillMaxWidth()) {
          Label(text = "SCAN")
          FlowRow { VButton(label = "Rescan", onClick = {}); VButton(label = "Back", onClick = {}) }
          Column { VButton(label = "A", onClick = {}); VButton(label = "B", onClick = {}) }
        }
        Row { VButton(label = "Reset", onClick = {}) }
        Row { CopyButton(value = "x", label = "Copy"); VButton(label = "Try", onClick = {}) }
        """
            .trimIndent()
    assertEquals(listOf(7 to 2), rowsWithSideBySideButtons(src))
  }

  private companion object {
    const val SCREENS =
        "apps/suites/vitruvian-wand/android/src/main/kotlin/com/vitruviansoftware/wand/ui/WandScreens.kt"

    val BUTTON = Regex("""(?<![A-Za-z0-9_])(VButton|CopyButton)\(""")
    val ROW = Regex("""(?<![A-Za-z0-9_])Row\s*[({]""")
    val NESTED = Regex("""(?<![A-Za-z0-9_])(FlowRow|Column|LazyColumn)\b""")

    /** (1-based line, button count) for every plain `Row` that places two or more buttons. */
    fun rowsWithSideBySideButtons(src: String): List<Pair<Int, Int>> =
        ROW.findAll(src)
            .mapNotNull { match ->
              val bracket = match.range.last
              val end =
                  if (src[bracket] == '{') matching(src, bracket, '{', '}')
                  else callEnd(src, bracket)
              val body = removeNested(src.substring(bracket, end))
              val count = BUTTON.findAll(body).count()
              if (count >= 2) lineOf(src, match.range.first) to count else null
            }
            .toList()

    /** Index just past a call whose `(` is at [openParen], including a trailing `{ … }` lambda. */
    fun callEnd(src: String, openParen: Int): Int {
      var i = matching(src, openParen, '(', ')')
      var j = i
      while (j < src.length && src[j].isWhitespace()) j++
      if (j < src.length && src[j] == '{') i = matching(src, j, '{', '}')
      return i
    }

    /** Index just past the bracket that closes the one at [start]. */
    fun matching(src: String, start: Int, open: Char, close: Char): Int {
      var depth = 0
      for (k in start until src.length) {
        when (src[k]) {
          open -> depth++
          close -> if (--depth == 0) return k + 1
        }
      }
      return src.length
    }

    /** [body] with every nested FlowRow/Column call cut out: the row sees each as one item. */
    fun removeNested(body: String): String {
      val out = StringBuilder()
      var i = 0
      while (i < body.length) {
        val m = NESTED.find(body, i) ?: break
        out.append(body, i, m.range.first)
        var j = m.range.last + 1
        while (j < body.length && body[j].isWhitespace()) j++
        i =
            when {
              j < body.length && body[j] == '(' -> callEnd(body, j)
              j < body.length && body[j] == '{' -> matching(body, j, '{', '}')
              else -> m.range.last + 1
            }
      }
      out.append(body, minOf(i, body.length), body.length)
      return out.toString()
    }

    fun lineOf(src: String, index: Int): Int = src.substring(0, index).count { it == '\n' } + 1

    fun resolvePath(rel: String): File {
      val direct = File(rel)
      if (direct.exists()) return direct
      val base = System.getenv("TEST_SRCDIR") ?: error("TEST_SRCDIR unset and missing $rel")
      return listOf("_main", "vitruvian_core", "")
          .map { sub -> if (sub.isEmpty()) File(base, rel) else File(File(base, sub), rel) }
          .firstOrNull { it.exists() } ?: error("Runfile not found: $rel")
    }
  }
}
