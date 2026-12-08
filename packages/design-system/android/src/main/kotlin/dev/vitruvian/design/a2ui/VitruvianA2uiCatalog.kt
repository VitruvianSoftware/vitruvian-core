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

import androidx.a2ui.compose.runtime.A2uiComponentProperties
import androidx.a2ui.compose.runtime.A2uiComponentReference
import androidx.a2ui.compose.runtime.A2uiComponentScope
import androidx.a2ui.compose.runtime.A2uiComponentState
import androidx.a2ui.compose.runtime.A2uiProperty
import androidx.a2ui.compose.runtime.observeA2uiComponentState
import androidx.a2ui.compose.ui.A2uiCatalog
import androidx.a2ui.compose.ui.A2uiComponent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.ui.unit.Dp
import dev.vitruvian.design.Banner
import dev.vitruvian.design.BannerTone
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Card
import dev.vitruvian.design.CardSurface
import dev.vitruvian.design.Code
import dev.vitruvian.design.FontSize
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
import kotlinx.coroutines.delay

/**
 * Jetpack Compose renderer and `androidx.a2ui` catalog registration for the Vitruvian custom A2UI
 * trust catalog (`https://vitruviansoftware.dev/a2ui/catalog/v1`).
 */
public object VitruvianA2uiCatalog {
  /** Builds an [A2uiCatalog] registering all 14 Vitruvian trust-catalog components. */
  public fun catalog(): A2uiCatalog =
      A2uiCatalog(
          VitruvianCatalogSpec.CATALOG_ID,
          listOf(
              VColumnComponent,
              VRowComponent,
              VCardComponent,
              VTextComponent,
              VStatusComponent,
              VMetricComponent,
              VMeterComponent,
              VSegBarComponent,
              VTagComponent,
              VBannerComponent,
              VKeyValueComponent,
              VCodeComponent,
              VTerminalComponent,
              VActionRowComponent,
          ),
      )

  @Composable
  private fun A2uiComponentScope.Child(
      ref: A2uiComponentReference,
      modifier: Modifier = Modifier,
  ) {
    when (val state = observeA2uiComponentState(ref)) {
      is A2uiComponentState.Success -> A2uiComponent(state.component, modifier)
      is A2uiComponentState.Error ->
          FailClosedNotice(
              message = state.exception.message ?: "Component could not be rendered.",
              modifier = modifier,
          )
      A2uiComponentState.Loading -> Unit
    }
  }

  private object VColumnComponent : A2uiComponent {
    private val childrenProp = A2uiProperty.childList("children", true, "Child component IDs.")
    private val gapProp = A2uiProperty.string("gap", false, "Fibonacci spacing token.")
    private val alignProp = A2uiProperty.string("align", false, "Cross-axis alignment.")

    override val name: String = "VColumn"
    override val description: String = "Vertical stack using Fibonacci spacing tokens."
    override val properties: List<A2uiProperty<*>> = listOf(childrenProp, gapProp, alignProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      val children = properties.bindChildReferences(childrenProp).orEmpty()
      val gap = resolveSpace(properties.get(gapProp), Space.s3)
      val horizontalAlignment = resolveColumnAlign(properties.get(alignProp))
      Column(
          modifier = modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(gap),
          horizontalAlignment = horizontalAlignment,
      ) {
        children.forEach { ref -> Child(ref, Modifier.fillMaxWidth()) }
      }
    }
  }

  private object VRowComponent : A2uiComponent {
    private val childrenProp = A2uiProperty.childList("children", true, "Child component IDs.")
    private val gapProp = A2uiProperty.string("gap", false, "Fibonacci spacing token.")
    private val alignProp = A2uiProperty.string("align", false, "Cross-axis alignment.")
    private val wrapProp = A2uiProperty.boolean("wrap", false, "Wrap onto additional lines.")

    override val name: String = "VRow"
    override val description: String = "Horizontal layout using Fibonacci spacing tokens."
    override val properties: List<A2uiProperty<*>> =
        listOf(childrenProp, gapProp, alignProp, wrapProp)

