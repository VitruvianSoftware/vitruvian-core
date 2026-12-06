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

package dev.vitruvian.remote.screens

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.vitruvian.design.A11y
import dev.vitruvian.design.AutoGrid
import dev.vitruvian.design.BlinkingCursor
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Hit
import dev.vitruvian.design.Label
import dev.vitruvian.design.ListItem
import dev.vitruvian.design.Metric
import dev.vitruvian.design.OptionSheet
import dev.vitruvian.design.Plate
import dev.vitruvian.design.SegmentOption
import dev.vitruvian.design.Segmented
import dev.vitruvian.design.SheetOption
import dev.vitruvian.design.Space
import dev.vitruvian.design.Status
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.Terminal
import dev.vitruvian.design.TerminalLine
import dev.vitruvian.design.TerminalTone
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VDialog
import dev.vitruvian.design.VInput
import dev.vitruvian.design.VSwitch
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianIcons
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.design.bottomHairline
import dev.vitruvian.design.darkColors
import dev.vitruvian.design.terminalBackgroundColor
import dev.vitruvian.remote.a2ui.ClaudeQuestionCard
import dev.vitruvian.remote.a2ui.ClaudeSurfaces
import dev.vitruvian.remote.overlays.DictateButton
import dev.vitruvian.remote.state.AppsView
import dev.vitruvian.remote.state.Derive
import dev.vitruvian.remote.state.Markdown
import dev.vitruvian.remote.state.MockHost
import dev.vitruvian.remote.state.ModuleComposer
import dev.vitruvian.remote.state.ModuleDashboard
import dev.vitruvian.remote.state.ModuleMetric
import dev.vitruvian.remote.state.ModuleRow
import dev.vitruvian.remote.state.PendingPermission
import dev.vitruvian.remote.state.QuickAction
import dev.vitruvian.remote.state.RemoteState
import dev.vitruvian.remote.state.RowAction
import dev.vitruvian.remote.state.RowTextPrompt
import kotlinx.coroutines.delay

private fun Modifier.controlTag(id: String?): Modifier = if (id != null) testTag(id) else this

private val METRIC_MIN = 150.dp
private val QUICK_FOUR_UP_MIN = 520.dp
private val STREAM_MAX_HEIGHT = 220.dp
private val INSTALL_BUTTON_MIN = 89.dp
private val CHIP_HEIGHT = 32.dp
private val STREAM_FONT = 12.sp
private val SELECTED_RULE = 2.dp

/** A prompt's summary is one command or path; three lines is enough to recognise it. */
private const val SUMMARY_MAX_LINES = 3

/** The countdowns move a second at a time, so the clock does too. */
private const val COUNTDOWN_TICK_MS = 1000L

/** Longer than this and a metric value is a name, not a number, and needs the smaller face. */
private const val METRIC_VALUE_MAX = 10

/**
 * Apps: installed module dashboards, and the gallery that installs them.
 *
 * A module is a manifest plus a data source plus a widget set; installing one adds a dashboard
 * here, widgets on Home and macros everywhere. The gallery is the whole extensibility story in one
 * list.
 */
