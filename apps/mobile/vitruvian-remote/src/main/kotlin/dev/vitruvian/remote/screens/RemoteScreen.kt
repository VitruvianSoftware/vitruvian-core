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

import android.content.Context
import android.graphics.BitmapFactory
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.util.Base64
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.vitruvian.design.A11y
import dev.vitruvian.design.AutoGrid
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Hit
import dev.vitruvian.design.Kbd
import dev.vitruvian.design.Label
import dev.vitruvian.design.ListItem
import dev.vitruvian.design.Meter
import dev.vitruvian.design.Plate
import dev.vitruvian.design.Rule
import dev.vitruvian.design.Space
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.Terminal
import dev.vitruvian.design.TerminalLine
import dev.vitruvian.design.TerminalTone
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VDialog
import dev.vitruvian.design.VIcon
import dev.vitruvian.design.VInput
import dev.vitruvian.design.VSwitch
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianIcons
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.remote.hid.HidAction
import dev.vitruvian.remote.hid.HidLinkState
import dev.vitruvian.remote.overlays.DictateButton
import dev.vitruvian.remote.shell.LocalDockShowsTrackpad
import dev.vitruvian.remote.state.Derive
import dev.vitruvian.remote.state.DialogKind
import dev.vitruvian.remote.state.InputTransportMode
import dev.vitruvian.remote.state.REMOTE_DESKTOP_ACTIONS
import dev.vitruvian.remote.state.REMOTE_PALETTE_KEYS
import dev.vitruvian.remote.state.REMOTE_WINDOW_ACTIONS
import dev.vitruvian.remote.state.RemoteSection
import dev.vitruvian.remote.state.RemoteState
import dev.vitruvian.remote.state.ResolvedInputTransport
import dev.vitruvian.remote.state.Slice3Policy
import dev.vitruvian.remote.state.TRACK_PERCENT
import dev.vitruvian.remote.trackpad.TrackpadHandlers
import dev.vitruvian.remote.trackpad.TrackpadTuning
import dev.vitruvian.remote.trackpad.trackpadGestures
import java.util.Locale
import kotlinx.coroutines.delay

/** `minmax(300dp, 1fr)` - the two-up boards. */
internal val TWO_UP_MIN = 300.dp

private val TRACKPAD_HEIGHT = 230.dp

/** The peek plate's ceiling: a still taller than this pushes the trackpad off the screen. */
private val PEEK_MAX_HEIGHT = 260.dp

// The width asked of `/v1/screen`, in pixels. The contract accepts 200-1600
// and defaults to 800; the floor here is higher than the contract's because a
// 200 px still of a 6K display is not a picture of anything.
private const val PEEK_DEFAULT_WIDTH = 800
private const val PEEK_MIN_WIDTH = 400
private const val PEEK_MAX_WIDTH = 1600

/** Width of the square nudge buttons: `Hit.h1`, so they are as tall as they are wide. */
private val NUDGE_SIZE = 44.dp

/**
 * Content padding for a nudge button.
 *
 * VButton defaults to `Space.s5` (21 dp) EACH SIDE, which at 44 dp wide leaves 2 dp for the label
 * -- so the glyph was ellipsised away and both buttons rendered as a single "…" dot. They looked
 * like disabled placeholders, and volume and brightness had shipped that way. A one-character label
 * needs the padding out of its way, not a wider button.
 */
private val NUDGE_PADDING = PaddingValues(horizontal = Space.s2)

private val METER_HEIGHT = 8.dp
private const val VOLUME_STEP = 6
private const val BRIGHTNESS_STEP = 10

/** The on-screen key palette uses `state.REMOTE_PALETTE_KEYS` for pure JVM testability. */

/**
 * Remote: the controls.
 *
 * Trackpad and keys, media, volume and brightness, an agent prompt, the macros, the clipboard, and
 * power - in that order, because that is roughly how often each is reached for.
 */
/** Light key/tap haptic shared by the trackpad, dock controls, key grids, media, and nudges. */
internal fun View.hapticTick() {
  performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
}

private fun RemoteState.remoteTargetLabel(): String =
    hostShortName.takeIf { !isUnpaired && it.isNotBlank() && it != "no host" } ?: "the Mac"