    @OptIn(ExperimentalLayoutApi::class)
    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      val children = properties.bindChildReferences(childrenProp).orEmpty()
      val gap = resolveSpace(properties.get(gapProp), Space.s3)
      val verticalAlignment = resolveRowAlign(properties.get(alignProp))
      val wrap = properties.get(wrapProp) == true
      if (wrap) {
        FlowRow(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
          children.forEach { ref -> Child(ref) }
        }
      } else {
        Row(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalAlignment = verticalAlignment,
        ) {
          children.forEach { ref -> Child(ref) }
        }
      }
    }
  }

  private object VCardComponent : A2uiComponent {
    private val childProp = A2uiProperty.componentId("child", false, "Single child component ID.")
    private val childrenProp =
        A2uiProperty.childList("children", false, "Ordered child component IDs.")
    private val kickerProp = A2uiProperty.dynamicString("kicker", false, "Card kicker.")
    private val titleProp = A2uiProperty.dynamicString("title", false, "Card title.")
    private val metaProp = A2uiProperty.dynamicString("meta", false, "Card metadata.")
    private val surfaceProp = A2uiProperty.string("surface", false, "plate | fill | glass")
    private val liveProp = A2uiProperty.boolean("live", false, "Live indicator.")

    override val name: String = "VCard"
    override val description: String = "Vitruvian Card plate."
    override val properties: List<A2uiProperty<*>> =
        listOf(childProp, childrenProp, kickerProp, titleProp, metaProp, surfaceProp, liveProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      val singleChildId = properties.get(childProp)
      val childRefs = properties.bindChildReferences(childrenProp).orEmpty()
      val kicker = properties.bind(kickerProp)
      val title = properties.bind(titleProp)
      val meta = properties.bind(metaProp)
      val surface = resolveCardSurface(properties.get(surfaceProp))
      val live = properties.get(liveProp) == true
      Card(
          modifier = modifier.fillMaxWidth(),
          kicker = kicker,
          title = title,
          meta = meta,
          surface = surface,
          live = live,
      ) {
        if (!singleChildId.isNullOrBlank()) {
          Child(A2uiComponentReference(singleChildId), Modifier.fillMaxWidth())
        }
        childRefs.forEach { ref -> Child(ref, Modifier.fillMaxWidth()) }
      }
    }
  }

  private object VTextComponent : A2uiComponent {
    private val textProp = A2uiProperty.dynamicString("text", true, "Text content.")
    private val variantProp = A2uiProperty.string("variant", false, "Vitruvian type variant.")
    private val dimProp = A2uiProperty.boolean("dim", false, "Use dimmed text color.")

    override val name: String = "VText"
    override val description: String = "Vitruvian typography primitive."
    override val properties: List<A2uiProperty<*>> = listOf(textProp, variantProp, dimProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVText(
          text = properties.bind(textProp).orEmpty(),
          variant = properties.get(variantProp),
          dim = properties.get(dimProp) == true,
          modifier = modifier,
      )
    }
  }

  private object VStatusComponent : A2uiComponent {
    private val signalProp = A2uiProperty.dynamicString("signal", true, "Status signal.")
    private val textProp = A2uiProperty.dynamicString("text", true, "Visible status word.")
    private val labelProp = A2uiProperty.dynamicString("label", false, "A11y override.")

    override val name: String = "VStatus"
    override val description: String = "7dp status square paired with state text."
    override val properties: List<A2uiProperty<*>> = listOf(signalProp, textProp, labelProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVStatus(
          signal = properties.bind(signalProp),
          text = properties.bind(textProp).orEmpty(),
          label = properties.bind(labelProp),
          modifier = modifier,
      )
    }
  }

  private object VMetricComponent : A2uiComponent {
    private val labelProp = A2uiProperty.dynamicString("label", true, "Metric label.")
    private val valueProp = A2uiProperty.dynamicString("value", true, "Metric value.")
    private val deltaProp = A2uiProperty.dynamicString("delta", false, "Delta caption.")
    private val downProp = A2uiProperty.dynamicBoolean("down", false, "Negative delta.")

    override val name: String = "VMetric"
    override val description: String = "KPI metric readout."
    override val properties: List<A2uiProperty<*>> =
        listOf(labelProp, valueProp, deltaProp, downProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVMetric(
          label = properties.bind(labelProp).orEmpty(),
          value = properties.bind(valueProp).orEmpty(),
          delta = properties.bind(deltaProp),
          down = properties.bind(downProp) == true,
          modifier = modifier,
      )
    }
  }

  private object VMeterComponent : A2uiComponent {
    private val valueProp = A2uiProperty.dynamicNumber("value", true, "Normalized 0-1 value.")
    private val toneProp = A2uiProperty.dynamicString("tone", false, "default | warn | crit")
    private val labelProp = A2uiProperty.dynamicString("label", false, "Optional label.")

    override val name: String = "VMeter"
    override val description: String = "Normalized 0-1 utilization bar."
    override val properties: List<A2uiProperty<*>> = listOf(valueProp, toneProp, labelProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVMeter(
          value = properties.bind(valueProp)?.toFloat() ?: 0f,
          tone = properties.bind(toneProp),
          label = properties.bind(labelProp),
          modifier = modifier,
      )
    }
  }

  private object VSegBarComponent : A2uiComponent {
    private val totalProp = A2uiProperty.dynamicNumber("total", true, "Total segments.")
    private val filledProp = A2uiProperty.dynamicNumber("filled", true, "Filled segments.")
    private val warnProp = A2uiProperty.dynamicNumber("warn", false, "Warning segments.")

    override val name: String = "VSegBar"
    override val description: String = "Segmented capacity bar."
    override val properties: List<A2uiProperty<*>> = listOf(totalProp, filledProp, warnProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVSegBar(
          total = properties.bind(totalProp)?.toInt() ?: 1,
          filled = properties.bind(filledProp)?.toInt() ?: 0,
          warn = properties.bind(warnProp)?.toInt() ?: 0,
          modifier = modifier,
      )
    }
  }

  private object VTagComponent : A2uiComponent {
    private val textProp = A2uiProperty.dynamicString("text", true, "Tag text.")
    private val toneProp = A2uiProperty.dynamicString("tone", false, "Tag tone.")

    override val name: String = "VTag"
    override val description: String = "Uppercase mono badge."
    override val properties: List<A2uiProperty<*>> = listOf(textProp, toneProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVTag(
          text = properties.bind(textProp).orEmpty(),
          tone = properties.bind(toneProp),
          modifier = modifier,
      )
    }
  }

  private object VBannerComponent : A2uiComponent {
    private val toneProp = A2uiProperty.dynamicString("tone", false, "info | warn | err")
    private val labelProp = A2uiProperty.dynamicString("label", true, "Banner label.")
    private val bodyProp = A2uiProperty.dynamicString("body", true, "Banner body.")

    override val name: String = "VBanner"
    override val description: String = "Bordered severity banner."
    override val properties: List<A2uiProperty<*>> = listOf(toneProp, labelProp, bodyProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVBanner(
          tone = properties.bind(toneProp),
          label = properties.bind(labelProp).orEmpty(),
          body = properties.bind(bodyProp).orEmpty(),
          modifier = modifier,
      )
    }
  }

  private object VKeyValueComponent : A2uiComponent {
    private val itemsProp = A2uiProperty.dynamicAny("items", true, "Key-value items.")

    override val name: String = "VKeyValue"
    override val description: String = "Two-column technical ledger."
    override val properties: List<A2uiProperty<*>> = listOf(itemsProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVKeyValue(
          rawItems = properties.bind(itemsProp),
          dataModel = null,
          modifier = modifier,
      )
    }
  }

  private object VCodeComponent : A2uiComponent {
    private val codeProp = A2uiProperty.dynamicString("code", true, "Code text.")
    private val titleProp = A2uiProperty.dynamicString("title", false, "Snippet title.")
    private val copyableProp = A2uiProperty.boolean("copyable", false, "Show copy button.")

    override val name: String = "VCode"
    override val description: String = "Framed monospace snippet block."
    override val properties: List<A2uiProperty<*>> = listOf(codeProp, titleProp, copyableProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      Code(
          code = properties.bind(codeProp).orEmpty(),
          modifier = modifier,
          title = properties.bind(titleProp),
          copyable = properties.get(copyableProp) == true,
      )
    }
  }

  private object VTerminalComponent : A2uiComponent {
    private val titleProp = A2uiProperty.dynamicString("title", false, "Terminal title.")
    private val linesProp = A2uiProperty.dynamicAny("lines", true, "Terminal lines.")
    private val framedProp = A2uiProperty.booleanWithDefault("framed", true, "Draw border.")
    private val cursorProp = A2uiProperty.boolean("cursor", false, "Show blinking cursor.")

    override val name: String = "VTerminal"
    override val description: String = "Command transcript surface."
    override val properties: List<A2uiProperty<*>> =
        listOf(titleProp, linesProp, framedProp, cursorProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      RenderVTerminal(
          title = properties.bind(titleProp),
          rawLines = properties.bind(linesProp),
          cursor = properties.get(cursorProp) == true,
          dataModel = null,
          modifier = modifier,
      )
    }
  }

  private object VActionRowComponent : A2uiComponent {
    private val actionsProp = A2uiProperty.anyList("actions", true, "Action descriptors.")
    private val gapProp = A2uiProperty.string("gap", false, "Fibonacci spacing token.")

    override val name: String = "VActionRow"
    override val description: String = "Row of Vitruvian buttons with confirmTap support."
    override val properties: List<A2uiProperty<*>> = listOf(actionsProp, gapProp)

    @Composable
    override fun A2uiComponentScope.Content(
        properties: A2uiComponentProperties,
        modifier: Modifier,
    ) {
      val actions = properties.get(actionsProp).orEmpty()
      val gap = resolveSpace(properties.get(gapProp), Space.s3)
      RenderVActionRow(
          rawActions = actions,
          gap = gap,
          dataModel = null,
          modifier = modifier,
          onInvoke = { actionName, ctx ->
            dispatchAction(mapOf("event" to mapOf("name" to actionName, "context" to ctx)))
          },
      )
    }
  }
}

