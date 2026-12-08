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

import androidx.a2ui.compose.runtime.A2uiMessageProcessor
import androidx.a2ui.compose.ui.catalog.A2uiBasicCatalogV1
import androidx.a2ui.model.processor.A2uiJsonMessageParser
import androidx.a2ui.model.processor.A2uiJsonReader
import androidx.a2ui.model.processor.A2uiJsonToken
import androidx.a2ui.model.processor.processInput
import androidx.a2ui.model.protocol.A2uiCreateSurfaceMessage
import androidx.a2ui.model.protocol.A2uiException
import androidx.a2ui.model.protocol.A2uiExecutionContext
import androidx.a2ui.model.protocol.A2uiUpdateComponentsMessage
import androidx.a2ui.model.protocol.A2uiUpdateDataModelMessage
import dev.vitruvian.design.a2ui.VitruvianA2uiCatalog
import dev.vitruvian.design.a2ui.VitruvianCatalogSpec
import dev.vitruvian.remote.a2ui.VitruvianA2ui
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * The phone side of the A2UI contract, against the Mac helper's own golden screens: the list
 * parses, and every message the helper writes is one the phone's renderer (androidx.a2ui) accepts.
 * A mismatch here is silent on a real phone -- the card would simply draw nothing.
 */
public class ClaudeQuestionsTest {
  /**
   * The library's own message parser. On a phone it reads through `android.util.JsonReader`, which
   * is a stub off-device, so the test plugs in [TreeJsonReader]; the parsing and version checks
   * under test are the library's.
   */
  private fun parser() = A2uiJsonMessageParser { TreeJsonReader(JsonReader(it).readValue()) }

  private val kinds = listOf("permission", "choice", "plan", "form", "link", "pair")

  private fun golden(kind: String): String =
      readRunfile("apps/mobile/vitruvian-remote/macagent/testdata/questions/$kind.a2ui.json")

  private fun listBody(): String {
    val pending =
        kinds.mapIndexed { i, kind ->
          """{"id":"q-${i + 1}","kind":"$kind","session_id":"s-1","project":"acme",""" +
              """"created_at":"2026-12-06T08:32:14.428488Z","expires_at":"2026-12-06T08:34:14.428488Z",""" +
              """"summary":"s $kind","a2ui":${golden(kind)}}"""
        }
    return """{"enabled":true,"forms":true,"wait_seconds":120,"pending":[${pending.joinToString(",")}]}"""
  }

  @Test
  public fun parsesTheListAroundEachGoldenScreen() {
    val list = ClaudeQuestionsWire.parse(listBody())
    assertEquals(true, list.enabled)
    assertEquals(true, list.forms)
    assertEquals(120, list.waitSeconds)
    assertEquals(kinds, list.pending.map { it.kind })
    val q = list.pending[1]
    assertEquals("q-2", q.id)
    assertEquals("acme", q.project)
    assertEquals(120_000L, q.expiresAtMs - q.createdAtMs)
    // createSurface, updateDataModel, updateComponents
    for (p in list.pending) assertEquals(p.kind, 3, p.a2ui.size)
  }

  @Test
  public fun theRendererAcceptsEveryMessageTheMacWrites() {
    val parser = parser()
    for (q in ClaudeQuestionsWire.parse(listBody()).pending) {
      val messages = q.a2ui.map { parser.parse(it) }
      val create = messages[0] as A2uiCreateSurfaceMessage
      assertEquals(
          q.kind,
          "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json",
          create.catalogId)
      val data = messages[1] as A2uiUpdateDataModelMessage
      assertEquals("/", data.path)
      assertTrue(q.kind, data.value is Map<*, *>)
      val components = (messages[2] as A2uiUpdateComponentsMessage).components
      assertTrue(q.kind, components.isNotEmpty())
      // Every surface is the same id the answer goes back with.
      for (m in messages) assertEquals(create.surfaceId, m.surfaceId)
    }
  }

  @Test
  public fun aV1MessageIsRefusedSoTheVersionCheckIsReal() {
    // The renderer reads v0.9 only (its v1.0 support is "planned"). Were the Mac to send v1.0,
    // this is what the phone would see.
    val v1 =
        """{"version":"1.0","createSurface":{"surfaceId":"q-1",""" +
            """"catalogId":"https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"}}"""
    try {
      parser().parse(v1)
      fail("a v1.0 message parsed")
    } catch (e: A2uiException) {
      assertTrue(e.message.orEmpty(), e.message.orEmpty().contains("version"))
    }
  }