@OptIn(ExperimentalLayoutApi::class)
@Composable
public fun ColumnScope.RemoteScreen(state: RemoteState) {
  val colors = Vitruvian
  val view = LocalView.current
  val showMainTrackpad = Derive.showsMainTrackpad(LocalDockShowsTrackpad.current)
  val hostLabel = state.remoteTargetLabel()

  // Refresh Bluetooth readiness when entering Remote; permission is only requested when the user
  // taps the banner's button.
  LaunchedEffect(state) { state.onRemoteScreenVisited() }

  // How wide a capture to ask the Mac for: the plate's own width in pixels, so
  // a foldable's open panel gets a sharper still than a phone does and neither
  // pays for pixels it will not draw. Until the plate has measured itself
  // there is nothing to go on but the contract's default.
  var peekWidth by remember { mutableIntStateOf(PEEK_DEFAULT_WIDTH) }

  Box(modifier = Modifier.padding(start = Space.s4, end = Space.s4, top = Space.s5)) {
    AutoGrid(minItemWidth = TWO_UP_MIN, gap = Space.s4) {
      item {
        Column(verticalArrangement = Arrangement.spacedBy(Space.s3)) {
          Label("Trackpad")
          FlowRow(
              horizontalArrangement = Arrangement.spacedBy(Space.s2),
              verticalArrangement = Arrangement.spacedBy(Space.s2),
          ) {
            InputTransportMode.entries.forEach { mode ->
              val selected = state.inputTransportMode == mode
              VButton(
                  label = mode.label,
                  onClick = { state.updateInputTransportMode(mode) },
                  variant = if (selected) ButtonVariant.Primary else ButtonVariant.Ghost,
                  contentPadding = PaddingValues(horizontal = Space.s3, vertical = Space.s1),
              )
            }
          }
          when (state.resolvedInputTransport) {
            ResolvedInputTransport.Agent ->
                VText(
                    text =
                        if (state.hidLink == HidLinkState.Connected)
                            "Sending pointer & full Unicode keys via Mac Agent"
                        else "Bluetooth HID disconnected — using Mac Agent Tailscale/LAN fallback",
                    style = VitruvianType.listSub,
                    color = colors.accentText,
                )
            ResolvedInputTransport.Unavailable ->
                state.remoteBluetoothBanner?.let { banner ->
                  BluetoothStatusBanner(banner = banner, state = state)
                }
            ResolvedInputTransport.Hid -> Unit
          }
          if (state.inputFallbackError.isNotBlank()) {
            Plate {
              VText(
                  text = state.inputFallbackError,
                  style = VitruvianType.listSub,
                  color = colors.warn,
              )
            }
          }
          // Above the pad, because it is what you are pointing AT: a still of
          // the Mac over the surface that moves its cursor.
          if (state.peekOpen) {
            PeekPlate(state = state, onMeasured = { peekWidth = it })
          }
          if (showMainTrackpad) {
            Trackpad(state = state, modifier = Modifier.height(TRACKPAD_HEIGHT))
          }
          val fontScale = LocalConfiguration.current.fontScale
          // Two groups: pointer buttons then secondary toggles. At large font scales, column
          // counts adapt downward so multi-word labels wrap at word boundaries without clipping.
          BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
            val cols =
                Derive.adaptiveButtonColumns(
                    availableWidthDp = maxWidth.value,
                    fontScale = fontScale,
                    labels = listOf("Click", "Right"),
                    maxColumns = 2,
                    gapDp = Space.s3.value,
                    horizontalPaddingDp = Space.s3.value,
                    maxLines = 2,
                )
            AutoGrid(minItemWidth = 1.dp, gap = Space.s3, maxColumns = cols) {
              item {
                VButton(
                    label = "Click",
                    onClick = { if (state.click()) view.hapticTick() },
                    modifier = Modifier.fillMaxWidth(),
                    contentPadding = PaddingValues(horizontal = Space.s3),
                    maxLines = 2,
                )
              }
              item {
                VButton(
                    label = "Right",
                    onClick = { if (state.rightClick()) view.hapticTick() },
                    modifier = Modifier.fillMaxWidth(),
                    contentPadding = PaddingValues(horizontal = Space.s3),
                    maxLines = 2,
                )
              }
            }
          }
          BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
            val cols =
                Derive.adaptiveButtonColumns(
                    availableWidthDp = maxWidth.value,
                    fontScale = fontScale,
                    labels = listOf("Keys", "Trackpad settings", "View screen"),
                    maxColumns = 3,
                    gapDp = Space.s3.value,
                    horizontalPaddingDp = Space.s3.value,
                    maxLines = 2,
                )
            AutoGrid(minItemWidth = 1.dp, gap = Space.s3, maxColumns = cols) {
              item {
                VButton(
                    label = "Keys",
                    onClick = state::toggleKeyboard,
                    modifier = Modifier.fillMaxWidth(),
                    contentColor = if (state.keyboardOpen) colors.accentText else null,
                    contentPadding = PaddingValues(horizontal = Space.s3),
                    maxLines = 2,
                )
              }
              item {
                VButton(
                    label = "Trackpad settings",
                    onClick = state::toggleTuning,
                    modifier = Modifier.fillMaxWidth(),
                    contentColor = if (state.tuningOpen) colors.accentText else null,
                    contentPadding = PaddingValues(horizontal = Space.s3),
                    maxLines = 2,
                )
              }
              item {
                VButton(
                    label = "View screen",
                    // The width is decided when the plate has measured itself;
                    // before it has, the contract's own default is the honest
                    // guess.
                    onClick = { state.togglePeek(peekWidth) },
                    modifier = Modifier.fillMaxWidth(),
                    contentColor = if (state.peekOpen) colors.accentText else null,
                    contentPadding = PaddingValues(horizontal = Space.s3),
                    maxLines = 2,
                )
              }
            }
          }
          if (state.tuningOpen) {
            TuningPlate(state)
          }
          if (state.keyboardOpen) {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
              VInput(
                  value = state.typed,
                  onValueChange = state::updateTyped,
                  modifier = Modifier.weight(1f),
                  placeholder =
                      if (state.resolvedInputTransport == ResolvedInputTransport.Agent)
                          "Type any Unicode text on $hostLabel…"
                      else "Type on $hostLabel…",
              )
              VButton("Send", state::sendTyped, variant = ButtonVariant.Primary)
            }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(Space.s2),
                verticalArrangement = Arrangement.spacedBy(Space.s2),
            ) {
              REMOTE_PALETTE_KEYS.forEach { (glyph, description, action) ->
                Kbd(
                    text = glyph,
                    onClick = {
                      view.hapticTick()
                      state.sendMacChord(action)
                    },
                    contentDescription = description,
                )
              }
            }
          }
        }
      }
      item {
        Column(verticalArrangement = Arrangement.spacedBy(Space.s4)) {
          MediaPlate(state)
          DesktopPlate(state)
          WindowPlate(state)
          OutputPlate(state)
        }
      }
    }
  }

  // Everything below the two-up board folds away: it is reached for far less
  // often than the pad, and with all of it open the screen was three phones
  // tall. Open or closed is remembered per section.
  FoldingSection(state, RemoteSection.AGENT, "Mac helper") {
    Row(
        modifier = Modifier.padding(horizontal = Space.s4),
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      VInput(
          value = state.prompt,
          onValueChange = state::updatePrompt,
          modifier = Modifier.weight(1f),
          placeholder = "Ask Claude Code on $hostLabel…",
      )
      DictateButton(state) { spoken ->
        state.updatePrompt(
            listOf(state.prompt.trim(), spoken).filter { it.isNotBlank() }.joinToString(" "))
      }
      VButton(
          "Send",
          state::sendPrompt,
          variant = ButtonVariant.Primary,
          enabled = !state.actsNeedPairing,
      )
    }
  }

  FoldingSection(state, RemoteSection.COMMANDS, "Commands · allow-list") {
    val cmdState = state.agentCommands
    val fontScale = LocalConfiguration.current.fontScale
    Column(
        modifier = Modifier.padding(horizontal = Space.s4),
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      if (cmdState == null || cmdState.commands.isEmpty()) {
        VText(
            text =
                "No commands configured in ${cmdState?.configPath?.ifBlank { "~/.config/vitruvian-remote-agent/commands.json" } ?: "~/.config/vitruvian-remote-agent/commands.json"}.",
            style = VitruvianType.listSub,
            color = colors.textDim,
        )
        VButton("Refresh commands", state::refreshCommands, enabled = !state.actsNeedPairing)
      } else {
        BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
          val cols =
              Derive.adaptiveButtonColumns(
                  availableWidthDp = maxWidth.value,
                  fontScale = fontScale,
                  labels = cmdState.commands.map { it.name },
                  maxColumns = 2,
                  gapDp = Space.s3.value,
                  horizontalPaddingDp = Space.s3.value,
                  maxLines = 2,
              )
          AutoGrid(minItemWidth = 1.dp, gap = Space.s3, maxColumns = cols) {
            cmdState.commands.forEach { cmd ->
              item {
                val running = state.runningCommandId == cmd.id
                VButton(
                    label = if (running) "Running…" else cmd.name,
                    onClick = { state.runConfiguredCommand(cmd.id) },
                    modifier = Modifier.fillMaxWidth(),
                    enabled = !state.actsNeedPairing && state.runningCommandId == null,
                    maxLines = 2,
                )
              }
            }
          }
        }
        state.lastCommandResult?.let { res ->
          Terminal(
              lines =
                  buildList {
                    add(
                        TerminalLine(
                            "$",
                            "${res.name.ifBlank { res.id }} -> exit ${res.exitCode} (${res.durationMs}ms)",
                            if (res.exitCode == 0) TerminalTone.Ok else TerminalTone.Err,
                        ))
                    res.stdout
                        .lineSequence()
                        .filter { it.isNotBlank() }
                        .take(4)
                        .forEach { line -> add(TerminalLine(" ", line, TerminalTone.Dim)) }
                    res.stderr
                        .lineSequence()
                        .filter { it.isNotBlank() }
                        .take(3)
                        .forEach { line -> add(TerminalLine("!", line, TerminalTone.Err)) }
                  },
              fontSize = 12.sp,
          )
        }
      }
    }
  }

  FoldingSection(state, RemoteSection.KDE_LAN, "KDE Connect LAN (opt-in)") {
    val kde = state.kdePeersState
    Column(
        modifier = Modifier.padding(horizontal = Space.s4),
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      if (kde == null || !kde.enabled) {
        VText(
            text =
                kde?.reason?.ifBlank { "Opt-in via VITRUVIAN_REMOTE_KDECONNECT_LAN=1 on Mac" }
                    ?: "Opt-in via VITRUVIAN_REMOTE_KDECONNECT_LAN=1 on Mac",
            style = VitruvianType.listSub,
            color = colors.textDim,
        )
        VButton("Refresh peers", state::refreshKdePeers, enabled = !state.actsNeedPairing)
      } else if (kde.peers.isEmpty()) {
        VText(
            text =
                "Listening on UDP/TCP 1716 (${kde.localDeviceName}). No LAN peers discovered yet.",
            style = VitruvianType.listSub,
            color = colors.textDim,
        )
        VButton("Refresh peers", state::refreshKdePeers, enabled = !state.actsNeedPairing)
      } else {
        Plate {
          Column {
            kde.peers.forEachIndexed { idx, peer ->
              if (idx > 0) Rule()
              val subtitle = buildString {
                append("${peer.type} · ${peer.address}:${peer.tcpPort} · ${peer.state}")
                if (peer.verificationKey.isNotBlank()) {
                  append("\nKey: ${peer.verificationKey}")
                }
              }
              ListItem(
                  title = peer.name,
                  subtitle = subtitle,
                  status = if (peer.trusted) StatusTone.Ok else StatusTone.Neutral,
                  contentPadding = PaddingValues(vertical = Space.s2),
              ) {
                val busy = state.kdePairPendingId == peer.deviceId
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.s2)) {
                  when (peer.state) {
                    "paired" ->
                        VButton(
                            "Unpair",
                            { state.kdePairAction(peer.deviceId, "unpair") },
                            enabled = !busy && !state.actsNeedPairing,
                        )
                    "requested_by_peer" -> {
                      VButton(
                          "Accept",
                          { state.kdePairAction(peer.deviceId, "accept") },
                          variant = ButtonVariant.Primary,
                          enabled = !busy && !state.actsNeedPairing,
                      )
                      VButton(
                          "Reject",
                          { state.kdePairAction(peer.deviceId, "reject") },
                          enabled = !busy && !state.actsNeedPairing,
                      )
                    }
                    "requested_by_us" ->
                        VButton(
                            "Cancel",
                            { state.kdePairAction(peer.deviceId, "reject") },
                            enabled = !busy && !state.actsNeedPairing,
                        )
                    else ->
                        VButton(
                            "Pair",
                            { state.kdePairAction(peer.deviceId, "request") },
                            variant = ButtonVariant.Primary,
                            enabled = !busy && !state.actsNeedPairing,
                        )
                  }
                }
              }
            }
          }
        }
      }
    }
  }

  FoldingSection(state, RemoteSection.MACROS, "Macros · scripts") {
    if (state.macros.isEmpty()) {
      Box(modifier = Modifier.padding(horizontal = Space.s4)) {
        VButton(
            label = "+ New macro",
            onClick = state::openMacroEditor,
            modifier = Modifier.fillMaxWidth(),
            dashed = true,
            contentColor = Vitruvian.textDim,
        )
      }
    } else {
      state.macros.forEach { macro ->
        ListItem(
            title = macro.label,
            subtitle = macro.command,
            status = StatusTone.Ok,
        ) {
          VButton("Run", { state.runMacro(macro) }, enabled = !state.actsNeedPairing)
        }
      }
    }
  }

  FoldingSection(state, RemoteSection.CLIPBOARD, "Clipboard") {
    Column(verticalArrangement = Arrangement.spacedBy(Space.s3)) {
      Row(
          modifier = Modifier.padding(horizontal = Space.s4),
          horizontalArrangement = Arrangement.spacedBy(Space.s3),
          verticalAlignment = Alignment.CenterVertically,
      ) {
        Terminal(
            lines =
                listOf(
                    TerminalLine(
                        " ",
                        state.clipboard.ifBlank { "No clipboard fetched yet" },
                        TerminalTone.Dim,
                    )),
            modifier = Modifier.weight(1f),
            fontSize = 12.sp,
        )
        VButton("Push", state::pushClipboard)
        VButton("Pull", state::pullClipboard)
      }
      Box(modifier = Modifier.padding(horizontal = Space.s4)) {
        VSwitch(
            checked = state.clipboardSyncEnabled,
            onCheckedChange = state::updateClipboardSyncEnabled,
            label = "Auto-sync when open",
        )
      }
    }
  }

  FoldingSection(state, RemoteSection.POWER, "Power") {
    val fontScale = LocalConfiguration.current.fontScale
    BoxWithConstraints(modifier = Modifier.fillMaxWidth().padding(horizontal = Space.s4)) {
      val cols =
          Derive.adaptiveButtonColumns(
              availableWidthDp = maxWidth.value,
              fontScale = fontScale,
              labels = listOf("Ping Mac", "Ring Mac", "Lock", "Sleep", "Restart"),
              maxColumns = 3,
              gapDp = Space.s3.value,
              horizontalPaddingDp = Space.s3.value,
              maxLines = 2,
          )
      AutoGrid(minItemWidth = 1.dp, gap = Space.s3, maxColumns = cols) {
        item {
          VButton(
              label = "Ping Mac",
              onClick = state::pingMac,
              modifier = Modifier.fillMaxWidth(),
              contentPadding = PaddingValues(horizontal = Space.s3),
              maxLines = 2,
          )
        }
        item {
          VButton(
              label = "Ring Mac",
              onClick = state::findMac,
              modifier = Modifier.fillMaxWidth(),
              contentPadding = PaddingValues(horizontal = Space.s3),
              maxLines = 2,
          )
        }
        item {
          VButton(
              label = "Lock",
              onClick = state::lock,
              modifier = Modifier.fillMaxWidth(),
              contentPadding = PaddingValues(horizontal = Space.s3),
              maxLines = 2,
          )
        }
        item {
          VButton(
              label = "Sleep",
              onClick = { state.openDialog(DialogKind.Sleep) },
              modifier = Modifier.fillMaxWidth(),
              contentPadding = PaddingValues(horizontal = Space.s3),
              maxLines = 2,
          )
        }
        item {
          VButton(
              label = "Restart",
              onClick = { state.openDialog(DialogKind.Restart) },
              modifier = Modifier.fillMaxWidth(),
              variant = ButtonVariant.Danger,
              contentPadding = PaddingValues(horizontal = Space.s3),
              maxLines = 2,
          )
        }
      }
    }
  }
}

