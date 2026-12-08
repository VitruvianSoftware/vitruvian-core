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

package com.vitruviansoftware.watch.code

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.sp
import com.vitruviansoftware.watch.common.TwoTapConfirmController
import com.vitruviansoftware.watch.common.WatchA2uiTrustCatalog
import dev.vitruvian.design.Banner
import dev.vitruvian.design.BannerTone
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Card
import dev.vitruvian.design.CardSurface
import dev.vitruvian.design.Code
import dev.vitruvian.design.KeyValue
import dev.vitruvian.design.KeyValueEntry
import dev.vitruvian.design.Label
import dev.vitruvian.design.Meter
import dev.vitruvian.design.Metric
import dev.vitruvian.design.SegBar
import dev.vitruvian.design.SegState
import dev.vitruvian.design.Space
import dev.vitruvian.design.Status
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.Terminal
import dev.vitruvian.design.TerminalLine
import dev.vitruvian.design.TerminalTone
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.design.a2ui.VitruvianA2uiActionEvent
import dev.vitruvian.design.a2ui.VitruvianA2uiNode
import dev.vitruvian.design.a2ui.VitruvianA2uiSurfaceModel
import dev.vitruvian.design.a2ui.VitruvianCatalogSpec
import kotlinx.coroutines.delay

/**
 * Compact Wear OS Compose renderer for the Vitruvian custom A2UI trust catalog
 * (`https://vitruviansoftware.dev/a2ui/catalog/v1`).
 *
 * Uses `//packages/design-system/android:a2ui_spec` and `//packages/design-system/android:lib`
 * directly without pulling mobile-only `androidx.a2ui` dependencies onto Wear OS. Enforces strict
 * catalog/component allowlisting, RFC 6901 data-model binding, fail-closed notices for unknown or
 * invalid nodes, and a 4-second two-tap armed confirmation window for sensitive actions.
 */