  @Test
  public fun answerBodyCarriesTheActionAndItsContext() {
    val body =
        ClaudeQuestionsWire.answerBody(
            "q-2",
            "answer",
            mapOf(
                "q0_picked" to listOf("Tea", "Water"), "q0_other" to "", "ok" to true, "n" to 3.0),
        )
    val o = JsonReader(body).readValue() as Map<*, *>
    assertEquals("q-2", o["id"])
    val action = o["action"] as Map<*, *>
    assertEquals("answer", action["name"])
    val ctx = action["context"] as Map<*, *>
    assertEquals(listOf("Tea", "Water"), ctx["q0_picked"])
    assertEquals("", ctx["q0_other"])
    assertEquals(true, ctx["ok"])
    // A whole number goes back without a fraction.
    assertTrue(body, body.contains("\"n\":3}") || body.contains("\"n\":3,"))
  }

  @Test
  public fun writeJsonEscapesAndRoundTrips() {
    val tricky = "a \"quote\", a \\ back, a\nnew line, a \u0001 control, \u2028 and é"
    val back =
        JsonReader(ClaudeQuestionsWire.writeJson(mapOf("s" to tricky))).readValue() as Map<*, *>
    assertEquals(tricky, back["s"])
    assertEquals("[1.5,null,false]", ClaudeQuestionsWire.writeJson(listOf(1.5, null, false)))
  }

  @Test
  public fun aBadEntryIsSkippedNotFatal() {
    val list =
        ClaudeQuestionsWire.parse(
            """{"enabled":true,"pending":[{"kind":"choice"},"x",{"id":"q-9","kind":"plan","expires_at":"soon"}]}""")
    assertEquals(listOf("q-9"), list.pending.map { it.id })
    assertEquals(0L, list.pending.single().expiresAtMs)
  }

  @Test
  public fun openUrlComesOnlyFromAnOpenAnswerAndOnlyAsAWebLink() {
    assertEquals(
        "https://login.example/a?b=c",
        ClaudeQuestionsWire.openUrlFrom("""{"open_url":"https://login.example/a?b=c"}"""))
    assertEquals(
        "http://x.example", ClaudeQuestionsWire.openUrlFrom("""{"open_url":"http://x.example"}"""))
    for (reply in
        listOf(
            "{}",
            """{"open_url":""}""",
            """{"open_url":"javascript:alert(1)"}""",
            """{"open_url":"intent://x#Intent;end"}""",
            """{"open_url":"file:///sdcard/x"}""",
            """{"open_url":"https://a.example/with space"}""",
            """{"open_url":5}""",
            "not json",
        )) {
      assertEquals(reply, null, ClaudeQuestionsWire.openUrlFrom(reply))
    }
    assertEquals("Link", ClaudeQuestionsWire.kindLabel("link"))
  }

  @Test
  public fun aScreenPairingRequestIsLabelledAndAnsweredLikeAnyQuestion() {
    // Vitruvian Hub asks, through the Mac, to let a screen answer Claude (API v1.20).
    assertEquals("Pair a screen", ClaudeQuestionsWire.kindLabel("pair"))
    val pair = ClaudeQuestionsWire.parse(listBody()).pending.single { it.kind == "pair" }
    val components = (parser().parse(pair.a2ui[2]) as A2uiUpdateComponentsMessage).components
    assertTrue(components.isNotEmpty())
    assertTrue(pair.a2ui[2].contains("482 917"))
    assertEquals(
        """{"id":"q-6","action":{"name":"allow","context":{}}}""",
        ClaudeQuestionsWire.answerBody(pair.id, "allow", emptyMap()))
  }