/**
 * A section header that opens and closes what is under it.
 *
 * The whole row is the target, at least [Hit.h1] tall, and it says which way it is set both with
 * the chevron and to TalkBack -- a header that folds content away without saying so reads as
 * content that has gone missing.
 */
@Composable
private fun FoldHeader(
    title: String,
    open: Boolean,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
) {
  Row(
      modifier =
          modifier
              .fillMaxWidth()
              .defaultMinSize(minHeight = Hit.h1)
              .clickable(
                  role = Role.Button,
                  onClickLabel = if (open) "Collapse" else "Expand",
                  onClick = onToggle,
              )
              .semantics { stateDescription = if (open) "Expanded" else "Collapsed" },
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.spacedBy(Space.s3),
  ) {
    Label(text = title, modifier = Modifier.weight(1f))
    VIcon(
        path = if (open) VitruvianIcons.CHEVRON_DOWN else VitruvianIcons.CHEVRON_RIGHT,
        iconSize = 16.dp,
        color = Vitruvian.textDim,
    )
  }
}

@Composable
private fun BluetoothStatusBanner(banner: Derive.BluetoothBannerSpec, state: RemoteState) {
  Column(verticalArrangement = Arrangement.spacedBy(Space.s2)) {
    banner.rationale?.let { rationale ->
      VText(
          text = rationale,
          style = VitruvianType.listSub,
          color = Vitruvian.textDim,
      )
    }
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
        verticalAlignment = Alignment.CenterVertically,
    ) {
      Column(
          modifier = Modifier.weight(1f),
          verticalArrangement = Arrangement.spacedBy(Space.s1),
      ) {
        VText(
            text = banner.message,
            style = VitruvianType.listSub,
            color = Vitruvian.warn,
        )
        banner.steps.forEach { stepText ->
          VText(
              text = stepText,
              style = VitruvianType.listSub,
              color = Vitruvian.textDim,
          )
        }
      }
      val action = banner.action
      val actionLabel = banner.actionLabel
      if (action != null && actionLabel != null) {
        VButton(
            label = actionLabel,
            maxLines = 2,
            onClick = { state.performBluetoothBannerAction(action) },
        )
      }
    }
  }
}

