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

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.vitruvian.design.AutoGrid
import dev.vitruvian.design.Hit
import dev.vitruvian.design.Label
import dev.vitruvian.design.ListItem
import dev.vitruvian.design.Meter
import dev.vitruvian.design.Metric
import dev.vitruvian.design.Plate
import dev.vitruvian.design.SegBar
import dev.vitruvian.design.Space
import dev.vitruvian.design.Spark
import dev.vitruvian.design.Status
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.TableColumn
import dev.vitruvian.design.Tag
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VInput
import dev.vitruvian.design.VTable
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.remote.state.Derive
import dev.vitruvian.remote.state.HonestMetric
import dev.vitruvian.remote.state.Notice
import dev.vitruvian.remote.state.RemoteState

private val PLATE_MIN = 150.dp
private val CPU_SPARK_HEIGHT = 44.dp
private val NET_SPARK_HEIGHT = 38.dp
private val PANEL_PREVIEW_HEIGHT = 96.dp
private const val STALE_ALPHA = 0.55f

/** Above this a process reads as hot and its CPU cell turns warn-coloured. */
private const val PROCESS_WARN_CPU = 30

/**
 * Mac: the host dashboard.
 *
 * Everything here ticks; the numbers animate rather than jump because a jumping figure reads as a
 * glitch and an eased one reads as a measurement.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
public fun ColumnScope.MacScreen(state: RemoteState) {
  val colors = Vitruvian

  Row(
      modifier = Modifier.sectionPadding().fillMaxWidth(),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.spacedBy(Space.s4),
  ) {
    Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Space.s1)) {
      Label("Compute")
      VText(
          text = state.computeSubline,
          style = VitruvianType.listSub,
          color = colors.textDim,
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
      )
    }
    // The source, not a decorative "live" - this said "live · 1s" while every
    // figure under it came from a random walk.
    Status(
        tone =
            when (state.hostPhase) {
              Derive.HostPhase.Live -> StatusTone.Run
              Derive.HostPhase.Offline -> StatusTone.Crit
              else -> StatusTone.Neutral
            },
        text = state.metricsTagLabel,
    )
  }

  Box(modifier = Modifier.padding(horizontal = Space.s4)) {
    AutoGrid(minItemWidth = PLATE_MIN) {
      item(span = 2) {
        Plate(
            modifier = Modifier.fillMaxWidth().alpha(if (state.isStaleReading) STALE_ALPHA else 1f),
        ) {
          Column(
              modifier = Modifier.padding(Space.s4),
              verticalArrangement = Arrangement.spacedBy(Space.s3),
          ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.Bottom,
            ) {
              Label(text = "CPU", modifier = Modifier.weight(1f))
              VText(
                  text =
                      if (state.agentMetrics == null && !state.isDemoMode) "—"
                      else "${state.cpu.last()}%",
                  style = VitruvianType.metricValue,
              )
            }
            Spark(values = state.cpu.toList(), height = CPU_SPARK_HEIGHT)
            Row(modifier = Modifier.fillMaxWidth()) {
              VText(
                  text = state.cpuBreakdown,
                  modifier = Modifier.weight(1f),
                  style = VitruvianType.label,
                  color = colors.textDim,
              )
              VText(text = "60 s", style = VitruvianType.label, color = colors.textDim)
            }
          }
        }
      }
      item { HonestPlate(state.gpuPlate) }
      item { HonestPlate(state.anePlate) }
    }
  }

  Column(
      modifier = Modifier.sectionPadding().fillMaxWidth(),
      verticalArrangement = Arrangement.spacedBy(Space.s3),
  ) {
    val memory = state.memoryPlate
    Label(memory.label)
    Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
      VText(
          text = memory.value,
          modifier = Modifier.weight(1f),
          style = VitruvianType.metricValue,
      )
      VText(text = memory.sub, style = VitruvianType.listSub, color = colors.textDim)
    }
    SegBar(segments = state.memorySegments)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.s4)) {
      state.memoryBreakdown.forEach {
        VText(text = it, style = VitruvianType.label, color = colors.textDim)
      }
    }
  }

  Box(modifier = Modifier.padding(horizontal = Space.s4)) {
    AutoGrid(minItemWidth = PLATE_MIN) {
      item { HonestPlate(state.thermalPlate) }
      item { HonestPlate(state.batteryPlate) }
      item { HonestPlate(state.diskPlate) }
      item {
        Plate(
            modifier =
                Modifier.fillMaxWidth().alpha(if (state.isStaleReading) STALE_ALPHA else 1f)) {
              Column(
                  modifier = Modifier.padding(Space.s4),
                  verticalArrangement = Arrangement.spacedBy(Space.s3),
              ) {
                // The label has the row to itself. Sharing it with the rates
                // truncated it to "NETWOR…", and a section heading that cannot
                // finish its own word is worse than a second line.
                Label(text = state.networkLabel)
                // Scaled to the traffic actually seen, not to a fixed 100 Mb/s:
                // on that scale a 1 Mb/s trickle drew as a flat line and the
                // panel looked dead while the link was in use.
                Spark(
                    values = state.net.toList(),
                    height = NET_SPARK_HEIGHT,
                    max = maxOf(state.net.maxOrNull() ?: 0, NET_SPARK_FLOOR),
                )
                VText(
                    text = state.networkSubline,
                    modifier = Modifier.fillMaxWidth(),
                    style = VitruvianType.listSub.copy(textAlign = TextAlign.End),
                    color = colors.textDim,
                )
              }
            }
      }
    }
  }

  // One line for everything this Mac cannot be asked, instead of an "n/a"
  // on each of five plates above.
  state.computeFootnote?.let { footnote ->
    VText(
        text = footnote,
        modifier = Modifier.padding(horizontal = Space.s4, vertical = Space.s3).fillMaxWidth(),
        style = VitruvianType.listSub,
        color = colors.textDim,
    )
  }

  Label(text = "Top processes", modifier = Modifier.sectionPadding())
  val processNotice = state.processesNotice
  if (processNotice != null) {
    Unavailable(processNotice)
  } else {
    VTable(
        columns =
            listOf(
                TableColumn("Process"),
                TableColumn("CPU", alignEnd = true),
                TableColumn("Mem", alignEnd = true),
            ),
        rows =
            state.processes.map { process ->
              listOf(
                  process.name to null,
                  "${process.cpu}%" to if (process.cpu > PROCESS_WARN_CPU) colors.warn else null,
                  process.memory to null,
              )
            },
        modifier = Modifier.padding(horizontal = Space.s4),
        weights = listOf(2f, 1f, 1f),
    )
  }

  val devTools = state.macDeveloperTools
  if (devTools.anyVisible) {
    var devToolsOpen by rememberSaveable { mutableStateOf(false) }
    Row(
        modifier =
            Modifier.sectionPadding()
                .fillMaxWidth()
                .defaultMinSize(minHeight = Hit.h1)
                .clickable(
                    role = Role.Button,
                    onClickLabel = if (devToolsOpen) "Collapse" else "Expand",
                    onClick = { devToolsOpen = !devToolsOpen },
                )
                .semantics { stateDescription = if (devToolsOpen) "Expanded" else "Collapsed" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      Label(text = "Developer tools", modifier = Modifier.weight(1f))
      VText(
          text = if (devToolsOpen) "▾" else "▸",
          style = VitruvianType.listTitle,
          color = colors.textDim,
      )
    }

    if (devToolsOpen) {
      if (devTools.showContainers) {
        Label(text = state.containersLabel, modifier = Modifier.sectionPadding())
        val containersNotice = state.containersNotice
        if (containersNotice != null) {
          Unavailable(containersNotice)
        } else {
          // Capped: even grouped, a busy cluster is a screenful of rows under the
          // sections that come after it. The toggle says how many there are.
          val all = state.containers
          var showAll by remember { mutableStateOf(false) }
          val shown = if (showAll) all else all.take(Derive.CONTAINER_ROWS)
          shown.forEach { container ->
            ListItem(
                title = container.name,
                subtitle = container.subtitle,
                status = StatusTone.Ok,
                statusAdjacentText = container.trailing,
            ) {
              VText(
                  text = container.trailing,
                  style = VitruvianType.listSub,
                  color = colors.textDim,
              )
            }
          }
          val hidden = state.hiddenPauseContainers
          if (all.size > Derive.CONTAINER_ROWS || hidden > 0) {
            Row(
                modifier =
                    Modifier.padding(horizontal = Space.s4, vertical = Space.s2).fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.s3),
            ) {
              // Said, not silently dropped: a pause sandbox is a real container
              // and someone counting `docker ps` rows should be able to reconcile.
              VText(
                  text =
                      if (hidden > 0) "$hidden pause sandbox${if (hidden == 1) "" else "es"} hidden"
                      else "",
                  modifier = Modifier.weight(1f),
                  style = VitruvianType.listSub,
                  color = colors.textDim,
              )
              if (all.size > Derive.CONTAINER_ROWS) {
                VButton(
                    label = if (showAll) "Show fewer" else "Show all ${all.size}",
                    onClick = { showAll = !showAll },
                )
              }
            }
          }
        }
      }

      if (devTools.showLimaVms) {
        Label(text = "Lima VMs", modifier = Modifier.sectionPadding())
        val vmsNotice = state.vmsNotice
        if (vmsNotice != null) {
          Unavailable(vmsNotice)
        } else {
          state.vms.forEach { vm ->
            ListItem(
                title = vm.name,
                subtitle = vm.subtitle,
                status = vm.tone,
                statusAdjacentText = vm.tag,
            ) {
              Tag(text = vm.tag, tone = vm.tagTone)
            }
          }
        }
      }

      if (devTools.showK3sNodes) {
        Label(text = "K3s nodes", modifier = Modifier.sectionPadding())
        val nodesNotice = state.nodesNotice
        if (nodesNotice != null) {
          Unavailable(nodesNotice)
        } else {
          state.nodes.forEach { node ->
            ListItem(
                title = node.name,
                subtitle = node.subtitle,
                status = node.tone,
                statusAdjacentText = node.tag,
            ) {
              Tag(text = node.tag, tone = node.tagTone)
            }
          }
        }
      }

      if (devTools.showCustomPanel) {
        Column(
            modifier = Modifier.sectionPadding().fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(Space.s3),
        ) {
          Label("Custom panel · PromQL")
          Plate(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(Space.s4),
                verticalArrangement = Arrangement.spacedBy(Space.s3),
            ) {
              Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
                VInput(
                    value = state.promql,
                    onValueChange = state::updatePromql,
                    modifier = Modifier.weight(1f),
                    textStyle = VitruvianType.mono,
                )
                VButton("Query", state::runPromql)
              }
              val rows = state.promqlPanelRows
              val (promHeadline, promDetail) = Derive.promqlStatusLines(state.promqlStatus)
              if (rows.isEmpty()) {
                Plate(
                    modifier = Modifier.fillMaxWidth().height(PANEL_PREVIEW_HEIGHT),
                    dashed = true,
                    gridField = true,
                ) {
                  Column(
                      modifier =
                          Modifier.align(Alignment.Center)
                              .padding(horizontal = Space.s3, vertical = Space.s1),
                      horizontalAlignment = Alignment.CenterHorizontally,
                      verticalArrangement = Arrangement.spacedBy(Space.s1),
                  ) {
                    Label(text = promHeadline)
                    promDetail?.let { detail ->
                      VText(
                          text = detail,
                          style = VitruvianType.listSub,
                          color = colors.textDim,
                          maxLines = 2,
                          overflow = TextOverflow.Ellipsis,
                      )
                    }
                  }
                }
              } else {
                // The reply, in place of the placeholder. Still no chart -- there
                // is nothing here that could draw one -- but a series name and its
                // newest value is what the query actually came back with.
                Column(verticalArrangement = Arrangement.spacedBy(Space.s2)) {
                  Label(promHeadline)
                  promDetail?.let { detail ->
                    VText(
                        text = detail,
                        style = VitruvianType.listSub,
                        color = colors.textDim,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                  }
                  rows.forEach { row ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(Space.s3),
                    ) {
                      VText(
                          text = row.name,
                          modifier = Modifier.weight(1f),
                          style = VitruvianType.listSub,
                          color = colors.textDim,
                          maxLines = 1,
                          overflow = TextOverflow.Ellipsis,
                      )
                      VText(text = row.value, style = VitruvianType.mono)
                    }
                  }
                }
              }
              VText(
                  text = state.promqlSource,
                  style = VitruvianType.label,
                  color = colors.textDim,
              )
            }
          }
        }
      }
    }
  }
}

/**
 * A metric whose meter is optional.
 *
 * The nullable percent is the point. A bar drawn at zero says "this is idle"; there is no way to
 * draw "we cannot read this", so when there is no number the bar is simply absent and the sub-line
 * carries the reason.
 */