@Composable
public fun ColumnScope.AppsScreen(state: RemoteState) {
  Box(modifier = Modifier.sectionPadding()) {
    Segmented(
        options =
            listOf(
                SegmentOption(
                    label = "Dashboards",
                    selected = state.appsView == AppsView.Dashboards,
                    onSelect = { state.showAppsView(AppsView.Dashboards) },
                ),
                SegmentOption(
                    label = "Gallery · ${MockHost.gallery.size}",
                    selected = state.appsView == AppsView.Gallery,
                    onSelect = { state.showAppsView(AppsView.Gallery) },
                ),
            ),
    )
  }
  when (state.appsView) {
    AppsView.Dashboards -> DashboardsPane(state)
    AppsView.Gallery -> GalleryPane(state)
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ColumnScope.DashboardsPane(state: RemoteState) {
  val colors = Vitruvian
  val module = state.currentModule

  // One row that scrolls sideways. Nine chips wrapped to three rows and
  // took a third of a folded screen before the dashboard started.
  val chips = state.moduleChips
  val chipRow = rememberLazyListState()
  // Keep the selection on screen, including when it was chosen elsewhere --
  // a tap on Home's "Running now" lands here with a chip possibly off the end.
  LaunchedEffect(state.module, chips.size) {
    val index = chips.indexOfFirst { it.id == state.module }
    if (index >= 0) chipRow.animateScrollToItem(index)
  }
  LazyRow(
      state = chipRow,
      modifier = Modifier.fillMaxWidth(),
      contentPadding = PaddingValues(horizontal = Space.s4),
      horizontalArrangement = Arrangement.spacedBy(Space.s2),
  ) {
    items(chips, key = { it.id }) { entry ->
      Tag(
          text = entry.name,
          tone = if (state.module == entry.id) TagTone.Accent else TagTone.Outline,
          onClick = { state.selectModule(entry.id) },
          selected = state.module == entry.id,
          minHeight = CHIP_HEIGHT,
          contentPadding = PaddingValues(horizontal = Space.s4),
      )
    }
  }

  Row(
      modifier = Modifier.sectionPadding().fillMaxWidth(),
      verticalAlignment = Alignment.Bottom,
      horizontalArrangement = Arrangement.spacedBy(Space.s4),
  ) {
    Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Space.s1)) {
      VText(
          text = module.name,
          style = VitruvianType.h2,
          maxLines = 1,
          overflow = TextOverflow.Ellipsis)
      VText(
          text = module.meta,
          style = VitruvianType.listSub,
          color = if (module.metaWarn) colors.warn else colors.textDim)
    }
    Status(tone = module.statusTone, text = module.status)
  }

  if (module.quick.isNotEmpty()) {
    module.composer?.let { composer ->
      Box(modifier = Modifier.padding(start = Space.s4, end = Space.s4, bottom = Space.s4)) {
        Plate(modifier = Modifier.fillMaxWidth()) {
          Box(modifier = Modifier.padding(Space.s4)) {
            ComposerRow(state = state, composer = composer)
          }
        }
      }
    }
    Box(modifier = Modifier.padding(start = Space.s4, end = Space.s4, bottom = Space.s4)) {
      NowStrip(quick = module.quick)
    }
  }

  Box(modifier = Modifier.padding(horizontal = Space.s4)) {
    AutoGrid(minItemWidth = METRIC_MIN) {
      module.metrics.forEach { metric -> item { ModuleMetricPlate(metric) } }
    }
  }

  // Above the transcript: a prompt waiting here is the most urgent thing on
  // this dashboard, and a Claude session stays blocked until it is answered.
  if (module.id == "claude") {
    Box(modifier = Modifier.padding(start = Space.s4, end = Space.s4, top = Space.s4)) {
      ClaudePromptsPlate(state)
    }
  }

  Box(modifier = Modifier.padding(start = Space.s4, end = Space.s4, top = Space.s4)) {
    AutoGrid(minItemWidth = TWO_UP_MIN, gap = Space.s4) {
      item { StreamPlate(state = state, module = module) }
      item { ModuleListPlate(module.listLabel, module.rows) }
      module.extraLists.forEach { list ->
        item { key(list.label) { ModuleListPlate(list.label, list.rows) } }
      }
    }
  }
}

@Composable
private fun NowStrip(quick: List<QuickAction>) {
  BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
    if (maxWidth >= QUICK_FOUR_UP_MIN || quick.size <= 2) {
      Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        quick.forEach { action -> QuickActionCell(action = action, modifier = Modifier.weight(1f)) }
      }
    } else {
      Column(
          modifier = Modifier.fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        quick.chunked(2).forEach { pair ->
          Row(
              modifier = Modifier.fillMaxWidth(),
              horizontalArrangement = Arrangement.spacedBy(Space.s2),
          ) {
            pair.forEach { action ->
              QuickActionCell(action = action, modifier = Modifier.weight(1f))
            }
          }
        }
      }
    }
  }
}

@Composable
private fun QuickActionCell(action: QuickAction, modifier: Modifier = Modifier) {
  val colors = Vitruvian
  val hasChoices = action.choices.isNotEmpty()
  var sheetOpen by remember { mutableStateOf(false) }
  Column(
      modifier =
          modifier.semantics(mergeDescendants = true) {
            contentDescription = action.contentDescription
          },
      verticalArrangement = Arrangement.spacedBy(Space.s1),
  ) {
    VButton(
        label = action.label,
        secondary = action.secondary,
        onClick = { if (hasChoices) sheetOpen = true else action.onClick() },
        modifier =
            Modifier.fillMaxWidth().defaultMinSize(minHeight = Hit.h1).controlTag(action.controlId),
        variant = ButtonVariant.Secondary,
        borderColor = if (action.active) colors.accent else null,
        contentColor = if (action.active) colors.accentText else null,
        enabled = action.enabled,
        contentPadding =
            if (!action.secondary.isNullOrBlank()) {
              PaddingValues(horizontal = Space.s3, vertical = Space.s2)
            } else {
              PaddingValues(horizontal = Space.s3)
            },
        trailingIcon = if (hasChoices) VitruvianIcons.CHEVRON_DOWN else null,
    )
    if (!action.error.isNullOrBlank()) {
      VText(
          text = action.error,
          style = VitruvianType.listSub,
          color = colors.crit,
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
      )
    }
  }
  if (sheetOpen && hasChoices) {
    OptionSheet(
        title = action.choiceTitle,
        options =
            action.choices.map { choice ->
              SheetOption(
                  label = choice.label,
                  selected = choice.selected,
                  enabled = choice.enabled,
                  danger = choice.danger,
              )
            },
        onSelect = { index -> action.choices[index].onClick() },
        onDismissRequest = { sheetOpen = false },
    )
  }
}

