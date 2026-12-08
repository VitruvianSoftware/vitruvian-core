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

/**
 * Pure JVM specification and security allowlist for the Vitruvian custom A2UI trust catalog.
 *
 * Kept free of Android/Compose imports so JVM unit tests can assert 100% parity with
 * `packages/design-system/web/src/a2ui/catalog.json` without an emulator or Android SDK.
 */
public object VitruvianCatalogSpec {
  public const val CATALOG_ID: String = "https://vitruviansoftware.dev/a2ui/catalog/v1"
  public const val A2UI_VERSION: String = "0.9"
  public const val CONFIRM_TAP_WINDOW_MS: Long = 4_000L

  public data class ComponentSpec(
      val name: String,
      val category: String,
      val requiredProps: List<String>,
      val optionalProps: List<String>,
  )

  public data class ValidationResult(
      val valid: Boolean,
      val componentType: String,
      val errors: List<String>,
  )

  public val COMPONENT_SPECS: Map<String, ComponentSpec> =
      linkedMapOf(
          "VColumn" to
              ComponentSpec(
                  name = "VColumn",
                  category = "layout",
                  requiredProps = listOf("children"),
                  optionalProps = listOf("gap", "align"),
              ),
          "VRow" to
              ComponentSpec(
                  name = "VRow",
                  category = "layout",
                  requiredProps = listOf("children"),
                  optionalProps = listOf("gap", "align", "wrap"),
              ),
          "VCard" to
              ComponentSpec(
                  name = "VCard",
                  category = "layout",
                  requiredProps = emptyList(),
                  optionalProps =
                      listOf("child", "children", "kicker", "title", "meta", "surface", "live"),
              ),
          "VText" to
              ComponentSpec(
                  name = "VText",
                  category = "layout",
                  requiredProps = listOf("text"),
                  optionalProps = listOf("variant", "dim"),
              ),
          "VStatus" to
              ComponentSpec(
                  name = "VStatus",
                  category = "trust",
                  requiredProps = listOf("signal", "text"),
                  optionalProps = listOf("label"),
              ),
          "VMetric" to
              ComponentSpec(
                  name = "VMetric",
                  category = "trust",
                  requiredProps = listOf("label", "value"),
                  optionalProps = listOf("delta", "down"),
              ),
          "VMeter" to
              ComponentSpec(
                  name = "VMeter",
                  category = "trust",
                  requiredProps = listOf("value"),
                  optionalProps = listOf("tone", "label"),
              ),
          "VSegBar" to
              ComponentSpec(
                  name = "VSegBar",
                  category = "trust",
                  requiredProps = listOf("total", "filled"),
                  optionalProps = listOf("warn"),
              ),
          "VTag" to
              ComponentSpec(
                  name = "VTag",
                  category = "trust",
                  requiredProps = listOf("text"),
                  optionalProps = listOf("tone"),
              ),
          "VBanner" to
              ComponentSpec(
                  name = "VBanner",
                  category = "trust",
                  requiredProps = listOf("label", "body"),
                  optionalProps = listOf("tone"),
              ),
          "VKeyValue" to
              ComponentSpec(
                  name = "VKeyValue",
                  category = "trust",
                  requiredProps = listOf("items"),
                  optionalProps = emptyList(),
              ),
          "VCode" to
              ComponentSpec(
                  name = "VCode",
                  category = "trust",
                  requiredProps = listOf("code"),
                  optionalProps = listOf("title", "copyable"),
              ),
          "VTerminal" to
              ComponentSpec(
                  name = "VTerminal",
                  category = "trust",
                  requiredProps = listOf("lines"),
                  optionalProps = listOf("title", "framed", "cursor"),
              ),
          "VActionRow" to
              ComponentSpec(
                  name = "VActionRow",
                  category = "trust",
                  requiredProps = listOf("actions"),
                  optionalProps = listOf("gap"),
              ),
      )

  public val SUPPORTED_COMPONENTS: Set<String> = COMPONENT_SPECS.keys

