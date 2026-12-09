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

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.graphics.Bitmap
import android.os.Handler
import android.os.Looper
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Label
import dev.vitruvian.design.OptionSheet
import dev.vitruvian.design.Plate
import dev.vitruvian.design.SheetOption
import dev.vitruvian.design.Space
import dev.vitruvian.design.Status
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VSwitch
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianIcons
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.remote.shell.DeviceLayout
import dev.vitruvian.remote.state.Derive
import dev.vitruvian.remote.state.HubWire
import dev.vitruvian.remote.state.RemoteState
import dev.vitruvian.remote.state.Screen

private const val POWER_BRIDGE_NAME: String = "VitruvianRemotePower"
private const val DIMMED_BRIGHTNESS: Float = 0.01f
private const val POWER_HOOK_SCRIPT: String =
    """
    (function() {
      if (window.__vhubPowerHooked) return;
      window.__vhubPowerHooked = true;
      function attach(es) {
        if (!es || es.__vhubAttached) return es;
        es.__vhubAttached = true;
        es.addEventListener('power', function(ev) {
          try {
            var payload = JSON.parse(ev.data || '{}');
            if (payload && typeof payload.state === 'string' && window.$POWER_BRIDGE_NAME) {
              window.$POWER_BRIDGE_NAME.onPowerState(payload.state);
            }
          } catch (_) {}
        });
        return es;
      }
      var OrigES = window.EventSource;
      if (typeof OrigES === 'function') {
        var PatchedES = function(url, cfg) {
          return attach(cfg !== undefined ? new OrigES(url, cfg) : new OrigES(url));
        };
        PatchedES.prototype = OrigES.prototype;
        PatchedES.CONNECTING = OrigES.CONNECTING;
        PatchedES.OPEN = OrigES.OPEN;
        PatchedES.CLOSED = OrigES.CLOSED;
        window.EventSource = PatchedES;
      }
    })();
    """

private class HubPowerBridge(private val onPowerStateChange: (String) -> Unit) {
  @JavascriptInterface
  public fun onPowerState(state: String) {
    onPowerStateChange(state)
  }
}

private tailrec fun Context.findActivity(): Activity? =
    when (this) {
      is Activity -> this
      is ContextWrapper -> baseContext.findActivity()
      else -> null
    }

/**
 * Full-screen immersive DashHub viewer for desk-stand, folded, unfolded, and tabletop postures.
 *
 * Uses Android's built-in `WebView` with a JS EventSource hook so Mac sleep/wake power events dim
 * and restore the screen automatically, while locking cross-origin navigation out to the phone's
 * external browser.
 */