/** A full-width section under the board, with a [FoldHeader] in the section padding. */
@Composable
private fun FoldingSection(
    state: RemoteState,
    id: String,
    title: String,
    content: @Composable () -> Unit,
) {
  val open = state.isRemoteSectionOpen(id)
  FoldHeader(
      title = title,
      open = open,
      onToggle = { state.toggleRemoteSection(id) },
      modifier = Modifier.padding(start = Space.s4, end = Space.s4, top = Space.s4),
  )
  if (open) {
    Column(modifier = Modifier.padding(bottom = Space.s3)) { content() }
  }
}

/** A plate in the board's second column whose body folds under its header. */
@Composable
private fun FoldingPlate(
    state: RemoteState,
    id: String,
    title: String,
    content: @Composable ColumnScope.() -> Unit,
) {
  val open = state.isRemoteSectionOpen(id)
  Plate(modifier = Modifier.fillMaxWidth()) {
    Column(
        modifier = Modifier.padding(horizontal = Space.s4, vertical = Space.s2),
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      FoldHeader(title = title, open = open, onToggle = { state.toggleRemoteSection(id) })
      if (open) {
        content()
        // The header's own padding is above; this matches it underneath.
        Box(modifier = Modifier.height(Space.s1))
      }
    }
  }
}

/**
 * A still of the Mac's screen, on demand.
 *
 * Never on a timer. Every picture here is one tap and one `screencapture` on the Mac, which is the
 * difference between a remote that can look and one that is watching.
 *
 * The reason path is the one most people will meet first: without Screen Recording granted to the
 * agent binary macOS refuses, and the agent's 503 carries the exact route through System Settings.
 * That sentence is printed verbatim -- paraphrasing it would cost the only actionable thing in it.
 */
@Composable
private fun PeekPlate(state: RemoteState, onMeasured: (Int) -> Unit) {
  val colors = Vitruvian
  val bytes = state.peekImage
  val bitmap =
      remember(bytes) {
        bytes?.let { runCatching { BitmapFactory.decodeByteArray(it, 0, it.size) }.getOrNull() }
      }
  // Kept here as well as reported upward: Refresh needs the width this plate
  // actually is, and the Peek button above needs it before the plate exists.
  var width by remember { mutableIntStateOf(PEEK_DEFAULT_WIDTH) }
  Plate(modifier = Modifier.fillMaxWidth()) {
    Column(
        modifier =
            Modifier.padding(Space.s4).fillMaxWidth().onSizeChanged { size ->
              if (size.width > 0) {
                width = size.width.coerceIn(PEEK_MIN_WIDTH, PEEK_MAX_WIDTH)
                onMeasured(width)
              }
            },
        verticalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      val hostLabel = state.remoteTargetLabel()
      val region = state.peekRegion
      Label(
          if (region.isFull) "Screen · $hostLabel"
          else
              "Screen · $hostLabel · " +
                  String.format(Locale.ROOT, "%.1f", region.zoom) +
                  "× · double-tap to reset")
      when {
        bitmap != null ->
            ZoomableStill(
                bitmap = bitmap,
                onZoom = { scale, offset, size ->
                  state.zoomPeek(
                      Derive.zoomedRegion(
                          region, scale, offset.x, offset.y, size.width, size.height),
                      width)
                },
                onReset = { state.resetPeekZoom(width) },
            )
        state.peekReason.isNotBlank() ->
            VText(
                text = state.peekReason,
                style = VitruvianType.listSub,
                color = colors.warn,
            )
        // Neither a picture nor a reason yet: the capture is in flight.
        else ->
            VText(
                text = if (state.peekLoading) "capturing…" else "no capture yet",
                style = VitruvianType.listSub,
                color = colors.textDim,
            )
      }
      // Said while a picture is on screen too: without it a second tap on
      // Refresh looks like it did nothing at all.
      if (state.peekLoading && bitmap != null) {
        VText(text = "capturing…", style = VitruvianType.listSub, color = colors.textDim)
      }
      Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
        VButton(
            label = "Refresh",
            onClick = { state.capturePeek(width) },
            modifier = Modifier.weight(1f),
            enabled = !state.peekLoading,
        )
        VButton("Close", state::closePeek, modifier = Modifier.weight(1f))
      }
    }
  }
}

/**
 * The peek picture, with a pinch on it.
 *
 * The finger's zoom and pan are applied to the picture on the spot, so the plate feels like any
 * photo. Then, once the fingers have been still for [PEEK_SETTLE_MS], the window they left visible
 * is sent to the Mac as a region and the picture is replaced by a fresh capture of just that part
 * at native detail -- the whole desktop at phone width is a smear on an 8K display, a corner of it
 * is not. The local transform resets when the new picture lands, because the new picture IS the
 * transform. Double-tap goes back to the whole display.
 *
 * The Image sizes itself to the bitmap's aspect, so the view's size is the picture's size and the
 * region keeps the display's aspect through every pinch.
 */
@Composable
private fun ZoomableStill(
    bitmap: android.graphics.Bitmap,
    onZoom: (scale: Float, offset: Offset, size: IntSize) -> Boolean,
    onReset: () -> Boolean,
) {
  var scale by remember { mutableFloatStateOf(1f) }
  var offset by remember { mutableStateOf(Offset.Zero) }
  var size by remember { mutableStateOf(IntSize.Zero) }
  // A new picture is the settled state of the last pinch: start flat again.
  LaunchedEffect(bitmap) {
    scale = 1f
    offset = Offset.Zero
  }
  // Settle: the effect restarts on every movement, so it only fires once the
  // fingers have stopped -- and never for a pinch that undid itself.
  // If the pinch asks for nothing new -- a shrink past 1x on the whole
  // display, a wobble that landed where it started -- no picture is coming
  // to reset the transform, so it is reset here, or the still stays stuck
  // at whatever size the fingers left it.
  LaunchedEffect(scale, offset) {
    if (scale != 1f || offset != Offset.Zero) {
      delay(PEEK_SETTLE_MS)
      if (!onZoom(scale, offset, size)) {
        scale = 1f
        offset = Offset.Zero
      }
    }
  }
  // The box is the picture's shape, so the picture fills it edge to edge:
  // the region maths reads the view's size as the picture's size, and a
  // letterboxed picture would put every pinch a margin's width off.
  val aspect = bitmap.width.toFloat() / bitmap.height.toFloat().coerceAtLeast(1f)
  Box(
      modifier =
          Modifier.fillMaxWidth()
              .aspectRatio(aspect)
              .heightIn(max = PEEK_MAX_HEIGHT)
              .clipToBounds()
              .onSizeChanged { size = it }
              .pointerInput(Unit) {
                detectTransformGestures { centroid, pan, zoom, _ ->
                  // Scale about the fingers, not the corner: the point under
                  // them stays under them.
                  offset = (offset - centroid) * zoom + centroid + pan
                  scale *= zoom
                }
              }
              .pointerInput(Unit) {
                detectTapGestures(
                    onDoubleTap = {
                      if (!onReset()) {
                        scale = 1f
                        offset = Offset.Zero
                      }
                    })
              },
  ) {
    Image(
        bitmap = bitmap.asImageBitmap(),
        // The Mac's screen, not a decoration. Its own words would be an
        // invention; what it is is all this can honestly say.
        contentDescription = "A still of the Mac's screen",
        modifier =
            Modifier.fillMaxSize().graphicsLayer {
              scaleX = scale
              scaleY = scale
              translationX = offset.x
              translationY = offset.y
              transformOrigin = TransformOrigin(0f, 0f)
            },
        contentScale = ContentScale.FillBounds,
    )
  }
}

