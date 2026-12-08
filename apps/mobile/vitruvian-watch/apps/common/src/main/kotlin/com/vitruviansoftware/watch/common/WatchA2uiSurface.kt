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

package com.vitruviansoftware.watch.common

import dev.vitruvian.design.a2ui.VitruvianA2uiNode
import dev.vitruvian.design.a2ui.VitruvianA2uiSurfaceModel
import dev.vitruvian.design.a2ui.VitruvianCatalogSpec

/**
 * Pure-JVM A2UI trust-catalog parser, validator, data-model resolver, and two-tap confirmation
 * state machine for `vitruvian-watch`.
 *
 * Kept free of Android/Compose imports so JVM unit tests verify fail-closed allowlist behavior, RFC
 * 6901 pointer resolution, and 4s armed confirmation without an emulator.
 */
public sealed class WatchA2uiParseResult {
  public data class Success(public val surface: VitruvianA2uiSurfaceModel) : WatchA2uiParseResult()

  public data class Failure(public val error: String) : WatchA2uiParseResult()
}

public data class WatchA2uiSurfaceValidation(
    val valid: Boolean,
    val errors: List<String>,
    val rootId: String? = null,
    val invalidNodeIds: Set<String> = emptySet(),
)

public object WatchA2uiTrustCatalog {
  public val SENSITIVE_ACTIONS: Set<String> =
      setOf(
          "approve_enqueue",
          "approve_pr",
          "enqueue_pr",
          "dispatch_agent",
          "merge",
          "deploy",
          "restart",
          "delete",
      )

  public fun validateComponent(type: String): Boolean =
      VitruvianCatalogSpec.validateCatalogComponent(type)

  public fun validateComponent(
      type: String,
      props: Map<String, Any?>,
  ): VitruvianCatalogSpec.ValidationResult =
      VitruvianCatalogSpec.validateCatalogComponent(type, props)

  public fun resolvePath(path: String, dataModel: Map<String, Any?>?): Any? =
      VitruvianCatalogSpec.resolveA2uiPath(path, dataModel)

  public fun resolveValue(raw: Any?, dataModel: Map<String, Any?>?): Any? =
      VitruvianCatalogSpec.resolveA2uiValue(raw, dataModel)

  public fun resolveActionContext(value: Any?, dataModel: Map<String, Any?>?): Any? =
      VitruvianCatalogSpec.resolveActionContext(value, dataModel)

  public fun requiresConfirmTap(actionName: String, explicitConfirmTap: Boolean?): Boolean =
      explicitConfirmTap == true || actionName in SENSITIVE_ACTIONS

  public fun resolveRootId(surface: VitruvianA2uiSurfaceModel): String? {
    val nodeIds = surface.components.mapTo(HashSet()) { it.id }
    val explicit = surface.rootId
    if (!explicit.isNullOrBlank()) {
      return explicit.takeIf { it in nodeIds }
    }
    return if ("root" in nodeIds) "root" else surface.components.firstOrNull()?.id
  }

