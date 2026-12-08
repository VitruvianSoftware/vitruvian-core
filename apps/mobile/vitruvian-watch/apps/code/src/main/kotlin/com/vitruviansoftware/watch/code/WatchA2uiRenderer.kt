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

private object WearA2uiLookups {
  val spaces: Map<String, Dp> =
      mapOf(
          "s1" to Space.s1,
          "s2" to Space.s2,
          "s3" to Space.s3,
          "s4" to Space.s4,
          "s5" to Space.s5,
          "s6" to Space.s6,
      )

  val columnAligns: Map<String, Alignment.Horizontal> =
      mapOf(
          "center" to Alignment.CenterHorizontally,
          "end" to Alignment.End,
      )

  val rowAligns: Map<String, Alignment.Vertical> =
      mapOf(
          "start" to Alignment.Top,
          "end" to Alignment.Bottom,
      )

  val cardSurfaces: Map<String, CardSurface> =
      mapOf(
          "fill" to CardSurface.Fill,
          "glass" to CardSurface.Glass,
      )

  val statusTones: Map<String, StatusTone> =
      mapOf(
          "ok" to StatusTone.Ok,
          "warn" to StatusTone.Warn,
          "crit" to StatusTone.Crit,
          "run" to StatusTone.Run,
      )

  val tagTones: Map<String, TagTone> =
      mapOf(
          "accent" to TagTone.Accent,
          "sanguine" to TagTone.Sanguine,
          "ok" to TagTone.Ok,
          "warn" to TagTone.Warn,
          "outline" to TagTone.Outline,
      )

  val bannerTones: Map<String, BannerTone> =
      mapOf(
          "warn" to BannerTone.Warn,
          "err" to BannerTone.Err,
      )

  val terminalLineStyles: Map<String, Pair<String, TerminalTone>> =
      mapOf(
          "cmd" to ("$" to TerminalTone.Text),
          "ok" to ("✓" to TerminalTone.Ok),
          "warn" to ("!" to TerminalTone.Warn),
          "err" to ("×" to TerminalTone.Err),
      )

  val buttonVariants: Map<String, ButtonVariant> =
      mapOf(
          "primary" to ButtonVariant.Primary,
          "ghost" to ButtonVariant.Ghost,
          "danger" to ButtonVariant.Danger,
      )
}

private class WearBoundProps(
    private val props: Map<String, Any?>,
    private val dataModel: Map<String, Any?>,
) {
  fun boundValue(key: String): Any? = VitruvianCatalogSpec.resolveA2uiValue(props[key], dataModel)

  fun boundText(key: String): String? = boundValue(key)?.toString()

  fun requiredText(key: String): String = boundText(key).orEmpty()

  fun boundNumber(key: String): Number? = boundValue(key) as? Number

  fun flag(key: String): Boolean = props[key] as? Boolean == true

  fun rawString(key: String): String? = props[key] as? String

  fun childIds(): List<String> = buildList {
    (props["child"] as? String)?.takeIf { it.isNotBlank() }?.let(::add)
    (props["children"] as? List<*>)?.filterIsInstance<String>()?.forEach(::add)
  }
}

/**
 * Compact Wear OS Compose renderer for the Vitruvian custom A2UI trust catalog
 * (`https://vitruviansoftware.dev/a2ui/catalog/v1`).
 *
 * Uses `//packages/design-system/android:a2ui_spec` and `//packages/design-system/android:lib`
 * directly without pulling mobile-only `androidx.a2ui` dependencies onto Wear OS.
 */
@Composable
public fun WearVitruvianA2uiSurface(
    surface: VitruvianA2uiSurfaceModel,
    modifier: Modifier = Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)? = null,
    onActionArmed: ((action: String, label: String) -> Unit)? = null,
) {
  if (surface.catalogId != VitruvianCatalogSpec.CATALOG_ID) {
    WearFailClosedNotice("Unsupported A2UI catalog: \"${surface.catalogId}\".", modifier)
    return
  }

  val nodeMap = remember(surface.components) { surface.components.associateBy { it.id } }
  if (nodeMap.size != surface.components.size) {
    WearFailClosedNotice("Duplicate A2UI component ids in surface.", modifier)
    return
  }

  val rootId = remember(surface) { WatchA2uiTrustCatalog.resolveRootId(surface) }
  if (rootId == null || !nodeMap.containsKey(rootId)) {
    WearFailClosedNotice("A2UI surface has no root component.", modifier)
    return
  }

  WearNodeDispatch(
      nodeId = rootId,
      nodeMap = nodeMap,
      surface = surface,
      ancestors = emptySet(),
      modifier = modifier,
      onAction = onAction,
      onActionArmed = onActionArmed,
  )
}