/** How long the fingers must be still before a pinch becomes a capture on the Mac. */
private const val PEEK_SETTLE_MS = 300L

/**
 * The trackpad surface.
 *
 * Shared with the tabletop dock, which is why the caption prefix is a parameter: in the dock the
 * same field is labelled `Trackpad · …` because it has no section header above it.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
public fun Trackpad(
    state: RemoteState,
    modifier: Modifier = Modifier,
    captionPrefix: String = "",
) {
  val colors = Vitruvian
  val view = LocalView.current
  fun tick() = view.hapticTick()
  // Remembered, NOT allocated inline: `trackpadGestures` cannot key its pointer
  // loop on this object (see its docs), and a fresh instance every recomposition
  // would be a new identity for anything that later did. One instance for the
  // life of the surface, forwarding to the same state, is what the gesture loop
  // expects.
  val handlers =
      remember(state, view) {
        object : TrackpadHandlers {
          override fun onMove(dx: Float, dy: Float) = state.movePointerBy(dx, dy)

          override fun onTap() {
            if (state.click()) tick()
          }

          override fun onRightClick() {
            if (state.rightClick()) tick()
          }

          override fun onDragBegin() {
            // Heavier than a tap: arming a drag is a mode change and
            // should feel different from a click.
            if (state.beginDrag()) {
              view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            }
          }

          override fun onDragMove(dx: Float, dy: Float) = state.dragBy(dx, dy)

          override fun onDragEnd(): Unit = state.endDrag()

          // No haptic. entangle does not buzz on scroll and they are
          // right: a tick per notch during a long scroll is constant
          // vibration, not feedback.
          override fun onScroll(dy: Float) {
            state.scrollByDelta(dy)
          }

          override fun onSpaceSwipe(right: Boolean) {
            tick()
            state.sendMacChord(if (right) HidAction.SpaceRight else HidAction.SpaceLeft)
          }

          override fun onMissionControl() {
            tick()
            state.sendMacChord(HidAction.MissionControl)
          }
        }
      }

  Plate(
      modifier =
          modifier
              .fillMaxWidth()
              .heightIn(min = TRACKPAD_HEIGHT)
              .clipToBounds()
              .semantics { contentDescription = A11y.TRACKPAD_DESCRIPTION }
              .trackpadGestures(handlers, dragHoldMillis = state.tuning.dragHoldMillis),
      marks = true,
      gridField = true,
  ) {
    Label(
        text = captionPrefix + state.pointerLabel,
        modifier =
            Modifier.align(Alignment.BottomStart)
                .padding(start = Space.s4, bottom = Space.s3)
                .clearAndSetSemantics {},
        style = VitruvianType.tabLabel,
    )
  }
}

/**
 * Trackpad feel.
 *
 * Lives directly under the pad, not on a settings screen, because it is tuned by feel: you change a
 * number, put your thumb back on the pad, and decide. Anything that made you navigate away and back
 * would not get used, which is how these values stayed guesses for as long as they did.
 *
 * Shows the raw milliseconds for the hold and percentages for the speeds. Percent because "a bit
 * faster than before" is the actual question; milliseconds because a hold time is a duration you
 * can count, and rendering it as a percentage would hide the only number that means anything.
 */
@Composable
private fun TuningPlate(state: RemoteState) {
  val tuning = state.tuning
  Plate(modifier = Modifier.fillMaxWidth()) {
    Column(
        modifier = Modifier.padding(Space.s4),
        verticalArrangement = Arrangement.spacedBy(Space.s4),
    ) {
      TuneRow(
          label = "Pointer speed",
          value = "${tuning.pointerPercent}%",
          fraction = percentFraction(tuning.pointerPercent),
          onDown = { state.nudgePointerSpeed(-1) },
          onUp = { state.nudgePointerSpeed(1) },
      )
      TuneRow(
          label = "Scroll speed",
          value = "${tuning.scrollPercent}%",
          fraction = percentFraction(tuning.scrollPercent),
          onDown = { state.nudgeScrollSpeed(-1) },
          onUp = { state.nudgeScrollSpeed(1) },
      )
      TuneRow(
          label = "Hold to drag",
          value = "${tuning.dragHoldMillis} ms",
          fraction = holdFraction(tuning.dragHoldMillis),
          onDown = { state.nudgeDragHold(-1) },
          onUp = { state.nudgeDragHold(1) },
      )
      VButton("Reset to defaults", state::resetTuning, modifier = Modifier.fillMaxWidth())
    }
  }
}

/** Position within the settable range, NOT the value itself - 100% is not 100% of the bar. */
private fun percentFraction(percent: Int): Float =
    (percent - TrackpadTuning.MIN_PERCENT).toFloat() /
        (TrackpadTuning.MAX_PERCENT - TrackpadTuning.MIN_PERCENT)

private fun holdFraction(millis: Int): Float =
    (millis - TrackpadTuning.MIN_DRAG_HOLD_MILLIS).toFloat() /
        (TrackpadTuning.MAX_DRAG_HOLD_MILLIS - TrackpadTuning.MIN_DRAG_HOLD_MILLIS)

/**
 * One tunable, as label, value, bar and a pair of nudges.
 *
 * Same shape as [NudgeRow] but takes a formatted value and an explicit bar fraction: volume and
 * brightness are percentages that ARE their own fraction, and these are not - a 400% pointer would
 * otherwise overflow the meter.
 */
@Composable
private fun TuneRow(
    label: String,
    value: String,
    fraction: Float,
    onDown: () -> Unit,
    onUp: () -> Unit,
) {
  Column(verticalArrangement = Arrangement.spacedBy(Space.s3)) {
    Row(modifier = Modifier.fillMaxWidth()) {
      Label(text = label, modifier = Modifier.weight(1f))
      VText(text = value, style = VitruvianType.listSub, color = Vitruvian.textDim)
    }
    Row(
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
        verticalAlignment = Alignment.CenterVertically,
    ) {
      VButton(
          label = "−",
          onClick = onDown,
          modifier = Modifier.width(NUDGE_SIZE),
          contentPadding = NUDGE_PADDING,
          contentDescription = "$label down",
      )
      Meter(fraction = fraction, modifier = Modifier.weight(1f), height = METER_HEIGHT)
      VButton(
          label = "+",
          onClick = onUp,
          modifier = Modifier.width(NUDGE_SIZE),
          contentPadding = NUDGE_PADDING,
          contentDescription = "$label up",
      )
    }
  }
}

