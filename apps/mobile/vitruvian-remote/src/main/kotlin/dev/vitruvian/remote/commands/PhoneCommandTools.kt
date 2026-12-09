// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package dev.vitruvian.remote.commands

import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.media.AudioManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.accessibility.AccessibilityNodeInfo
import dev.vitruvian.remote.bridge.BridgeAccessibilityService
import dev.vitruvian.remote.bridge.PhoneTool
import dev.vitruvian.remote.bridge.ToolResult
import dev.vitruvian.remote.bridge.tool
import dev.vitruvian.remote.ime.RemoteKeyboardBus
import dev.vitruvian.remote.state.Slice4Policy
import dev.vitruvian.remote.state.ToolTier
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONArray
import org.json.JSONObject

/**
 * Strictly allow-listed phone shortcuts (`phone.commands.list`, `phone.command.run`) and Mac ->
 * Phone typing helper (`phone.keyboard.input`). Never executes arbitrary shell commands.
 */
public object PhoneCommandTools {

  private val torchKnownOn = AtomicBoolean(false)

  public fun all(context: Context): List<PhoneTool> =
      listOf(
          commandsList(),
          commandRun(context),
          keyboardInput(context),
      )

  private fun commandsList(): PhoneTool =
      tool(
          name = "phone.commands.list",
          tier = ToolTier.Read,
          description = "Lists allow-listed safe phone quick actions.",
      ) {
        val arr = JSONArray()
        for (item in Slice4Policy.PHONE_SHORTCUTS) {
          arr.put(
              JSONObject()
                  .put("id", item.id)
                  .put("name", item.name)
                  .put("description", item.description),
          )
        }
        ToolResult(JSONObject().put("commands", arr).toString())
      }