@Composable
public fun WearVitruvianA2uiSurface(
    surface: VitruvianA2uiSurfaceModel,
    modifier: Modifier = Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)? = null,
    onActionArmed: ((action: String, label: String) -> Unit)? = null,
) {
  if (surface.catalogId != VitruvianCatalogSpec.CATALOG_ID) {
    WearFailClosedNotice(
        message = "Unsupported A2UI catalog: \"${surface.catalogId}\".",
        modifier = modifier,
    )
    return
  }

  val nodeMap = remember(surface.components) { surface.components.associateBy { it.id } }
  if (nodeMap.size != surface.components.size) {
    WearFailClosedNotice(
        message = "Duplicate A2UI component ids in surface.",
        modifier = modifier,
    )
    return
  }

  val rootId = remember(surface) { WatchA2uiTrustCatalog.resolveRootId(surface) }
  if (rootId == null || !nodeMap.containsKey(rootId)) {
    WearFailClosedNotice(
        message = "A2UI surface has no root component.",
        modifier = modifier,
    )
    return
  }

  RenderWearSurfaceNode(
      nodeId = rootId,
      nodeMap = nodeMap,
      surface = surface,
      ancestors = emptySet(),
      modifier = modifier,
      onAction = onAction,
      onActionArmed = onActionArmed,
  )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RenderWearSurfaceNode(
    nodeId: String,
    nodeMap: Map<String, VitruvianA2uiNode>,
    surface: VitruvianA2uiSurfaceModel,
    ancestors: Set<String>,
    modifier: Modifier = Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)? = null,
    onActionArmed: ((action: String, label: String) -> Unit)? = null,
) {
  if (nodeId in ancestors) {
    WearFailClosedNotice(
        message = "Cyclic A2UI reference at \"$nodeId\".",
        modifier = modifier,
    )
    return
  }

  val node = nodeMap[nodeId]
  if (node == null) {
    WearFailClosedNotice(
        message = "Missing A2UI component \"$nodeId\".",
        modifier = modifier,
    )
    return
  }

  val validation = VitruvianCatalogSpec.validateCatalogComponent(node.component, node.props)
  if (!validation.valid) {
    WearFailClosedNotice(
        message = validation.errors.joinToString("; "),
        modifier = modifier,
    )
    return
  }

  val nextAncestors = ancestors + nodeId
  val props = node.props
  val dataModel = surface.dataModel

  when (node.component) {
    "VColumn" -> {
      val childIds = (props["children"] as? List<*>)?.filterIsInstance<String>().orEmpty()
      val gap = resolveWearSpace(props["gap"] as? String, Space.s2)
      val align = resolveWearColumnAlign(props["align"] as? String)
      Column(
          modifier = modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(gap),
          horizontalAlignment = align,
      ) {
        childIds.forEach { cid ->
          RenderWearSurfaceNode(
              nodeId = cid,
              nodeMap = nodeMap,
              surface = surface,
              ancestors = nextAncestors,
              modifier = Modifier.fillMaxWidth(),
              onAction = onAction,
              onActionArmed = onActionArmed,
          )
        }
      }
    }
    "VRow" -> {
      val childIds = (props["children"] as? List<*>)?.filterIsInstance<String>().orEmpty()
      val gap = resolveWearSpace(props["gap"] as? String, Space.s2)
      val wrap = props["wrap"] as? Boolean ?: true
      if (wrap) {
        FlowRow(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
          childIds.forEach { cid ->
            RenderWearSurfaceNode(
                nodeId = cid,
                nodeMap = nodeMap,
                surface = surface,
                ancestors = nextAncestors,
                onAction = onAction,
                onActionArmed = onActionArmed,
            )
          }
        }
      } else {
        Row(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalAlignment = resolveWearRowAlign(props["align"] as? String),
        ) {
          childIds.forEach { cid ->
            RenderWearSurfaceNode(
                nodeId = cid,
                nodeMap = nodeMap,
                surface = surface,
                ancestors = nextAncestors,
                onAction = onAction,
                onActionArmed = onActionArmed,
            )
          }
        }
      }
    }
    "VCard" -> {
      val singleChild = props["child"] as? String
      val childIds = (props["children"] as? List<*>)?.filterIsInstance<String>().orEmpty()
      val kicker = VitruvianCatalogSpec.resolveA2uiValue(props["kicker"], dataModel)?.toString()
      val title = VitruvianCatalogSpec.resolveA2uiValue(props["title"], dataModel)?.toString()
      val meta = VitruvianCatalogSpec.resolveA2uiValue(props["meta"], dataModel)?.toString()
      val surfaceStyle = resolveWearCardSurface(props["surface"] as? String)
      val live = props["live"] as? Boolean == true
      Card(
          modifier = modifier.fillMaxWidth(),
          kicker = kicker,
          title = title,
          meta = meta,
          surface = surfaceStyle,
          live = live,
          contentPadding = PaddingValues(Space.s3),
      ) {
        if (!singleChild.isNullOrBlank()) {
          RenderWearSurfaceNode(
              nodeId = singleChild,
              nodeMap = nodeMap,
              surface = surface,
              ancestors = nextAncestors,
              modifier = Modifier.fillMaxWidth(),
              onAction = onAction,
              onActionArmed = onActionArmed,
          )
        }
        childIds.forEach { cid ->
          RenderWearSurfaceNode(
              nodeId = cid,
              nodeMap = nodeMap,
              surface = surface,
              ancestors = nextAncestors,
              modifier = Modifier.fillMaxWidth(),
              onAction = onAction,
              onActionArmed = onActionArmed,
          )
        }
      }
    }
    "VText" ->
        RenderWearText(
            text =
                VitruvianCatalogSpec.resolveA2uiValue(props["text"], dataModel)
                    ?.toString()
                    .orEmpty(),
            variant = props["variant"] as? String,
            dim = props["dim"] as? Boolean == true,
            modifier = modifier,
        )
    "VStatus" ->
        RenderWearStatus(
            signal = VitruvianCatalogSpec.resolveA2uiValue(props["signal"], dataModel)?.toString(),
            text =
                VitruvianCatalogSpec.resolveA2uiValue(props["text"], dataModel)
                    ?.toString()
                    .orEmpty(),
            label = VitruvianCatalogSpec.resolveA2uiValue(props["label"], dataModel)?.toString(),
            modifier = modifier,
        )
    "VMetric" ->
        RenderWearMetric(
            label =
                VitruvianCatalogSpec.resolveA2uiValue(props["label"], dataModel)
                    ?.toString()
                    .orEmpty(),
            value =
                VitruvianCatalogSpec.resolveA2uiValue(props["value"], dataModel)
                    ?.toString()
                    .orEmpty(),
            delta = VitruvianCatalogSpec.resolveA2uiValue(props["delta"], dataModel)?.toString(),
            down =
                VitruvianCatalogSpec.resolveA2uiValue(props["down"], dataModel) as? Boolean == true,
            modifier = modifier,
        )
    "VMeter" -> {
      val raw = VitruvianCatalogSpec.resolveA2uiValue(props["value"], dataModel) as? Number
      RenderWearMeter(
          value = raw?.toFloat() ?: 0f,
          tone = VitruvianCatalogSpec.resolveA2uiValue(props["tone"], dataModel)?.toString(),
          label = VitruvianCatalogSpec.resolveA2uiValue(props["label"], dataModel)?.toString(),
          modifier = modifier,
      )
    }
    "VSegBar" -> {
      val total =
          (VitruvianCatalogSpec.resolveA2uiValue(props["total"], dataModel) as? Number)?.toInt()
              ?: 1
      val filled =
          (VitruvianCatalogSpec.resolveA2uiValue(props["filled"], dataModel) as? Number)?.toInt()
              ?: 0
      val warn =
          (VitruvianCatalogSpec.resolveA2uiValue(props["warn"], dataModel) as? Number)?.toInt() ?: 0
      RenderWearSegBar(total = total, filled = filled, warn = warn, modifier = modifier)
    }
    "VTag" ->
        RenderWearTag(
            text =
                VitruvianCatalogSpec.resolveA2uiValue(props["text"], dataModel)
                    ?.toString()
                    .orEmpty(),
            tone = VitruvianCatalogSpec.resolveA2uiValue(props["tone"], dataModel)?.toString(),
            modifier = modifier,
        )
    "VBanner" ->
        RenderWearBanner(
            tone = VitruvianCatalogSpec.resolveA2uiValue(props["tone"], dataModel)?.toString(),
            label =
                VitruvianCatalogSpec.resolveA2uiValue(props["label"], dataModel)
                    ?.toString()
                    .orEmpty(),
            body =
                VitruvianCatalogSpec.resolveA2uiValue(props["body"], dataModel)
                    ?.toString()
                    .orEmpty(),
            modifier = modifier,
        )
    "VKeyValue" ->
        RenderWearKeyValue(
            rawItems = VitruvianCatalogSpec.resolveA2uiValue(props["items"], dataModel),
            dataModel = dataModel,
            modifier = modifier,
        )
    "VCode" ->
        Code(
            code =
                VitruvianCatalogSpec.resolveA2uiValue(props["code"], dataModel)
                    ?.toString()
                    .orEmpty(),
            modifier = modifier,
            title = VitruvianCatalogSpec.resolveA2uiValue(props["title"], dataModel)?.toString(),
            copyable = false,
        )
    "VTerminal" ->
        RenderWearTerminal(
            title = VitruvianCatalogSpec.resolveA2uiValue(props["title"], dataModel)?.toString(),
            rawLines = VitruvianCatalogSpec.resolveA2uiValue(props["lines"], dataModel),
            cursor = props["cursor"] as? Boolean == true,
            dataModel = dataModel,
            modifier = modifier,
        )
    "VActionRow" -> {
      val actions = props["actions"] as? List<*> ?: emptyList<Any?>()
      val gap = resolveWearSpace(props["gap"] as? String, Space.s2)
      RenderWearActionRow(
          surfaceId = surface.surfaceId,
          rawActions = actions,
          gap = gap,
          dataModel = dataModel,
          modifier = modifier,
          onArmed = onActionArmed,
          onInvoke = { actionName, ctx ->
            onAction?.invoke(
                VitruvianA2uiActionEvent(
                    surfaceId = surface.surfaceId,
                    componentId = node.id,
                    action = actionName,
                    context = ctx,
                ),
            )
          },
      )
    }
    else ->
        WearFailClosedNotice(
            message = "Unsupported A2UI component: \"${node.component}\".",
            modifier = modifier,
        )
  }
}

