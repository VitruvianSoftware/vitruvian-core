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

package dev.vitruvian.design.a2ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

public class VitruvianA2uiCatalogTest {
  @Test
  public fun catalogJsonMatchesVitruvianCatalogSpecWithFullParity() {
    val jsonText = readRunfile("packages/design-system/web/src/a2ui/catalog.json")
    val catalog = MiniJsonParser(jsonText).parseValue() as Map<*, *>

    assertEquals(VitruvianCatalogSpec.CATALOG_ID, catalog["catalogId"])
    assertEquals(VitruvianCatalogSpec.A2UI_VERSION, catalog["a2uiVersion"])

    val jsonComponents = catalog["components"] as Map<*, *>
    val jsonNames = jsonComponents.keys.map { it.toString() }.toSet()
    assertEquals(jsonNames, VitruvianCatalogSpec.SUPPORTED_COMPONENTS)
    assertEquals(14, VitruvianCatalogSpec.SUPPORTED_COMPONENTS.size)

    for ((nameAny, rawSpec) in jsonComponents) {
      val name = nameAny.toString()
      val jsonSpec = rawSpec as Map<*, *>
      val ktSpec = VitruvianCatalogSpec.COMPONENT_SPECS[name]
      assertTrue("Missing ComponentSpec for $name", ktSpec != null)
      ktSpec!!
      assertEquals("$name category mismatch", jsonSpec["category"], ktSpec.category)
      assertEquals(
          "$name requiredProps mismatch",
          (jsonSpec["requiredProps"] as List<*>).map { it.toString() },
          ktSpec.requiredProps,
      )
      assertEquals(
          "$name optionalProps mismatch",
          (jsonSpec["optionalProps"] as List<*>).map { it.toString() },
          ktSpec.optionalProps,
      )
    }
  }

  @Test
  public fun resolveA2uiPathResolvesPointersAndBlocksPrototypeKeys() {
    val dataModel =
        mapOf(
            "pr" to
                mapOf(
                    "title" to "Ship trust catalog",
                    "checks" to listOf(mapOf("status" to "ok"), mapOf("status" to "warn")),
                ),
            "a/b" to mapOf("c~d" to "escaped"),
        )

    assertEquals(dataModel, VitruvianCatalogSpec.resolveA2uiPath("/", dataModel))
    assertEquals("Ship trust catalog", VitruvianCatalogSpec.resolveA2uiPath("/pr/title", dataModel))
    assertEquals("warn", VitruvianCatalogSpec.resolveA2uiPath("/pr/checks/1/status", dataModel))
    assertEquals("escaped", VitruvianCatalogSpec.resolveA2uiPath("/a~1b/c~0d", dataModel))

    assertNull(VitruvianCatalogSpec.resolveA2uiPath("pr/title", dataModel))
    assertNull(VitruvianCatalogSpec.resolveA2uiPath("/pr/missing", dataModel))
    assertNull(VitruvianCatalogSpec.resolveA2uiPath("/pr/checks/99", dataModel))
    assertNull(VitruvianCatalogSpec.resolveA2uiPath("/__proto__/polluted", dataModel))
    assertNull(VitruvianCatalogSpec.resolveA2uiPath("/constructor/name", dataModel))
    assertNull(VitruvianCatalogSpec.resolveA2uiPath("/prototype", dataModel))
  }

  @Test
  public fun resolveA2uiValueAndActionContextResolveBoundValues() {
    val dataModel = mapOf("branch" to "feat/design-system-a2ui-catalog", "count" to 14)

    assertEquals(
        "feat/design-system-a2ui-catalog",
        VitruvianCatalogSpec.resolveA2uiValue(mapOf("path" to "/branch"), dataModel),
    )
    assertEquals(
        "explicit",
        VitruvianCatalogSpec.resolveA2uiValue(mapOf("literal" to "explicit"), dataModel),
    )
    assertEquals("inline", VitruvianCatalogSpec.resolveA2uiValue("inline", dataModel))

    val resolvedCtx =
        VitruvianCatalogSpec.resolveActionContext(
            mapOf(
                "branch" to mapOf("path" to "/branch"),
                "mode" to mapOf("literal" to "merge-queue"),
                "__proto__" to "ignored",
            ),
            dataModel,
        ) as Map<*, *>
    assertEquals("feat/design-system-a2ui-catalog", resolvedCtx["branch"])
    assertEquals("merge-queue", resolvedCtx["mode"])
    assertFalse(resolvedCtx.containsKey("__proto__"))
  }