/**
 * One metric plate on a module dashboard.
 *
 * The display face is 26 sp and a metric plate is 150 dp wide, so a value that is a metric NAME
 * rather than a number -- `mac_soc_power_watts` -- was arriving on screen as "mac_soc_powe". Long
 * values drop to the next size down, and wrap to a second line before they ellipsise: a name is
 * words, and "Lake Office display" cut to "Lake Office disp…" reads as a different speaker from the
 * one the Mac is actually using. The ellipsis stays for the third line, where it says "there is
 * more" rather than clipping silently.
 */
@Composable
private fun ModuleMetricPlate(metric: ModuleMetric) {
  val colors = Vitruvian
  val plateModifier =
      if (metric.onClick != null) {
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = metric.onClick)
      } else {
        Modifier.fillMaxWidth()
      }
  Plate(modifier = plateModifier) {
    if (metric.value.length <= METRIC_VALUE_MAX) {
      Metric(
          label = metric.label,
          value = metric.value,
          delta = metric.sub,
          modifier = Modifier.padding(Space.s4),
      )
    } else {
      Column(
          modifier = Modifier.padding(Space.s4),
          verticalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        Label(metric.label)
        VText(
            text = metric.value,
            style = VitruvianType.barTitle,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        VText(
            text = metric.sub,
            style = VitruvianType.listSub,
            color = colors.textDim,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
      }
    }
  }
}

/**
 * Claude Code's permission prompts, answered from the phone (API v1.6).
 *
 * The toggle installs a hook in Claude Code on the Mac, so it shows the Mac's state rather than the
 * tap, and says what it is doing while the Mac does it. Anything that stops it working -- no
 * pairing, an older agent, a Mac not answering -- replaces the controls with one line saying which,
 * because a switch that silently does nothing is worse than no switch.
 */
@Composable
private fun ClaudePromptsPlate(state: RemoteState) {
  val colors = Vitruvian
  // One clock for every countdown on the plate, so the cards tick together.
  var now by remember { mutableStateOf(System.currentTimeMillis()) }
  LaunchedEffect(Unit) {
    while (true) {
      now = System.currentTimeMillis()
      delay(COUNTDOWN_TICK_MS)
    }
  }
  Plate(modifier = Modifier.fillMaxWidth()) {
    Column(
        modifier = Modifier.padding(Space.s4),
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      Label("Permission prompts")
      val notice = state.claudeApprovalsNotice
      if (notice != null) {
        VText(text = notice, style = VitruvianType.listSub, color = colors.textDim)
        return@Column
      }
      val pending = state.claudeEnabledPending
      VSwitch(
          checked = state.claudeEnabled,
          onCheckedChange = state::setClaudePermissionsEnabled,
          label = "Answer Claude prompts on this phone",
          enabled = pending == null,
      )
      VText(
          text =
              if (pending != null) Derive.claudeHookBusyLabel(pending)
              else
                  Derive.claudeHookExplanation(
                      state.claudeEnabled, state.hostShortName, state.claudeWaitSeconds),
          style = VitruvianType.listSub,
          color = colors.textDim,
      )
      // The Mac's own words, e.g. that settings.json is not valid JSON.
      if (state.claudeEnabledError.isNotBlank()) {
        VText(
            text = state.claudeEnabledError,
            style = VitruvianType.listSub,
            color = colors.sanguineText,
        )
      }
      if (!state.claudeEnabled) return@Column
      if (state.claudeApprovalsError.isNotBlank()) {
        VText(
            text = "Could not refresh: ${state.claudeApprovalsError}",
            style = VitruvianType.listSub,
            color = colors.warn,
        )
      }
      if (state.claudeQuestionsSupported == true) {
        // v1.13: every kind of question, each drawn from the Mac's own screen.
        val questions = state.claudeQuestions
        LaunchedEffect(questions.map { it.id }) {
          ClaudeSurfaces.retain(questions.map { it.id }.toSet())
        }
        if (questions.isEmpty()) {
          VText(text = "Nothing waiting.", style = VitruvianType.listSub, color = colors.textDim)
        }
        questions.forEach { q ->
          key(q.id) {
            ClaudeQuestionCard(
                question = q,
                now = now,
                error = state.claudeQuestionErrors[q.id],
                sending = q.id in state.claudeAnswering,
                onAnswer = { action, context -> state.answerClaudeQuestion(q.id, action, context) },
                onProblem = { state.claudeQuestionProblem(q.id, it) },
            )
          }
        }
        return@Column
      }
      if (state.claudePending.isEmpty()) {
        VText(text = "Nothing waiting.", style = VitruvianType.listSub, color = colors.textDim)
      }
      state.claudePending.forEach { item -> PendingPromptCard(state, item, now) }
    }
  }
}

/** One prompt: what Claude wants to do, where, how long is left, and the two answers. */
@Composable
private fun PendingPromptCard(state: RemoteState, item: PendingPermission, now: Long) {
  val colors = Vitruvian
  var expanded by remember(item.id) { mutableStateOf(false) }
  // An unreadable deadline shows no countdown rather than "expired": the
  // agent may well still be holding it, and it answers 404 if not.
  val left = if (item.expiresAtMs > 0) Derive.timeLeft(item.expiresAtMs, now) else null
  val expired = left == "expired"
  Column(
      modifier = Modifier.fillMaxWidth().bottomHairline(colors.line).padding(bottom = Space.s3),
      verticalArrangement = Arrangement.spacedBy(Space.s2),
  ) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      Status(tone = if (expired) StatusTone.Neutral else StatusTone.Warn)
      VText(
          text = listOf(item.tool, item.project).filter { it.isNotBlank() }.joinToString(" · "),
          style = VitruvianType.listTitle,
          modifier = Modifier.weight(1f),
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
      )
      if (left != null) Tag(text = left, tone = if (expired) TagTone.Neutral else TagTone.Warn)
    }
    if (item.summary.isNotBlank()) {
      VText(
          text = item.summary,
          style = VitruvianType.mono,
          maxLines = SUMMARY_MAX_LINES,
          overflow = TextOverflow.Ellipsis,
      )
    }
    if (item.detail.isNotBlank() && item.detail != item.summary) {
      VButton(
          label = if (expanded) "Hide details" else "Show details",
          onClick = { expanded = !expanded },
          variant = ButtonVariant.Ghost,
          contentPadding = PaddingValues(horizontal = Space.s1),
      )
      if (expanded) {
        VText(
            text = item.detail,
            style = VitruvianType.mono,
            color = colors.textDim,
            modifier =
                Modifier.fillMaxWidth()
                    .heightIn(max = STREAM_MAX_HEIGHT)
                    .verticalScroll(rememberScrollState()),
        )
      }
    }
    if (state.claudeDenyingId == item.id) {
      // Optional: an empty reason still denies, and the Mac's hook fills in
      // "Denied from the phone".
      VInput(
          value = state.claudeDenyReason,
          onValueChange = state::updateClaudeDenyReason,
          modifier = Modifier.fillMaxWidth(),
          placeholder = "Reason for Claude (optional)",
          imeAction = ImeAction.Send,
          onImeAction = { state.denyClaude(item.id, state.claudeDenyReason) },
      )
      Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
        VButton(
            label = "Cancel",
            onClick = state::cancelDenyClaude,
            modifier = Modifier.weight(1f),
        )
        VButton(
            label = "Send deny",
            onClick = { state.denyClaude(item.id, state.claudeDenyReason) },
            modifier = Modifier.weight(1f),
            variant = ButtonVariant.Danger,
            enabled = !expired,
        )
      }
    } else {
      Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
        VButton(
            label = "Deny",
            onClick = { state.startDenyClaude(item.id) },
            modifier = Modifier.weight(1f),
            variant = ButtonVariant.Danger,
            enabled = !expired,
        )
        VButton(
            label = "Approve",
            onClick = { state.approveClaude(item.id) },
            modifier = Modifier.weight(1f),
            variant = ButtonVariant.Primary,
            enabled = !expired,
        )
      }
    }
  }
}