/**
 * Desktop and Spaces.
 *
 * Everything here is a documented macOS keyboard shortcut sent over HID, so it works with no
 * software on the Mac.
 *
 * An even grid rather than a flow: wrapped, six buttons of different widths made ragged rows and
 * "Capture…" was cut short. [DESKTOP_CELL_MIN] gives two to a row on a folded phone -- wide enough
 * for "MISSION CONTROL" on one line -- and more where there is room.
 */
@Composable
private fun DesktopPlate(state: RemoteState) {
  FoldingPlate(state, RemoteSection.DESKTOP, "Desktop · Spaces") {
    val labels = listOf("Space ←", "Space →") + REMOTE_DESKTOP_ACTIONS.map { it.first }
    val fontScale = LocalConfiguration.current.fontScale
    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
      val baselineCols =
          ((maxWidth + Space.s2) / (DESKTOP_CELL_MIN + Space.s2)).toInt().coerceAtLeast(1)
      val cols =
          Derive.adaptiveButtonColumns(
              availableWidthDp = maxWidth.value,
              fontScale = fontScale,
              labels = labels,
              maxColumns = baselineCols,
              gapDp = Space.s2.value,
              horizontalPaddingDp = Space.s2.value,
              maxLines = 2,
          )
      AutoGrid(minItemWidth = DESKTOP_CELL_MIN, gap = Space.s2, maxColumns = cols) {
        item { GridKey("Space ←") { state.sendMacChord(HidAction.SpaceLeft) } }
        item { GridKey("Space →") { state.sendMacChord(HidAction.SpaceRight) } }
        REMOTE_DESKTOP_ACTIONS.forEach { (label, action) ->
          item { GridKey(label) { state.sendMacChord(action) } }
        }
      }
    }
  }
}

/** Window control, the same even grid; the labels are shorter, so three fit folded. */
@Composable
private fun WindowPlate(state: RemoteState) {
  FoldingPlate(state, RemoteSection.WINDOW, "Window") {
    val labels = REMOTE_WINDOW_ACTIONS.map { it.first }
    val fontScale = LocalConfiguration.current.fontScale
    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
      val baselineCols =
          ((maxWidth + Space.s2) / (WINDOW_CELL_MIN + Space.s2)).toInt().coerceAtLeast(1)
      val cols =
          Derive.adaptiveButtonColumns(
              availableWidthDp = maxWidth.value,
              fontScale = fontScale,
              labels = labels,
              maxColumns = baselineCols,
              gapDp = Space.s2.value,
              horizontalPaddingDp = Space.s2.value,
              maxLines = 2,
          )
      AutoGrid(minItemWidth = WINDOW_CELL_MIN, gap = Space.s2, maxColumns = cols) {
        REMOTE_WINDOW_ACTIONS.forEach { (label, action) ->
          item { GridKey(label) { state.sendMacChord(action) } }
        }
      }
    }
  }
}

/**
 * One cell of a key grid: full cell width, padding small enough that the label fits, and haptic
 * tick.
 */
@Composable
private fun GridKey(label: String, onClick: () -> Unit) {
  val view = LocalView.current
  VButton(
      label = label,
      onClick = {
        view.hapticTick()
        onClick()
      },
      modifier = Modifier.fillMaxWidth(),
      contentPadding = GRID_KEY_PADDING,
      maxLines = 2,
  )
}

/** Two cells across a folded phone's plate (about 330 dp inside it), three from about 480 dp. */
private val DESKTOP_CELL_MIN = 150.dp

/** Three cells across a folded plate: the longest label is ten characters. */
private val WINDOW_CELL_MIN = 95.dp

/** VButton's default is 21 dp a side, which is most of a 110 dp cell. */
private val GRID_KEY_PADDING = PaddingValues(horizontal = Space.s2)

/**
 * Media keys, and what is playing when anything can say.
 *
 * Live, nothing can: macOS has no public now-playing API a shell can read. The plate used to say so
 * in a title row ("Now playing · n/a") above a highlighted PAUSE, which claimed to know the player
 * was playing. Live it is now three plain keys -- they are HID media keys and work whatever is
 * playing -- and the middle one is a toggle that does not pretend to know which way it will go. The
 * simulated screen keeps its track, because there the state is the mock's own.
 */
