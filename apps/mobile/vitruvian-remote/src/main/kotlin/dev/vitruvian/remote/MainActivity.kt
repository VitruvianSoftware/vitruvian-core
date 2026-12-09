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

package dev.vitruvian.remote

import android.Manifest
import android.app.ActivityManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.vitruvian.remote.bridge.BridgeHub
import dev.vitruvian.remote.bridge.BridgePermissions
import dev.vitruvian.remote.bridge.PhoneBridgeService
import dev.vitruvian.remote.bridge.PhoneTools
import dev.vitruvian.remote.files.SafFileTools
import dev.vitruvian.remote.hid.BluetoothHidTransport
import dev.vitruvian.remote.hid.HidAction
import dev.vitruvian.remote.ime.RemoteKeyboardService
import dev.vitruvian.remote.state.AgentClient
import dev.vitruvian.remote.state.AppInfo
import dev.vitruvian.remote.state.BluetoothControl
import dev.vitruvian.remote.state.BridgeControl
import dev.vitruvian.remote.state.BridgePending
import dev.vitruvian.remote.state.BridgePermissionState
import dev.vitruvian.remote.state.BridgeRestartPolicy
import dev.vitruvian.remote.state.BridgeStatus
import dev.vitruvian.remote.state.DeepLink
import dev.vitruvian.remote.state.Derive
import dev.vitruvian.remote.state.DialogKind
import dev.vitruvian.remote.state.ImeControl
import dev.vitruvian.remote.state.ImeStatus
import dev.vitruvian.remote.state.Notifier
import dev.vitruvian.remote.state.Persistence
import dev.vitruvian.remote.state.PhoneClipboard
import dev.vitruvian.remote.state.PhoneVoiceOption
import dev.vitruvian.remote.state.PhoneVoices
import dev.vitruvian.remote.state.RemoteState
import dev.vitruvian.remote.state.SafControl
import dev.vitruvian.remote.state.SafRootSummary
import dev.vitruvian.remote.state.Screen
import dev.vitruvian.remote.state.TrustDuration
import dev.vitruvian.remote.update.AppUpdater
import io.sentry.android.core.SentryAndroid
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout

/**
 * The single activity.
 *
 * Edge-to-edge because the shell draws its own bars and applies the safe insets to them itself -
 * the language's 55 dp top bar is 55 dp *plus* the status inset, not 55 dp inclusive of it.
 */
public class MainActivity : ComponentActivity() {

  private lateinit var persistence: Persistence
  private lateinit var hid: BluetoothHidTransport
  private lateinit var state: RemoteState
  private var handledIntentKey: String? = null
  private var pendingTileClipboardPush: Boolean = false

  /** Backed by [Persistence] so "not asked yet" vs permanent denial stay distinguishable. */
  private var askedForBluetooth = false
  private var pendingBluetoothPermissionCallback: ((Boolean, Boolean) -> Unit)? = null
  /**
   * Whether this install has ever asked for `POST_NOTIFICATIONS`. Backed by [Persistence] so we can
   * distinguish "not asked yet" (`shouldShowRationale == false`) from "permanently blocked".
   */
  private var askedForNotifications = false
  private var pendingNotificationPermissionCallback: ((Boolean, Boolean) -> Unit)? = null