@Composable
private fun StreamPlate(state: RemoteState, module: ModuleDashboard) {
  Plate(modifier = Modifier.fillMaxWidth()) {
    Column(
        modifier = Modifier.padding(Space.s4),
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      if (module.streamActions.isEmpty()) {
        Label(module.streamLabel)
      } else {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.s2),
        ) {
          Label(text = module.streamLabel, modifier = Modifier.weight(1f))
          module.streamActions.forEach { action ->
            VButton(
                label = action.label,
                onClick = action.onClick,
                modifier = Modifier.controlTag(action.controlId),
                enabled = action.enabled,
                variant = if (action.danger) ButtonVariant.Danger else ButtonVariant.Secondary,
                contentPadding = PaddingValues(horizontal = Space.s3),
            )
          }
        }
        module.streamActions
            .mapNotNull { it.error?.takeIf(String::isNotBlank) }
            .distinct()
            .forEach { err ->
              VText(
                  text = err,
                  style = VitruvianType.listSub,
                  color = Vitruvian.crit,
                  modifier = Modifier.fillMaxWidth(),
                  maxLines = 1,
                  overflow = TextOverflow.Ellipsis,
              )
            }
      }
      // A transcript nobody has written to is a lone cursor, which looks
      // like a stream that failed rather than one waiting for a first
      // prompt. Not a transcript line: nothing was said, so nothing is
      // quoted.
      // Markdown streams are the two agents' transcripts: Claude's and Antigravity's.
      if ((module.prompts || module.markdown) && module.lines.isEmpty()) {
        VText(
            text = "No prompts from this phone yet — type below.",
            style = VitruvianType.listSub,
            color = Vitruvian.textDim,
        )
      }
      // Follow the newest line. The box is capped in height, and without
      // this a reply streamed in below the fold: on the Fold the answer to a
      // second prompt was invisible under the first one's output, and the
      // page scrolled instead of the box. Scrolling to the end whenever the
      // line count changes keeps the latest exchange in view.
      val streamScroll = rememberSaveable(module.id, saver = ScrollState.Saver) { ScrollState(0) }
      LaunchedEffect(module.id, module.lines.size) {
        streamScroll.animateScrollTo(streamScroll.maxValue)
      }
      val streamModifier = Modifier.heightIn(max = STREAM_MAX_HEIGHT).verticalScroll(streamScroll)
      if (module.markdown) {
        MarkdownStream(lines = module.lines, modifier = streamModifier, cursor = module.cursor)
      } else {
        Terminal(
            lines = module.lines,
            modifier = streamModifier,
            fontSize = STREAM_FONT,
            cursor = module.cursor,
        )
      }
      if (module.quick.isEmpty()) {
        module.composer?.let { composer -> ComposerRow(state = state, composer = composer) }
      }
      if (module.prompts) {
        Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
          VInput(
              value = state.prompt,
              onValueChange = state::updatePrompt,
              modifier = Modifier.weight(1f),
              placeholder = "Supplemental instruction…",
          )
          DictateButton(state) { spoken ->
            state.updatePrompt(
                listOf(state.prompt.trim(), spoken).filter { it.isNotBlank() }.joinToString(" "))
          }
          VButton(
              "Send",
              state::sendModulePrompt,
              variant = ButtonVariant.Primary,
              enabled = !state.actsNeedPairing,
          )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
          VButton(
              label = if (state.agentPaused) "Resume updates" else "Pause updates",
              onClick = state::toggleAgentPaused,
              modifier = Modifier.weight(1f),
          )
        }
      }
    }
  }
}