  @Test
  public fun bothBasicAndTrustCatalogsRegisterCleanlyAndValidateAgainstSpec() {
    val basicCatalog =
        VitruvianA2ui.catalog(
            object : A2uiBasicCatalogV1.Functions {
              override fun openUrl(url: String, executionContext: A2uiExecutionContext) = Unit
            })
    val trustCatalog = VitruvianA2uiCatalog.catalog()

    assertEquals(
        "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json",
        basicCatalog.id,
    )
    assertEquals(VitruvianCatalogSpec.CATALOG_ID, trustCatalog.id)

    val trustComponents =
        listOf(
            "VStatus" to mapOf("signal" to "ok", "text" to "Operational"),
            "VMetric" to mapOf("label" to "Latency", "value" to "12 ms"),
            "VMeter" to mapOf("value" to 75),
            "VSegBar" to mapOf("total" to 4, "filled" to 3),
            "VTag" to mapOf("text" to "L1"),
            "VBanner" to mapOf("label" to "Gate", "body" to "Ready"),
            "VKeyValue" to mapOf("items" to listOf(mapOf("key" to "Branch", "value" to "main"))),
            "VCode" to mapOf("code" to "bazel test //..."),
            "VTerminal" to mapOf("lines" to listOf(mapOf("kind" to "ok", "text" to "PASS"))),
            "VActionRow" to
                mapOf(
                    "actions" to listOf(mapOf("action" to "approve", "label" to "Approve")),
                ),
        )
    for ((name, props) in trustComponents) {
      assertTrue(
          "Expected $name in VitruvianA2uiCatalog.components",
          trustCatalog.components[name] != null,
      )
      assertTrue(
          "Expected $name to pass VitruvianCatalogSpec allowlist",
          VitruvianCatalogSpec.validateCatalogComponent(name),
      )
      val validation = VitruvianCatalogSpec.validateCatalogComponent(name, props)
      assertTrue("Expected $name props to validate: ${validation.errors}", validation.valid)
    }
    assertFalse(VitruvianCatalogSpec.validateCatalogComponent("UnknownTrustWidget"))

    val processor = A2uiMessageProcessor(catalogs = listOf(basicCatalog, trustCatalog))
    val parser = parser()
    val basicQuestion = ClaudeQuestionsWire.parse(listBody()).pending.first()
    val trustSurfaceMessages =
        listOf(
            """{"version":"v0.9","createSurface":{"surfaceId":"trust-1","catalogId":"${VitruvianCatalogSpec.CATALOG_ID}"}}""",
            """{"version":"v0.9","updateDataModel":{"surfaceId":"trust-1","path":"/","value":{"status":"ready"}}}""",
            """{"version":"v0.9","updateComponents":{"surfaceId":"trust-1","components":[{"id":"root","component":"VColumn","children":["st","mt","mr","sb","tg","bn","kv","cd","tm","ar"]},{"id":"st","component":"VStatus","signal":"ok","text":"Ready"},{"id":"mt","component":"VMetric","label":"Checks","value":"14/14"},{"id":"mr","component":"VMeter","value":80},{"id":"sb","component":"VSegBar","total":4,"filled":4},{"id":"tg","component":"VTag","text":"v0.9"},{"id":"bn","component":"VBanner","label":"Notice","body":"Catalog wired"},{"id":"kv","component":"VKeyValue","items":[{"key":"Host","value":"studio"}]},{"id":"cd","component":"VCode","code":"echo ok"},{"id":"tm","component":"VTerminal","lines":[{"kind":"ok","text":"ok"}]},{"id":"ar","component":"VActionRow","actions":[{"action":"approve","label":"Approve"}]}]}}""",
        )

    val surfaceIds = runBlocking {
      val errors = mutableListOf<String>()
      val errLoop =
          launch(start = CoroutineStart.UNDISPATCHED) {
            processor.outboundEvents.collect { errors += it.toString() }
          }
      val loop = launch(start = CoroutineStart.UNDISPATCHED) { processor.collectMessages() }
      try {
        basicQuestion.a2ui.forEach { processor.processInput(parser, it) }
        trustSurfaceMessages.forEach { processor.processInput(parser, it) }
        val surfaces =
            try {
              withTimeout(2_000) {
                processor.activeSurfaces.first { list ->
                  list.any { it.id == "p-1" } && list.any { it.id == "trust-1" }
                }
              }
            } catch (e: Exception) {
              val cur = processor.activeSurfaces.value.map { it.id }
              throw AssertionError("Timed out: surfaces=$cur errors=$errors", e)
            }
        assertTrue("Unexpected outbound errors: $errors", errors.isEmpty())
        surfaces.map { it.id }.toSet()
      } finally {
        loop.cancel()
        errLoop.cancel()
      }
    }
    assertTrue("Expected basic surface in $surfaceIds", "p-1" in surfaceIds)
    assertTrue("Expected trust surface in $surfaceIds", "trust-1" in surfaceIds)
  }

