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
package dev.vitruvian.remote.a2ui

import android.content.Context
import androidx.a2ui.compose.runtime.A2uiComponentReference
import androidx.a2ui.compose.runtime.A2uiComponentScope
import androidx.a2ui.compose.runtime.A2uiComponentState
import androidx.a2ui.compose.runtime.observeA2uiComponentState
import androidx.a2ui.compose.ui.A2uiCatalog
import androidx.a2ui.compose.ui.A2uiComponent
import androidx.a2ui.compose.ui.catalog.A2uiBasicCatalogV1
import androidx.a2ui.compose.ui.catalog.A2uiBasicCatalogV1.AccessibilityAttributes
import androidx.a2ui.compose.ui.catalog.A2uiBasicCatalogV1.CheckRule
import androidx.a2ui.compose.ui.catalog.toA2uiCatalog
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Card
import dev.vitruvian.design.Field
import dev.vitruvian.design.Label
import dev.vitruvian.design.Space
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VCheckbox
import dev.vitruvian.design.VInput
import dev.vitruvian.design.VRadio
import dev.vitruvian.design.VText
import dev.vitruvian.design.VTextarea
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.design.bottomHairline

/**
 * The A2UI basic catalog drawn with the Vitruvian design system.
 *
 * androidx.a2ui parses the Mac's screens and holds each one's data; this file is the only place
 * that says what each A2UI component looks like, and every one is a design-system control. The Mac
 * helper uses Text, Column, Row, Card, Divider, Button, TextField, CheckBox and ChoicePicker
 * (macagent/rs/src/a2ui.rs). The rest of the catalog says, honestly, that the Mac shows it.
 */
public object VitruvianA2ui {
  /** The catalog to give the processor. [context] only opens links, which no screen uses yet. */
  public fun catalog(context: Context): A2uiCatalog = catalog(A2uiBasicCatalogV1.Functions(context))

  /**
   * The catalog built with explicit [functions], allowing pure-JVM tests to register it alongside
   * [dev.vitruvian.design.a2ui.VitruvianA2uiCatalog] without an Android [Context].
   */
  public fun catalog(functions: A2uiBasicCatalogV1.Functions): A2uiCatalog =
      A2uiBasicCatalogV1(
              text = TextImpl,
              image = ImageImpl,
              icon = IconImpl,
              video = VideoImpl,
              audioPlayer = AudioPlayerImpl,
              row = RowImpl,
              column = ColumnImpl,
              list = ListImpl,
              card = CardImpl,
              tabs = TabsImpl,
              modal = ModalImpl,
              divider = DividerImpl,
              button = ButtonImpl,
              textField = TextFieldImpl,
              checkBox = CheckBoxImpl,
              choicePicker = ChoicePickerImpl,
              slider = SliderImpl,
              dateTimeInput = DateTimeInputImpl,
              functions = functions,
          )
          .toA2uiCatalog()

  /** Action names that turn something down; their buttons are drawn as danger. */
  private val REFUSING_ACTIONS = setOf("deny", "decline")

  @Composable
  private fun A2uiComponentScope.Child(ref: A2uiComponentReference, modifier: Modifier = Modifier) {
    when (val state = observeA2uiComponentState(ref)) {
      is A2uiComponentState.Success -> A2uiComponent(state.component, modifier)
      is A2uiComponentState.Error ->
          VText(
              text = "Part of this question could not be drawn: ${state.exception.message}",
              style = VitruvianType.listSub,
              color = Vitruvian.sanguineText,
              modifier = modifier,
          )
      A2uiComponentState.Loading -> {}
    }
  }

  /** A Button's label: its child, which the Mac always makes a Text. */
  @Composable
  private fun A2uiComponentScope.childText(id: String): String {
    val model =
        (observeA2uiComponentState(id, null) as? A2uiComponentState.Success)?.component ?: return ""
    if (model.type != "Text") return ""
    return with(model.scope) { model.properties.bind(A2uiBasicCatalogV1.Text.TextProperty) }
        .orEmpty()
  }

  @Composable
  private fun ShownOnTheMac(modifier: Modifier) {
    VText(
        text = "Part of this question can only be shown on the Mac.",
        style = VitruvianType.listSub,
        color = Vitruvian.textDim,
        modifier = modifier,
    )
  }