  private val FORBIDDEN_SEGMENTS = setOf("__proto__", "constructor", "prototype")

  /** Strict allowlist check for a component type name. */
  public fun validateCatalogComponent(type: String): Boolean = type in SUPPORTED_COMPONENTS

  /** Validates a component type against the allowlist and checks its required props. */
  public fun validateCatalogComponent(type: String, props: Map<String, Any?>): ValidationResult {
    val spec = COMPONENT_SPECS[type]
    if (spec == null) {
      return ValidationResult(
          valid = false,
          componentType = type,
          errors = listOf("Unsupported A2UI component type: \"$type\""),
      )
    }
    val errors = mutableListOf<String>()
    for (req in spec.requiredProps) {
      if (!props.containsKey(req) || props[req] == null) {
        errors += "Component \"$type\" is missing required prop \"$req\""
      }
    }
    return ValidationResult(
        valid = errors.isEmpty(),
        componentType = type,
        errors = errors,
    )
  }

  /**
   * Resolves an RFC 6901 JSON pointer (e.g. `"/checks/0/status"`) against [dataModel]. Rejects
   * non-pointer strings, out-of-range indices, and prototype-pollution keys.
   */
  public fun resolveA2uiPath(path: String, dataModel: Map<String, Any?>?): Any? {
    if (dataModel == null) return null
    if (path.isEmpty() || path == "/") return dataModel
    if (!path.startsWith("/")) return null

    val segments =
        path.substring(1).split("/").map { seg -> seg.replace("~1", "/").replace("~0", "~") }
    var current: Any? = dataModel

    for (segment in segments) {
      if (segment in FORBIDDEN_SEGMENTS) return null
      current =
          when (current) {
            is Map<*, *> -> {
              if (!current.containsKey(segment)) return null
              current[segment]
            }
            is List<*> -> {
              val index = segment.toIntOrNull() ?: return null
              if (index < 0 || index >= current.size) return null
              current[index]
            }
            else -> return null
          }
    }
    return current
  }

  /** Resolves an A2UI bound value (`{ path }`, `{ literal }`, or inline literal). */
  public fun resolveA2uiValue(raw: Any?, dataModel: Map<String, Any?>?): Any? {
    if (raw is Map<*, *>) {
      val path = raw["path"] as? String
      if (path != null) return resolveA2uiPath(path, dataModel)
      if (raw.containsKey("literal")) return raw["literal"]
    }
    return raw
  }

  /** Recursively resolves any `{ path }` / `{ literal }` values inside an action context map. */
  public fun resolveActionContext(
      value: Any?,
      dataModel: Map<String, Any?>?,
      depth: Int = 0,
  ): Any? {
    if (depth > 16 || value == null) return value
    return when (value) {
      is List<*> -> value.map { resolveActionContext(it, dataModel, depth + 1) }
      is Map<*, *> -> {
        val path = value["path"] as? String
        if (path != null) {
          resolveA2uiPath(path, dataModel)
        } else if (value.size == 1 && value.containsKey("literal")) {
          value["literal"]
        } else {
          val out = linkedMapOf<String, Any?>()
          for ((k, v) in value) {
            val key = k as? String ?: continue
            if (key in FORBIDDEN_SEGMENTS) continue
            out[key] = resolveActionContext(v, dataModel, depth + 1)
          }
          out
        }
      }
      else -> value
    }
  }
}

public data class VitruvianA2uiNode(
    val id: String,
    val component: String,
    val props: Map<String, Any?> = emptyMap(),
)

public data class VitruvianA2uiSurfaceModel(
    val surfaceId: String,
    val catalogId: String,
    val a2uiVersion: String = VitruvianCatalogSpec.A2UI_VERSION,
    val rootId: String? = null,
    val dataModel: Map<String, Any?> = emptyMap(),
    val components: List<VitruvianA2uiNode> = emptyList(),
)

public data class VitruvianA2uiActionEvent(
    val surfaceId: String,
    val componentId: String,
    val action: String,
    val context: Map<String, Any?> = emptyMap(),
)
