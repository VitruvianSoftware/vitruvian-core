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

import java.time.Instant

/**
 * One Claude question the Mac holds for this phone (`GET /v1/claude/questions`, API v1.13): a tool
 * permission, a multiple-choice question, a plan to approve, or an MCP server's form.
 *
 * The screen to draw is [a2ui]: A2UI messages, one JSON object each, in the order the Mac sent
 * them. The phone draws them and posts back which button was tapped and what was filled in; the Mac
 * checks that against its own copy of the question, so nothing here needs to understand the
 * question itself.
 */
public data class ClaudeQuestion(
    val id: String,
    /** `permission`, `choice`, `plan` or `form`. */
    val kind: String,
    val sessionId: String,
    val project: String,
    val createdAtMs: Long,
    /** When the Mac stops waiting and shows its own dialog; 0 when unreadable. */
    val expiresAtMs: Long,
    val summary: String,
    val a2ui: List<String>,
)

/** The whole list, with the switch's state. */
public data class ClaudeQuestions(
    val enabled: Boolean,
    /** Whether the MCP forms hook is installed too. */
    val forms: Boolean,
    val waitSeconds: Int,
    val pending: List<ClaudeQuestion>,
)

/** What the Mac made of an answer (`POST /v1/claude/questions/answer`). */
public sealed interface ClaudeAnswerResult {
  /**
   * Accepted and handed to Claude. [openUrl] is set when the answer was "Open link": the page to
   * open on this phone, from the Mac's own copy of the request.
   */
  public data class Sent(val openUrl: String? = null) : ClaudeAnswerResult

  /** It failed the Mac's check; [reason] is one line to show under the screen, which stays. */
  public data class Refused(val reason: String) : ClaudeAnswerResult

  /** The Mac no longer holds it: answered on the Mac, or its wait ran out. */
  public data object Gone : ClaudeAnswerResult
}

/**
 * The questions endpoint's wire format, without `org.json`, so the JVM tests can read the Mac's own
 * golden screens (`macagent/testdata/questions/`).
 */
public object ClaudeQuestionsWire {
  /** Parses `GET /v1/claude/questions`. Throws on a body that is not that JSON object. */
  public fun parse(json: String): ClaudeQuestions {
    val o = JsonReader(json).readValue() as? Map<*, *> ?: error("not a JSON object")
    val pending =
        (o["pending"] as? List<*>).orEmpty().mapNotNull { item ->
          val q = item as? Map<*, *> ?: return@mapNotNull null
          val id = q["id"] as? String ?: return@mapNotNull null
          if (id.isBlank()) return@mapNotNull null
          ClaudeQuestion(
              id = id,
              kind = q["kind"] as? String ?: "",
              sessionId = q["session_id"] as? String ?: "",
              project = q["project"] as? String ?: "",
              createdAtMs = millis(q["created_at"]),
              expiresAtMs = millis(q["expires_at"]),
              summary = q["summary"] as? String ?: "",
              a2ui = (q["a2ui"] as? List<*>).orEmpty().map { writeJson(it) },
          )
        }
    return ClaudeQuestions(
        enabled = o["enabled"] as? Boolean ?: false,
        forms = o["forms"] as? Boolean ?: false,
        waitSeconds = (o["wait_seconds"] as? Number)?.toInt() ?: 0,
        pending = pending,
    )
  }

  /** The `POST /v1/claude/questions/answer` body: the tapped button's action and its context. */
  public fun answerBody(id: String, actionName: String, context: Map<String, Any?>): String =
      writeJson(mapOf("id" to id, "action" to mapOf("name" to actionName, "context" to context)))

  /**
   * Writes [value] as JSON: maps (string keys), lists, strings, numbers, booleans and null. A whole
   * number is written without a fraction, so a count read as a `Double` goes back as it came.
   */
  public fun writeJson(value: Any?): String = buildString { write(value) }

  /**
   * The link to open from an answer's reply (`{"open_url": …}`), or null. Only a web link (https,
   * http) is returned: the Mac already refuses anything else, and the phone does not rely on it.
   */
  public fun openUrlFrom(reply: String): String? {
    val o = runCatching { JsonReader(reply).readValue() as? Map<*, *> }.getOrNull() ?: return null
    val url = (o["open_url"] as? String)?.trim().orEmpty()
    val lower = url.lowercase()
    if (!lower.startsWith("https://") && !lower.startsWith("http://")) return null
    if (url.any { it.isWhitespace() || it.isISOControl() }) return null
    return url
  }

  /** A short name for the kind, for the card's header. */
  public fun kindLabel(kind: String): String =
      when (kind) {
        "permission" -> "Permission"
        "choice" -> "Question"
        "plan" -> "Plan"
        "form" -> "Form"
        "link" -> "Link"
        "pair" -> "Pair a screen"
        else -> "Question"
      }

  private fun millis(v: Any?): Long =
      (v as? String)?.let { runCatching { Instant.parse(it).toEpochMilli() }.getOrNull() } ?: 0L

  private fun StringBuilder.write(v: Any?) {
    when (v) {
      null -> append("null")
      is String -> quoteJson(v)
      is Boolean -> append(v)
      is Double ->
          if (v.isFinite() && v == Math.rint(v) && kotlin.math.abs(v) < 1e15) append(v.toLong())
          else if (v.isFinite()) append(v) else append("null")
      is Float -> write(v.toDouble())
      is Number -> append(v)
      is Map<*, *> -> {
        append('{')
        var first = true
        for ((k, item) in v) {
          if (!first) append(',')
          first = false
          quoteJson(k.toString())
          append(':')
          write(item)
        }
        append('}')
      }
      is Iterable<*> -> {
        append('[')
        var first = true
        for (item in v) {
          if (!first) append(',')
          first = false
          write(item)
        }
        append(']')
      }
      is Array<*> -> write(v.asList())
      else -> quoteJson(v.toString())
    }
  }

  private fun StringBuilder.quoteJson(s: String) {
    append('"')
    for (c in s) {
      when (c) {
        '"' -> append("\\\"")
        '\\' -> append("\\\\")
        '\n' -> append("\\n")
        '\r' -> append("\\r")
        '\t' -> append("\\t")
        '\b' -> append("\\b")
        '\u000C' -> append("\\f")
        else ->
            if (c < ' ' || c == ' ' || c == ' ') {
              append("\\u").append(String.format("%04x", c.code))
            } else append(c)
      }
    }
    append('"')
  }
}