@Composable
private fun ComposerRow(state: RemoteState, composer: ModuleComposer) {
  Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
    VInput(
        value = composer.value,
        onValueChange = composer.onValueChange,
        modifier = Modifier.weight(1f),
        placeholder = composer.placeholder,
    )
    DictateButton(state) { spoken ->
      composer.onValueChange(
          listOf(composer.value.trim(), spoken).filter { it.isNotBlank() }.joinToString(" "))
    }
    VButton(
        composer.buttonLabel,
        composer.onSubmit,
        modifier = Modifier.controlTag(composer.controlId),
        enabled = composer.enabled,
        variant = ButtonVariant.Primary)
  }
}

@Composable
private fun ModuleListPlate(label: String, rows: List<ModuleRow>) {
  Plate(modifier = Modifier.fillMaxWidth()) {
    Column(modifier = Modifier.padding(Space.s4)) {
      Label(text = label, modifier = Modifier.padding(bottom = Space.s3))
      rows.forEach { row -> key(row.title) { ModuleListRow(row) } }
    }
  }
}

/**
 * One row of a module list, with its controls placed by [Derive.rowControl]: a row with one control
 * (a switch, a dropdown, a Set… button, one action) carries it in its own trailing slot, so it is
 * one line instead of two. Only a row with several controls keeps a line under it -- four buttons
 * in a 55 dp row's trailing slot leaves the title two characters wide on a phone.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ModuleListRow(row: ModuleRow) {
  val colors = Vitruvian
  val placement =
      Derive.rowControl(
          hasToggle = row.toggle != null,
          actionCount = row.actions.size,
          choiceCount = row.choices.size,
          hasPrompt = row.textPrompt != null,
      )
  var promptOpen by remember { mutableStateOf(false) }
  val toggle = row.toggle
  val trailingText =
      when {
        toggle != null -> Derive.toggleTrailing(row.trailing)
        // The dropdown names the current value; the same words beside it say nothing new.
        placement == Derive.RowControl.InlineDropdown -> ""
        else -> row.trailing
      }
  val combinedAdjacent =
      listOfNotNull(row.tag, trailingText.takeIf { it.isNotBlank() }).joinToString(" ").ifBlank {
        null
      }
  val trailing: @Composable RowScope.() -> Unit = {
    if (row.tag != null) {
      Tag(text = row.tag, tone = row.tagTone)
    }
    if (trailingText.isNotBlank()) {
      VText(
          text = trailingText,
          style = VitruvianType.listSub,
          color = colors.textDim,
          maxLines = 1,
      )
    }
    // Weighted but not filled: a long value ("Zephyr · Gemini") ellipsises inside its button
    // instead of squeezing the title out of the row.
    val inline = Modifier.weight(1f, fill = false)
    when (placement) {
      Derive.RowControl.InlineDropdown -> ChoiceDropdown(row, modifier = inline)
      Derive.RowControl.InlinePrompt ->
          VButton(
              label = promptLabel(row),
              onClick = { promptOpen = true },
              modifier = inline,
              enabled = row.textPrompt?.enabled != false,
              variant = ButtonVariant.Secondary,
              contentPadding = PaddingValues(horizontal = Space.s4),
          )
      Derive.RowControl.InlineAction -> {
        val action = row.actions.single()
        VButton(
            label = action.label,
            onClick = action.onClick,
            modifier = inline.controlTag(action.controlId),
            enabled = action.enabled,
            variant = if (action.danger) ButtonVariant.Danger else ButtonVariant.Secondary,
            contentPadding = PaddingValues(horizontal = Space.s4),
        )
      }
      else -> {}
    }
    if (toggle != null) {
      // Semantics are owned by the enclosing ListItem/WrappingRow via Role.Switch toggleable.
      VSwitch(
          checked = toggle.checked,
          onCheckedChange = null,
          enabled = toggle.enabled,
      )
    }
  }
  // Tapping the row does what its one control does: flips the switch, opens the prompt, executes
  // single action.
  val onRowClick: (() -> Unit)? =
      when {
        toggle != null -> null
        placement == Derive.RowControl.InlinePrompt ->
            row.textPrompt?.takeIf { it.enabled }?.let { { promptOpen = true } }
        placement == Derive.RowControl.InlineAction && row.actions.size == 1 ->
            row.actions.single().takeIf { it.enabled }?.onClick
        else -> row.onSelect
      }
  if (row.titleLines > 1) {
    WrappingRow(
        row = row,
        onClick = onRowClick,
        statusAdjacentText = combinedAdjacent,
        checked = toggle?.checked,
        onCheckedChange = toggle?.onToggle,
        enabled = toggle?.enabled ?: true,
        switchTrailingDescription = combinedAdjacent,
        trailing = trailing,
    )
  } else {
    ListItem(
        title = row.title,
        subtitle = row.subtitle,
        modifier = Modifier.controlTag(row.controlId),
        status = row.tone,
        onClick = onRowClick,
        // The same accent rule the Hosts list uses for the selected Mac:
        // one selection idiom in the app, not two.
        selectedRule = if (row.selected) colors.accent else Color.Transparent,
        contentPadding = PaddingValues(vertical = Space.s3),
        statusAdjacentText = combinedAdjacent,
        checked = toggle?.checked,
        onCheckedChange = toggle?.onToggle,
        enabled = toggle?.enabled ?: true,
        switchTrailingDescription = combinedAdjacent,
        trailing = trailing,
    )
  }
  if (placement == Derive.RowControl.Stacked) {
    // Everything but the switch, on one wrapping line under the row: the dropdown and the Set…
    // button sit beside the steppers rather than on lines of their own.
    FlowRow(
        modifier = Modifier.fillMaxWidth().padding(bottom = Space.s3),
        horizontalArrangement = Arrangement.spacedBy(Space.s2),
        verticalArrangement = Arrangement.spacedBy(Space.s2),
    ) {
      row.actions.forEach { action ->
        VButton(
            label = action.label,
            onClick = action.onClick,
            modifier = Modifier.controlTag(action.controlId),
            enabled = action.enabled,
            variant = if (action.danger) ButtonVariant.Danger else ButtonVariant.Secondary,
        )
      }
      if (row.choices.isNotEmpty()) {
        ChoiceDropdown(row)
      }
      if (row.textPrompt != null) {
        VButton(
            label = promptLabel(row),
            onClick = { promptOpen = true },
            enabled = row.textPrompt.enabled,
            variant = ButtonVariant.Secondary,
        )
      }
    }
  }
  if (!row.error.isNullOrBlank()) {
    VText(
        text = row.error,
        style = VitruvianType.listSub,
        color = colors.crit,
        modifier = Modifier.fillMaxWidth().padding(bottom = Space.s2),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
  }
  val prompt = row.textPrompt
  if (promptOpen && prompt != null && prompt.enabled) {
    RowPromptDialog(prompt = prompt, onDismiss = { promptOpen = false })
  }
}

private fun promptLabel(row: ModuleRow): String {
  val prompt = row.textPrompt ?: return "Set…"
  return Derive.promptButtonLabel(secret = prompt.secret, hasValue = prompt.hasValue)
}

@Composable
private fun RowPromptDialog(
    prompt: RowTextPrompt,
    onDismiss: () -> Unit,
) {
  var text by remember { mutableStateOf(prompt.initialValue) }
  val colors = Vitruvian
  VDialog(
      onDismissRequest = onDismiss,
      kicker = "Settings",
      kickerColor = colors.accentText,
      title = prompt.title,
      body =
          if (prompt.secret) "Saved securely in secrets.json on the Mac."
          else "Configured on the Mac.",
  ) {
    BasicTextField(
        value = text,
        onValueChange = { text = it },
        modifier =
            Modifier.fillMaxWidth()
                .defaultMinSize(minHeight = Hit.h1)
                .background(colors.surface)
                .border(1.dp, colors.divider)
                .padding(horizontal = Space.s3, vertical = Space.s3),
        textStyle = VitruvianType.body.copy(color = colors.text),
        cursorBrush = SolidColor(colors.accentText),
        singleLine = true,
        visualTransformation =
            if (prompt.secret) PasswordVisualTransformation() else VisualTransformation.None,
        decorationBox = { inner ->
          Box(contentAlignment = Alignment.CenterStart) {
            if (text.isEmpty() && prompt.placeholder.isNotEmpty()) {
              VText(
                  text = prompt.placeholder,
                  style = VitruvianType.body,
                  color = colors.textDim,
              )
            }
            inner()
          }
        },
    )
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(Space.s3, Alignment.End),
    ) {
      val clear =
          prompt.clearAction
              ?: if (prompt.clearLabel != null && prompt.onClear != null) {
                RowAction(prompt.clearLabel, danger = true, onClick = prompt.onClear)
              } else {
                null
              }
      if (clear != null) {
        VButton(
            label = clear.label,
            onClick = {
              clear.onClick()
              onDismiss()
            },
            modifier = Modifier.controlTag(clear.controlId),
            enabled = clear.enabled,
            variant = ButtonVariant.Danger,
        )
      }
      VButton("Cancel", onDismiss)
      VButton(
          label = prompt.submitLabel,
          onClick = {
            prompt.onSubmit(text)
            onDismiss()
          },
          variant = ButtonVariant.Primary,
      )
    }
  }
}

/**
 * One button for a row's mutually exclusive [ModuleRow.choices]: it names the current value and
 * opens a sheet listing every option. Eight voices as buttons wrapped to three lines on a folded
 * phone; this is one line in every posture.
 */