@Composable
public fun HubScreen(state: RemoteState, layout: DeviceLayout) {
  val colors = Vitruvian
  val context = LocalContext.current
  val view = LocalView.current
  val activity = remember(context) { context.findActivity() }
  val density = LocalDensity.current

  var controlsOpen by remember { mutableStateOf(false) }
  var profileSheetOpen by remember { mutableStateOf(false) }
  var macSleeping by remember { mutableStateOf(false) }
  var webLoadError by remember { mutableStateOf<String?>(null) }

  // Back press reveals the collapsible controls first when hidden, then exits Hub. A status card
  // (no page, or a page that failed) already carries its own buttons, so there Back exits at once.
  BackHandler {
    val showingCard =
        state.isUnpaired ||
            state.agentUrl.isBlank() ||
            !state.paired ||
            state.hubSessionUrl == null ||
            webLoadError != null
    if (showingCard) {
      state.closeHub()
    } else if (!controlsOpen) {
      controlsOpen = true
    } else {
      state.closeHub()
    }
  }

  // Ensure a session is minted whenever Hub becomes active or pairing/host changes.
  LaunchedEffect(state.selectedHostId, state.paired, state.hubShow) {
    webLoadError = null
    if (state.agentUrl.isNotBlank() &&
        state.paired &&
        state.hubSessionUrl == null &&
        !state.hubLoading) {
      state.loadHubSession()
    }
  }

  // Immersive sticky system bars + window keep-screen-on + Mac sleep dimming.
  DisposableEffect(activity, view) {
    val window = activity?.window
    val hadKeepScreenOn =
        window != null &&
            (window.attributes.flags and WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) != 0
    val originalBrightness =
        window?.attributes?.screenBrightness ?: WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
    if (window != null) {
      val controller = WindowCompat.getInsetsController(window, view)
      controller.systemBarsBehavior =
          WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      controller.hide(WindowInsetsCompat.Type.systemBars())
    }
    onDispose {
      if (window != null) {
        val controller = WindowCompat.getInsetsController(window, view)
        controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
        controller.show(WindowInsetsCompat.Type.systemBars())
        window.attributes = window.attributes.apply { screenBrightness = originalBrightness }
        if (hadKeepScreenOn) {
          window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
          window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
      }
    }
  }

  LaunchedEffect(activity, state.hubKeepScreenOn, state.hubDimOnSleep, macSleeping) {
    val window = activity?.window ?: return@LaunchedEffect
    if (state.hubKeepScreenOn) {
      window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
    val targetBrightness =
        if (macSleeping && state.hubDimOnSleep) DIMMED_BRIGHTNESS
        else WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
    if (window.attributes.screenBrightness != targetBrightness) {
      window.attributes = window.attributes.apply { screenBrightness = targetBrightness }
    }
  }

  val sessionUrl = state.hubSessionUrl
  val hasError = state.hubError ?: webLoadError

  Box(modifier = Modifier.fillMaxSize().background(colors.bg)) {
    when {
      state.isUnpaired || state.agentUrl.isBlank() -> {
        HubStatusCard(
            title = "Pair a Mac first",
            detail =
                "Connect and pair a Mac helper in Settings to cast Vitruvian Hub on this phone.",
            tone = StatusTone.Neutral,
            primaryLabel = "Open Settings",
            onPrimary = { state.go(Screen.Hosts) },
            onExit = state::closeHub,
        )
      }
      !state.paired -> {
        HubStatusCard(
            title = "Not paired with ${state.hostShortName}",
            detail = Derive.notPairedText(state.hostShortName),
            tone = StatusTone.Warn,
            primaryLabel = "Open Settings",
            onPrimary = { state.go(Screen.Hosts) },
            onExit = state::closeHub,
        )
      }
      hasError != null && sessionUrl == null -> {
        HubStatusCard(
            title = "Vitruvian Hub unavailable",
            detail = hasError,
            tone = StatusTone.Warn,
            primaryLabel = "Retry",
            onPrimary = {
              webLoadError = null
              state.loadHubSession()
            },
            onExit = state::closeHub,
        )
      }
      sessionUrl == null -> {
        HubStatusCard(
            title = "Opening Vitruvian Hub…",
            detail = "Minting a session on ${state.hostShortName}",
            tone = StatusTone.Neutral,
            primaryLabel = "Retry",
            onPrimary = state::loadHubSession,
            onExit = state::closeHub,
        )
      }
      else -> {
        val topPaneHeight =
            if (layout.isTabletop && controlsOpen && layout.hingeBottomPx != null) {
              with(density) { layout.hingeBottomPx.toDp() }
            } else {
              null
            }
        val webModifier =
            if (topPaneHeight != null) {
              Modifier.fillMaxWidth().height(topPaneHeight).align(Alignment.TopCenter)
            } else {
              Modifier.fillMaxSize()
            }
        Box(modifier = webModifier) {
          HubWebView(
              url = sessionUrl,
              activeOrigin = state.hubActiveOrigin,
              reloadNonce = state.hubReloadNonce,
              onPowerState = { powerState ->
                when (powerState.lowercase()) {
                  "sleep" -> macSleeping = true
                  "wake" -> macSleeping = false
                }
              },
              onOpenExternal = { externalUrl -> state.openExternalUrl(externalUrl) },
              onError = { message -> webLoadError = message },
              onHttpError = { requestUrl, isMainFrame, status ->
                when (HubWire.httpErrorAction(
                    requestUrl, isMainFrame, status, state.hubActiveOrigin)) {
                  HubWire.HttpErrorAction.Renew -> {
                    webLoadError = null
                    state.renewExpiredHubSession()
                  }
                  HubWire.HttpErrorAction.Show -> webLoadError = HubWire.httpErrorText(status)
                  HubWire.HttpErrorAction.Ignore -> Unit
                }
              },
          )
          if (webLoadError != null) {
            HubStatusCard(
                title = "Could not load Vitruvian Hub",
                detail = webLoadError.orEmpty(),
                tone = StatusTone.Warn,
                primaryLabel = "Reload",
                onPrimary = {
                  webLoadError = null
                  state.reloadHub()
                },
                onExit = state::closeHub,
            )
          }
        }
      }
    }

    // Subtle dim badge when Mac sleep dimmed the display so one tap restores brightness locally.
    if (macSleeping && state.hubDimOnSleep) {
      Box(
          modifier =
              Modifier.align(Alignment.TopStart)
                  .windowInsetsPadding(WindowInsets.safeDrawing)
                  .padding(Space.s3),
      ) {
        Tag(
            text = "Mac asleep · tap to wake",
            tone = TagTone.Outline,
            onClick = { macSleeping = false },
        )
      }
    }

    // Subtle top-right toggle pill & posture-aware collapsible overlay bar.
    HubOverlayContainer(
        layout = layout,
        controlsOpen = controlsOpen,
        onToggleControls = { controlsOpen = !controlsOpen },
        state = state,
        onOpenProfiles = { profileSheetOpen = true },
    )
  }

  if (profileSheetOpen) {
    val options = state.hubOptions
    OptionSheet(
        title = "Hub view",
        options =
            options.map { (key, label) ->
              SheetOption(label = label, selected = key == state.hubShow)
            },
        onSelect = { index -> options.getOrNull(index)?.first?.let(state::selectHubShow) },
        onDismissRequest = { profileSheetOpen = false },
    )
  }
}

@Composable
private fun HubStatusCard(
    title: String,
    detail: String,
    tone: StatusTone,
    primaryLabel: String,
    onPrimary: () -> Unit,
    onExit: () -> Unit,
) {
  val colors = Vitruvian
  Box(
      modifier =
          Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(Space.s4),
      contentAlignment = Alignment.Center,
  ) {
    Plate(modifier = Modifier.fillMaxWidth()) {
      Column(
          modifier = Modifier.padding(Space.s4),
          verticalArrangement = Arrangement.spacedBy(Space.s3),
      ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
          Label("Vitruvian Hub")
          Status(tone = tone, text = title)
        }
        VText(text = detail, style = VitruvianType.body, color = colors.textDim)
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(Space.s3),
        ) {
          VButton(
              label = primaryLabel,
              onClick = onPrimary,
              modifier = Modifier.weight(1f),
              variant = ButtonVariant.Primary,
          )
          VButton(
              label = "Exit",
              onClick = onExit,
              modifier = Modifier.weight(1f),
              variant = ButtonVariant.Secondary,
          )
        }
      }
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HubOverlayContainer(
    layout: DeviceLayout,
    controlsOpen: Boolean,
    onToggleControls: () -> Unit,
    state: RemoteState,
    onOpenProfiles: () -> Unit,
) {
  val density = LocalDensity.current
  val overlayAlignment =
      if (layout.isTabletop && controlsOpen) Alignment.BottomCenter else Alignment.TopEnd
  val postureModifier =
      when {
        layout.isBook && layout.hingeRightPx != null -> {
          val startDp = with(density) { layout.hingeRightPx.toDp() }
          Modifier.fillMaxSize().padding(start = startDp)
        }
        else -> Modifier.fillMaxSize()
      }

  Box(modifier = postureModifier.windowInsetsPadding(WindowInsets.safeDrawing).padding(Space.s3)) {
    if (!controlsOpen) {
      Tag(
          text = "Hub",
          tone = TagTone.Outline,
          onClick = onToggleControls,
          modifier = Modifier.align(Alignment.TopEnd),
      )
    } else {
      Box(modifier = Modifier.align(overlayAlignment)) {
        Plate(modifier = Modifier.fillMaxWidth()) {
          Column(
              modifier = Modifier.padding(Space.s3),
              verticalArrangement = Arrangement.spacedBy(Space.s3),
          ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
              Label("Vitruvian Hub · ${state.hostShortName}")
              Tag(
                  text = "Hide",
                  tone = TagTone.Outline,
                  onClick = onToggleControls,
              )
            }
            BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
              FlowRow(
                  modifier = Modifier.fillMaxWidth(),
                  horizontalArrangement = Arrangement.spacedBy(Space.s4),
                  verticalArrangement = Arrangement.spacedBy(Space.s2),
              ) {
                VSwitch(
                    checked = state.hubKeepScreenOn,
                    onCheckedChange = state::updateHubKeepScreenOn,
                    label = "Keep screen on",
                )
                VSwitch(
                    checked = state.hubDimOnSleep,
                    onCheckedChange = state::updateHubDimOnSleep,
                    label = "Dim on Mac sleep",
                )
              }
            }
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(Space.s2),
                verticalArrangement = Arrangement.spacedBy(Space.s2),
            ) {
              VButton(
                  label = state.hubSelectedLabel,
                  onClick = onOpenProfiles,
                  trailingIcon = VitruvianIcons.CHEVRON_DOWN,
                  variant = ButtonVariant.Secondary,
                  contentPadding = PaddingValues(horizontal = Space.s3),
              )
              VButton(
                  label = "Reload",
                  onClick = state::reloadHub,
                  icon = VitruvianIcons.REFRESH,
                  variant = ButtonVariant.Secondary,
                  contentPadding = PaddingValues(horizontal = Space.s3),
              )
              VButton(
                  label = "Exit",
                  onClick = state::closeHub,
                  icon = VitruvianIcons.CLOSE,
                  variant = ButtonVariant.Danger,
                  contentPadding = PaddingValues(horizontal = Space.s3),
              )
            }
          }
        }
      }
    }
  }
}