  /**
   * The bridge's runtime permissions, one row at a time.
   *
   * One launcher for all six because the Grant buttons are pressed one at a time and each row names
   * its own permission; asking for six at once would produce a stack of dialogs for capabilities
   * the user may only want one of.
   */
  private val requestBridgePermission =
      registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        // Either way, re-read: a denial must turn the row red rather than
        // leaving it looking as though the Grant is still pending.
        state.refreshBridgePermissions()
      }

  private val bridgeListener: () -> Unit = {
    // The hub is written from the service's IO threads and from a broadcast
    // receiver; Compose state may only be touched from the main one.
    runOnUiThread { pushBridgeStatus() }
  }

  private val hubCommandListener: BridgeHub.HubCommandListener =
      object : BridgeHub.HubCommandListener {
        override fun onHubOpen(show: String?, title: String?) {
          runOnUiThread {
            BridgeHub.cancelHubCastNotification(this@MainActivity)
            state.openHub(show)
          }
        }

        override fun onHubClose() {
          runOnUiThread {
            BridgeHub.cancelHubCastNotification(this@MainActivity)
            state.closeHub()
          }
        }
      }

  private val requestNotifications =
      registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val callback = pendingNotificationPermissionCallback
        pendingNotificationPermissionCallback = null
        askedForNotifications = true
        persistence.askedForNotifications = true
        val reallyGranted = granted && hasPostNotificationsPermission()
        val shouldShowRationale = !reallyGranted && shouldShowPostNotificationsRationale()
        if (reallyGranted && BridgeHub.enabled()) {
          // The service re-posts its foreground notice on start (PhoneBridgeService.kt:108).
          PhoneBridgeService.start(this)
        }
        callback?.invoke(reallyGranted, shouldShowRationale)
      }

  // Registered unconditionally: a launcher must exist before onCreate returns,
  // so it cannot be created lazily inside the version check below.
  private val requestBluetooth =
      registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val callback = pendingBluetoothPermissionCallback
        pendingBluetoothPermissionCallback = null
        askedForBluetooth = true
        persistence.askedForBluetooth = true
        val reallyGranted = granted && hid.hasConnectPermission()
        val shouldShowRationale = !reallyGranted && shouldShowBluetoothRationale()
        if (reallyGranted) hid.start()
        state.refreshBluetoothStatus()
        callback?.invoke(reallyGranted, shouldShowRationale)
      }

  private val enableBluetoothLauncher =
      registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (hid.isBluetoothEnabled()) hid.start()
        state.refreshBluetoothStatus()
      }

  private val openSafTreeLauncher =
      registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
          SafFileTools.persistTreeGrant(this, uri)
          state.refreshSafRoots()
        }
      }

  private val bluetoothReceiver =
      object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
          if (hid.isBluetoothEnabled()) hid.start()
          state.refreshBluetoothStatus()
        }
      }

  private fun readAppVersion(): String {
    val rawVersion =
        runCatching {
              val info =
                  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    packageManager.getPackageInfo(
                        packageName,
                        PackageManager.PackageInfoFlags.of(0),
                    )
                  } else {
                    @Suppress("DEPRECATION") packageManager.getPackageInfo(packageName, 0)
                  }
              info.versionName
            }
            .getOrNull()
    return AppInfo.normalizeVersion(rawVersion)
  }

  private fun readCrashReportDeviceDetails(): AppInfo.CrashReportDeviceDetails {
    val metrics = runCatching { resources?.displayMetrics }.getOrNull()
    val memorySizeBytes =
        runCatching {
              val manager = getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
              if (manager != null) {
                ActivityManager.MemoryInfo()
                    .also { manager.getMemoryInfo(it) }
                    .totalMem
                    .takeIf { it > 0L }
              } else {
                null
              }
            }
            .getOrNull()
    return AppInfo.CrashReportDeviceDetails(
        androidRelease = Build.VERSION.RELEASE.orEmpty(),
        model = Build.MODEL.orEmpty(),
        screenWidthPx = metrics?.widthPixels?.takeIf { it > 0 },
        screenHeightPx = metrics?.heightPixels?.takeIf { it > 0 },
        memorySizeBytes = memorySizeBytes,
    )
  }

  private fun configureSentry(enabled: Boolean, appVersion: String) {
    if (!enabled) {
      AppInfo.disableCrashReporting(cacheDir)
      return
    }
    val sentryDsn = System.getenv("SENTRY_DSN") ?: AppInfo.DEFAULT_SENTRY_DSN
    val device = readCrashReportDeviceDetails()
    SentryAndroid.init(this) { options ->
      AppInfo.configureSentryOptions(
          options = options,
          dsn = sentryDsn,
          appVersion = appVersion,
          device = device,
          appCacheDir = cacheDir,
      )
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    persistence = Persistence(this)
    val appVersion = readAppVersion()
    if (persistence.sendCrashReports) {
      configureSentry(enabled = true, appVersion = appVersion)
    } else {
      AppInfo.clearSentryCache(cacheDir)
    }
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // A remote that blanks itself mid-use is not a remote. The phone is being
    // held and looked at for the whole time it is in the foreground, and the
    // system idle timeout has no way to know that -- it sees no touches while
    // you watch the Mac react. Released automatically when the activity leaves
    // the foreground, so it costs nothing when the app is not on screen.
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

    askedForNotifications = persistence.askedForNotifications
    askedForBluetooth = persistence.askedForBluetooth
    // The state holder is created first so the transport can report link
    // changes straight into it -- that is what drives the trackpad caption
    // between "drag to move" and "not connected".
    hid = BluetoothHidTransport(this) { link -> state.onHidLinkChanged(link) }
    // Before the state, because the state reads the bridge's permission rows
    // the first time the Hosts screen composes.
    BridgeHub.attach(this)
    state =
        RemoteState(
            persistence = persistence,
            hid = hid,
            phoneClipboard = SystemClipboard(this),
            notifier =
                ShadeNotifier(
                    context = this,
                    hasPermission = ::hasPostNotificationsPermission,
                    hasAsked = ::hasAskedForPostNotifications,
                    shouldShowRationale = ::shouldShowPostNotificationsRationale,
                    ensurePermission = ::ensurePostNotificationsPermission,
                ),
            bridge = ServiceBridge(),
            openUrl = { url -> PhoneTools.openUrl(this, url).isSuccess },
            appVersion = appVersion,
            androidRelease = Build.VERSION.RELEASE.orEmpty(),
            deviceModel = Build.MODEL.orEmpty(),
            onCrashReportsChanged = { enabled -> configureSentry(enabled, appVersion) },
            bluetooth =
                ActivityBluetoothControl(
                    context = this,
                    hid = hid,
                    hasAsked = ::hasAskedForBluetoothPermission,
                    shouldShowRationale = ::shouldShowBluetoothRationale,
                    ensurePermission = ::ensureBluetoothPermission,
                    enableBluetooth = ::requestEnableBluetoothSystem,
                ),
            updates = AppUpdater(this),
            phoneVoices = DevicePhoneVoices(),
            saf =
                object : SafControl {
                  override fun roots(): List<SafRootSummary> =
                      SafFileTools.listGrantedRoots(this@MainActivity)

                  override fun requestAddFolder() {
                    openSafTreeLauncher.launch(null)
                  }

                  override fun revokeFolder(rootId: String): Boolean =
                      SafFileTools.revokeTreeGrant(this@MainActivity, rootId)
                },
            ime =
                object : ImeControl {
                  override fun status(): ImeStatus =
                      ImeStatus(
                          enabled = RemoteKeyboardService.isEnabledInSettings(this@MainActivity),
                          selected = RemoteKeyboardService.isSelected(this@MainActivity),
                      )

                  override fun openSettings() {
                    RemoteKeyboardService.openInputMethodSettings(this@MainActivity)
                  }

                  override fun showPicker() {
                    RemoteKeyboardService.showInputMethodPicker(this@MainActivity)
                  }
                },
        )
    BridgeHub.addListener(bridgeListener)
    BridgeHub.addHubListener(hubCommandListener)
    pushBridgeStatus()
    // The system kills a foreground service under memory pressure and does not
    // always bring it back. Starting it here means opening the app repairs a
    // bridge that went quiet, which is otherwise invisible from the phone.
    if (BridgeRestartPolicy.shouldStartOnForeground(
        bridgeEnabled = BridgeHub.enabled(),
        serviceRunning = PhoneBridgeService.running,
    )) {
      // Not "off": the service has not run yet, and "off" while switched on
      // reads as a stopped service -- a false alarm for the second it takes.
      if (!BridgeHub.linked) BridgeHub.setLink(false, "starting…")
      PhoneBridgeService.start(this)
    }
    setContent { RemoteApp(state) }
    handledIntentKey = savedInstanceState?.getString(KEY_HANDLED_INTENT)
    routeIntent(
        intent = intent,
        savedScreen = savedInstanceState?.getString(KEY_SAVED_SCREEN),
        isNewIntent = false,
    )
  }

  override fun onSaveInstanceState(outState: Bundle) {
    super.onSaveInstanceState(outState)
    if (::state.isInitialized) {
      outState.putString(KEY_SAVED_SCREEN, state.screen.name)
    }
    handledIntentKey?.let { outState.putString(KEY_HANDLED_INTENT, it) }
  }

  /** Copies the hub's view of the bridge into the state the screens read. */
  private fun pushBridgeStatus() {
    state.onBridgeStatus(
        BridgeStatus(
            enabled = BridgeHub.enabled(),
            linked = BridgeHub.linked,
            link = BridgeHub.linkStatus,
            trustUntil = BridgeHub.trustUntil,
            pending = BridgeHub.pending?.let { BridgePending(it.id, it.tool, it.question) },
            audit = BridgeHub.audit,
        ))
  }

  /**
   * The picker's port onto [PhoneTools]' ML Kit voices. Every call runs on IO: the tool's calls
   * block on the speech engine and take its lock, which an announcement may be holding.
   */
  private inner class DevicePhoneVoices : PhoneVoices {
    override suspend fun list(): List<PhoneVoiceOption> =
        withContext(Dispatchers.IO) { PhoneTools.listMlKitVoices() }

    override suspend fun download(name: String): Boolean =
        withContext(Dispatchers.IO) { PhoneTools.downloadMlKitVoice(name) }

    override suspend fun preview(name: String): String? =
        withContext(Dispatchers.IO) { PhoneTools.previewMlKitVoice(this@MainActivity, name) }

    override suspend fun choiceChanged(name: String) {
      withContext(Dispatchers.IO) { PhoneTools.reloadPreferredMlKitVoice(this@MainActivity) }
    }
  }

  /**
   * The bridge, behind the state's port.
   *
   * An inner class because granting a permission needs the activity's result launcher, which only
   * an activity can own -- everything else here is a call into the process-wide hub or the service.
   */
  private inner class ServiceBridge : BridgeControl {
    override fun setEnabled(enabled: Boolean) {
      BridgeHub.setEnabled(enabled)
      if (enabled) {
        if (!BridgeHub.linked) BridgeHub.setLink(false, "starting…")
        PhoneBridgeService.start(this@MainActivity)
      } else {
        PhoneBridgeService.stop(this@MainActivity)
      }
    }

    override fun reconnect() {
      BridgeHub.setEnabled(true)
      if (!BridgeHub.linked) BridgeHub.setLink(false, "starting…")
      PhoneBridgeService.reconnect(this@MainActivity)
    }

    override fun trust(duration: TrustDuration) {
      BridgeHub.trust(duration)
    }

    override fun endTrust() {
      BridgeHub.endTrust()
    }

    override fun answer(approved: Boolean) {
      BridgeHub.answerPending(approved)
    }

    override fun permissions(): List<BridgePermissionState> =
        BridgePermissions.ROWS.map { row ->
          BridgePermissionState(
              id = row.id,
              label = row.label,
              tools = row.tools,
              granted = BridgePermissions.granted(this@MainActivity, row),
              // True for the Settings rows too: their Grant button opens the
              // Settings page rather than raising a dialog, which beats making
              // someone read a path and go hunting for it.
              grantable = row.grantable,
              howTo = row.howTo,
          )
        }

    override fun grant(id: String) {
      val row = BridgePermissions.byId(id) ?: return
      row.permission?.let {
        requestBridgePermission.launch(it)
        return
      }
      // Notification access and the accessibility service: Android grants
      // neither from a dialog, only from its own Settings page. NEW_TASK
      // because some OEM builds put these pages in their own task, and
      // without it the back gesture would land on Settings rather than here.
      val action = row.settingsAction ?: return
      runCatching { startActivity(Intent(action).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
          // Some phones ship without the exact page. The app-details screen
          // always exists and gets the user within one tap of it, which is
          // better than a Grant button that does nothing at all.
          .onFailure {
            runCatching {
              startActivity(
                  Intent(
                          Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                          Uri.fromParts("package", packageName, null),
                      )
                      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
          }
    }
  }

  /** A deep link, or a tile, arriving at an activity that is already running. */
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    routeIntent(intent = intent, savedScreen = null, isNewIntent = true)
  }

  private fun routeIntent(intent: Intent?, savedScreen: String?, isNewIntent: Boolean) {
    val dataUri = intent?.data?.toString()
    val actionExtra = intent?.getStringExtra(EXTRA_ACTION)
    val createdAt =
        if (intent != null && intent.hasExtra(EXTRA_CREATED_AT)) {
          intent.getLongExtra(EXTRA_CREATED_AT, 0L)
        } else {
          null
        }
    val key =
        Derive.intentKey(
            dataUri = dataUri,
            actionExtra = actionExtra,
            createdAt = createdAt,
        )
    val actionable =
        Derive.hasActionableIntentData(
            dataUri = dataUri,
            actionExtra = actionExtra,
        )
    when (Derive.intentDecision(
        intentKey = key,
        savedHandledKey = handledIntentKey,
        hasActionableData = actionable,
        isNewIntent = isNewIntent,
    )) {
      Derive.IntentDecision.Handle -> {
        handledIntentKey = key
        handleIntent(intent)
      }
      Derive.IntentDecision.Restore -> {
        if (!isNewIntent) {
          state.restoreScreen(savedScreen)
        }
      }
    }
  }

  /**
   * Routes what launched us.
   *
   * Two things can: a `vitruvian-remote://<screen>` link (from a notification, this app's own or
   * the agent's ntfy `Click` header) and a Quick Settings tile, which carries an action extra
   * instead of a URL because it is asking for a key press rather than a screen.
   */
  private fun handleIntent(intent: Intent?) {
    if (intent == null) return
    val link = intent.data?.toString()
    DeepLink.screen(link)?.let { key ->
      if (key == "hub") {
        BridgeHub.cancelHubCastNotification(this)
        state.openHub(DeepLink.hubShow(link))
      } else {
        Derive.restoredScreen(key)?.let { state.go(it) }
      }
    }
    // `apps/claude` is what the agent's permission-prompt notification opens: the
    // Claude dashboard itself, where the prompt can be answered.
    DeepLink.appsModule(link)?.let(state::openLinkedModule)
    // A pairing QR code, via the agent's /pair page. Asks before it pairs.
    DeepLink.pairing(link)?.let { state.openDialog(DialogKind.PairFromQr(it)) }
    when (intent.getStringExtra(EXTRA_ACTION)) {
      ACTION_DISPLAY_SLEEP -> state.runTileAction(HidAction.DisplaySleepChord)
      ACTION_LOCK_MAC -> state.runTileAction(HidAction.LockScreen)
      ACTION_PUSH_CLIPBOARD -> {
        if (hasWindowFocus()) {
          state.pushClipboard()
        } else {
          pendingTileClipboardPush = true
        }
      }
      else -> Unit
    }
  }

  override fun onResume() {
    super.onResume()
    val hadNotifications = state.notificationsGranted
    // All three change while the app is away: permissions granted or revoked in
    // Settings (re-read by onForeground), and everything the bridge did while
    // nobody was looking.
    state.onForeground(true)
    BridgeHub.isHubForeground = state.effectiveScreen == Screen.Hub
    val needsRestart =
        BridgeRestartPolicy.shouldStartOnForeground(
            bridgeEnabled = BridgeHub.enabled(),
            serviceRunning = PhoneBridgeService.running,
        )
    val notificationsNewlyGranted =
        !hadNotifications && state.notificationsGranted && BridgeHub.enabled()
    if (needsRestart || notificationsNewlyGranted) {
      // Repairs a bridge that stopped while the activity sat in the background
      // (for example after onTimeout), or re-posts its foreground notice once
      // notification permission is granted.
      if (!BridgeHub.linked) BridgeHub.setLink(false, "starting…")
      PhoneBridgeService.start(this)
    }
    state.refreshBridgePermissions()
    pushBridgeStatus()
    // Back from "Install unknown apps" with it switched on: the update carries on.
    state.onAppResumed()
  }

  override fun onPause() {
    // From here on a finished command is worth a notification: nobody is
    // looking at the output.
    BridgeHub.isHubForeground = false
    state.onForeground(false)
    super.onPause()
  }

  override fun onStart() {
    super.onStart()
    // Unconditional: start() no-ops without the permission rather than
    // throwing, so there is one path here instead of two, and a user who
    // already granted the permission is connected before the window is even up.
    hid.start()
    val btFilter =
        IntentFilter().apply {
          addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
          addAction(BluetoothDevice.ACTION_BOND_STATE_CHANGED)
        }
    ContextCompat.registerReceiver(
        this, bluetoothReceiver, btFilter, ContextCompat.RECEIVER_EXPORTED)
    state.refreshBluetoothStatus()
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    // Refresh status when returning from the system BT/permission sheets; the runtime prompt is
    // only raised contextually when visiting the Remote tab, never at cold launch.
    if (hasFocus) {
      if (hid.isBluetoothEnabled()) hid.start()
      state.refreshBluetoothStatus()
      if (pendingTileClipboardPush) {
        pendingTileClipboardPush = false
        state.pushClipboard()
      } else {
        state.syncClipboardOnForeground()
      }
    }
  }

  private fun shouldShowBluetoothRationale(): Boolean =
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
          shouldShowRequestPermissionRationale(Manifest.permission.BLUETOOTH_CONNECT)

  private fun hasAskedForBluetoothPermission(): Boolean {
    if (hid.hasConnectPermission()) return true
    return askedForBluetooth || shouldShowBluetoothRationale()
  }

  private fun ensureBluetoothPermission(onResult: (Boolean, Boolean) -> Unit) {
    if (hid.hasConnectPermission()) {
      onResult(true, false)
      return
    }
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
      onResult(false, false)
      return
    }
    val previous = pendingBluetoothPermissionCallback
    pendingBluetoothPermissionCallback =
        if (previous == null) {
          onResult
        } else {
          { granted, shouldShowRationale ->
            previous(granted, shouldShowRationale)
            onResult(granted, shouldShowRationale)
          }
        }
    if (previous == null) {
      requestBluetooth.launch(Manifest.permission.BLUETOOTH_CONNECT)
    }
  }

  private fun requestEnableBluetoothSystem() {
    val intent = Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE)
    runCatching { enableBluetoothLauncher.launch(intent) }
        .onFailure { runCatching { startActivity(Intent(Settings.ACTION_BLUETOOTH_SETTINGS)) } }
  }

  private fun hasPostNotificationsPermission(): Boolean {
    if (!NotificationManagerCompat.from(this).areNotificationsEnabled()) return false
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
    return ContextCompat.checkSelfPermission(this, PERMISSION_POST_NOTIFICATIONS) ==
        PackageManager.PERMISSION_GRANTED
  }

  private fun shouldShowPostNotificationsRationale(): Boolean =
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
          shouldShowRequestPermissionRationale(PERMISSION_POST_NOTIFICATIONS)

  private fun hasAskedForPostNotifications(): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
      return !NotificationManagerCompat.from(this).areNotificationsEnabled()
    }
    if (ContextCompat.checkSelfPermission(this, PERMISSION_POST_NOTIFICATIONS) ==
        PackageManager.PERMISSION_GRANTED) {
      return true
    }
    return askedForNotifications || shouldShowPostNotificationsRationale()
  }

  private fun ensurePostNotificationsPermission(onResult: (Boolean, Boolean) -> Unit) {
    if (hasPostNotificationsPermission()) {
      onResult(true, false)
      return
    }
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
        ContextCompat.checkSelfPermission(this, PERMISSION_POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED) {
      askedForNotifications = true
      persistence.askedForNotifications = true
      onResult(false, false)
      return
    }
    val previous = pendingNotificationPermissionCallback
    pendingNotificationPermissionCallback =
        if (previous == null) {
          onResult
        } else {
          { granted, shouldShowRationale ->
            previous(granted, shouldShowRationale)
            onResult(granted, shouldShowRationale)
          }
        }
    if (previous == null) {
      requestNotifications.launch(PERMISSION_POST_NOTIFICATIONS)
    }
  }

  override fun onDestroy() {
    // The hub outlives this activity -- the service keeps running -- so the
    // listener has to come off or it holds a dead window forever.
    BridgeHub.removeListener(bridgeListener)
    BridgeHub.removeHubListener(hubCommandListener)
    BridgeHub.isHubForeground = false
    super.onDestroy()
  }

  override fun onStop() {
    // Give the HID profile back when we are not on screen. Holding it would
    // keep the phone advertising as a keyboard indefinitely, which is both
    // rude to the Mac and a battery cost for a remote nobody is looking at.
    runCatching { unregisterReceiver(bluetoothReceiver) }
    hid.stop()
    super.onStop()
  }

  public companion object {
    /** The extra a Quick Settings tile sets, and the two values it can carry. */
    public const val EXTRA_ACTION: String = "action"
    public const val EXTRA_CREATED_AT: String = "created_at"
    public const val ACTION_DISPLAY_SLEEP: String = Derive.ACTION_DISPLAY_SLEEP
    public const val ACTION_LOCK_MAC: String = Derive.ACTION_LOCK_MAC
    public const val ACTION_PUSH_CLIPBOARD: String = Derive.ACTION_PUSH_CLIPBOARD
    internal const val KEY_SAVED_SCREEN: String = "saved_screen"
    internal const val KEY_HANDLED_INTENT: String = "handled_intent_key"

    /**
     * `Manifest.permission.POST_NOTIFICATIONS` by name.
     *
     * Spelled out rather than referenced so this file compiles against an SDK older than 33, where
     * the constant does not exist -- the runtime check above already guards the use.
     */
    private const val PERMISSION_POST_NOTIFICATIONS = "android.permission.POST_NOTIFICATIONS"
  }
}