@Composable
private fun WearFailClosedNotice(message: String, modifier: Modifier = Modifier) {
  Banner(
      tone = BannerTone.Warn,
      label = "A2UI BLOCKED",
      body = message,
      modifier = modifier,
  )
}

@Composable
private fun RenderWearText(
    text: String,
    variant: String?,
    dim: Boolean,
    modifier: Modifier = Modifier,
) {
  val color = if (dim) Vitruvian.textDim else Vitruvian.text
  when (variant) {
    "h1" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.h2.copy(fontSize = 19.sp),
            color = color,
        )
    "h2" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.barTitle,
            color = color,
        )
    "h3" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.barTitle.copy(fontSize = 15.sp),
            color = color,
        )
    "label" -> Label(text = text, modifier = modifier, color = color)
    "caption" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.listSub,
            color = Vitruvian.textDim,
        )
    "mono" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.mono.copy(fontSize = 12.sp),
            color = color,
        )
    else ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.body.copy(fontSize = 13.sp),
            color = color,
        )
  }
}

@Composable
private fun RenderWearStatus(
    signal: String?,
    text: String,
    label: String?,
    modifier: Modifier = Modifier,
) {
  val tone =
      when (signal) {
        "ok" -> StatusTone.Ok
        "warn" -> StatusTone.Warn
        "crit" -> StatusTone.Crit
        "run" -> StatusTone.Run
        else -> StatusTone.Neutral
      }
  Status(tone = tone, modifier = modifier, text = text.ifEmpty { signal ?: "idle" }, label = label)
}