  /**
   * Validates a full surface fail-closed against [VitruvianCatalogSpec]. Checks catalog ID,
   * duplicate node IDs, root presence, reachable cycles, missing referenced nodes, and strict
   * component allowlist + required props.
   */
  public fun validateSurface(surface: VitruvianA2uiSurfaceModel): WatchA2uiSurfaceValidation {
    if (surface.catalogId != VitruvianCatalogSpec.CATALOG_ID) {
      return WatchA2uiSurfaceValidation(
          valid = false,
          errors = listOf("Unsupported A2UI catalog: \"${surface.catalogId}\""),
      )
    }

    val errors = mutableListOf<String>()
    val invalidIds = linkedSetOf<String>()
    val nodeMap = linkedMapOf<String, VitruvianA2uiNode>()

    for (node in surface.components) {
      if (node.id.isBlank()) {
        errors += "A2UI component is missing a non-blank id"
        continue
      }
      if (nodeMap.containsKey(node.id)) {
        errors += "Duplicate A2UI component id: \"${node.id}\""
        invalidIds += node.id
        continue
      }
      nodeMap[node.id] = node
    }

    val rootId =
        surface.rootId
            ?: if (nodeMap.containsKey("root")) "root" else surface.components.firstOrNull()?.id
    if (rootId.isNullOrBlank() || !nodeMap.containsKey(rootId)) {
      errors += "A2UI surface has no valid root component"
      return WatchA2uiSurfaceValidation(
          valid = false,
          errors = errors,
          rootId = rootId,
          invalidNodeIds = invalidIds,
      )
    }

    val visited = mutableSetOf<String>()

    fun visit(nodeId: String, ancestors: Set<String>) {
      if (nodeId in ancestors) {
        errors += "Cyclic A2UI reference detected at \"$nodeId\""
        invalidIds += nodeId
        return
      }
      if (!visited.add(nodeId)) return

      val node = nodeMap[nodeId]
      if (node == null) {
        errors += "Missing A2UI component \"$nodeId\""
        invalidIds += nodeId
        return
      }

      val result = VitruvianCatalogSpec.validateCatalogComponent(node.component, node.props)
      if (!result.valid) {
        errors += result.errors
        invalidIds += node.id
      }

      val nextAncestors = ancestors + nodeId
      for (childId in childIdsForNode(node)) {
        visit(childId, nextAncestors)
      }
    }

    visit(rootId, emptySet())

    return WatchA2uiSurfaceValidation(
        valid = errors.isEmpty(),
        errors = errors,
        rootId = rootId,
        invalidNodeIds = invalidIds,
    )
  }

  private fun childIdsForNode(node: VitruvianA2uiNode): List<String> {
    val ids = mutableListOf<String>()
    val singleChild = node.props["child"] as? String
    if (!singleChild.isNullOrBlank()) {
      ids += singleChild
    }
    val children = node.props["children"] as? List<*>
    if (children != null) {
      for (item in children) {
        if (item is String && item.isNotBlank()) {
          ids += item
        }
      }
    }
    return ids
  }
}

/**
 * Pure-JVM stdlib-only parser for Vitruvian A2UI JSON surface payloads.
 *
 * Accepts both flat component objects (`{"id": "...", "component": "VCard", "title": "..."}`) and
 * wrapped-props objects (`{"id": "...", "component": "VCard", "props": {...}}`).
 */
public object WatchA2uiSurfaceParser {
  private const val MAX_JSON_DEPTH = 32

  public fun parse(jsonText: String): WatchA2uiParseResult {
    if (jsonText.isBlank()) {
      return WatchA2uiParseResult.Failure("Empty A2UI payload")
    }
    val rootObj =
        try {
          val parsed = MiniJsonParser(jsonText, MAX_JSON_DEPTH).parseValue()
          parsed as? Map<*, *>
              ?: return WatchA2uiParseResult.Failure("A2UI surface root must be a JSON object")
        } catch (e: IllegalStateException) {
          return WatchA2uiParseResult.Failure(e.message ?: "Malformed A2UI JSON")
        }

    val surfaceId = (rootObj["surfaceId"] as? String)?.trim().orEmpty()
    if (surfaceId.isEmpty()) {
      return WatchA2uiParseResult.Failure("Missing required \"surfaceId\"")
    }
    val catalogId = (rootObj["catalogId"] as? String)?.trim().orEmpty()
    if (catalogId.isEmpty()) {
      return WatchA2uiParseResult.Failure("Missing required \"catalogId\"")
    }
    val a2uiVersion =
        (rootObj["a2uiVersion"] as? String)?.takeIf { it.isNotBlank() }
            ?: VitruvianCatalogSpec.A2UI_VERSION
    val rootId = (rootObj["rootId"] as? String)?.takeIf { it.isNotBlank() }

    val dataModel =
        when (val rawDataModel = rootObj["dataModel"]) {
          null -> emptyMap()
          is Map<*, *> -> toStringKeyedMap(rawDataModel)
          else -> return WatchA2uiParseResult.Failure("\"dataModel\" must be a JSON object")
        }

    val rawComponents =
        rootObj["components"] as? List<*>
            ?: return WatchA2uiParseResult.Failure("Missing required \"components\" array")
    val nodes = mutableListOf<VitruvianA2uiNode>()

    rawComponents.forEachIndexed { idx, rawItem ->
      val compMap =
          rawItem as? Map<*, *>
              ?: return WatchA2uiParseResult.Failure("Component at index $idx must be an object")
      val id = (compMap["id"] as? String)?.trim().orEmpty()
      if (id.isEmpty()) {
        return WatchA2uiParseResult.Failure("Component at index $idx is missing \"id\"")
      }
      val component = (compMap["component"] as? String)?.trim().orEmpty()
      if (component.isEmpty()) {
        return WatchA2uiParseResult.Failure("Component \"$id\" is missing \"component\"")
      }

      val wrappedProps = compMap["props"] as? Map<*, *>
      val hasFlatProps = compMap.keys.any { it != "id" && it != "component" && it != "props" }
      val props =
          if (!hasFlatProps && wrappedProps != null) {
            toStringKeyedMap(wrappedProps)
          } else {
            val out = linkedMapOf<String, Any?>()
            for ((k, v) in compMap) {
              val key = k as? String ?: continue
              if (key == "id" || key == "component") continue
              out[key] = v
            }
            out
          }

      nodes += VitruvianA2uiNode(id = id, component = component, props = props)
    }

    return WatchA2uiParseResult.Success(
        VitruvianA2uiSurfaceModel(
            surfaceId = surfaceId,
            catalogId = catalogId,
            a2uiVersion = a2uiVersion,
            rootId = rootId,
            dataModel = dataModel,
            components = nodes,
        ),
    )
  }

