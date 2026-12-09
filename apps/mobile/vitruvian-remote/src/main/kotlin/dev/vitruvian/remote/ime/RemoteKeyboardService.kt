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

package dev.vitruvian.remote.ime

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.inputmethodservice.InputMethodService
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import dev.vitruvian.remote.R
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * In-process bus connecting [RemoteKeyboardService] (`InputMethodService`) with
 * `phone.keyboard.input` in `PhoneCommandTools` so Mac-originated text, key presses, and clear
 * commands commit directly through `currentInputConnection` whenever the IME is active.
 */
public object RemoteKeyboardBus {
  private const val INPUT_TIMEOUT_MS: Long = 2000L

  @Volatile private var activeService: RemoteKeyboardService? = null

  internal fun register(service: RemoteKeyboardService) {
    activeService = service
  }

  internal fun unregister(service: RemoteKeyboardService) {
    if (activeService === service) {
      activeService = null
    }
  }

  public fun isServiceActive(): Boolean = activeService != null

  /**
   * Commits [text], optional normalized [key], and/or [clear] via the bound
   * [RemoteKeyboardService]'s `currentInputConnection`. Returns `false` if the IME is not active or
   * no editor `InputConnection` is attached.
   */
  public fun commitInput(text: String?, key: String?, clear: Boolean): Boolean {
    val svc = activeService ?: return false
    return svc.dispatchRemoteInput(
        text = text, key = key, clear = clear, timeoutMs = INPUT_TIMEOUT_MS)
  }
}

/**
 * Opt-in Android `InputMethodService` (`remotekeyboard`) allowing paired Mac helpers and agents to
 * type directly into any focused Android field via `currentInputConnection`.
 */
public class RemoteKeyboardService : InputMethodService() {
  private val mainHandler = Handler(Looper.getMainLooper())

  override fun onCreate() {
    super.onCreate()
    RemoteKeyboardBus.register(this)
  }

  override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
    super.onStartInput(attribute, restarting)
    RemoteKeyboardBus.register(this)
  }

  override fun onFinishInput() {
    super.onFinishInput()
  }

  override fun onDestroy() {
    RemoteKeyboardBus.unregister(this)
    super.onDestroy()
  }

  override fun onCreateInputView(): View {
    val density = resources.displayMetrics.density
    val padH = (16f * density).toInt()
    val padV = (10f * density).toInt()
    val container =
        LinearLayout(this).apply {
          orientation = LinearLayout.HORIZONTAL
          gravity = Gravity.CENTER_VERTICAL
          setPadding(padH, padV, padH, padV)
          val bgTyped = TypedValue()
          if (theme.resolveAttribute(android.R.attr.colorBackground, bgTyped, true)) {
            setBackgroundColor(bgTyped.data)
          }
        }
    val label =
        TextView(this).apply {
          text = getString(R.string.ime_active_banner)
          layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
    val switchButton =
        Button(this).apply {
          text = getString(R.string.ime_switch_keyboard)
          setOnClickListener { showInputMethodPicker(this@RemoteKeyboardService) }
        }
    container.addView(label)
    container.addView(switchButton)
    return container
  }

  internal fun dispatchRemoteInput(
      text: String?,
      key: String?,
      clear: Boolean,
      timeoutMs: Long,
  ): Boolean {
    if (Looper.myLooper() == Looper.getMainLooper()) {
      return applyOnMainThread(text = text, key = key, clear = clear)
    }
    val done = CountDownLatch(1)
    val ok = AtomicBoolean(false)
    mainHandler.post {
      try {
        ok.set(applyOnMainThread(text = text, key = key, clear = clear))
      } finally {
        done.countDown()
      }
    }
    return done.await(timeoutMs, TimeUnit.MILLISECONDS) && ok.get()
  }

  private fun applyOnMainThread(text: String?, key: String?, clear: Boolean): Boolean {
    val ic = currentInputConnection ?: return false
    ic.beginBatchEdit()
    return try {
      if (clear) {
        val before = ic.getTextBeforeCursor(4096, 0)?.length ?: 0
        val after = ic.getTextAfterCursor(4096, 0)?.length ?: 0
        if (before > 0 || after > 0) {
          ic.deleteSurroundingText(before, after)
        }
      }
      if (!text.isNullOrEmpty()) {
        ic.commitText(text, 1)
      }
      if (key != null) {
        val keyCode = keyCodeForNormalizedKey(key) ?: return false
        ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
        ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, keyCode))
      }
      true
    } finally {
      ic.endBatchEdit()
    }
  }

  public companion object {
    public fun componentName(context: Context): ComponentName =
        ComponentName(context, RemoteKeyboardService::class.java)

    public fun isEnabledInSettings(context: Context): Boolean {
      val target = componentName(context)
      val imm = context.getSystemService(InputMethodManager::class.java)
      if (imm != null && imm.enabledInputMethodList.any { it.component == target }) {
        return true
      }
      val raw =
          runCatching {
                Settings.Secure.getString(
                    context.contentResolver, Settings.Secure.ENABLED_INPUT_METHODS)
              }
              .getOrNull()
              .orEmpty()
      val shortName = target.flattenToShortString()
      val fullName = target.flattenToString()
      return raw.split(':').any { entry ->
        val id = entry.substringBefore(';').trim()
        id == shortName || id == fullName
      }
    }

    public fun isSelected(context: Context): Boolean {
      if (RemoteKeyboardBus.isServiceActive()) return true
      val target = componentName(context)
      val current =
          runCatching {
                Settings.Secure.getString(
                    context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
              }
              .getOrNull()
              ?.trim()
              .orEmpty()
      return current == target.flattenToShortString() || current == target.flattenToString()
    }

    public fun openInputMethodSettings(context: Context) {
      runCatching {
            context.startActivity(
                Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
          }
          .onFailure {
            runCatching {
              context.startActivity(
                  Intent(
                          Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                          Uri.fromParts("package", context.packageName, null),
                      )
                      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
          }
    }

    public fun showInputMethodPicker(context: Context) {
      val imm = context.getSystemService(InputMethodManager::class.java) ?: return
      imm.showInputMethodPicker()
    }

    internal fun keyCodeForNormalizedKey(key: String): Int? =
        when (key) {
          "enter" -> KeyEvent.KEYCODE_ENTER
          "backspace" -> KeyEvent.KEYCODE_DEL
          "forward_delete" -> KeyEvent.KEYCODE_FORWARD_DEL
          "tab" -> KeyEvent.KEYCODE_TAB
          "space" -> KeyEvent.KEYCODE_SPACE
          "escape" -> KeyEvent.KEYCODE_ESCAPE
          "up" -> KeyEvent.KEYCODE_DPAD_UP
          "down" -> KeyEvent.KEYCODE_DPAD_DOWN
          "left" -> KeyEvent.KEYCODE_DPAD_LEFT
          "right" -> KeyEvent.KEYCODE_DPAD_RIGHT
          "home" -> KeyEvent.KEYCODE_MOVE_HOME
          "end" -> KeyEvent.KEYCODE_MOVE_END
          else -> null
        }
  }
}