@Composable
private fun RenderWearMetric(
    label: String,
    value: String,
    delta: String?,
    down: Boolean,
    modifier: Modifier = Modifier,
) {
  Metric(
      label = label,
      value = value,
      modifier = modifier,
      delta = delta,
      valueSize = 20.sp,
      valueColor = if (down) Vitruvian.sanguineText else Vitruvian.text,
  )
}

@Composable
private fun RenderWearMeter(
    value: Float,
    tone: String?,
    label: String?,
    modifier: Modifier = Modifier,
) {
  val fillColor =
      when (tone) {
        "warn" -> Vitruvian.warn
        "crit" -> Vitruvian.crit
        else -> Vitruvian.accent
      }
  Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Space.s1)) {
    if (!label.isNullOrBlank()) {
      Label(text = label)
    }
    Meter(fraction = value.coerceIn(0f, 1f), fillColor = fillColor)
  }
}

@Composable
private fun RenderWearSegBar(
    total: Int,
    filled: Int,
    warn: Int,
    modifier: Modifier = Modifier,
) {
  val safeTotal = total.coerceAtLeast(1)
  val safeFilled = filled.coerceAtLeast(0)
  val safeWarn = warn.coerceAtLeast(0)
  val segments =
      List(safeTotal) { index ->
        when {
          index < safeFilled -> SegState.On
          index < safeFilled + safeWarn -> SegState.Warn
          else -> SegState.Empty
        }
      }
  SegBar(segments = segments, modifier = modifier)
}

@Composable
private fun RenderWearTag(text: String, tone: String?, modifier: Modifier = Modifier) {
  val tagTone =
      when (tone) {
        "accent" -> TagTone.Accent
        "sanguine" -> TagTone.Sanguine
        "ok" -> TagTone.Ok
        "warn" -> TagTone.Warn
        "outline" -> TagTone.Outline
        else -> TagTone.Neutral
      }
  Tag(text = text, tone = tagTone, modifier = modifier)
}

@Composable
private fun RenderWearBanner(
    tone: String?,
    label: String,
    body: String,
    modifier: Modifier = Modifier,
) {
  val bannerTone =
      when (tone) {
        "warn" -> BannerTone.Warn
        "err" -> BannerTone.Err
        else -> BannerTone.Info
      }
  Banner(tone = bannerTone, label = label, body = body, modifier = modifier)
}

@Composable
private fun RenderWearKeyValue(
    rawItems: Any?,
    dataModel: Map<String, Any?>?,
    modifier: Modifier = Modifier,
) {
  val entries =
      (rawItems as? List<*>)
          ?.mapNotNull { item ->
            val map = item as? Map<*, *> ?: return@mapNotNull null
            val key =
                VitruvianCatalogSpec.resolveA2uiValue(map["key"], dataModel)?.toString().orEmpty()
            val value =
                VitruvianCatalogSpec.resolveA2uiValue(map["value"], dataModel)?.toString().orEmpty()
            val mono = map["mono"] as? Boolean ?: true
            KeyValueEntry(key = key, value = value, mono = mono)
          }
          .orEmpty()
  KeyValue(items = entries, modifier = modifier)
}

