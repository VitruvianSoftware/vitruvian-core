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

package dev.vitruvian.remote.continuity

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.ListItem
import dev.vitruvian.design.Meter
import dev.vitruvian.design.Plate
import dev.vitruvian.design.Space
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianTheme
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.remote.MainActivity
import dev.vitruvian.remote.mirror.MirrorBridgeService
import dev.vitruvian.remote.mirror.MirrorBridgeWire
import dev.vitruvian.remote.mirror.MirrorItems
import dev.vitruvian.remote.shell.Posture
import dev.vitruvian.remote.shell.rememberDeviceLayout
import dev.vitruvian.remote.state.AgentClient
import dev.vitruvian.remote.state.AgentHostEntry
import dev.vitruvian.remote.state.ContinuityPolicy
import dev.vitruvian.remote.state.Persistence
import dev.vitruvian.remote.state.SharedClipboardEchoSuppressor
import kotlin.concurrent.thread
import kotlinx.coroutines.launch

/**
 * Android Share Sheet receiver (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) sending files to
 * `~/Downloads` on a paired Mac (`POST /v1/share/file`), opening `http`/`https` links on the Mac
 * (`POST /v1/share/url`), or pushing plain text snippets to the Mac clipboard.
 */
public class ShareReceiverActivity : ComponentActivity() {
  private sealed interface SharePayload {
    data class Files(val items: List<SharedFileMeta>) : SharePayload

    data class Link(val url: String, val title: String) : SharePayload

    data class Text(val text: String) : SharePayload

    data object Empty : SharePayload
  }

  private data class SharedFileMeta(val uri: Uri, val filename: String, val sizeBytes: Long)

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    val persistence = Persistence(applicationContext)
    val hosts = persistence.hosts
    val defaultHostId = persistence.selectedHostId.ifBlank { hosts.firstOrNull()?.id.orEmpty() }
    if (sendToMirror()) return
    val payload = extractPayload(intent)