@Composable
private fun ChoiceDropdown(row: ModuleRow, modifier: Modifier = Modifier) {
  var open by remember { mutableStateOf(false) }
  VButton(
      label = row.trailing.ifBlank { "Select" },
      onClick = { open = true },
      // An icon, not a "▾" on the end of the label: a long value ellipsises before it, and the
      // ellipsis took the one sign that the button opens a list.
      trailingIcon = VitruvianIcons.CHEVRON_DOWN,
      modifier = modifier,
      contentPadding = PaddingValues(horizontal = Space.s4),
      // Unpaired, every choice is disabled: say so on the button, not with a sheet that does
      // nothing. Only the choices that can be made count -- the current value is always marked
      // selected, paired or not, so counting it kept the button live with nothing to choose.
      enabled = row.choices.any { it.enabled },
      variant = ButtonVariant.Secondary,
  )
  if (open) {
    // The sheet grows to show every choice when they fit, scrolls under a pinned title when they
    // do not (24 quiet-hours slots on a tabletop half-screen), and opens on the current value.
    OptionSheet(
        title = row.title,
        options =
            row.choices.map { choice ->
              SheetOption(
                  label = choice.label,
                  selected = choice.selected,
                  enabled = choice.enabled,
                  danger = choice.danger,
              )
            },
        onSelect = { index -> row.choices[index].onClick() },
        onDismissRequest = { open = false },
    )
  }
}