@Composable
private fun RenderWearTerminal(
    title: String?,
    rawLines: Any?,
    cursor: Boolean,
    dataModel: Map<String, Any?>?,
    modifier: Modifier = Modifier,
) {
  val lines =
      (rawLines as? List<*>)
          ?.mapNotNull { item ->
            val map = item as? Map<*, *> ?: return@mapNotNull null
            val kind = map["kind"] as? String ?: "out"
            val text =
                VitruvianCatalogSpec.resolveA2uiValue(map["text"], dataModel)?.toString().orEmpty()
            val (prefix, tone) =
                when (kind) {
                  "cmd" -> "$" to TerminalTone.Text
                  "ok" -> "✓" to TerminalTone.Ok
                  "warn" -> "!" to TerminalTone.Warn
                  "err" -> "×" to TerminalTone.Err
                  else -> " " to TerminalTone.Dim
                }
            TerminalLine(prefix = prefix, text = text, tone = tone)
          }
          .orEmpty()
  Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Space.s1)) {
    if (!title.isNullOrBlank()) {
      Label(text = title)
    }
    Terminal(lines = lines, fontSize = 11.sp, cursor = cursor)
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RenderWearActionRow(
    surfaceId: String,
    rawActions: List<*>,
    gap: Dp,
    dataModel: Map<String, Any?>?,
    modifier: Modifier = Modifier,
    onArmed: ((action: String, label: String) -> Unit)?,
    onInvoke: (action: String, context: Map<String, Any?>) -> Unit,
) {
  val view = LocalView.current
  val confirmController = remember(surfaceId) { TwoTapConfirmController() }
  var armedId by remember(surfaceId) { mutableStateOf<String?>(null) }

  LaunchedEffect(armedId) {
    if (armedId != null) {
      delay(confirmController.confirmWindowMs)
      confirmController.reset()
      armedId = null
    }
  }

  FlowRow(
      modifier = modifier.fillMaxWidth(),
      horizontalArrangement = Arrangement.spacedBy(gap),
      verticalArrangement = Arrangement.spacedBy(Space.s2),
  ) {
    rawActions.forEachIndexed { idx, raw ->
      val map = raw as? Map<*, *> ?: return@forEachIndexed
      val actionName = map["action"] as? String ?: return@forEachIndexed
      val id = map["id"] as? String ?: "$actionName-$idx"
      val label =
          VitruvianCatalogSpec.resolveA2uiValue(map["label"], dataModel)?.toString() ?: actionName
      val confirmTap =
          WatchA2uiTrustCatalog.requiresConfirmTap(actionName, map["confirmTap"] as? Boolean)
      val disabled = map["disabled"] as? Boolean == true
      val isArmed = confirmTap && armedId == id
      val variant =
          if (isArmed) {
            ButtonVariant.Danger
          } else {
            when (map["variant"] as? String) {
              "primary" -> ButtonVariant.Primary
              "ghost" -> ButtonVariant.Ghost
              "danger" -> ButtonVariant.Danger
              else -> ButtonVariant.Secondary
            }
          }
      VButton(
          label = if (isArmed) "Confirm $label" else label,
          onClick = {
            val nowMs = System.currentTimeMillis()
            when (confirmController.onActionTap(id, confirmTap, nowMs)) {
              is TwoTapConfirmController.TapOutcome.Armed -> {
                armedId = id
                view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                onArmed?.invoke(actionName, label)
              }
              is TwoTapConfirmController.TapOutcome.Dispatched -> {
                armedId = null
                val resolvedCtx =
                    VitruvianCatalogSpec.resolveActionContext(map["context"], dataModel)
                        as? Map<*, *>
                val safeCtx =
                    resolvedCtx
                        ?.entries
                        ?.mapNotNull { (k, v) -> (k as? String)?.let { it to v } }
                        ?.toMap()
                        .orEmpty()
                view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
                onInvoke(actionName, safeCtx)
              }
            }
          },
          variant = variant,
          enabled = !disabled,
          contentPadding = PaddingValues(horizontal = Space.s3, vertical = Space.s1),
          maxLines = 2,
      )
    }
  }
}

private fun resolveWearSpace(token: String?, fallback: Dp): Dp =
    when (token) {
      "s1" -> Space.s1
      "s2" -> Space.s2
      "s3" -> Space.s3
      "s4" -> Space.s4
      "s5" -> Space.s5
      "s6" -> Space.s6
      else -> fallback
    }

private fun resolveWearColumnAlign(align: String?): Alignment.Horizontal =
    when (align) {
      "center" -> Alignment.CenterHorizontally
      "end" -> Alignment.End
      else -> Alignment.Start
    }

private fun resolveWearRowAlign(align: String?): Alignment.Vertical =
    when (align) {
      "start" -> Alignment.Top
      "end" -> Alignment.Bottom
      else -> Alignment.CenterVertically
    }

private fun resolveWearCardSurface(surface: String?): CardSurface =
    when (surface) {
      "fill" -> CardSurface.Fill
      "glass" -> CardSurface.Glass
      else -> CardSurface.Plate
    }