/**
 * The phone's notification shade, behind the model's port.
 *
 * One channel, at default importance: these are "your Mac stopped answering" and "the build you
 * started has finished", which are worth a glance and not worth a full-screen interruption.
 *
 * The channel is created on every construction because that call is idempotent -- creating a
 * channel that exists changes nothing, and there is no other moment in this app's lifecycle that is
 * guaranteed to run before the first notification.
 */
private class ShadeNotifier(
    private val context: Context,
    private val hasPermission: () -> Boolean = { true },
    private val hasAsked: () -> Boolean = { false },
    private val shouldShowRationale: () -> Boolean = { false },
    private val ensurePermission: ((Boolean, Boolean) -> Unit) -> Unit = { it(true, false) },
) : Notifier {
  init {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val manager = context.getSystemService(NotificationManager::class.java)
      val channel =
          NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_DEFAULT)
      channel.description = "Your Mac going quiet, and commands that finish in the background."
      manager?.createNotificationChannel(channel)

      // The channel HomeSpeaker announcements used before the rename. Its importance is the
      // person's choice in Android's settings, so the new channel starts from it; then the old one
      // goes, or Settings would keep listing "HomeSpeaker" next to the new name.
      val legacy = manager?.getNotificationChannel(LEGACY_CHANNEL_HOMESPEAKER_ID)
      val vitruvianSpeakerChannel =
          NotificationChannel(
              CHANNEL_SPEAKER_ID,
              CHANNEL_SPEAKER_NAME,
              legacy?.importance ?: NotificationManager.IMPORTANCE_DEFAULT,
          )
      vitruvianSpeakerChannel.description = "Announcements spoken by Vitruvian Speaker on your Mac."
      manager?.createNotificationChannel(vitruvianSpeakerChannel)
      if (legacy != null) manager.deleteNotificationChannel(LEGACY_CHANNEL_HOMESPEAKER_ID)
    }
  }

  override fun hasNotificationPermission(): Boolean = hasPermission()

  override fun hasAskedNotificationPermission(): Boolean = hasAsked()

  override fun shouldShowNotificationRationale(): Boolean = shouldShowRationale()

  override fun ensureNotificationPermission(
      onResult: (granted: Boolean, shouldShowRationale: Boolean) -> Unit,
  ) {
    ensurePermission(onResult)
  }

  override fun openNotificationSettings() {
    val intent =
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(intent) }
        .onFailure {
          val fallback =
              Intent(
                      Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                      Uri.fromParts("package", context.packageName, null),
                  )
                  .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          runCatching { context.startActivity(fallback) }
        }
  }

  override fun notify(id: String, title: String, body: String, deepLink: String) {
    if (!hasNotificationPermission()) return
    val intent =
        Intent(Intent.ACTION_VIEW, Uri.parse(deepLink), context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(MainActivity.EXTRA_CREATED_AT, SystemClock.elapsedRealtimeNanos())
    val pending =
        PendingIntent.getActivity(
            context,
            id.hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    val notification =
        NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(pending)
            .setAutoCancel(true)
            .build()
    // Wrapped: posting without POST_NOTIFICATIONS throws nothing on most
    // builds but has thrown SecurityException on some, and a notification is
    // never important enough to take the app down with it.
    runCatching { NotificationManagerCompat.from(context).notify(id, id.hashCode(), notification) }
  }

  override fun notifyAnnouncement(id: String, text: String) {
    if (!hasNotificationPermission()) return
    // One notification slot: each announcement replaces the last, so the shade never fills up and
    // turning mirroring off (one cancel) clears everything this feature posted.
    val notificationId = VitruvianSpeakerNotificationReceiver.MIRROR_NOTIFICATION_ID
    val openIntent =
        Intent(
                Intent.ACTION_VIEW,
                Uri.parse("vitruvian-remote://apps/speaker"),
                context,
                MainActivity::class.java,
            )
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(MainActivity.EXTRA_CREATED_AT, SystemClock.elapsedRealtimeNanos())
    val openPending =
        PendingIntent.getActivity(
            context,
            notificationId,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    val replayPending =
        actionPendingIntent(
            action = VitruvianSpeakerNotificationReceiver.ACTION_REPLAY,
            requestCode = notificationId xor 0x101,
            announcementId = id,
            announcementText = text,
            notificationId = notificationId,
        )
    val mutePending =
        actionPendingIntent(
            action = VitruvianSpeakerNotificationReceiver.ACTION_MUTE,
            requestCode = notificationId xor 0x202,
            announcementId = id,
            announcementText = text,
            notificationId = notificationId,
        )
    val notification =
        NotificationCompat.Builder(context, CHANNEL_SPEAKER_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("Vitruvian Speaker")
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(openPending)
            .setAutoCancel(true)
            .addAction(0, "Replay", replayPending)
            .addAction(0, "Mute", mutePending)
            .build()
    runCatching {
      NotificationManagerCompat.from(context)
          .notify(
              VitruvianSpeakerNotificationReceiver.NOTIFICATION_TAG, notificationId, notification)
    }
  }

  override fun cancelAnnouncement(id: String) {
    runCatching {
      NotificationManagerCompat.from(context)
          .cancel(
              VitruvianSpeakerNotificationReceiver.NOTIFICATION_TAG,
              VitruvianSpeakerNotificationReceiver.MIRROR_NOTIFICATION_ID)
    }
  }

  private fun actionPendingIntent(
      action: String,
      requestCode: Int,
      announcementId: String,
      announcementText: String,
      notificationId: Int,
  ): PendingIntent {
    val intent =
        Intent(context, VitruvianSpeakerNotificationReceiver::class.java)
            .setAction(action)
            .putExtra(VitruvianSpeakerNotificationReceiver.EXTRA_ANNOUNCEMENT_ID, announcementId)
            .putExtra(
                VitruvianSpeakerNotificationReceiver.EXTRA_ANNOUNCEMENT_TEXT, announcementText)
            .putExtra(VitruvianSpeakerNotificationReceiver.EXTRA_NOTIFICATION_ID, notificationId)
    return PendingIntent.getBroadcast(
        context,
        requestCode,
        intent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
  }

  private companion object {
    const val CHANNEL_ID = "vitruvian-remote"
    const val CHANNEL_NAME = "Vitruvian Remote"
    const val CHANNEL_SPEAKER_ID = "vitruvian-speaker-announcements"

    /** The announcements channel before the rename; removed when the app starts. */
    const val LEGACY_CHANNEL_HOMESPEAKER_ID = "vitruvian-homespeaker-announcements"
    const val CHANNEL_SPEAKER_NAME = "Vitruvian Speaker announcements"
  }
}

/**
 * Handles the "Replay" and "Mute" action buttons on a Vitruvian Speaker announcement notification
 * off the main thread with a 3-second timeout, then cancels the notification.
 */
public class VitruvianSpeakerNotificationReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val action = intent.action ?: return
    val announcementId = intent.getStringExtra(EXTRA_ANNOUNCEMENT_ID).orEmpty()
    val announcementText = intent.getStringExtra(EXTRA_ANNOUNCEMENT_TEXT).orEmpty()
    val notificationId = intent.getIntExtra(EXTRA_NOTIFICATION_ID, MIRROR_NOTIFICATION_ID)
    val pendingResult = goAsync()
    val appContext = context.applicationContext
    CoroutineScope(Dispatchers.IO).launch {
      try {
        val store = Persistence(appContext)
        val hosts = store.hosts
        val selectedId = store.selectedHostId
        val host = hosts.firstOrNull { it.id == selectedId } ?: hosts.firstOrNull()
        if (host != null && host.url.isNotBlank() && host.token.isNotBlank()) {
          val client = AgentClient.forHost(host)
          runCatching {
            withTimeout(ACTION_TIMEOUT_MS) {
              when (action) {
                ACTION_REPLAY ->
                    client.vitruvianSpeakerSay(
                        text = announcementText,
                        replay = true,
                        replayId = announcementId.ifBlank { null },
                        readTimeoutMs = ACTION_TIMEOUT_MS.toInt(),
                    )
                ACTION_MUTE ->
                    client.setVitruvianSpeakerVolume(
                        muted = true,
                        readTimeoutMs = ACTION_TIMEOUT_MS.toInt(),
                    )
              }
            }
          }
        }
        runCatching {
          NotificationManagerCompat.from(appContext).cancel(NOTIFICATION_TAG, notificationId)
        }
      } finally {
        pendingResult.finish()
      }
    }
  }

  public companion object {
    public const val ACTION_REPLAY: String = "dev.vitruvian.remote.speaker.REPLAY"
    public const val ACTION_MUTE: String = "dev.vitruvian.remote.speaker.MUTE"
    public const val EXTRA_ANNOUNCEMENT_ID: String = "announcement_id"
    public const val EXTRA_ANNOUNCEMENT_TEXT: String = "announcement_text"
    public const val EXTRA_NOTIFICATION_ID: String = "notification_id"
    public const val NOTIFICATION_TAG: String = "speaker-announcement"
    /** The single slot every mirrored announcement is posted in. */
    public const val MIRROR_NOTIFICATION_ID: Int = 1
    private const val ACTION_TIMEOUT_MS = 3_000L
  }
}

/**
 * The phone's clipboard, behind the model's port.
 *
 * `coerceToText` rather than `text`: a copied URL or styled span arrives as an Intent or a Spanned
 * and `item.text` is null for both, which would have made "push" silently do nothing for exactly
 * the content most worth pushing to a Mac.
 *
 * From Android 12 a read raises the system's "pasted from" toast. That is correct and stays: this
 * app reads the clipboard only when the user presses Push, and the notification is the user's
 * confirmation that it happened.
 */
private class SystemClipboard(private val context: Context) : PhoneClipboard {
  private val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager

  override fun read(): String =
      manager.primaryClip
          ?.takeIf { it.itemCount > 0 }
          ?.getItemAt(0)
          ?.coerceToText(context)
          ?.toString()
          .orEmpty()

  override fun write(text: String) {
    manager.setPrimaryClip(ClipData.newPlainText("Vitruvian Remote", text))
  }

  override fun readImage(): dev.vitruvian.remote.state.ClipboardImage? =
      dev.vitruvian.remote.continuity.ClipboardImageStore.readClipboardImage(context)

  override fun writeImage(mime: String, bytes: ByteArray): Boolean =
      dev.vitruvian.remote.continuity.ClipboardImageStore.writeClipboardImage(
          context, mime, bytes) != null
}

/**
 * The phone's Bluetooth readiness and Settings bridge behind [BluetoothControl].
 *
 * Isolates all `Context`, `BluetoothAdapter`, and `ActivityResultLauncher` calls from
 * [RemoteState], mirroring [ShadeNotifier].
 */
private class ActivityBluetoothControl(
    private val context: Context,
    private val hid: BluetoothHidTransport,
    private val hasAsked: () -> Boolean,
    private val shouldShowRationale: () -> Boolean,
    private val ensurePermission: ((Boolean, Boolean) -> Unit) -> Unit,
    private val enableBluetooth: () -> Unit,
) : BluetoothControl {
  override fun isBluetoothHidSupported(): Boolean = hid.isHidSupported()

  override fun hasBluetoothAdapter(): Boolean = hid.hasBluetoothAdapter()

  override fun hasBluetoothPermission(): Boolean = hid.hasConnectPermission()

  override fun hasAskedBluetoothPermission(): Boolean = hasAsked()

  override fun shouldShowBluetoothRationale(): Boolean = shouldShowRationale()

  override fun isBluetoothEnabled(): Boolean = hid.isBluetoothEnabled()

  override fun hasPairedComputer(): Boolean = hid.hasPairedComputer()

  override fun ensureBluetoothPermission(
      onResult: (granted: Boolean, shouldShowRationale: Boolean) -> Unit,
  ) {
    ensurePermission(onResult)
  }

  override fun openAppSettings() {
    val intent =
        Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            )
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(intent) }
  }

  override fun requestEnableBluetooth() {
    enableBluetooth()
  }

  override fun openBluetoothSettings() {
    val intent = Intent(Settings.ACTION_BLUETOOTH_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(intent) }
  }
}