  @Test
  public fun validateCatalogComponentFailsClosedOnUnknownTypesAndMissingRequiredProps() {
    for (component in VitruvianCatalogSpec.SUPPORTED_COMPONENTS) {
      assertTrue(
          "Expected $component to be allowlisted",
          VitruvianCatalogSpec.validateCatalogComponent(component),
      )
    }

    assertFalse(VitruvianCatalogSpec.validateCatalogComponent("RawHtml"))
    assertFalse(VitruvianCatalogSpec.validateCatalogComponent("Script"))
    assertFalse(VitruvianCatalogSpec.validateCatalogComponent(""))

    val unknownRes =
        VitruvianCatalogSpec.validateCatalogComponent(
            "UnsafeHtml",
            mapOf("html" to "<script>alert(1)</script>"),
        )
    assertFalse(unknownRes.valid)
    assertTrue(unknownRes.errors.first().contains("Unsupported A2UI component type"))

    val missingRequired =
        VitruvianCatalogSpec.validateCatalogComponent(
            "VStatus",
            mapOf("signal" to "ok"),
        )
    assertFalse(missingRequired.valid)
    assertTrue(missingRequired.errors.first().contains("missing required prop \"text\""))

    val validStatus =
        VitruvianCatalogSpec.validateCatalogComponent(
            "VStatus",
            mapOf("signal" to "ok", "text" to "operational"),
        )
    assertTrue(validStatus.valid)
    assertTrue(validStatus.errors.isEmpty())
  }

  private fun readRunfile(relPath: String): String {
    val direct = File(relPath)
    if (direct.isFile) return direct.readText()
    val testSrcDir = System.getenv("TEST_SRCDIR")
    if (!testSrcDir.isNullOrBlank()) {
      for (workspace in listOf("_main", "vitruvian_core", "")) {
        val candidate =
            if (workspace.isEmpty()) File(testSrcDir, relPath)
            else File(File(testSrcDir, workspace), relPath)
        if (candidate.isFile) return candidate.readText()
      }
    }
    error("Runfile not found: $relPath")
  }

  /** Minimal stdlib-only JSON parser so this JVM test requires zero external dependencies. */
  private class MiniJsonParser(private val src: String) {
    private var pos = 0

    fun parseValue(): Any? {
      skipWs()
      check(pos < src.length) { "Unexpected EOF at $pos" }
      return when (val ch = src[pos]) {
        '{' -> parseObject()
        '[' -> parseArray()
        '"' -> parseString()
        't' -> expectLiteral("true", true)
        'f' -> expectLiteral("false", false)
        'n' -> expectLiteral("null", null)
        '-',
        in '0'..'9' -> parseNumber()
        else -> error("Unexpected char '$ch' at $pos")
      }
    }

    private fun parseObject(): Map<String, Any?> {
      expect('{')
      val map = linkedMapOf<String, Any?>()
      skipWs()
      if (peek() == '}') {
        pos++
        return map
      }
      while (true) {
        skipWs()
        val key = parseString()
        skipWs()
        expect(':')
        map[key] = parseValue()
        skipWs()
        when (peek()) {
          ',' -> pos++
          '}' -> {
            pos++
            return map
          }
          else -> error("Expected ',' or '}' at $pos")
        }
      }
    }

    private fun parseArray(): List<Any?> {
      expect('[')
      val list = mutableListOf<Any?>()
      skipWs()
      if (peek() == ']') {
        pos++
        return list
      }
      while (true) {
        list += parseValue()
        skipWs()
        when (peek()) {
          ',' -> pos++
          ']' -> {
            pos++
            return list
          }
          else -> error("Expected ',' or ']' at $pos")
        }
      }
    }

    private fun parseString(): String {
      expect('"')
      val sb = StringBuilder()
      while (pos < src.length) {
        val ch = src[pos++]
        when (ch) {
          '"' -> return sb.toString()
          '\\' -> {
            val esc = src[pos++]
            when (esc) {
              '"' -> sb.append('"')
              '\\' -> sb.append('\\')
              '/' -> sb.append('/')
              'b' -> sb.append('\b')
              'f' -> sb.append('\u000C')
              'n' -> sb.append('\n')
              'r' -> sb.append('\r')
              't' -> sb.append('\t')
              'u' -> {
                val hex = src.substring(pos, pos + 4)
                pos += 4
                sb.append(hex.toInt(16).toChar())
              }
              else -> sb.append(esc)
            }
          }
          else -> sb.append(ch)
        }
      }
      error("Unterminated string")
    }

    private fun parseNumber(): Number {
      val start = pos
      if (src[pos] == '-') pos++
      while (pos < src.length && src[pos].isDigit()) pos++
      var isFloat = false
      if (pos < src.length && src[pos] == '.') {
        isFloat = true
        pos++
        while (pos < src.length && src[pos].isDigit()) pos++
      }
      if (pos < src.length && (src[pos] == 'e' || src[pos] == 'E')) {
        isFloat = true
        pos++
        if (pos < src.length && (src[pos] == '+' || src[pos] == '-')) pos++
        while (pos < src.length && src[pos].isDigit()) pos++
      }
      val raw = src.substring(start, pos)
      return if (isFloat) raw.toDouble() else raw.toLong()
    }

    private fun <T> expectLiteral(lit: String, value: T): T {
      check(src.startsWith(lit, pos)) { "Expected '$lit' at $pos" }
      pos += lit.length
      return value
    }

    private fun expect(ch: Char) {
      check(pos < src.length && src[pos] == ch) { "Expected '$ch' at $pos" }
      pos++
    }

    private fun peek(): Char? = if (pos < src.length) src[pos] else null

    private fun skipWs() {
      while (pos < src.length && src[pos].isWhitespace()) pos++
    }
  }
}