@Composable
private fun HonestPlate(metric: HonestMetric) {
  val colors = Vitruvian
  Plate(modifier = Modifier.fillMaxWidth().alpha(if (metric.stale) STALE_ALPHA else 1f)) {
    Column(
        modifier = Modifier.padding(Space.s4),
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      // Red over amber over the ordinary colour: a disk at 95% must not look
      // like one at 81%.
      val tone =
          when {
            metric.crit -> colors.sanguineText
            metric.warn -> colors.warn
            else -> null
          }
      Metric(
          label = metric.label,
          value = metric.value,
          delta = metric.sub,
          valueColor = tone ?: colors.text,
      )
      // A tile without a meter still reserves its height, so Thermals sits
      // level with Battery instead of a row of plates with ragged bottoms.
      val percent = metric.percent
      if (percent != null) {
        Meter(
            fraction = percent / 100f,
            fillColor = if (metric.crit) colors.sanguine else tone ?: colors.accent,
        )
      } else {
        Box(modifier = Modifier.height(METER_SLOT))
      }
    }
  }
}

/**
 * The reason a list is not here, in place of the list.
 *
 * Never an empty section: "no rows" and "the tool that produces the rows is not installed" look the
 * same on screen and mean opposite things. The headline says which; the reason underneath is the
 * tool's own words, clipped to the row.
 */
@Composable
private fun Unavailable(notice: Notice) {
  // No trailing "n/a": the row already says the list is not here, and the
  // tool's own reason under the headline is what someone debugging needs.
  ListItem(title = notice.title, subtitle = notice.detail, status = StatusTone.Neutral)
}

/** The meter's height, reserved on tiles that have none so a row of plates lines up. */
private val METER_SLOT = 8.dp

/** Lowest ceiling for the network spark: below this, noise would fill the panel. */
private const val NET_SPARK_FLOOR = 5