/**
 * Fail-closed Jetpack Compose surface renderer for a parsed [VitruvianA2uiSurfaceModel]. Unknown
 * catalog IDs, unknown component types, missing required props, or cycles render safe
 * non-interactive notices via [Banner].
 */
@Composable
public fun VitruvianA2uiSurface(
    surface: VitruvianA2uiSurfaceModel,
    modifier: Modifier = Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)? = null,
) {
  if (surface.catalogId != VitruvianCatalogSpec.CATALOG_ID) {
    FailClosedNotice(
        message = "Unsupported A2UI catalog: \"${surface.catalogId}\".",
        modifier = modifier,
    )
    return
  }

  val nodeMap = remember(surface.components) { surface.components.associateBy { it.id } }
  val rootId =
      surface.rootId
          ?: if (nodeMap.containsKey("root")) "root" else surface.components.firstOrNull()?.id

  if (rootId == null || !nodeMap.containsKey(rootId)) {
    FailClosedNotice(message = "A2UI surface has no root component.", modifier = modifier)
    return
  }

  RenderSurfaceNode(
      nodeId = rootId,
      nodeMap = nodeMap,
      surface = surface,
      ancestors = emptySet(),
      modifier = modifier,
      onAction = onAction,
  )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RenderSurfaceNode(
    nodeId: String,
    nodeMap: Map<String, VitruvianA2uiNode>,
    surface: VitruvianA2uiSurfaceModel,
    ancestors: Set<String>,
    modifier: Modifier = Modifier,
    onAction: ((VitruvianA2uiActionEvent) -> Unit)? = null,
) {
  if (nodeId in ancestors) {
    FailClosedNotice(
        message = "Cyclic A2UI reference detected at \"$nodeId\".",
        modifier = modifier,
    )
    return
  }
  val node = nodeMap[nodeId]
  if (node == null) {
    FailClosedNotice(message = "Missing A2UI component \"$nodeId\".", modifier = modifier)
    return
  }
  val validation = VitruvianCatalogSpec.validateCatalogComponent(node.component, node.props)
  if (!validation.valid) {
    FailClosedNotice(message = validation.errors.joinToString("; "), modifier = modifier)
    return
  }

  val nextAncestors = ancestors + nodeId
  val props = node.props
  val dataModel = surface.dataModel

  when (node.component) {
    "VColumn" -> {
      val childIds = (props["children"] as? List<*>)?.filterIsInstance<String>().orEmpty()
      val gap = resolveSpace(props["gap"] as? String, Space.s3)
      val align = resolveColumnAlign(props["align"] as? String)
      Column(
          modifier = modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(gap),
          horizontalAlignment = align,
      ) {
        childIds.forEach { cid ->
          RenderSurfaceNode(cid, nodeMap, surface, nextAncestors, Modifier.fillMaxWidth(), onAction)
        }
      }
    }
    "VRow" -> {
      val childIds = (props["children"] as? List<*>)?.filterIsInstance<String>().orEmpty()
      val gap = resolveSpace(props["gap"] as? String, Space.s3)
      val wrap = props["wrap"] as? Boolean == true
      if (wrap) {
        FlowRow(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
          childIds.forEach { cid ->
            RenderSurfaceNode(cid, nodeMap, surface, nextAncestors, Modifier, onAction)
          }
        }
      } else {
        Row(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalAlignment = resolveRowAlign(props["align"] as? String),
        ) {
          childIds.forEach { cid ->
            RenderSurfaceNode(cid, nodeMap, surface, nextAncestors, Modifier, onAction)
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
      val surfaceStyle = resolveCardSurface(props["surface"] as? String)
      val live = props["live"] as? Boolean == true
      Card(
          modifier = modifier.fillMaxWidth(),
          kicker = kicker,
          title = title,
          meta = meta,
          surface = surfaceStyle,
          live = live,
      ) {
        if (!singleChild.isNullOrBlank()) {
          RenderSurfaceNode(
              singleChild, nodeMap, surface, nextAncestors, Modifier.fillMaxWidth(), onAction)
        }
        childIds.forEach { cid ->
          RenderSurfaceNode(cid, nodeMap, surface, nextAncestors, Modifier.fillMaxWidth(), onAction)
        }
      }
    }
    "VText" ->
        RenderVText(
            text =
                VitruvianCatalogSpec.resolveA2uiValue(props["text"], dataModel)
                    ?.toString()
                    .orEmpty(),
            variant = props["variant"] as? String,
            dim = props["dim"] as? Boolean == true,
            modifier = modifier,
        )
    "VStatus" ->
        RenderVStatus(
            signal = VitruvianCatalogSpec.resolveA2uiValue(props["signal"], dataModel)?.toString(),
            text =
                VitruvianCatalogSpec.resolveA2uiValue(props["text"], dataModel)
                    ?.toString()
                    .orEmpty(),
            label = VitruvianCatalogSpec.resolveA2uiValue(props["label"], dataModel)?.toString(),
            modifier = modifier,
        )
    "VMetric" ->
        RenderVMetric(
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
      RenderVMeter(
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
      RenderVSegBar(total = total, filled = filled, warn = warn, modifier = modifier)
    }
    "VTag" ->
        RenderVTag(
            text =
                VitruvianCatalogSpec.resolveA2uiValue(props["text"], dataModel)
                    ?.toString()
                    .orEmpty(),
            tone = VitruvianCatalogSpec.resolveA2uiValue(props["tone"], dataModel)?.toString(),
            modifier = modifier,
        )
    "VBanner" ->
        RenderVBanner(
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
        RenderVKeyValue(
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
            copyable = props["copyable"] as? Boolean == true,
        )
    "VTerminal" ->
        RenderVTerminal(
            title = VitruvianCatalogSpec.resolveA2uiValue(props["title"], dataModel)?.toString(),
            rawLines = VitruvianCatalogSpec.resolveA2uiValue(props["lines"], dataModel),
            cursor = props["cursor"] as? Boolean == true,
            dataModel = dataModel,
            modifier = modifier,
        )
    "VActionRow" -> {
      val actions = props["actions"] as? List<*> ?: emptyList<Any?>()
      val gap = resolveSpace(props["gap"] as? String, Space.s3)
      RenderVActionRow(
          rawActions = actions,
          gap = gap,
          dataModel = dataModel,
          modifier = modifier,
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
    else -> FailClosedNotice(message = "Unsupported A2UI component: \"${node.component}\".")
  }
}

@Composable
private fun FailClosedNotice(message: String, modifier: Modifier = Modifier) {
  Banner(
      tone = BannerTone.Warn,
      label = "A2UI Notice",
      body = message,
      modifier = modifier,
  )
}

@Composable
private fun RenderVText(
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
            style = VitruvianType.h2.copy(fontSize = FontSize.mobileH1),
            color = color)
    "h2" -> VText(text = text, modifier = modifier, style = VitruvianType.h2, color = color)
    "h3" -> VText(text = text, modifier = modifier, style = VitruvianType.barTitle, color = color)
    "label" ->
        Label(text = text, modifier = modifier, color = if (dim) Vitruvian.textDim else color)
    "caption" ->
        VText(
            text = text,
            modifier = modifier,
            style = VitruvianType.listSub,
            color = Vitruvian.textDim)
    "mono" -> VText(text = text, modifier = modifier, style = VitruvianType.mono, color = color)
    else -> VText(text = text, modifier = modifier, style = VitruvianType.body, color = color)
  }
}

@Composable
private fun RenderVStatus(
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
private fun RenderVMetric(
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
      valueColor = if (down) Vitruvian.sanguineText else Vitruvian.text,
  )
}

@Composable
private fun RenderVMeter(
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
private fun RenderVSegBar(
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
private fun RenderVTag(text: String, tone: String?, modifier: Modifier = Modifier) {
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
private fun RenderVBanner(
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
private fun RenderVKeyValue(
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
private fun RenderVTerminal(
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
    Terminal(lines = lines, cursor = cursor)
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RenderVActionRow(
    rawActions: List<*>,
    gap: Dp,
    dataModel: Map<String, Any?>?,
    modifier: Modifier = Modifier,
    onInvoke: (action: String, context: Map<String, Any?>) -> Unit,
) {
  var armedKey by remember { mutableStateOf<String?>(null) }

  LaunchedEffect(armedKey) {
    if (armedKey != null) {
      delay(VitruvianCatalogSpec.CONFIRM_TAP_WINDOW_MS)
      armedKey = null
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
      val confirmTap = map["confirmTap"] as? Boolean == true
      val disabled = map["disabled"] as? Boolean == true
      val isArmed = confirmTap && armedKey == id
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
            if (confirmTap && armedKey != id) {
              armedKey = id
            } else {
              armedKey = null
              val resolvedCtx =
                  VitruvianCatalogSpec.resolveActionContext(map["context"], dataModel) as? Map<*, *>
              val safeCtx =
                  resolvedCtx
                      ?.entries
                      ?.mapNotNull { (k, v) -> (k as? String)?.let { it to v } }
                      ?.toMap()
                      .orEmpty()
              onInvoke(actionName, safeCtx)
            }
          },
          variant = variant,
          enabled = !disabled,
      )
    }
  }
}

private fun resolveSpace(token: String?, fallback: Dp): Dp =
    when (token) {
      "s1" -> Space.s1
      "s2" -> Space.s2
      "s3" -> Space.s3
      "s4" -> Space.s4
      "s5" -> Space.s5
      "s6" -> Space.s6
      else -> fallback
    }

private fun resolveColumnAlign(align: String?): Alignment.Horizontal =
    when (align) {
      "center" -> Alignment.CenterHorizontally
      "end" -> Alignment.End
      else -> Alignment.Start
    }

private fun resolveRowAlign(align: String?): Alignment.Vertical =
    when (align) {
      "start" -> Alignment.Top
      "end" -> Alignment.Bottom
      else -> Alignment.CenterVertically
    }

private fun resolveCardSurface(surface: String?): CardSurface =
    when (surface) {
      "fill" -> CardSurface.Fill
      "glass" -> CardSurface.Glass
      else -> CardSurface.Plate
    }