@Composable
private fun MediaTrackSummary(state: RemoteState) {
  val colors = Vitruvian
  val artworkBitmap =
      remember(state.mediaArtworkBase64) {
        val b64 = state.mediaArtworkBase64 ?: return@remember null
        runCatching {
              val bytes = Base64.decode(b64, Base64.DEFAULT)
              BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            }
            .getOrNull()
      }
  Row(
      modifier = Modifier.fillMaxWidth(),
      horizontalArrangement = Arrangement.spacedBy(Space.s3),
      verticalAlignment = Alignment.CenterVertically,
  ) {
    if (artworkBitmap != null) {
      Image(
          bitmap = artworkBitmap,
          contentDescription = "Album artwork for ${state.mediaTitle}",
          contentScale = ContentScale.Crop,
          modifier = Modifier.width(Space.s7).height(Space.s7).clip(RoundedCornerShape(Space.s2)),
      )
    }
    Column(
        modifier = Modifier.weight(1f),
        verticalArrangement = Arrangement.spacedBy(Space.s2),
    ) {
      VText(
          text = state.mediaTitle,
          style = VitruvianType.barTitle,
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
      )
      VText(
          text = state.mediaSub,
          style = VitruvianType.listSub,
          color = colors.textDim,
          maxLines = 2,
          overflow = TextOverflow.Ellipsis,
      )
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MediaPlate(state: RemoteState) {
  val activePlayer = state.activeMediaPlayer
  val players = state.agentMedia?.players.orEmpty()
  val fallbackHeading = if (state.isDemoMode) "Media · Music" else "Media keys"
  val heading =
      if (!state.isDemoMode && activePlayer != null) "Media · ${activePlayer.name}"
      else fallbackHeading
  FoldingPlate(state, RemoteSection.MEDIA, heading) {
    if (!state.isDemoMode && players.size > 1) {
      FlowRow(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(Space.s2),
          verticalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        players.forEach { p ->
          val selected = activePlayer?.id == p.id
          VButton(
              label = p.name,
              onClick = { state.selectMediaPlayer(p.id) },
              variant = if (selected) ButtonVariant.Primary else ButtonVariant.Secondary,
              contentPadding = PaddingValues(horizontal = Space.s3),
          )
        }
      }
    }
    if (state.isDemoMode) {
      MediaTrackSummary(state)
      Meter(fraction = TRACK_PERCENT / 100f)
    } else if (state.agentMedia != null) {
      MediaTrackSummary(state)
      val progress = state.mediaProgress
      if (progress != null) {
        var meterWidthPx by remember { mutableIntStateOf(1) }
        val seekable = activePlayer?.canSeek == true
        Meter(
            fraction = progress,
            modifier =
                Modifier.fillMaxWidth()
                    .onSizeChanged { meterWidthPx = it.width.coerceAtLeast(1) }
                    .then(
                        if (seekable) {
                          Modifier.pointerInput(activePlayer.id) {
                            detectTapGestures { offset ->
                              val frac = (offset.x / meterWidthPx.toFloat()).coerceIn(0f, 1f)
                              state.seekMediaFraction(frac)
                            }
                          }
                        } else {
                          Modifier
                        }),
        )
      }
    }
    MediaTransportRow(state = state)
    FlowRow(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(Space.s2),
        verticalArrangement = Arrangement.spacedBy(Space.s2),
    ) {
      if (!state.isDemoMode && activePlayer != null) {
        if (activePlayer.canSeek) {
          VButton(
              label = "−15s",
              onClick = { state.seekRelativeMedia(-15_000L) },
              contentPadding = PaddingValues(horizontal = Space.s3),
          )
        }
        VButton(
            label = "Stop",
            onClick = { state.mediaAction("stop") },
            contentPadding = PaddingValues(horizontal = Space.s3),
        )
        if (activePlayer.canSeek) {
          VButton(
              label = "+15s",
              onClick = { state.seekRelativeMedia(15_000L) },
              contentPadding = PaddingValues(horizontal = Space.s3),
          )
        }
      }
      VButton(
          label = "Presenter",
          onClick = state::openPresenter,
          contentPadding = PaddingValues(horizontal = Space.s3),
      )
    }
  }
}

/** Shared transport key row (`Previous`, `Play/Pause` or `Play`/`Pause`, `Next`) with haptics. */
@Composable
internal fun MediaTransportRow(state: RemoteState, modifier: Modifier = Modifier) {
  val view = LocalView.current
  val spacing = if (modifier == Modifier) Space.s3 else Space.s2
  val showExplicitPlayPause = state.isDemoMode || state.activeMediaPlayer != null
  Row(modifier = modifier, horizontalArrangement = Arrangement.spacedBy(spacing)) {
    VButton(
        label = "",
        icon = VitruvianIcons.PREVIOUS,
        onClick = {
          view.hapticTick()
          state.previousTrack()
        },
        modifier = Modifier.weight(1f),
        contentPadding = GRID_KEY_PADDING,
        contentDescription = "Previous track",
    )
    if (!showExplicitPlayPause) {
      VButton(
          label = "",
          icon = VitruvianIcons.PLAY_PAUSE,
          onClick = {
            view.hapticTick()
            state.togglePlay()
          },
          modifier = Modifier.weight(1f),
          contentPadding = GRID_KEY_PADDING,
          contentDescription = "Play or pause",
      )
    } else {
      VButton(
          label = "",
          icon = if (state.isMediaPlaying) VitruvianIcons.PAUSE else VitruvianIcons.PLAY,
          onClick = {
            view.hapticTick()
            state.togglePlay()
          },
          modifier = Modifier.weight(1f),
          variant = ButtonVariant.Primary,
          contentPadding = GRID_KEY_PADDING,
          contentDescription = if (state.isMediaPlaying) "Pause" else "Play",
      )
    }
    VButton(
        label = "",
        icon = VitruvianIcons.NEXT,
        onClick = {
          view.hapticTick()
          state.nextTrack()
        },
        modifier = Modifier.weight(1f),
        contentPadding = GRID_KEY_PADDING,
        contentDescription = "Next track",
    )
  }
}

/** Volume, output device selector, brightness, display mirror, and Keep Mac Awake. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OutputPlate(state: RemoteState) {
  val colors = Vitruvian
  val audio = state.agentAudio
  val devices = audio?.devices.orEmpty()
  val defaultDevice = devices.firstOrNull { it.isDefault }
  FoldingPlate(state, RemoteSection.OUTPUT, "Volume · brightness · display") {
    Column(verticalArrangement = Arrangement.spacedBy(Space.s4)) {
      NudgeRow(
          label = "Volume",
          value = state.volumeValue,
          fraction = state.volumeFraction,
          downDescription = "Volume down",
          upDescription = "Volume up",
          onDown = { state.nudgeVolume(-VOLUME_STEP) },
          onUp = { state.nudgeVolume(VOLUME_STEP) },
      )
      if (!state.isDemoMode && state.paired) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(Space.s2),
            verticalArrangement = Arrangement.spacedBy(Space.s2),
        ) {
          VButton(
              label = if (audio?.muted == true) "Unmute" else "Mute",
              onClick = state::toggleMacMute,
              variant =
                  if (audio?.muted == true) ButtonVariant.Primary else ButtonVariant.Secondary,
              contentPadding = PaddingValues(horizontal = Space.s3),
          )
          if (devices.isNotEmpty()) {
            VButton(
                label = "Output · ${defaultDevice?.name ?: "Select"}",
                onClick = { state.updateAudioDevicePickerOpen(true) },
                contentPadding = PaddingValues(horizontal = Space.s3),
            )
          }
        }
      }
      NudgeRow(
          label = "Brightness",
          value = state.brightnessValue,
          fraction = state.brightnessFraction,
          downDescription = "Brightness down",
          upDescription = "Brightness up",
          onDown = { state.nudgeBrightness(-BRIGHTNESS_STEP) },
          onUp = { state.nudgeBrightness(BRIGHTNESS_STEP) },
      )
      VSwitch(
          checked = state.mirror,
          onCheckedChange = { state.toggleMirror() },
          label = "Mirror to Studio Display",
      )
      if (state.isDemoMode || state.paired) {
        val inhibit = state.agentInhibit
        VSwitch(
            checked = inhibit?.active == true,
            onCheckedChange = { state.toggleKeepAwake() },
            enabled = !state.inhibitPending,
            label = "Keep Mac awake",
        )
        if (inhibit?.active == true) {
          val reasonText = inhibit.reasons.joinToString(", ").ifBlank { "active" }
          val expiryText = inhibit.expiresAt?.let { " · until $it" }.orEmpty()
          VText(
              text = "Awake ($reasonText$expiryText)",
              style = VitruvianType.listSub,
              color = colors.textDim,
          )
        }
      }
    }
  }
  if (state.audioDevicePickerOpen) {
    AudioDevicePickerDialog(state)
  }
  if (state.presenterOpen) {
    PresenterDialog(state)
  }
}

@Composable
private fun AudioDevicePickerDialog(state: RemoteState) {
  val colors = Vitruvian
  val devices = state.agentAudio?.devices.orEmpty()
  VDialog(
      onDismissRequest = { state.updateAudioDevicePickerOpen(false) },
      kicker = "Mac audio",
      kickerColor = colors.accent,
      title = "Output device",
      body = "Choose which audio output device your Mac routes sound to.",
  ) {
    Column(verticalArrangement = Arrangement.spacedBy(Space.s2)) {
      devices.forEach { device ->
        ListItem(
            title = device.name,
            subtitle =
                when {
                  device.isDefault && device.volumePercent != null ->
                      "Active · ${device.volumePercent}%"
                  device.isDefault -> "Active output"
                  device.supportsVolume && device.volumePercent != null ->
                      "${device.volumePercent}%"
                  else -> "Fixed level"
                },
            contentPadding = PaddingValues(vertical = Space.s2),
        ) {
          if (device.isDefault) {
            Tag(text = "Default", tone = TagTone.Accent)
          } else {
            VButton(
                label = "Use",
                onClick = { state.selectAudioDevice(device.id) },
                variant = ButtonVariant.Primary,
                contentPadding = PaddingValues(horizontal = Space.s3),
            )
          }
        }
      }
      Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        VButton(label = "Close", onClick = { state.updateAudioDevicePickerOpen(false) })
      }
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PresenterDialog(state: RemoteState) {
  val colors = Vitruvian
  val view = LocalView.current
  val context = LocalContext.current
  val sensorManager =
      remember(context) { context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager }
  val hasGyro =
      remember(sensorManager) { sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE) != null }

  DisposableEffect(state.presenterOpen, state.presenterGyroEnabled, sensorManager) {
    val gyro = sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    if (!state.presenterOpen || !state.presenterGyroEnabled || gyro == null) {
      onDispose {}
    } else {
      var lastNs = 0L
      val listener =
          object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
              if (lastNs == 0L) {
                lastNs = event.timestamp
                return
              }
              val dtSec = (event.timestamp - lastNs) / 1_000_000_000f
              lastNs = event.timestamp
              val (dx, dy) =
                  Slice3Policy.gyroDeltaToPointerDelta(
                      gyroXRadPerSec = event.values.getOrElse(0) { 0f },
                      gyroZRadPerSec = event.values.getOrElse(2) { 0f },
                      dtSec = dtSec,
                      sensitivity = state.presenterSensitivity,
                  )
              if (dx != 0f || dy != 0f) {
                state.presenterMoveBy(dx, dy)
              }
            }

            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
          }
      sensorManager.registerListener(listener, gyro, SensorManager.SENSOR_DELAY_GAME)
      onDispose { sensorManager.unregisterListener(listener) }
    }
  }

  VDialog(
      onDismissRequest = state::closePresenter,
      kicker = "Presenter mode",
      kickerColor = colors.accent,
      title = "Slides & laser pointer",
      body = "Drag the pad or use the gyroscope to move the click-through laser on your Mac.",
  ) {
    Column(verticalArrangement = Arrangement.spacedBy(Space.s3)) {
      Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        VButton(
            label = "Prev",
            onClick = {
              view.hapticTick()
              state.presenterAction("prev")
            },
            modifier = Modifier.weight(1f),
        )
        VButton(
            label = "Blank",
            onClick = {
              view.hapticTick()
              state.presenterAction("blank")
            },
            modifier = Modifier.weight(1f),
        )
        VButton(
            label = "Next",
            onClick = {
              view.hapticTick()
              state.presenterAction("next")
            },
            modifier = Modifier.weight(1f),
            variant = ButtonVariant.Primary,
        )
      }
      FlowRow(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(Space.s2),
          verticalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        VButton(
            label = "Start show",
            onClick = { state.presenterAction("start") },
            contentPadding = PaddingValues(horizontal = Space.s3),
        )
        VButton(
            label = "End show",
            onClick = { state.presenterAction("stop") },
            contentPadding = PaddingValues(horizontal = Space.s3),
        )
        VButton(
            label = "Hide laser",
            onClick = { state.presenterAction("pointer_hide") },
            contentPadding = PaddingValues(horizontal = Space.s3),
        )
      }
      var padSize by remember { mutableStateOf(IntSize(1, 1)) }
      Plate(
          modifier =
              Modifier.fillMaxWidth()
                  .height(TRACKPAD_HEIGHT)
                  .onSizeChanged { padSize = it }
                  .pointerInput(state.presenterSensitivity) {
                    detectDragGestures { change, dragAmount ->
                      change.consume()
                      val (dx, dy) =
                          Slice3Policy.touchPadToPointerDelta(
                              dxPx = dragAmount.x,
                              dyPx = dragAmount.y,
                              widthPx = padSize.width.toFloat().coerceAtLeast(1f),
                              heightPx = padSize.height.toFloat().coerceAtLeast(1f),
                              sensitivity = state.presenterSensitivity,
                          )
                      state.presenterMoveBy(dx, dy)
                    }
                  },
      ) {
        Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
          Column(
              horizontalAlignment = Alignment.CenterHorizontally,
              verticalArrangement = Arrangement.spacedBy(Space.s1),
          ) {
            VText(
                text =
                    if (state.presenterPointerVisible) "Laser visible on Mac"
                    else "Drag to aim laser pointer",
                style = VitruvianType.barTitle,
                color = if (state.presenterPointerVisible) colors.accent else colors.text,
            )
            VText(
                text =
                    String.format(
                        Locale.US,
                        "x %.0f%% · y %.0f%% · %.1fx",
                        state.presenterPointerX * 100f,
                        state.presenterPointerY * 100f,
                        state.presenterSensitivity,
                    ),
                style = VitruvianType.listSub,
                color = colors.textDim,
            )
          }
        }
      }
      VSwitch(
          checked = state.presenterGyroEnabled,
          onCheckedChange = { state.togglePresenterGyro() },
          enabled = hasGyro,
          label = "Gyroscope laser aiming",
      )
      if (!hasGyro) {
        VText(
            text = "No gyroscope sensor on this device — use the touch pad above.",
            style = VitruvianType.listSub,
            color = colors.textDim,
        )
      }
      Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(Space.s2),
          verticalAlignment = Alignment.CenterVertically,
      ) {
        Label(text = "Sensitivity", modifier = Modifier.weight(1f))
        VButton(
            label = "−",
            onClick = { state.nudgePresenterSensitivity(-0.25f) },
            modifier = Modifier.width(NUDGE_SIZE),
            contentPadding = NUDGE_PADDING,
            contentDescription = "Decrease sensitivity",
        )
        VText(
            text = String.format(Locale.US, "%.2fx", state.presenterSensitivity),
            style = VitruvianType.listSub,
            color = colors.textDim,
        )
        VButton(
            label = "+",
            onClick = { state.nudgePresenterSensitivity(0.25f) },
            modifier = Modifier.width(NUDGE_SIZE),
            contentPadding = NUDGE_PADDING,
            contentDescription = "Increase sensitivity",
        )
      }
      VSwitch(
          checked = state.presenterAutoInhibit,
          onCheckedChange = { state.togglePresenterAutoInhibit() },
          label = "Keep Mac awake while presenting",
      )
      Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        VButton(label = "Done", onClick = state::closePresenter, variant = ButtonVariant.Primary)
      }
    }
  }
}

/**
 * A pair of nudge keys with a bar the caller may not be able to fill.
 *
 * [fraction] is nullable because the two rows that use this are asymmetric: the Mac reports its
 * volume, and nothing reports its brightness. The keys work either way -- they are HID -- but a bar
 * drawn from a local guess drifts away from the machine on every press made at the Mac itself, and
 * looks exactly as authoritative as one that does not.
 */
@Composable
internal fun NudgeRow(
    label: String,
    value: String,
    fraction: Float?,
    onDown: () -> Unit,
    onUp: () -> Unit,
    downDescription: String = "$label down",
    upDescription: String = "$label up",
) {
  val view = LocalView.current
  Column(verticalArrangement = Arrangement.spacedBy(Space.s3)) {
    Row(modifier = Modifier.fillMaxWidth()) {
      Label(text = label, modifier = Modifier.weight(1f))
      VText(text = value, style = VitruvianType.listSub, color = Vitruvian.textDim)
    }
    Row(
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
        verticalAlignment = Alignment.CenterVertically,
    ) {
      VButton(
          label = "−",
          onClick = {
            view.hapticTick()
            onDown()
          },
          modifier = Modifier.width(NUDGE_SIZE),
          contentPadding = NUDGE_PADDING,
          contentDescription = downDescription,
      )
      if (fraction == null) {
        VText(
            text = "no reading · keys still work",
            modifier = Modifier.weight(1f),
            style = VitruvianType.label,
            color = Vitruvian.textDim,
        )
      } else {
        Meter(fraction = fraction, modifier = Modifier.weight(1f), height = METER_HEIGHT)
      }
      VButton(
          label = "+",
          onClick = {
            view.hapticTick()
            onUp()
          },
          modifier = Modifier.width(NUDGE_SIZE),
          contentPadding = NUDGE_PADDING,
          contentDescription = upDescription,
      )
    }
  }
}

/** `.m-section` padding, for the labels that head a full-bleed section. */
internal fun Modifier.sectionPadding(): Modifier =
    padding(start = Space.s4, end = Space.s4, top = Space.s5, bottom = Space.s3)