  private fun toStringKeyedMap(raw: Map<*, *>?): Map<String, Any?> {
    if (raw == null) return emptyMap()
    val out = linkedMapOf<String, Any?>()
    for ((k, v) in raw) {
      val key = k as? String ?: continue
      out[key] = v
    }
    return out
  }

  private class MiniJsonParser(
      private val src: String,
      private val maxDepth: Int,
  ) {
    private var pos = 0

    fun parseValue(depth: Int = 0): Any? {
      check(depth <= maxDepth) { "JSON nesting exceeds limit ($maxDepth)" }
      skipWs()
      check(pos < src.length) { "Unexpected EOF at $pos" }
      val value =
          when (val ch = src[pos]) {
            '{' -> parseObject(depth)
            '[' -> parseArray(depth)
            '"' -> parseString()
            't' -> expectLiteral("true", true)
            'f' -> expectLiteral("false", false)
            'n' -> expectLiteral("null", null)
            '-',
            in '0'..'9' -> parseNumber()
            else -> error("Unexpected char '$ch' at $pos")
          }
      if (depth == 0) {
        skipWs()
        check(pos == src.length) { "Trailing content at $pos" }
      }
      return value
    }

    private fun parseObject(depth: Int): Map<String, Any?> {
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
        map[key] = parseValue(depth + 1)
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

    private fun parseArray(depth: Int): List<Any?> {
      expect('[')
      val list = mutableListOf<Any?>()
      skipWs()
      if (peek() == ']') {
        pos++
        return list
      }
      while (true) {
        list += parseValue(depth + 1)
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
            check(pos < src.length) { "Unterminated escape at $pos" }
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
                check(pos + 4 <= src.length) { "Invalid unicode escape at $pos" }
                val hex = src.substring(pos, pos + 4)
                val code = hex.toIntOrNull(16) ?: error("Invalid hex escape \"$hex\"")
                pos += 4
                sb.append(code.toChar())
              }
              else -> error("Invalid escape '\\$esc' at $pos")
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
      check(pos < src.length && src[pos].isDigit()) { "Invalid number at $start" }
      while (pos < src.length && src[pos].isDigit()) pos++
      var isFloat = false
      if (pos < src.length && src[pos] == '.') {
        isFloat = true
        pos++
        check(pos < src.length && src[pos].isDigit()) { "Invalid fraction at $pos" }
        while (pos < src.length && src[pos].isDigit()) pos++
      }
      if (pos < src.length && (src[pos] == 'e' || src[pos] == 'E')) {
        isFloat = true
        pos++
        if (pos < src.length && (src[pos] == '+' || src[pos] == '-')) pos++
        check(pos < src.length && src[pos].isDigit()) { "Invalid exponent at $pos" }
        while (pos < src.length && src[pos].isDigit()) pos++
      }
      val raw = src.substring(start, pos)
      return if (isFloat) {
        raw.toDoubleOrNull() ?: error("Invalid float \"$raw\"")
      } else {
        raw.toLongOrNull() ?: error("Invalid integer \"$raw\"")
      }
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

/**
 * Pure-JVM two-tap armed confirmation controller enforcing
 * [VitruvianCatalogSpec.CONFIRM_TAP_WINDOW_MS] (4,000 ms) for sensitive wrist actions such as PR
 * approval or agent dispatch.
 */
public class TwoTapConfirmController(
    public val confirmWindowMs: Long = VitruvianCatalogSpec.CONFIRM_TAP_WINDOW_MS,
) {
  public sealed class TapOutcome {
    public data class Armed(
        public val actionId: String,
        public val expiresAtMs: Long,
    ) : TapOutcome()

    public data class Dispatched(public val actionId: String) : TapOutcome()
  }

  public var armedActionId: String? = null
    private set

  public var armedAtMs: Long? = null
    private set

  init {
    require(confirmWindowMs > 0L) { "confirmWindowMs must be positive" }
  }

  public fun isArmed(actionId: String, nowMs: Long): Boolean {
    val currentId = armedActionId ?: return false
    val startedAt = armedAtMs ?: return false
    if (currentId != actionId) return false
    return (nowMs - startedAt) in 0L..confirmWindowMs
  }

  public fun remainingMs(actionId: String, nowMs: Long): Long {
    if (!isArmed(actionId, nowMs)) return 0L
    val startedAt = armedAtMs ?: return 0L
    return (confirmWindowMs - (nowMs - startedAt)).coerceAtLeast(0L)
  }

  public fun expireIfElapsed(nowMs: Long): Boolean {
    val startedAt = armedAtMs ?: return false
    if (nowMs - startedAt > confirmWindowMs || nowMs < startedAt) {
      reset()
      return true
    }
    return false
  }

  public fun onActionTap(actionId: String, confirmTap: Boolean, nowMs: Long): TapOutcome {
    if (!confirmTap) {
      reset()
      return TapOutcome.Dispatched(actionId)
    }
    if (isArmed(actionId, nowMs)) {
      reset()
      return TapOutcome.Dispatched(actionId)
    }
    armedActionId = actionId
    armedAtMs = nowMs
    return TapOutcome.Armed(actionId = actionId, expiresAtMs = nowMs + confirmWindowMs)
  }

  public fun reset() {
    armedActionId = null
    armedAtMs = null
  }
}

/** Builds compact Vitruvian A2UI trust-catalog surfaces for `Vitruvian Watch Code` wrist cards. */
public object WatchA2uiApprovalCards {
  public fun forPendingApproval(item: PendingApprovalItem): VitruvianA2uiSurfaceModel {
    val isPr = item.prNumber != null
    val primaryAction =
        if (isPr) ApprovalDecision.APPROVE_AND_ENQUEUE else ApprovalDecision.ACK_ALERT
    val secondaryAction = if (isPr) ApprovalDecision.HOLD_PR else ApprovalDecision.DISMISS
    val statusSignal = if (isPr) "run" else "ok"
    val statusText = if (isPr) "awaiting sign-off" else "healthy"

    val dataModel =
        mapOf(
            "item" to
                mapOf(
                    "id" to item.id,
                    "title" to item.title,
                    "subtitle" to item.subtitle,
                    "agent" to "@${item.agent.id}",
                    "role" to item.agent.roleTitle,
                    "statusSignal" to statusSignal,
                    "statusText" to statusText,
                    "prNumber" to item.prNumber,
                ),
        )

    return VitruvianA2uiSurfaceModel(
        surfaceId = "watch-code-${item.id}",
        catalogId = VitruvianCatalogSpec.CATALOG_ID,
        rootId = "root",
        dataModel = dataModel,
        components =
            listOf(
                VitruvianA2uiNode(
                    id = "root",
                    component = "VCard",
                    props =
                        mapOf(
                            "kicker" to "CODE · @${item.agent.id}",
                            "title" to mapOf("path" to "/item/title"),
                            "meta" to mapOf("path" to "/item/subtitle"),
                            "surface" to "fill",
                            "live" to isPr,
                            "children" to listOf("status", "ledger", "actions"),
                        ),
                ),
                VitruvianA2uiNode(
                    id = "status",
                    component = "VStatus",
                    props =
                        mapOf(
                            "signal" to mapOf("path" to "/item/statusSignal"),
                            "text" to mapOf("path" to "/item/statusText"),
                        ),
                ),
                VitruvianA2uiNode(
                    id = "ledger",
                    component = "VKeyValue",
                    props =
                        mapOf(
                            "items" to
                                listOf(
                                    mapOf(
                                        "key" to "Agent",
                                        "value" to mapOf("path" to "/item/role"),
                                        "mono" to true,
                                    ),
                                    mapOf(
                                        "key" to "Item",
                                        "value" to mapOf("path" to "/item/id"),
                                        "mono" to true,
                                    ),
                                ),
                        ),
                ),
                VitruvianA2uiNode(
                    id = "actions",
                    component = "VActionRow",
                    props =
                        mapOf(
                            "gap" to "s2",
                            "actions" to
                                listOf(
                                    mapOf(
                                        "id" to "primary-${item.id}",
                                        "label" to primaryAction.label,
                                        "action" to primaryAction.wireValue,
                                        "variant" to "primary",
                                        "confirmTap" to isPr,
                                        "context" to
                                            mapOf(
                                                "itemId" to mapOf("path" to "/item/id"),
                                                "prNumber" to mapOf("path" to "/item/prNumber"),
                                            ),
                                    ),
                                    mapOf(
                                        "id" to "secondary-${item.id}",
                                        "label" to secondaryAction.label,
                                        "action" to secondaryAction.wireValue,
                                        "variant" to "danger",
                                        "confirmTap" to false,
                                        "context" to
                                            mapOf(
                                                "itemId" to mapOf("path" to "/item/id"),
                                                "prNumber" to mapOf("path" to "/item/prNumber"),
                                            ),
                                    ),
                                ),
                        ),
                ),
            ),
    )
  }

  public fun forVoiceDispatch(request: VoiceDispatchRequest): VitruvianA2uiSurfaceModel {
    val dataModel =
        mapOf(
            "dispatch" to
                mapOf(
                    "agent" to request.routedAgent.id,
                    "role" to request.routedAgent.roleTitle,
                    "prompt" to request.transcript.trim(),
                ),
        )
    return VitruvianA2uiSurfaceModel(
        surfaceId = "watch-voice-${request.routedAgent.id}",
        catalogId = VitruvianCatalogSpec.CATALOG_ID,
        rootId = "root",
        dataModel = dataModel,
        components =
            listOf(
                VitruvianA2uiNode(
                    id = "root",
                    component = "VCard",
                    props =
                        mapOf(
                            "kicker" to "VOICE DISPATCH",
                            "title" to "@${request.routedAgent.id}",
                            "meta" to mapOf("path" to "/dispatch/role"),
                            "surface" to "fill",
                            "live" to true,
                            "children" to listOf("prompt", "actions"),
                        ),
                ),
                VitruvianA2uiNode(
                    id = "prompt",
                    component = "VText",
                    props =
                        mapOf(
                            "text" to mapOf("path" to "/dispatch/prompt"),
                            "variant" to "mono",
                        ),
                ),
                VitruvianA2uiNode(
                    id = "actions",
                    component = "VActionRow",
                    props =
                        mapOf(
                            "gap" to "s2",
                            "actions" to
                                listOf(
                                    mapOf(
                                        "id" to "dispatch-${request.routedAgent.id}",
                                        "label" to "Dispatch",
                                        "action" to "dispatch_agent",
                                        "variant" to "primary",
                                        "confirmTap" to true,
                                        "context" to
                                            mapOf(
                                                "agent" to mapOf("path" to "/dispatch/agent"),
                                                "prompt" to mapOf("path" to "/dispatch/prompt"),
                                            ),
                                    ),
                                    mapOf(
                                        "id" to "cancel-${request.routedAgent.id}",
                                        "label" to "Cancel",
                                        "action" to "cancel_dispatch",
                                        "variant" to "ghost",
                                        "confirmTap" to false,
                                    ),
                                ),
                        ),
                ),
            ),
    )
  }
}