@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun HubWebView(
    url: String,
    activeOrigin: String?,
    reloadNonce: Int,
    onPowerState: (String) -> Unit,
    onOpenExternal: (String) -> Unit,
    onError: (String) -> Unit,
    onHttpError: (requestUrl: String?, isMainFrame: Boolean, status: Int) -> Unit,
) {
  val context = LocalContext.current
  val mainHandler = remember { Handler(Looper.getMainLooper()) }
  val latestOnPowerState by rememberUpdatedState(onPowerState)
  val latestOnOpenExternal by rememberUpdatedState(onOpenExternal)
  val latestOnError by rememberUpdatedState(onError)
  val latestOnHttpError by rememberUpdatedState(onHttpError)
  var loadedUrl by remember { mutableStateOf("") }
  var handledReloadNonce by remember { mutableIntStateOf(reloadNonce) }

  val webView =
      remember(context) {
        WebView(context).apply {
          layoutParams =
              ViewGroup.LayoutParams(
                  ViewGroup.LayoutParams.MATCH_PARENT,
                  ViewGroup.LayoutParams.MATCH_PARENT,
              )
          settings.javaScriptEnabled = true
          settings.domStorageEnabled = true
          settings.useWideViewPort = true
          settings.loadWithOverviewMode = true
          settings.mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
          settings.mediaPlaybackRequiresUserGesture = false
          addJavascriptInterface(
              HubPowerBridge { powerState -> mainHandler.post { latestOnPowerState(powerState) } },
              POWER_BRIDGE_NAME,
          )
        }
      }

  DisposableEffect(webView) {
    onDispose {
      webView.stopLoading()
      webView.loadUrl("about:blank")
      webView.removeJavascriptInterface(POWER_BRIDGE_NAME)
      webView.destroy()
    }
  }

  AndroidView(
      factory = { webView },
      modifier = Modifier.fillMaxSize(),
      update = { view ->
        view.webViewClient =
            object : WebViewClient() {
              override fun shouldOverrideUrlLoading(
                  wv: WebView?,
                  request: WebResourceRequest?,
              ): Boolean {
                val target = request?.url?.toString().orEmpty()
                if (target.isBlank()) return false
                if (HubWire.isSameOrigin(target, activeOrigin)) {
                  return false
                }
                latestOnOpenExternal(target)
                return true
              }

              override fun onPageStarted(wv: WebView?, pageUrl: String?, favicon: Bitmap?) {
                super.onPageStarted(wv, pageUrl, favicon)
                wv?.evaluateJavascript(POWER_HOOK_SCRIPT, null)
              }

              override fun onPageFinished(wv: WebView?, pageUrl: String?) {
                super.onPageFinished(wv, pageUrl)
                wv?.evaluateJavascript(POWER_HOOK_SCRIPT, null)
              }

              override fun onReceivedError(
                  wv: WebView?,
                  request: WebResourceRequest?,
                  error: WebResourceError?,
              ) {
                super.onReceivedError(wv, request, error)
                if (request?.isForMainFrame == true) {
                  val desc = error?.description?.toString()?.ifBlank { null }
                  latestOnError(desc ?: "Unable to load Vitruvian Hub")
                }
              }

              // HTTP errors are not load errors to WebView: without this, the helper's
              // `{"error":"invalid or expired hub session"}` body is shown as the page.
              override fun onReceivedHttpError(
                  wv: WebView?,
                  request: WebResourceRequest?,
                  errorResponse: WebResourceResponse?,
              ) {
                super.onReceivedHttpError(wv, request, errorResponse)
                val status = errorResponse?.statusCode ?: return
                latestOnHttpError(request?.url?.toString(), request?.isForMainFrame == true, status)
              }
            }
        if (loadedUrl != url) {
          loadedUrl = url
          handledReloadNonce = reloadNonce
          view.loadUrl(url)
        } else if (handledReloadNonce != reloadNonce) {
          handledReloadNonce = reloadNonce
          view.reload()
        }
      },
  )
}