    setContent {
      VitruvianTheme(dark = isSystemInDarkTheme()) {
        ShareSheetScreen(
            hosts = hosts,
            initialHostId = defaultHostId,
            payload = payload,
            onOpenMain = {
              startActivity(
                  Intent(this, MainActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
                  })
              finish()
            },
            onSend = { host, onProgress -> performSend(host, payload, onProgress) },
            onClose = { finish() },
        )
      }
    }
  }

  /**
   * A share made inside the Mac's phone mirror goes to the mirror window's shelf, where it is
   * dragged onto the Mac (docs/phone-mirror.md). True when it went there.
   */
  private fun sendToMirror(): Boolean {
    val bridge = MirrorBridgeService.current ?: return false
    val here = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) display?.displayId else null
    if (!MirrorBridgeWire.shareGoesToMirror(here, bridge.mirrorDisplayId, bridge.connected))
        return false
    val shared = intent ?: return false
    val uris =
        if (shared.action == Intent.ACTION_SEND_MULTIPLE)
            parcelableUriList(shared, Intent.EXTRA_STREAM)
        else listOfNotNull(parcelableUri(shared, Intent.EXTRA_STREAM))
    val sources =
        if (uris.isNotEmpty()) {
          uris.map { MirrorItems.Source(it, null) }
        } else {
          val text = shared.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
          if (text.isBlank()) return false
          listOf(MirrorItems.Source(null, text))
        }
    val context = applicationContext
    thread(name = "mirror-share") { MirrorItems.send(context, bridge, sources, offer = true) }
    Toast.makeText(this, "Sent to the Mac's mirror window", Toast.LENGTH_SHORT).show()
    finish()
    return true
  }

  private fun extractPayload(intent: Intent?): SharePayload {
    if (intent == null) return SharePayload.Empty
    val action = intent.action.orEmpty()
    if (action == Intent.ACTION_SEND_MULTIPLE) {
      val uris = parcelableUriList(intent, Intent.EXTRA_STREAM)
      if (uris.isNotEmpty()) {
        return SharePayload.Files(uris.map(::inspectUri))
      }
    }
    if (action == Intent.ACTION_SEND) {
      val stream = parcelableUri(intent, Intent.EXTRA_STREAM)
      if (stream != null) {
        return SharePayload.Files(listOf(inspectUri(stream)))
      }
      val rawText = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty().trim()
      val title = intent.getStringExtra(Intent.EXTRA_SUBJECT).orEmpty().trim()
      if (rawText.isNotEmpty()) {
        val url = ContinuityPolicy.extractShareUrl(rawText)
        return if (url != null && ContinuityPolicy.isShareableHttpUrl(url)) {
          SharePayload.Link(url = url, title = title)
        } else {
          SharePayload.Text(rawText)
        }
      }
    }
    return SharePayload.Empty
  }

  private fun inspectUri(uri: Uri): SharedFileMeta {
    var displayName = ""
    var size = -1L
    runCatching {
      contentResolver
          .query(
              uri,
              arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
              null,
              null,
              null,
          )
          ?.use { cursor ->
            if (cursor.moveToFirst()) {
              val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
              if (nameIdx >= 0) displayName = cursor.getString(nameIdx).orEmpty()
              val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
              if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) size = cursor.getLong(sizeIdx)
            }
          }
    }
    val fallback = uri.lastPathSegment?.substringAfterLast('/').orEmpty()
    val safeName = ContinuityPolicy.sanitizeDownloadFilename(displayName.ifBlank { fallback })
    return SharedFileMeta(uri = uri, filename = safeName, sizeBytes = size)
  }

  private suspend fun performSend(
      host: AgentHostEntry,
      payload: SharePayload,
      onProgress: (Float) -> Unit,
  ): String {
    val client = AgentClient(host.url, host.token, host.lanBaseUrl)
    return when (payload) {
      is SharePayload.Link -> {
        client.shareUrl(payload.url, payload.title)
        onProgress(1f)
        "Opened link on ${hostLabel(host)}."
      }
      is SharePayload.Text -> {
        client.setClipboard(payload.text)
        SharedClipboardEchoSuppressor.instance.recordPushedToMac(payload.text)
        onProgress(1f)
        "Copied text to ${hostLabel(host)} clipboard."
      }
      is SharePayload.Files -> {
        val oversized =
            payload.items.firstOrNull { it.sizeBytes > ContinuityPolicy.MAX_SHARE_FILE_BYTES }
        if (oversized != null) {
          throw IllegalArgumentException(
              "${oversized.filename} exceeds the 256 MiB file share limit.")
        }
        val count = payload.items.size.coerceAtLeast(1)
        payload.items.forEachIndexed { idx, item ->
          val baseFraction = idx.toFloat() / count.toFloat()
          val slice = 1f / count.toFloat()
          client.shareFile(
              filename = item.filename,
              contentLength = item.sizeBytes,
              openStream = { contentResolver.openInputStream(item.uri) },
              onProgress = { sent, total ->
                val itemFraction =
                    if (total > 0L) (sent.toFloat() / total.toFloat()).coerceIn(0f, 1f) else 0.5f
                onProgress((baseFraction + itemFraction * slice).coerceIn(0f, 1f))
              },
          )
        }
        onProgress(1f)
        if (payload.items.size == 1) {
          "Saved ${payload.items.first().filename} to ~/Downloads on ${hostLabel(host)}."
        } else {
          "Saved ${payload.items.size} files to ~/Downloads on ${hostLabel(host)}."
        }
      }
      SharePayload.Empty -> throw IllegalArgumentException("Nothing shareable in this request.")
    }
  }

  @Suppress("DEPRECATION")
  private fun parcelableUri(intent: Intent, key: String): Uri? =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        intent.getParcelableExtra(key, Uri::class.java)
      } else {
        intent.getParcelableExtra(key)
      }

  @Suppress("DEPRECATION")
  private fun parcelableUriList(intent: Intent, key: String): List<Uri> =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        intent.getParcelableArrayListExtra(key, Uri::class.java).orEmpty()
      } else {
        intent.getParcelableArrayListExtra<Uri>(key).orEmpty()
      }

  @Composable
  private fun ShareSheetScreen(
      hosts: List<AgentHostEntry>,
      initialHostId: String,
      payload: SharePayload,
      onOpenMain: () -> Unit,
      onSend: suspend (AgentHostEntry, (Float) -> Unit) -> String,
      onClose: () -> Unit,
  ) {
    val colors = Vitruvian
    val layout = rememberDeviceLayout()
    val scope = rememberCoroutineScope()
    var selectedHostId by remember { mutableStateOf(initialHostId) }
    var sending by remember { mutableStateOf(false) }
    var progress by remember { mutableFloatStateOf(0f) }
    var resultMessage by remember { mutableStateOf<String?>(null) }
    var errorMessage by remember { mutableStateOf<String?>(null) }

    val selectedHost = hosts.firstOrNull { it.id == selectedHostId } ?: hosts.firstOrNull()
    val twoPane =
        layout.posture == Posture.Book ||
            layout.posture == Posture.Tabletop ||
            layout.posture == Posture.Unfolded

    Box(
        modifier =
            Modifier.fillMaxSize()
                .background(colors.bg)
                .safeDrawingPadding()
                .padding(Space.s4)
                .verticalScroll(rememberScrollState()),
    ) {
      if (hosts.isEmpty()) {
        Plate(modifier = Modifier.fillMaxWidth()) {
          Column(
              modifier = Modifier.padding(Space.s4).fillMaxWidth(),
              verticalArrangement = Arrangement.spacedBy(Space.s3),
          ) {
            Tag(text = "No paired Mac", tone = TagTone.Warn)
            VText(
                text = "Pair a Mac first",
                style = VitruvianType.h2,
                color = colors.text,
            )
            VText(
                text = "Open Vitruvian Remote to pair with your Mac before sharing files or links.",
                style = VitruvianType.body,
                color = colors.textDim,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
              VButton("Open Vitruvian Remote", onOpenMain, variant = ButtonVariant.Primary)
              VButton("Cancel", onClose, variant = ButtonVariant.Ghost)
            }
          }
        }
      } else if (twoPane) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(Space.s4),
        ) {
          Column(modifier = Modifier.weight(1f)) {
            PayloadPlate(
                payload = payload,
                selectedHost = selectedHost,
                sending = sending,
                progress = progress,
                resultMessage = resultMessage,
                errorMessage = errorMessage,
                onSendClick = {
                  val target = selectedHost ?: return@PayloadPlate
                  scope.launch {
                    sending = true
                    errorMessage = null
                    resultMessage = null
                    runCatching { onSend(target) { p -> progress = p } }
                        .onSuccess { msg -> resultMessage = msg }
                        .onFailure { err ->
                          errorMessage = err.message ?: "Could not share to Mac."
                        }
                    sending = false
                  }
                },
                onClose = onClose,
            )
          }
          Column(modifier = Modifier.weight(1f)) {
            HostPickerPlate(
                hosts = hosts,
                selectedHostId = selectedHost?.id.orEmpty(),
                enabled = !sending,
                onSelect = { selectedHostId = it },
            )
          }
        }
      } else {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(Space.s4),
        ) {
          PayloadPlate(
              payload = payload,
              selectedHost = selectedHost,
              sending = sending,
              progress = progress,
              resultMessage = resultMessage,
              errorMessage = errorMessage,
              onSendClick = {
                val target = selectedHost ?: return@PayloadPlate
                scope.launch {
                  sending = true
                  errorMessage = null
                  resultMessage = null
                  runCatching { onSend(target) { p -> progress = p } }
                      .onSuccess { msg -> resultMessage = msg }
                      .onFailure { err -> errorMessage = err.message ?: "Could not share to Mac." }
                  sending = false
                }
              },
              onClose = onClose,
          )
          if (hosts.size > 1) {
            HostPickerPlate(
                hosts = hosts,
                selectedHostId = selectedHost?.id.orEmpty(),
                enabled = !sending,
                onSelect = { selectedHostId = it },
            )
          }
        }
      }
    }
  }

  @Composable
  private fun PayloadPlate(
      payload: SharePayload,
      selectedHost: AgentHostEntry?,
      sending: Boolean,
      progress: Float,
      resultMessage: String?,
      errorMessage: String?,
      onSendClick: () -> Unit,
      onClose: () -> Unit,
  ) {
    val colors = Vitruvian
    Plate(modifier = Modifier.fillMaxWidth()) {
      Column(
          modifier = Modifier.padding(Space.s4).fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(Space.s3),
      ) {
        Tag(text = "Share to Mac", tone = TagTone.Outline)
        VText(
            text =
                when (payload) {
                  is SharePayload.Files ->
                      if (payload.items.size == 1) payload.items.first().filename
                      else "${payload.items.size} files selected"
                  is SharePayload.Link -> payload.title.ifBlank { "Open link on Mac" }
                  is SharePayload.Text -> "Send text to Mac clipboard"
                  SharePayload.Empty -> "Nothing to share"
                },
            style = VitruvianType.h2,
            color = colors.text,
        )
        when (payload) {
          is SharePayload.Files -> {
            payload.items.forEach { item ->
              val sizeLabel =
                  if (item.sizeBytes >= 0L) formatBytes(item.sizeBytes) else "Unknown size"
              ListItem(
                  title = item.filename,
                  subtitle = sizeLabel,
                  contentPadding = PaddingValues(vertical = Space.s1),
              )
            }
          }
          is SharePayload.Link -> {
            VText(text = payload.url, style = VitruvianType.mono, color = colors.textDim)
          }
          is SharePayload.Text -> {
            VText(text = payload.text.take(400), style = VitruvianType.body, color = colors.textDim)
          }
          SharePayload.Empty -> Unit
        }
        if (sending || progress > 0f) {
          Meter(fraction = progress, fillColor = colors.accent)
        }
        resultMessage?.let { msg ->
          Tag(text = "Sent", tone = TagTone.Ok)
          VText(text = msg, style = VitruvianType.body, color = colors.text)
        }
        errorMessage?.let { err ->
          VText(text = err, style = VitruvianType.listSub, color = colors.sanguineText)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Space.s3)) {
          if (resultMessage != null) {
            VButton("Done", onClose, variant = ButtonVariant.Primary)
          } else {
            val targetLabel = selectedHost?.let(::hostLabel) ?: "Mac"
            VButton(
                if (sending) "Sending…" else "Send to $targetLabel",
                onSendClick,
                enabled = !sending && selectedHost != null && payload != SharePayload.Empty,
                variant = ButtonVariant.Primary,
            )
            VButton("Cancel", onClose, enabled = !sending, variant = ButtonVariant.Ghost)
          }
        }
      }
    }
  }

  @Composable
  private fun HostPickerPlate(
      hosts: List<AgentHostEntry>,
      selectedHostId: String,
      enabled: Boolean,
      onSelect: (String) -> Unit,
  ) {
    val colors = Vitruvian
    Plate(modifier = Modifier.fillMaxWidth()) {
      Column(
          modifier = Modifier.padding(Space.s4).fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(Space.s2),
      ) {
        VText(text = "Target Mac", style = VitruvianType.listTitle, color = colors.text)
        hosts.forEach { host ->
          val selected = host.id == selectedHostId
          ListItem(
              title = hostLabel(host),
              subtitle = host.url,
              onClick = if (enabled) ({ onSelect(host.id) }) else null,
              contentPadding = PaddingValues(vertical = Space.s2),
          ) {
            if (selected) {
              Tag(text = "Selected", tone = TagTone.Ok)
            }
          }
        }
      }
    }
  }

  private fun hostLabel(host: AgentHostEntry): String =
      host.alias.ifBlank { host.url.ifBlank { "Mac" } }

  private fun formatBytes(bytes: Long): String =
      when {
        bytes < 1024L -> "$bytes B"
        bytes < 1024L * 1024L -> "${bytes / 1024L} KiB"
        else -> String.format("%.1f MiB", bytes.toDouble() / (1024.0 * 1024.0))
      }
}