@Composable
private fun WearNodeDispatch(
    nodeId: String,
    nodeMap: Map<String, VitruvianA2uiNode>,
    surface: VitruvianA2uiSurfaceModel,
    ancestors: Set<String>,
    modifier: Modifier = Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)? = null,
    onActionArmed: ((action: String, label: String) -> Unit)? = null,
) {
  if (nodeId in ancestors) {
    WearFailClosedNotice("Cyclic A2UI reference at \"$nodeId\".", modifier)
    return
  }

  val node = nodeMap[nodeId]
  if (node == null) {
    WearFailClosedNotice("Missing A2UI component \"$nodeId\".", modifier)
    return
  }

  val validation = VitruvianCatalogSpec.validateCatalogComponent(node.component, node.props)
  if (!validation.valid) {
    WearFailClosedNotice(validation.errors.joinToString("; "), modifier)
    return
  }

  val bound = WearBoundProps(node.props, surface.dataModel)
  val childAncestors = ancestors + nodeId

  when (node.component) {
    "VColumn",
    "VRow",
    "VCard" ->
        WearLayoutLeaf(
            node = node,
            bound = bound,
            nodeMap = nodeMap,
            surface = surface,
            childAncestors = childAncestors,
            modifier = modifier,
            onAction = onAction,
            onActionArmed = onActionArmed,
        )
    "VActionRow" ->
        WearActionRowLeaf(
            surfaceId = surface.surfaceId,
            componentId = node.id,
            rawActions = node.props["actions"] as? List<*> ?: emptyList<Any?>(),
            gap = WearA2uiLookups.spaces[bound.rawString("gap")] ?: Space.s2,
            dataModel = surface.dataModel,
            modifier = modifier,
            onArmed = onActionArmed,
            onAction = onAction,
        )
    else -> WearTrustLeaf(node.component, bound, surface.dataModel, modifier)
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WearLayoutLeaf(
    node: VitruvianA2uiNode,
    bound: WearBoundProps,
    nodeMap: Map<String, VitruvianA2uiNode>,
    surface: VitruvianA2uiSurfaceModel,
    childAncestors: Set<String>,
    modifier: Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)?,
    onActionArmed: ((action: String, label: String) -> Unit)?,
) {
  val children = bound.childIds()
  val gap = WearA2uiLookups.spaces[bound.rawString("gap")] ?: Space.s2

  @Composable
  fun emitChild(childId: String, childModifier: Modifier) {
    WearNodeDispatch(
        nodeId = childId,
        nodeMap = nodeMap,
        surface = surface,
        ancestors = childAncestors,
        modifier = childModifier,
        onAction = onAction,
        onActionArmed = onActionArmed,
    )
  }

  when (node.component) {
    "VColumn" ->
        Column(
            modifier = modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(gap),
            horizontalAlignment =
                WearA2uiLookups.columnAligns[bound.rawString("align")] ?: Alignment.Start,
        ) {
          children.forEach { emitChild(it, Modifier.fillMaxWidth()) }
        }
    "VRow" ->
        if (node.props["wrap"] as? Boolean ?: true) {
          FlowRow(
              modifier = modifier.fillMaxWidth(),
              horizontalArrangement = Arrangement.spacedBy(gap),
              verticalArrangement = Arrangement.spacedBy(gap),
          ) {
            children.forEach { emitChild(it, Modifier) }
          }
        } else {
          Row(
              modifier = modifier.fillMaxWidth(),
              horizontalArrangement = Arrangement.spacedBy(gap),
              verticalAlignment =
                  WearA2uiLookups.rowAligns[bound.rawString("align")] ?: Alignment.CenterVertically,
          ) {
            children.forEach { emitChild(it, Modifier) }
          }
        }
    "VCard" ->
        Card(
            modifier = modifier.fillMaxWidth(),
            kicker = bound.boundText("kicker"),
            title = bound.boundText("title"),
            meta = bound.boundText("meta"),
            surface = WearA2uiLookups.cardSurfaces[bound.rawString("surface")] ?: CardSurface.Plate,
            live = bound.flag("live"),
            contentPadding = PaddingValues(Space.s3),
        ) {
          children.forEach { emitChild(it, Modifier.fillMaxWidth()) }
        }
  }
}

@Composable
private fun WearTrustLeaf(
    component: String,
    bound: WearBoundProps,
    dataModel: Map<String, Any?>,
    modifier: Modifier,
) {
  when (component) {
    "VText" -> WearTextLeaf(bound, modifier)
    "VStatus" -> {
      val signal = bound.boundText("signal")
      val tone = WearA2uiLookups.statusTones[signal] ?: StatusTone.Neutral
      val statusWord = bound.requiredText("text").ifEmpty { signal ?: "idle" }
      Status(tone = tone, modifier = modifier, text = statusWord, label = bound.boundText("label"))
    }
    "VMetric" ->
        Metric(
            label = bound.requiredText("label"),
            value = bound.requiredText("value"),
            modifier = modifier,
            delta = bound.boundText("delta"),
            valueSize = 20.sp,
            valueColor =
                if (bound.boundValue("down") as? Boolean == true) Vitruvian.sanguineText
                else Vitruvian.text,
        )
    "VMeter" -> {
      val fillColor =
          when (bound.boundText("tone")) {
            "warn" -> Vitruvian.warn
            "crit" -> Vitruvian.crit
            else -> Vitruvian.accent
          }
      Column(
          modifier = modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(Space.s1),
      ) {
        bound.boundText("label")?.takeIf { it.isNotBlank() }?.let { Label(text = it) }
        Meter(
            fraction = (bound.boundNumber("value")?.toFloat() ?: 0f).coerceIn(0f, 1f),
            fillColor = fillColor,
        )
      }
    }
    "VSegBar" -> {
      val total = (bound.boundNumber("total")?.toInt() ?: 1).coerceAtLeast(1)
      val filled = (bound.boundNumber("filled")?.toInt() ?: 0).coerceAtLeast(0)
      val warn = (bound.boundNumber("warn")?.toInt() ?: 0).coerceAtLeast(0)
      val segments =
          List(total) { idx ->
            when {
              idx < filled -> SegState.On
              idx < filled + warn -> SegState.Warn
              else -> SegState.Empty
            }
          }
      SegBar(segments = segments, modifier = modifier)
    }
    "VTag" ->
        Tag(
            text = bound.requiredText("text"),
            tone = WearA2uiLookups.tagTones[bound.boundText("tone")] ?: TagTone.Neutral,
            modifier = modifier,
        )
    "VBanner" ->
        Banner(
            tone = WearA2uiLookups.bannerTones[bound.boundText("tone")] ?: BannerTone.Info,
            label = bound.requiredText("label"),
            body = bound.requiredText("body"),
            modifier = modifier,
        )
    "VKeyValue" -> {
      val entries =
          (bound.boundValue("items") as? List<*>)
              ?.mapNotNull { raw ->
                val map = raw as? Map<*, *> ?: return@mapNotNull null
                KeyValueEntry(
                    key =
                        VitruvianCatalogSpec.resolveA2uiValue(map["key"], dataModel)
                            ?.toString()
                            .orEmpty(),
                    value =
                        VitruvianCatalogSpec.resolveA2uiValue(map["value"], dataModel)
                            ?.toString()
                            .orEmpty(),
                    mono = map["mono"] as? Boolean ?: true,
                )
              }
              .orEmpty()
      KeyValue(items = entries, modifier = modifier)
    }
    "VCode" ->
        Code(
            code = bound.requiredText("code"),
            modifier = modifier,
            title = bound.boundText("title"),
            copyable = false,
        )
    "VTerminal" -> {
      val lines =
          (bound.boundValue("lines") as? List<*>)
              ?.mapNotNull { raw ->
                val map = raw as? Map<*, *> ?: return@mapNotNull null
                val (prefix, tone) =
                    WearA2uiLookups.terminalLineStyles[map["kind"] as? String]
                        ?: (" " to TerminalTone.Dim)
                val lineText =
                    VitruvianCatalogSpec.resolveA2uiValue(map["text"], dataModel)
                        ?.toString()
                        .orEmpty()
                TerminalLine(prefix = prefix, text = lineText, tone = tone)
              }
              .orEmpty()
      Column(
          modifier = modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(Space.s1),
      ) {
        bound.boundText("title")?.takeIf { it.isNotBlank() }?.let { Label(text = it) }
        Terminal(lines = lines, fontSize = 11.sp, cursor = bound.flag("cursor"))
      }
    }
    else -> WearFailClosedNotice("Unsupported A2UI component: \"$component\".", modifier)
  }
}

@Composable
private fun WearTextLeaf(bound: WearBoundProps, modifier: Modifier) {
  val text = bound.requiredText("text")
  val color = if (bound.flag("dim")) Vitruvian.textDim else Vitruvian.text
  when (bound.rawString("variant")) {
    "label" -> Label(text = text, modifier = modifier, color = color)
    "caption" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.listSub,
            color = Vitruvian.textDim,
        )
    "h1" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.h2.copy(fontSize = 19.sp),
            color = color,
        )
    "h2" -> VText(text = text, modifier = modifier, style = VitruvianType.barTitle, color = color)
    "h3" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.barTitle.copy(fontSize = 15.sp),
            color = color,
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WearActionRowLeaf(
    surfaceId: String,
    componentId: String,
    rawActions: List<*>,
    gap: Dp,
    dataModel: Map<String, Any?>,
    modifier: Modifier,
    onArmed: ((action: String, label: String) -> Unit)?,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)?,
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
      val descriptor = raw as? Map<*, *> ?: return@forEachIndexed
      val actionName = descriptor["action"] as? String ?: return@forEachIndexed
      val actionId = descriptor["id"] as? String ?: "$actionName-$idx"
      val label =
          VitruvianCatalogSpec.resolveA2uiValue(descriptor["label"], dataModel)?.toString()
              ?: actionName
      val confirmTap =
          WatchA2uiTrustCatalog.requiresConfirmTap(actionName, descriptor["confirmTap"] as? Boolean)
      val disabled = descriptor["disabled"] as? Boolean == true
      val isArmed = confirmTap && armedId == actionId
      val variant =
          if (isArmed) {
            ButtonVariant.Danger
          } else {
            WearA2uiLookups.buttonVariants[descriptor["variant"] as? String]
                ?: ButtonVariant.Secondary
          }
      VButton(
          label = if (isArmed) "Confirm $label" else label,
          onClick = {
            val nowMs = System.currentTimeMillis()
            when (confirmController.onActionTap(actionId, confirmTap, nowMs)) {
              is TwoTapConfirmController.TapOutcome.Armed -> {
                armedId = actionId
                view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                onArmed?.invoke(actionName, label)
              }
              is TwoTapConfirmController.TapOutcome.Dispatched -> {
                armedId = null
                val resolvedCtx =
                    VitruvianCatalogSpec.resolveActionContext(descriptor["context"], dataModel)
                        as? Map<*, *>
                val safeCtx =
                    resolvedCtx
                        ?.entries
                        ?.mapNotNull { (k, v) -> (k as? String)?.let { it to v } }
                        ?.toMap()
                        .orEmpty()
                view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
                onAction?.invoke(
                    VitruvianA2uiActionEvent(
                        surfaceId = surfaceId,
                        componentId = componentId,
                        action = actionName,
                        context = safeCtx,
                    ),
                )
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

@Composable
private fun WearFailClosedNotice(message: String, modifier: Modifier = Modifier) {
  Banner(
      tone = BannerTone.Warn,
      label = "A2UI BLOCKED",
      body = message,
      modifier = modifier,
  )
}
