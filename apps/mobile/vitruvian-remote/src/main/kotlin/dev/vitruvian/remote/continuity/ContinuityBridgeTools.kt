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

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.MediaStore
import android.util.Base64
import androidx.core.app.NotificationCompat
import androidx.core.content.FileProvider
import dev.vitruvian.remote.bridge.PhoneTool
import dev.vitruvian.remote.bridge.PhoneTools
import dev.vitruvian.remote.bridge.ToolResult
import dev.vitruvian.remote.bridge.tool
import dev.vitruvian.remote.state.AgentClient
import dev.vitruvian.remote.state.AgentHostEntry
import dev.vitruvian.remote.state.ClipboardImage
import dev.vitruvian.remote.state.ContinuityPolicy
import dev.vitruvian.remote.state.SharedClipboardEchoSuppressor
import dev.vitruvian.remote.state.ToolTier
import dev.vitruvian.remote.state.readClipboardSyncEnabled
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.runBlocking
import org.json.JSONObject

/**
 * KDE Connect Slice 1 continuity tools registered into [dev.vitruvian.remote.bridge.ToolRegistry]
 * when [dev.vitruvian.remote.bridge.PhoneBridgeService] starts.
 */
public object ContinuityBridgeTools {
  private const val CONTINUITY_CHANNEL_ID = "vitruvian-continuity"
  private const val CONTINUITY_CHANNEL_NAME = "Mac continuity"
  private const val PING_NOTIFICATION_BASE_ID = 7420
  private const val SHARE_NOTIFICATION_BASE_ID = 7440

  @Volatile private var notificationSeq = 0

  public fun all(context: Context, hostProvider: () -> AgentHostEntry?): List<PhoneTool> =
      listOf(
          ping(context),
          ring(context),
          shareReceive(context, hostProvider),
          clipboardPush(context, hostProvider),
          clipboardSet(context),
          clipboardSetImage(context),
      )