  /** An [A2uiJsonReader] over an already-parsed value: a flat list of tokens, walked in order. */
  private class TreeJsonReader(root: Any?) : A2uiJsonReader {
    private sealed interface Tok {
      val kind: A2uiJsonToken
    }

    private data class Simple(override val kind: A2uiJsonToken, val value: Any? = null) : Tok

    private val toks = mutableListOf<Tok>()
    private var i = 0

    init {
      flatten(root)
    }

    private fun flatten(v: Any?) {
      when (v) {
        is Map<*, *> -> {
          toks += Simple(A2uiJsonToken.BEGIN_OBJECT)
          for ((k, item) in v) {
            toks += Simple(A2uiJsonToken.NAME, k.toString())
            flatten(item)
          }
          toks += Simple(A2uiJsonToken.END_OBJECT)
        }
        is List<*> -> {
          toks += Simple(A2uiJsonToken.BEGIN_ARRAY)
          v.forEach { flatten(it) }
          toks += Simple(A2uiJsonToken.END_ARRAY)
        }
        is String -> toks += Simple(A2uiJsonToken.STRING, v)
        is Boolean -> toks += Simple(A2uiJsonToken.BOOLEAN, v)
        is Number -> toks += Simple(A2uiJsonToken.NUMBER, v.toDouble())
        null -> toks += Simple(A2uiJsonToken.NULL)
        else -> error("unexpected $v")
      }
    }

    private fun take(kind: A2uiJsonToken): Simple {
      val t = toks.getOrNull(i) as? Simple ?: error("end of document, wanted $kind")
      check(t.kind == kind) { "wanted $kind, found ${t.kind}" }
      i++
      return t
    }

    override fun peek(): A2uiJsonToken = toks.getOrNull(i)?.kind ?: A2uiJsonToken.END_DOCUMENT

    override fun beginObject() {
      take(A2uiJsonToken.BEGIN_OBJECT)
    }

    override fun endObject() {
      take(A2uiJsonToken.END_OBJECT)
    }

    override fun beginArray() {
      take(A2uiJsonToken.BEGIN_ARRAY)
    }

    override fun endArray() {
      take(A2uiJsonToken.END_ARRAY)
    }

    override fun hasNext(): Boolean =
        peek().let {
          it != A2uiJsonToken.END_OBJECT &&
              it != A2uiJsonToken.END_ARRAY &&
              it != A2uiJsonToken.END_DOCUMENT
        }

    override fun nextName(): String = take(A2uiJsonToken.NAME).value as String

    override fun nextString(): String =
        when (peek()) {
          A2uiJsonToken.NUMBER -> take(A2uiJsonToken.NUMBER).value.toString()
          else -> take(A2uiJsonToken.STRING).value as String
        }

    override fun nextBoolean(): Boolean = take(A2uiJsonToken.BOOLEAN).value as Boolean

    override fun nextDouble(): Double = take(A2uiJsonToken.NUMBER).value as Double

    override fun nextInt(): Int = nextDouble().toInt()

    override fun nextLong(): Long = nextDouble().toLong()

    override fun nextNull() {
      take(A2uiJsonToken.NULL)
    }

    override fun skipValue() {
      var depth = 0
      do {
        when (toks[i].kind) {
          A2uiJsonToken.BEGIN_OBJECT,
          A2uiJsonToken.BEGIN_ARRAY -> depth++
          A2uiJsonToken.END_OBJECT,
          A2uiJsonToken.END_ARRAY -> depth--
          else -> {}
        }
        i++
      } while (depth > 0)
    }

    override fun close() {}
  }

  private fun readRunfile(relPath: String): String {
    val direct = java.io.File(relPath)
    if (direct.exists()) return direct.readText()
    val testSrcDir = System.getenv("TEST_SRCDIR")
    if (!testSrcDir.isNullOrBlank()) {
      for (workspace in listOf("_main", "vitruvian_core", "")) {
        val candidate =
            if (workspace.isEmpty()) java.io.File(testSrcDir, relPath)
            else java.io.File(java.io.File(testSrcDir, workspace), relPath)
        if (candidate.exists()) return candidate.readText()
      }
    }
    error("Runfile not found: $relPath")
  }
}