@Composable
private fun ColumnScope.GalleryPane(state: RemoteState) {
  val colors = Vitruvian
  VText(
      // What is true: there are no bundles and no SSH. Every module is a view
      // of something the Mac helper already reads.
      text =
          "Each module is a view of something the Mac helper can see. " +
              "Hide one to remove its dashboard.",
      modifier = Modifier.padding(start = Space.s4, end = Space.s4, bottom = Space.s3),
      style = VitruvianType.listSub,
      color = colors.textDim,
  )
  MockHost.gallery.forEach { entry ->
    val installed = entry.id in state.effectiveInstalled
    // Live, the gallery reflects the Mac: a module whose program is not
    // there says so instead of offering a Show button for nothing.
    val why = state.moduleUnavailableReason(entry.id)
    ListItem(
        title = entry.name,
        subtitle = why ?: entry.subtitle,
        status =
            when {
              installed -> StatusTone.Ok
              why != null -> StatusTone.Warn
              else -> StatusTone.Neutral
            },
    ) {
      if (entry.source == "config") {
        VButton(
            label = "Config",
            onClick = { state.configureModule(entry.id) },
            variant = ButtonVariant.Secondary,
            enabled = installed || why == null,
            contentPadding = PaddingValues(horizontal = Space.s3),
        )
      }
      VButton(
          label = Derive.galleryActionLabel(shown = installed, unavailable = why != null),
          onClick = { state.toggleModule(entry.id) },
          modifier = Modifier.widthIn(min = INSTALL_BUTTON_MIN),
          variant = if (installed) ButtonVariant.Secondary else ButtonVariant.Primary,
          enabled = installed || why == null,
      )
    }
  }
}

/**
 * A module row whose title may wrap.
 *
 * `ListItem` is one line of title by design, which is right for a session or a container and wrong
 * for a pull request: its title is the content, and on a folded phone one line of
 * "VitruvianSoftware/vitruvian-core#25…" was all there was. Built from the same parts -- the 55 dp
 * floor, the hairline, the status dot, the selected rule -- so it reads as the same list.
 */