  private object TextImpl : A2uiBasicCatalogV1.Text {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        text: String,
        variant: A2uiBasicCatalogV1.Text.Variant,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      when (variant) {
        A2uiBasicCatalogV1.Text.Variant.H1,
        A2uiBasicCatalogV1.Text.Variant.H2 -> VText(text, modifier, style = VitruvianType.h2)
        A2uiBasicCatalogV1.Text.Variant.H3,
        A2uiBasicCatalogV1.Text.Variant.H4,
        A2uiBasicCatalogV1.Text.Variant.H5 -> VText(text, modifier, style = VitruvianType.listTitle)
        A2uiBasicCatalogV1.Text.Variant.Caption ->
            VText(text, modifier, style = VitruvianType.listSub, color = Vitruvian.textDim)
        A2uiBasicCatalogV1.Text.Variant.Body -> VText(text, modifier, style = VitruvianType.body)
      }
    }
  }

  private object ColumnImpl : A2uiBasicCatalogV1.Column {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        children: List<A2uiComponentReference>,
        justify: A2uiBasicCatalogV1.Column.Justify,
        align: A2uiBasicCatalogV1.Column.Align,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      Column(
          modifier = modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(Space.s3),
      ) {
        children.forEach { Child(it, Modifier.fillMaxWidth()) }
      }
    }
  }

  private object RowImpl : A2uiBasicCatalogV1.Row {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        children: List<A2uiComponentReference>,
        justify: A2uiBasicCatalogV1.Row.Justify,
        align: A2uiBasicCatalogV1.Row.Align,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      // The Mac's rows are button bars: the buttons share the width, as the old card's did.
      Row(
          modifier = modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(Space.s3),
      ) {
        children.forEach { Child(it, Modifier.weight(1f)) }
      }
    }
  }

  private object ListImpl : A2uiBasicCatalogV1.List {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        children: List<A2uiComponentReference>,
        direction: A2uiBasicCatalogV1.List.Direction,
        align: A2uiBasicCatalogV1.List.Align,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(Space.s2)) {
        children.forEach { Child(it, Modifier.fillMaxWidth()) }
      }
    }
  }

  private object CardImpl : A2uiBasicCatalogV1.Card {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        childId: String,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      Card(modifier = modifier.fillMaxWidth()) { Child(A2uiComponentReference(childId)) }
    }
  }

  private object DividerImpl : A2uiBasicCatalogV1.Divider {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        axis: A2uiBasicCatalogV1.Divider.Axis,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      Box(modifier.fillMaxWidth().bottomHairline(Vitruvian.line))
    }
  }

  private object ButtonImpl : A2uiBasicCatalogV1.Button {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        childId: String,
        variant: A2uiBasicCatalogV1.Button.Variant,
        action: Map<String, Any?>,
        accessibility: AccessibilityAttributes?,
        checks: List<CheckRule>,
        modifier: Modifier,
    ) {
      val name = ((action["event"] as? Map<*, *>)?.get("name") as? String).orEmpty()
      val ok = checks.all { it.condition }
      VButton(
          label = childText(childId),
          onClick = { if (ok) dispatchAction(action) },
          modifier = modifier,
          variant =
              when {
                name in REFUSING_ACTIONS -> ButtonVariant.Danger
                variant == A2uiBasicCatalogV1.Button.Variant.Primary -> ButtonVariant.Primary
                variant == A2uiBasicCatalogV1.Button.Variant.Borderless -> ButtonVariant.Ghost
                else -> ButtonVariant.Secondary
              },
          enabled = ok,
          contentDescription = accessibility?.label,
          maxLines = 2,
      )
    }
  }

  private object TextFieldImpl : A2uiBasicCatalogV1.TextField {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        label: String,
        value: String?,
        variant: A2uiBasicCatalogV1.TextField.Variant,
        validationRegexp: String?,
        onValueChange: (String) -> Unit,
        enabled: Boolean,
        accessibility: AccessibilityAttributes?,
        checks: List<CheckRule>,
        modifier: Modifier,
    ) {
      val text = value.orEmpty()
      Field(
          label = label,
          modifier = modifier,
          error = checks.firstOrNull { !it.condition }?.message,
      ) {
        if (variant == A2uiBasicCatalogV1.TextField.Variant.LongText) {
          VTextarea(value = text, onValueChange = { if (enabled) onValueChange(it) })
        } else {
          VInput(
              value = text,
              onValueChange = { if (enabled) onValueChange(it) },
              modifier = Modifier.fillMaxWidth(),
          )
        }
      }
    }
  }

  private object CheckBoxImpl : A2uiBasicCatalogV1.CheckBox {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        label: String,
        value: Boolean,
        onValueChange: (Boolean) -> Unit,
        enabled: Boolean,
        accessibility: AccessibilityAttributes?,
        checks: List<CheckRule>,
        modifier: Modifier,
    ) {
      VCheckbox(
          checked = value,
          onCheckedChange = onValueChange,
          label = label,
          modifier = modifier,
          enabled = enabled,
      )
    }
  }

  private object ChoicePickerImpl : A2uiBasicCatalogV1.ChoicePicker {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        label: String?,
        options: List<A2uiBasicCatalogV1.ChoicePicker.Option>,
        value: List<String>,
        variant: A2uiBasicCatalogV1.ChoicePicker.Variant,
        displayStyle: A2uiBasicCatalogV1.ChoicePicker.DisplayStyle,
        filterable: Boolean,
        onValueChange: (List<String>) -> Unit,
        enabled: Boolean,
        accessibility: AccessibilityAttributes?,
        checks: List<CheckRule>,
        modifier: Modifier,
    ) {
      val several = variant == A2uiBasicCatalogV1.ChoicePicker.Variant.MultipleSelection
      Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(Space.s1)) {
        if (!label.isNullOrBlank()) Label(label)
        options.forEach { option ->
          val picked = option.value in value
          if (several) {
            VCheckbox(
                checked = picked,
                onCheckedChange = { on ->
                  onValueChange(if (on) value + option.value else value - option.value)
                },
                label = option.label,
                enabled = enabled,
            )
          } else {
            VRadio(
                selected = picked,
                // Tapping the picked one again clears it, so "Other…" can be used instead.
                onClick = { onValueChange(if (picked) emptyList() else listOf(option.value)) },
                label = option.label,
                enabled = enabled,
            )
          }
        }
      }
    }
  }

  // --- Not used by the Mac helper's screens -----------------------------------------------

  private object ImageImpl : A2uiBasicCatalogV1.Image {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        url: String,
        description: String?,
        fit: A2uiBasicCatalogV1.Image.Fit,
        variant: A2uiBasicCatalogV1.Image.Variant,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) = ShownOnTheMac(modifier)
  }

  private object IconImpl : A2uiBasicCatalogV1.Icon {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        source: A2uiBasicCatalogV1.Icon.Source,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {}
  }

  private object VideoImpl : A2uiBasicCatalogV1.Video {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        url: String,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) = ShownOnTheMac(modifier)
  }

  private object AudioPlayerImpl : A2uiBasicCatalogV1.AudioPlayer {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        url: String,
        description: String?,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) = ShownOnTheMac(modifier)
  }

  private object TabsImpl : A2uiBasicCatalogV1.Tabs {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        tabs: List<A2uiBasicCatalogV1.Tabs.Tab>,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      // Every tab, one after another: nothing is hidden behind a control we do not draw.
      Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(Space.s3)) {
        tabs.forEach { tab ->
          Label(tab.title)
          Child(A2uiComponentReference(tab.childId))
        }
      }
    }
  }

  private object ModalImpl : A2uiBasicCatalogV1.Modal {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        triggerId: String,
        contentId: String,
        accessibility: AccessibilityAttributes?,
        modifier: Modifier,
    ) {
      Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(Space.s3)) {
        Child(A2uiComponentReference(contentId))
      }
    }
  }

  private object SliderImpl : A2uiBasicCatalogV1.Slider {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        label: String?,
        min: Float,
        max: Float,
        value: Float,
        onValueChange: (Float) -> Unit,
        enabled: Boolean,
        accessibility: AccessibilityAttributes?,
        checks: List<CheckRule>,
        modifier: Modifier,
    ) = ShownOnTheMac(modifier)
  }

  private object DateTimeInputImpl : A2uiBasicCatalogV1.DateTimeInput {
    @Composable
    override fun A2uiComponentScope.TypedContent(
        value: Long?,
        onValueChange: ((Long?) -> Unit)?,
        enableDate: Boolean,
        enableTime: Boolean,
        min: Long?,
        max: Long?,
        label: String?,
        accessibility: AccessibilityAttributes?,
        checks: List<CheckRule>,
        modifier: Modifier,
    ) = ShownOnTheMac(modifier)
  }
}