  private fun ping(context: Context): PhoneTool =
      tool(
          name = "phone.ping",
          tier = ToolTier.Read,
          description = "Send an audible/vibrating ping notification to the phone.",
          inputSchema =
              """
              {"type":"object","properties":{
                "message":{"type":"string","description":"Optional message shown in the ping notification"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val message = args.optString("message").trim().ifBlank { "Ping from your paired Mac" }
        postContinuityNotification(context, "Mac ping", message, PING_NOTIFICATION_BASE_ID)
        vibrateBrief(context)
        ToolResult(JSONObject().put("ok", true).put("message", message).toString())
      }

  private fun ring(context: Context): PhoneTool =
      tool(
          name = "phone.ring",
          tier = ToolTier.Read,
          description =
              "Start or stop the loud Find My Phone alarm ringtone overriding silent mode.",
          inputSchema =
              """
              {"type":"object","properties":{
                "action":{"type":"string","enum":["start","stop"],"description":"start or stop (default start)"},
                "reason":{"type":"string","description":"Optional reason shown on screen"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val action = args.optString("action").trim().lowercase().ifBlank { "start" }
        val reason =
            args.optString("reason").trim().ifBlank { "Your paired Mac is ringing this phone." }
        when (action) {
          "stop" -> {
            RingManager.stop(context)
            ToolResult(JSONObject().put("ok", true).put("ringing", false).toString())
          }
          "start" -> {
            val audioStarted = RingManager.start(context, reason)
            ToolResult(
                JSONObject()
                    .put("ok", true)
                    .put("ringing", true)
                    .put("audio_started", audioStarted)
                    .toString())
          }
          else ->
              ToolResult("Unknown action '$action'; expected 'start' or 'stop'.", isError = true)
        }
      }

  private fun shareReceive(context: Context, hostProvider: () -> AgentHostEntry?): PhoneTool =
      tool(
          name = "phone.share.receive",
          tier = ToolTier.Act,
          description =
              "Receive a shared URL, text snippet, or staged file pushed from the paired Mac.",
          inputSchema =
              """
              {"type":"object","properties":{
                "kind":{"type":"string","enum":["file","url","text"]},
                "id":{"type":"string"},
                "filename":{"type":"string"},
                "download_path":{"type":"string"},
                "url":{"type":"string"},
                "text":{"type":"string"},
                "sha256":{"type":"string"},
                "bytes":{"type":"integer"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val explicitKind = args.optString("kind").trim().lowercase()
        val url = args.optString("url").trim()
        val text = args.optString("text").trim()
        val downloadPath = args.optString("download_path").trim()
        val shareId = args.optString("id").trim()

        val kind =
            explicitKind.ifBlank {
              when {
                downloadPath.isNotBlank() || shareId.isNotBlank() -> "file"
                url.isNotBlank() -> "url"
                else -> "text"
              }
            }

        when (kind) {
          "url" -> {
            if (!ContinuityPolicy.isShareableHttpUrl(url)) {
              return@tool ToolResult(
                  "Rejected non-HTTP(S) URL for sharing.",
                  isError = true,
              )
            }
            val openResult = PhoneTools.openUrl(context, url)
            postContinuityNotification(
                context, "Shared link from Mac", url, SHARE_NOTIFICATION_BASE_ID)
            if (openResult.isFailure) {
              return@tool ToolResult(
                  openResult.exceptionOrNull()?.message ?: "Could not open URL on phone.",
                  isError = true,
              )
            }
            ToolResult(JSONObject().put("ok", true).put("kind", "url").put("url", url).toString())
          }
          "text" -> {
            if (text.isBlank()) {
              return@tool ToolResult("Empty text share.", isError = true)
            }
            postContinuityNotification(
                context, "Shared note from Mac", text.take(240), SHARE_NOTIFICATION_BASE_ID)
            ToolResult(JSONObject().put("ok", true).put("kind", "text").toString())
          }
          "file" -> {
            val host =
                hostProvider()
                    ?: return@tool ToolResult(
                        "No active Mac host connected for downloading staged file.",
                        isError = true,
                    )
            val resolvedPath =
                ContinuityPolicy.resolveStagedSharePath(downloadPath, shareId)
                    ?: return@tool ToolResult(
                        "Missing valid staged share id or download_path.",
                        isError = true,
                    )
            val declaredBytes = args.optLong("bytes", -1L)
            if (declaredBytes > ContinuityPolicy.MAX_SHARE_FILE_BYTES) {
              return@tool ToolResult("Shared file exceeds 256 MiB limit.", isError = true)
            }
            val filename = ContinuityPolicy.sanitizeDownloadFilename(args.optString("filename"))
            val expectedSha = args.optString("sha256").trim().lowercase()
            val client = AgentClient(host.url, host.token, host.lanBaseUrl)

            val downloaded =
                runCatching {
                      runBlocking {
                        saveDownloadedFile(context, client, resolvedPath, filename, expectedSha)
                      }
                    }
                    .getOrElse { failure ->
                      return@tool ToolResult(
                          failure.message ?: "Failed to download shared file.",
                          isError = true,
                      )
                    }
            postContinuityNotification(
                context,
                "Saved $filename",
                "Downloaded ${downloaded.bytes} bytes from your paired Mac.",
                SHARE_NOTIFICATION_BASE_ID,
            )
            ToolResult(
                JSONObject()
                    .put("ok", true)
                    .put("kind", "file")
                    .put("filename", filename)
                    .put("bytes", downloaded.bytes)
                    .put("sha256", downloaded.sha256)
                    .toString())
          }
          else -> ToolResult("Unsupported share kind '$kind'.", isError = true)
        }
      }

  private fun clipboardPush(
      context: Context,
      hostProvider: () -> AgentHostEntry?,
  ): PhoneTool =
      tool(
          name = "phone.clipboard.push",
          tier = ToolTier.Act,
          description =
              "Read current Android clipboard text or image URI (<= 10 MiB) when foregrounded, pushing images to POST /v1/clipboard/image; returns an honest notice if blocked by Android 10+ background restriction.",
          inputSchema = """{"type":"object","properties":{}}""",
      ) {
        val image = ClipboardImageStore.readClipboardImage(context)
        if (image != null) {
          val sha = ContinuityPolicy.sha256Hex(image.bytes)
          SharedClipboardEchoSuppressor.instance.recordPushedToMacHash(sha)
          val host = hostProvider()
          if (host != null) {
            val client = AgentClient(host.url, host.token, host.lanBaseUrl)
            runCatching { runBlocking { client.setClipboardImage(image.mime, image.bytes) } }
                .onFailure { failure ->
                  return@tool ToolResult(
                      failure.message ?: "Failed to push clipboard image to Mac.",
                      isError = true,
                  )
                }
          }
          return@tool ToolResult(
              JSONObject()
                  .put("ok", true)
                  .put("kind", "image")
                  .put("mime", image.mime)
                  .put("bytes", image.bytes.size)
                  .put("sha256", sha)
                  .toString())
        }
        val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        val clip =
            runCatching { manager?.primaryClip }
                .getOrNull()
                ?.takeIf { it.itemCount > 0 }
                ?.getItemAt(0)
                ?.coerceToText(context)
                ?.toString()
        if (clip.isNullOrEmpty()) {
          ToolResult(
              "Android restricts reading the clipboard while Vitruvian Remote is in the background. Use the Quick Settings Push tile or open the app.",
              isError = true,
          )
        } else {
          SharedClipboardEchoSuppressor.instance.recordPushedToMac(clip)
          ToolResult(
              JSONObject()
                  .put("ok", true)
                  .put("text", clip)
                  .put("sha256", ContinuityPolicy.sha256Hex(clip))
                  .toString())
        }
      }

  private fun clipboardSetImage(context: Context): PhoneTool =
      tool(
          name = "phone.clipboard.set_image",
          tier = ToolTier.Act,
          description =
              "Write a validated PNG or JPEG image (<= 10 MiB) from the paired Mac to app cache and set its URI on the Android clipboard.",
          inputSchema =
              """
              {"type":"object","properties":{
                "mime":{"type":"string","enum":["image/png","image/jpeg"]},
                "base64":{"type":"string"},
                "sha256":{"type":"string"}
              },"required":["base64"]}
              """
                  .trimIndent(),
      ) { args ->
        val rawB64 = args.optString("base64").trim()
        if (rawB64.isEmpty()) {
          return@tool ToolResult("base64 image payload is required.", isError = true)
        }
        val bytes =
            runCatching { Base64.decode(rawB64, Base64.DEFAULT) }
                .getOrElse {
                  return@tool ToolResult("Invalid base64 image payload.", isError = true)
                }
        if (bytes.size > ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES) {
          return@tool ToolResult("Clipboard image exceeds 10 MiB cap.", isError = true)
        }
        val validMime =
            ContinuityPolicy.validateImageBytes(args.optString("mime").ifBlank { null }, bytes)
                .getOrElse { err ->
                  return@tool ToolResult(err.message ?: "Invalid image payload.", isError = true)
                }
        val sha = args.optString("sha256").trim().ifBlank { null }
        if (!SharedClipboardEchoSuppressor.instance.shouldAcceptFromMacBytes(bytes, sha)) {
          return@tool ToolResult(
              JSONObject().put("ok", true).put("skipped", "echo_or_empty").toString())
        }
        val uri =
            ClipboardImageStore.writeClipboardImage(context, validMime, bytes)
                ?: return@tool ToolResult(
                    "Clipboard service unavailable or failed to write image.", isError = true)
        val computedSha = ContinuityPolicy.sha256Hex(bytes)
        SharedClipboardEchoSuppressor.instance.recordReceivedFromMacHash(computedSha)
        ToolResult(
            JSONObject()
                .put("ok", true)
                .put("mime", validMime)
                .put("bytes", bytes.size)
                .put("sha256", computedSha)
                .put("uri", uri.toString())
                .toString())
      }

  private fun clipboardSet(context: Context): PhoneTool =
      tool(
          name = "phone.clipboard.set",
          tier = ToolTier.Read,
          description =
              "Update the Android clipboard from the paired Mac when automatic clipboard sync is opted in.",
          inputSchema =
              """
              {"type":"object","properties":{
                "text":{"type":"string"},
                "sha256":{"type":"string"}
              },"required":["text"]}
              """
                  .trimIndent(),
      ) { args ->
        if (!readClipboardSyncEnabled(context)) {
          return@tool ToolResult(
              "Clipboard sync is disabled on this phone (Settings / Clipboard -> Auto-sync when open).",
              isError = true,
          )
        }
        val text = args.optString("text")
        if (text.toByteArray(Charsets.UTF_8).size > ContinuityPolicy.MAX_CLIPBOARD_BYTES) {
          return@tool ToolResult("Clipboard text exceeds 64 KiB cap.", isError = true)
        }
        val sha = args.optString("sha256").trim().ifBlank { null }
        if (!SharedClipboardEchoSuppressor.instance.shouldAcceptFromMac(text, sha)) {
          return@tool ToolResult(
              JSONObject().put("ok", true).put("skipped", "echo_or_empty").toString())
        }
        val manager =
            context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                ?: return@tool ToolResult("Clipboard service unavailable.", isError = true)
        manager.setPrimaryClip(ClipData.newPlainText("Vitruvian Remote", text))
        SharedClipboardEchoSuppressor.instance.recordReceivedFromMac(text)
        ToolResult(
            JSONObject().put("ok", true).put("sha256", ContinuityPolicy.sha256Hex(text)).toString())
      }

  private suspend fun saveDownloadedFile(
      context: Context,
      client: AgentClient,
      downloadPath: String,
      filename: String,
      expectedSha: String,
  ): AgentClient.DownloadedShare {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      val resolver = context.applicationContext.contentResolver
      val values =
          ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, filename)
            put(MediaStore.Downloads.MIME_TYPE, "application/octet-stream")
            put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
            put(MediaStore.Downloads.IS_PENDING, 1)
          }
      val uri: Uri =
          resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
              ?: throw java.io.IOException("Could not create file in Downloads.")
      try {
        val result =
            resolver.openOutputStream(uri)?.use { out ->
              client.downloadStagedShare(downloadPath, out)
            } ?: throw java.io.IOException("Could not open Downloads output stream.")
        val shaToVerify = expectedSha.ifBlank { result.expectedSha256.lowercase() }
        if (shaToVerify.isNotBlank() && result.sha256 != shaToVerify) {
          throw IllegalStateException("Downloaded file checksum mismatch.")
        }
        val doneValues = ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }
        resolver.update(uri, doneValues, null, null)
        return result
      } catch (t: Throwable) {
        runCatching { resolver.delete(uri, null, null) }
        throw t
      }
    } else {
      val dir =
          (context.applicationContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
                  ?: File(context.applicationContext.filesDir, "downloads"))
              .also { it.mkdirs() }
      val canonicalDir = dir.canonicalFile
      val target = resolveUniqueTarget(canonicalDir, filename)
      check(target.parentFile?.canonicalFile == canonicalDir) { "Unsafe download target path." }
      val result =
          try {
            FileOutputStream(target).use { out -> client.downloadStagedShare(downloadPath, out) }
          } catch (t: Throwable) {
            runCatching { target.delete() }
            throw t
          }
      val shaToVerify = expectedSha.ifBlank { result.expectedSha256.lowercase() }
      if (shaToVerify.isNotBlank() && result.sha256 != shaToVerify) {
        runCatching { target.delete() }
        throw IllegalStateException("Downloaded file checksum mismatch.")
      }
      return result
    }
  }

  private fun resolveUniqueTarget(dir: File, filename: String): File {
    val candidate = File(dir, filename)
    if (!candidate.exists()) return candidate
    val dot = filename.lastIndexOf('.')
    val stem = if (dot > 0) filename.substring(0, dot) else filename
    val ext = if (dot > 0) filename.substring(dot) else ""
    for (n in 1..999) {
      val next = File(dir, "$stem-$n$ext")
      if (!next.exists()) return next
    }
    return File(dir, "${stem}-${System.currentTimeMillis()}$ext")
  }

  private fun postContinuityNotification(
      context: Context,
      title: String,
      text: String,
      baseId: Int,
  ) {
    val appContext = context.applicationContext
    val manager =
        appContext.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
        manager.getNotificationChannel(CONTINUITY_CHANNEL_ID) == null) {
      val channel =
          NotificationChannel(
              CONTINUITY_CHANNEL_ID,
              CONTINUITY_CHANNEL_NAME,
              NotificationManager.IMPORTANCE_HIGH,
          )
      manager.createNotificationChannel(channel)
    }
    val id = baseId + ((notificationSeq++).and(0x0f))
    val notification =
        NotificationCompat.Builder(appContext, CONTINUITY_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_notify_more)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .build()
    runCatching { manager.notify(id, notification) }
  }

  @Suppress("DEPRECATION")
  private fun vibrateBrief(context: Context) {
    runCatching {
      val vibrator =
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            (context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)
                ?.defaultVibrator
          } else {
            context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
          }
      if (vibrator?.hasVibrator() == true) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          vibrator.vibrate(VibrationEffect.createOneShot(250L, VibrationEffect.DEFAULT_AMPLITUDE))
        } else {
          vibrator.vibrate(250L)
        }
      }
    }
  }
}

/**
 * Shared helper for reading copied image URIs from `ClipboardManager` and writing received Mac
 * images to `cacheDir/clipboard_images/` exposed via `FileProvider`.
 */
internal object ClipboardImageStore {
  private const val MAX_CACHED_IMAGES = 5

  fun readClipboardImage(context: Context): ClipboardImage? {
    val manager =
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return null
    val clip = runCatching { manager.primaryClip }.getOrNull() ?: return null
    if (clip.itemCount <= 0) return null
    val uri = clip.getItemAt(0).uri ?: return null
    val resolver = context.contentResolver
    val mime = resolver.getType(uri)?.trim()?.lowercase().orEmpty()
    if (!mime.startsWith("image/")) return null

    val raw =
        runCatching {
              resolver.openInputStream(uri)?.use { stream ->
                val out = ByteArrayOutputStream()
                val buf = ByteArray(16 * 1024)
                var total = 0
                while (true) {
                  val n = stream.read(buf)
                  if (n < 0) break
                  total += n
                  if (total > ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES) return null
                  out.write(buf, 0, n)
                }
                out.toByteArray()
              }
            }
            .getOrNull() ?: return null
    if (raw.isEmpty()) return null

    val direct = ContinuityPolicy.validateImageBytes(mime, raw).getOrNull()
    if (direct != null) {
      return ClipboardImage(direct, raw)
    }
    // Transcode other image formats (e.g. WebP / HEIC screenshots) to PNG if within the 10 MiB cap.
    val decoded = BitmapFactory.decodeByteArray(raw, 0, raw.size) ?: return null
    val pngOut = ByteArrayOutputStream()
    val encoded =
        try {
          if (!decoded.compress(Bitmap.CompressFormat.PNG, 100, pngOut)) return null
          pngOut.toByteArray()
        } finally {
          decoded.recycle()
        }
    if (encoded.isEmpty() || encoded.size > ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES) return null
    return ClipboardImage("image/png", encoded)
  }

  fun writeClipboardImage(context: Context, mime: String, bytes: ByteArray): Uri? {
    val validMime = ContinuityPolicy.validateImageBytes(mime, bytes).getOrNull() ?: return null
    if (bytes.size > ContinuityPolicy.MAX_CLIPBOARD_IMAGE_BYTES) return null
    val manager =
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return null
    val appCtx = context.applicationContext
    val dir = File(appCtx.cacheDir, "clipboard_images").apply { mkdirs() }
    pruneOldImages(dir)
    val ext = if (validMime == "image/jpeg") "jpg" else "png"
    val target = File(dir, "clip-${System.currentTimeMillis()}.$ext")
    return runCatching {
          FileOutputStream(target).use { out ->
            out.write(bytes)
            out.flush()
          }
          val uri = FileProvider.getUriForFile(appCtx, "${appCtx.packageName}.fileprovider", target)
          manager.setPrimaryClip(ClipData.newUri(appCtx.contentResolver, "Vitruvian Remote", uri))
          uri
        }
        .getOrElse {
          runCatching { target.delete() }
          null
        }
  }

  private fun pruneOldImages(dir: File) {
    val files = dir.listFiles()?.sortedByDescending { it.lastModified() } ?: return
    files.drop(MAX_CACHED_IMAGES - 1).forEach { runCatching { it.delete() } }
  }
}