@Composable
private fun WrappingRow(
    row: ModuleRow,
    onClick: (() -> Unit)?,
    statusAdjacentText: String? = null,
    checked: Boolean? = null,
    onCheckedChange: ((Boolean) -> Unit)? = null,
    enabled: Boolean = true,
    switchTrailingDescription: String? = null,
    trailing: @Composable RowScope.() -> Unit,
) {
  val colors = Vitruvian
  val isSwitchRow = checked != null && onCheckedChange != null
  val interactiveModifier =
      when {
        isSwitchRow ->
            Modifier.toggleable(
                    value = checked!!,
                    enabled = enabled,
                    role = Role.Switch,
                    onValueChange = onCheckedChange!!,
                )
                .semantics {
                  val desc =
                      A11y.switchRowDescription(
                          title = row.title,
                          subtitle = row.subtitle,
                          statusTone = row.tone,
                          statusAdjacentText = statusAdjacentText,
                          trailingText = switchTrailingDescription,
                      )
                  if (desc.isNotEmpty()) contentDescription = desc
                }
        onClick != null -> Modifier.clickable(onClick = onClick)
        else -> Modifier
      }
  val childModifier = if (isSwitchRow) Modifier.clearAndSetSemantics {} else Modifier
  Row(
      modifier =
          Modifier.controlTag(row.controlId)
              .fillMaxWidth()
              .defaultMinSize(minHeight = Hit.h2)
              .bottomHairline(colors.line)
              .then(interactiveModifier)
              .padding(vertical = Space.s3),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.spacedBy(Space.s4),
  ) {
    if (row.selected) {
      Box(
          modifier =
              Modifier.width(SELECTED_RULE)
                  .fillMaxHeight()
                  .defaultMinSize(minHeight = Hit.h2)
                  .background(colors.accent),
      )
    }
    Status(tone = row.tone, adjacentText = statusAdjacentText, modifier = childModifier)
    Column(modifier = Modifier.weight(1f).then(childModifier)) {
      VText(
          text = row.title,
          style = VitruvianType.listTitle,
          maxLines = row.titleLines,
          overflow = TextOverflow.Ellipsis,
      )
      VText(
          text = row.subtitle,
          style = VitruvianType.listSub,
          color = colors.textDim,
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
      )
    }
    if (isSwitchRow) {
      Row(
          modifier = Modifier.clearAndSetSemantics {},
          verticalAlignment = Alignment.CenterVertically,
          horizontalArrangement = Arrangement.spacedBy(Space.s4),
      ) {
        trailing()
      }
    } else {
      trailing()
    }
  }
}

/**
 * The Claude Code transcript, with its Markdown drawn rather than printed.
 *
 * The same ground, prefix column and colours as `Terminal`, which takes plain strings and so showed
 * `**Gist**` and `- ` bullets literally. [Markdown] does the parsing (and is tested on the JVM);
 * this only turns its blocks into styled text. Each paragraph or bullet is its own row, with the
 * line's prefix on the first and blank space under it on the rest, so the prefix column stays a
 * column.
 */
@Composable
private fun MarkdownStream(lines: List<TerminalLine>, modifier: Modifier, cursor: Boolean) {
  val borderColor = Vitruvian.divider
  val colors = remember { darkColors() }
  val style = VitruvianType.terminal.copy(fontSize = STREAM_FONT)
  val code = SpanStyle(color = colors.accentText)
  Column(
      modifier =
          modifier
              .fillMaxWidth()
              .background(terminalBackgroundColor())
              .border(1.dp, borderColor)
              .padding(horizontal = Space.s4, vertical = Space.s3),
      verticalArrangement = Arrangement.spacedBy(Space.s1),
  ) {
    val roles = remember(lines) { Markdown.lineRoles(lines.map { it.text }) }
    lines.forEachIndexed { lineIndex, line ->
      val role = roles[lineIndex]
      if (role == Markdown.LineRole.Fence) return@forEachIndexed
      key(lineIndex) {
        val blocks =
            remember(role, line.text) {
              when (role) {
                Markdown.LineRole.Heading ->
                    listOf(
                        Markdown.Block(
                            Markdown.Kind.Paragraph,
                            listOf(Markdown.Span(Markdown.headingText(line.text), bold = true)),
                        ))
                Markdown.LineRole.Code ->
                    listOf(
                        Markdown.Block(
                            Markdown.Kind.Paragraph, listOf(Markdown.Span(line.text, code = true))))
                else -> Markdown.parse(line.text)
              }
            }
        val color =
            when (line.tone) {
              TerminalTone.Text -> colors.text
              TerminalTone.Dim -> colors.textDim
              TerminalTone.Ok -> colors.ok
              TerminalTone.Warn -> colors.warn
              TerminalTone.Err -> colors.sanguineText
            }
        val rows = blocks.ifEmpty { listOf(Markdown.Block(Markdown.Kind.Paragraph, emptyList())) }
        rows.forEachIndexed { index, block ->
          Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
            VText(
                // Mono, so spaces of the prefix's length hold the column.
                text = if (index == 0) line.prefix else " ".repeat(line.prefix.length),
                style = style,
                color = colors.accent400,
                softWrap = false,
            )
            VText(text = styled(block, code), style = style, color = color)
          }
        }
      }
    }
    if (cursor) BlinkingCursor()
  }
}

private fun styled(block: Markdown.Block, code: SpanStyle): AnnotatedString = buildAnnotatedString {
  if (block.kind == Markdown.Kind.Bullet) append("• ")
  block.spans.forEach { span ->
    val bold = if (span.bold) SpanStyle(fontWeight = FontWeight.Bold) else null
    when {
      span.code && bold != null -> withStyle(bold.merge(code)) { append(span.text) }
      span.code -> withStyle(code) { append(span.text) }
      bold != null -> withStyle(bold) { append(span.text) }
      else -> append(span.text)
    }
  }
}