  private fun commandRun(context: Context): PhoneTool =
      tool(
          name = "phone.command.run",
          tier = ToolTier.Act,
          description =
              "Runs one strictly allow-listed phone shortcut (flashlight, DND, ringer mode, or Settings). Never executes arbitrary shell.",
          inputSchema =
              """{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}""",
      ) { args ->
        val id = args.optString("id").trim()
        if (!Slice4Policy.isAllowedPhoneShortcut(id)) {
          val allowed = Slice4Policy.PHONE_SHORTCUTS.joinToString(", ") { it.id }
          return@tool ToolResult(
              "unknown or disallowed phone command \"$id\" (allowed: $allowed)", true)
        }
        when (id) {
          "flashlight_toggle",
          "flashlight_on",
          "flashlight_off" -> {
            val camMgr =
                context.getSystemService(CameraManager::class.java)
                    ?: return@tool ToolResult("CameraManager unavailable", true)
            val camId =
                runCatching {
                      camMgr.cameraIdList.firstOrNull { cid ->
                        camMgr
                            .getCameraCharacteristics(cid)
                            .get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
                      }
                    }
                    .getOrNull()
                    ?: return@tool ToolResult("no camera flash unit available on this device", true)
            val next =
                when (id) {
                  "flashlight_on" -> true
                  "flashlight_off" -> false
                  else -> !torchKnownOn.get()
                }
            runCatching {
                  camMgr.setTorchMode(camId, next)
                  torchKnownOn.set(next)
                }
                .onFailure { err ->
                  return@tool ToolResult("flashlight failed: ${err.message}", true)
                }
            ToolResult(
                JSONObject().put("ok", true).put("id", id).put("torch_on", next).toString(),
            )
          }
          "dnd_toggle" -> {
            val nm =
                context.getSystemService(NotificationManager::class.java)
                    ?: return@tool ToolResult("NotificationManager unavailable", true)
            if (!nm.isNotificationPolicyAccessGranted) {
              return@tool ToolResult(
                  "Do Not Disturb access not granted — enable Vitruvian Remote in Android Settings → Apps → Special app access → Do Not Disturb access",
                  true,
              )
            }
            val currentlyDnd =
                nm.currentInterruptionFilter != NotificationManager.INTERRUPTION_FILTER_ALL
            val nextFilter =
                if (currentlyDnd) NotificationManager.INTERRUPTION_FILTER_ALL
                else NotificationManager.INTERRUPTION_FILTER_PRIORITY
            nm.setInterruptionFilter(nextFilter)
            ToolResult(
                JSONObject()
                    .put("ok", true)
                    .put("id", id)
                    .put("dnd_enabled", !currentlyDnd)
                    .toString(),
            )
          }
          "ringer_vibrate",
          "ringer_normal" -> {
            val audio =
                context.getSystemService(AudioManager::class.java)
                    ?: return@tool ToolResult("AudioManager unavailable", true)
            val targetMode =
                if (id == "ringer_vibrate") AudioManager.RINGER_MODE_VIBRATE
                else AudioManager.RINGER_MODE_NORMAL
            runCatching { audio.ringerMode = targetMode }
                .onFailure { err ->
                  return@tool ToolResult("ringer change failed: ${err.message}", true)
                }
            ToolResult(
                JSONObject()
                    .put("ok", true)
                    .put("id", id)
                    .put("ringer_mode", if (id == "ringer_vibrate") "vibrate" else "normal")
                    .toString(),
            )
          }
          "open_settings" -> {
            runCatching {
                  context.startActivity(
                      Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
                .onFailure { err ->
                  return@tool ToolResult("failed to open Settings: ${err.message}", true)
                }
            ToolResult(JSONObject().put("ok", true).put("id", id).toString())
          }
          else -> ToolResult("unsupported shortcut", true)
        }
      }

  private fun keyboardInput(context: Context): PhoneTool =
      tool(
          name = "phone.keyboard.input",
          tier = ToolTier.Act,
          description =
              "Types Mac-originated text, named keys (enter, backspace, tab, etc.), or clear into the active Android field via RemoteKeyboardService IME when selected, falling back to Accessibility or clipboard.",
          inputSchema =
              """{"type":"object","properties":{"text":{"type":"string"},"key":{"type":"string"},"clear":{"type":"boolean"}}}""",
      ) { args ->
        val rawText = if (args.has("text") && !args.isNull("text")) args.optString("text") else null
        val rawKey = if (args.has("key") && !args.isNull("key")) args.optString("key") else null
        val clear = args.optBoolean("clear", false)
        val parsed =
            Slice4Policy.parseKeyboardInput(rawText = rawText, rawKey = rawKey, clear = clear)
                ?: return@tool ToolResult(
                    "provide text (<= 4096 bytes), a supported key (${Slice4Policy.ALLOWED_KEYBOARD_KEYS.sorted().joinToString(", ")}), or clear=true",
                    true,
                )

        // 1. Direct IME InputConnection when Vitruvian Remote Keyboard is the active IME.
        if (RemoteKeyboardBus.commitInput(
            text = parsed.text,
            key = parsed.key,
            clear = parsed.clear,
        )) {
          return@tool ToolResult(
              JSONObject()
                  .put("ok", true)
                  .put("mode", "ime_input_connection")
                  .put("bytes", parsed.text?.toByteArray(Charsets.UTF_8)?.size ?: 0)
                  .apply {
                    parsed.key?.let { put("key", it) }
                    if (parsed.clear) put("clear", true)
                  }
                  .toString(),
          )
        }

        // 2. Accessibility fallback on focused editable node.
        val svc = BridgeAccessibilityService.instance
        if (svc != null) {
          val focused = svc.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
          if (focused != null && focused.isEditable) {
            var nextText = if (parsed.clear) "" else focused.text?.toString().orEmpty()
            if (!parsed.text.isNullOrEmpty()) {
              nextText += parsed.text
            }
            when (parsed.key) {
              "backspace" -> if (nextText.isNotEmpty()) nextText = nextText.dropLast(1)
              "tab" -> nextText += "\t"
              "space" -> nextText += " "
              "enter" -> nextText += "\n"
              else -> Unit
            }
            val bundle =
                Bundle().apply {
                  putCharSequence(
                      AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,
                      nextText,
                  )
                }
            val ok = focused.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, bundle)
            if (ok) {
              return@tool ToolResult(
                  JSONObject()
                      .put("ok", true)
                      .put("mode", "accessibility_set_text")
                      .put("bytes", parsed.text?.toByteArray(Charsets.UTF_8)?.size ?: 0)
                      .apply {
                        parsed.key?.let { put("key", it) }
                        if (parsed.clear) put("clear", true)
                      }
                      .toString(),
              )
            }
          }
        }

        // 3. Clipboard-assisted fallback when neither IME nor Accessibility editable focus is
        // active.
        val fallbackText = parsed.text
        if (fallbackText != null) {
          val mainHandler = Handler(Looper.getMainLooper())
          mainHandler.post {
            val cm = context.getSystemService(ClipboardManager::class.java)
            cm?.setPrimaryClip(ClipData.newPlainText("Mac Keyboard", fallbackText))
          }
          return@tool ToolResult(
              JSONObject()
                  .put("ok", true)
                  .put("mode", "clipboard_assisted")
                  .put(
                      "note",
                      "Copied to phone clipboard — tap Paste in the active field, or enable Vitruvian Remote Keyboard (IME) or Accessibility in Settings → Phone Bridge for direct typing.",
                  )
                  .toString(),
          )
        }

        ToolResult(
            "Vitruvian Remote Keyboard (IME) is not selected and no editable Accessibility focus was found. Enable Remote Keyboard (IME) in Settings → Phone Bridge.",
            true,
        )
      }
}
