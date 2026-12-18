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

package dev.vitruvian.remote.state

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.toMutableStateList
import dev.vitruvian.design.LogEntry
import dev.vitruvian.design.SegState
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.TerminalLine
import dev.vitruvian.design.TerminalTone
import dev.vitruvian.remote.hid.HidAction
import dev.vitruvian.remote.hid.HidCodes
import dev.vitruvian.remote.hid.HidLinkState
import dev.vitruvian.remote.hid.HidSender
import dev.vitruvian.remote.trackpad.TrackpadTuning
import dev.vitruvian.remote.update.AppUpdates
import dev.vitruvian.remote.update.UpdateCheck
import dev.vitruvian.remote.update.UpdateInstallHub
import dev.vitruvian.remote.update.UpdateUi
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** How often the live metric series advances. */
private const val TICK_MS = 1500L

/** The window of samples the sparks show - 30 samples at 1.5 s is the "60 s" caption. */
public const val SERIES_LENGTH: Int = 30

private const val LOG_LIMIT = 40
private const val TERMINAL_LIMIT = 60

/** Fixed values the prototype states as constants rather than deriving. */
public const val MEMORY_PERCENT: Int = 41
public const val BATTERY_PERCENT: Int = 87
public const val DISK_PERCENT: Int = 60
public const val TRACK_PERCENT: Int = 66

/** Thermals above this read as warn, on both the widget and the Mac screen. */
public const val THERMAL_WARN_C: Int = 75

/**
 * Everything the app knows.
 *
 * A single observable holder rather than a per-screen ViewModel: the screens of this app are views
 * onto one host, and the dock shows two of them at once, so splitting the state would mean plumbing
 * most of it back together.
 */
@Stable
public class RemoteState(
    private val persistence: Persistence,
    initialConnection: Connection =
        if (persistence.hosts.isEmpty()) Connection.Unpaired else Connection.Connected,
    private val random: Random = Random.Default,
    /**
     * Sends real key presses to a Mac over Bluetooth HID.
     *
     * Null in previews and tests, and null on a device with no host connected -- every call site
     * below treats "not sent" as ordinary, because until the Mac agent exists the mock IS the
     * product for everything this cannot carry.
     */
    private val hid: HidSender? = null,
    /**
     * The phone's clipboard, as a port rather than a `ClipboardManager`.
     *
     * Named for the device it belongs to because [clipboard] below is the Mac's. Null in previews
     * and tests; the push and pull buttons then say so rather than pretending.
     */
    private val phoneClipboard: PhoneClipboard? = null,
    /**
     * The phone's own notification shade, as a port for the same reason as [phoneClipboard]: this
     * class has no `Context` and must not acquire one.
     *
     * Null in previews and tests, and then nothing is posted -- which is correct, because a
     * notification is a claim that something happened while nobody was looking, and a test is
     * always looking.
     */
    private val notifier: Notifier? = null,
    /**
     * The phone bridge -- the foreground service, the trust window and the permission dialogs.
     *
     * A port for the same reason as [notifier]: all three of those need a `Context` and this class
     * has none. Null in previews and tests, and the Hosts plate then says the bridge is unavailable
     * instead of drawing a switch that cannot start anything.
     */
    private val bridge: BridgeControl? = null,
    /**
     * Opens a browser URL on the phone via an `ACTION_VIEW` intent.
     *
     * A port for the same reason as [notifier]: this class has no `Context` and must not acquire
     * one. Null in previews and tests.
     */
    private val openUrl: ((String) -> Boolean)? = null,
    public val appVersion: String = "dev",
    public val androidRelease: String = "",
    public val deviceModel: String = "",
    private val onCrashReportsChanged: ((Boolean) -> Unit)? = null,
    /**
     * The phone's Bluetooth adapter, permission and Settings port -- same shape as [notifier] and
     * [bridge] because this class holds no `Context`.
     */
    private val bluetooth: BluetoothControl? = null,
    /**
     * Checks the signed update feed and installs the app's own updates -- a port for the same
     * reason as [notifier]. Null in previews and tests, and About then shows no Updates plate.
     */
    private val updates: AppUpdates? = null,
    /**
     * The phone's on-device announcement voices -- a port for the same reason as [bridge]. Null in
     * previews and tests, and the Phone Bridge page then draws no voice picker.
     */
    private val phoneVoices: PhoneVoices? = null,
    /**
     * Persisted Storage Access Framework (`ACTION_OPEN_DOCUMENT_TREE`) folder grants and picker.
     * Null in previews and tests, where the SAF folders plate renders empty/unavailable cleanly.
     */
    private val saf: SafControl? = null,
    /** Opt-in Remote Keyboard (`InputMethodService`) port. Null in previews and tests. */
    private val ime: ImeControl? = null,
    /**
     * Where fire-and-forget actions run.
     *
     * Everything that reaches the Mac over HTTP is a round trip, and none of it may block the frame
     * that dispatched it. A `SupervisorJob` so one failed exec does not cancel the next; the state
     * lives as long as the process, so there is nothing to cancel it from.
     */
    private val scope: CoroutineScope =
        CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate),
) {
  // --- navigation -------------------------------------------------------
  public var screen: Screen by mutableStateOf(Screen.Home)
    private set

  public var aboutPage: AboutPage by mutableStateOf(AboutPage.Main)
    private set

  public var sendCrashReports: Boolean by mutableStateOf(persistence.sendCrashReports)
    private set

  public var clipboardSyncEnabled: Boolean by mutableStateOf(persistence.clipboardSyncEnabled)
    private set

  public var notificationMirrorEnabled: Boolean by
      mutableStateOf(persistence.notificationMirrorEnabled)
    private set

  public var notificationFilterMode: NotificationFilterMode by
      mutableStateOf(persistence.notificationFilterMode)
    private set

  public var notificationFilterPackages: Set<String> by
      mutableStateOf(persistence.notificationFilterPackages)
    private set

  public var notificationFilterPackageDraft: String by mutableStateOf("")
    private set

  public var telephonyMirrorEnabled: Boolean by mutableStateOf(persistence.telephonyMirrorEnabled)
    private set

  public var smsMirrorEnabled: Boolean by mutableStateOf(persistence.smsMirrorEnabled)
    private set

  private var navBackStack: List<String> by mutableStateOf(emptyList())

  public var fallbackUrl: String? by mutableStateOf(null)
    private set

  public var versionCopied: Boolean by mutableStateOf(false)
    private set

  // --- updates ----------------------------------------------------------
  /** Where the app's own update stands; drawn on Settings → About. */
  public var update: UpdateUi by mutableStateOf(UpdateUi.Idle)
    private set

  public val canUpdate: Boolean
    get() = updates != null

  private var lastUpdateCheckMs: Long = 0L

  init {
    // One state per activity; a recreated activity's state takes the installer's answers over.
    if (updates != null) {
      UpdateInstallHub.listener = { event ->
        scope.launch { update = UpdateUi.after(update, event) }
      }
    }
  }

  public var dockOpen: Boolean by mutableStateOf(persistence.dockOpen)
    private set

  // --- host -------------------------------------------------------------
  public var connection: Connection by mutableStateOf(initialConnection)
    private set

  /**
   * Every Mac this phone knows, and which one it is talking to.
   *
   * A list rather than one host because the token is per-Mac: switching by retyping a URL would
   * throw away the pairing every time, which made a second Mac cost more than it was worth.
   */
  public var hosts: List<AgentHostEntry> by mutableStateOf(persistence.hosts)
    private set

  public var selectedHostId: String by
      mutableStateOf(
          persistence.selectedHostId.ifBlank { persistence.hosts.firstOrNull()?.id.orEmpty() })
    private set

  /** The Mac every call below goes to. Null means there is none and the app is simulating. */
  public val selectedHost: AgentHostEntry?
    get() = hosts.firstOrNull { it.id == selectedHostId } ?: hosts.firstOrNull()

  /** The code still on screen from before the app was closed, and its time left; null if none. */
  private val restoredPairCode: Pair<String, Long>? =
      persistence.pairCode
          .takeIf { SPACED_PAIR_CODE.matches(it) }
          ?.let { code ->
            val left = persistence.pairCodeExpiresAt - System.currentTimeMillis()
            if (left > 0) code to left.coerceAtMost(PAIR_TTL_MS) else null
          }

  /**
   * A real six-digit code, generated here and offered to the Mac.
   *
   * The phone is the one that invents it: the Mac's `pair` subcommand takes it as an argument, so
   * there is nothing to fetch and nothing to agree on beforehand. Spaced for reading aloud; the
   * digits alone go on the wire.
   */
  public var pairCode: String by
      mutableStateOf(restoredPairCode?.first ?: formatPairCode(random.nextInt(PAIR_CODE_BOUND)))
    private set

  /**
   * A scanned QR's code is being offered to the Mac, even though this host may already be paired.
   */
  private var qrPairPending: Boolean = false

  /**
   * Milliseconds left on [pairCode], counted down by the same loop that polls.
   *
   * Observable even though it is private: [pairTtl] is derived from it, and a plain field would
   * leave the countdown on screen frozen at 5:00 while the value underneath it ran out.
   */
  private var pairMillisLeft: Long by mutableStateOf(restoredPairCode?.second ?: PAIR_TTL_MS)

  init {
    if (restoredPairCode == null) savePairCode()
  }

  /**
   * Re-pair was pressed on a Mac this phone is already paired with. Like a QR scan, the pairing
   * tick then offers the code even though a token is held, and swaps the token only when a new one
   * arrives -- before, the button showed a code that nothing ever offered.
   */
  public var repairing: Boolean by mutableStateOf(false)
    private set

  /** Why the last scan did not pair, shown on the pairing card until the next try. */
  public var pairScanError: String? by mutableStateOf(null)
    private set

  /** Progress the scanner reports, such as fetching it on first use; not an error. */
  public var pairScanNote: String? by mutableStateOf(null)
    private set

  /** The code path needs somewhere to offer the code; without an address the tick never runs. */
  public val pairNeedsAddress: Boolean
    get() = agentUrl.isBlank()

  public val pairTtl: String
    get() {
      val seconds = (pairMillisLeft / 1000L).coerceAtLeast(0L)
      return "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
    }

  public var wakeOnLan: Boolean by mutableStateOf(persistence.wakeOnLan)
    private set

  public var confirmDestructive: Boolean by mutableStateOf(persistence.confirmDestructive)
    private set

  public var refreshInterval: String by mutableStateOf(persistence.refreshInterval)
    private set

  /** Non-persisted session demo mode entered from UnpairedState ("See a demo"). */
  public var demoMode: Boolean by mutableStateOf(false)
    private set

  /** True once the currently selected host has answered at least one poll. */
  public var hostResponded: Boolean by mutableStateOf(false)
    private set

  public val isDemoMode: Boolean
    get() = demoMode && hosts.isEmpty()

  public val hostPhase: Derive.HostPhase
    get() =
        Derive.hostPhase(
            hasHosts = hosts.isNotEmpty(),
            demoMode = demoMode,
            hasResponded = hostResponded,
            isOffline = connection == Connection.Offline,
        )

  public val isStaleReading: Boolean
    get() = Derive.isStaleReading(hostPhase)

  public val lastSeenLabel: String
    get() = Format.lastSeen(lastSampleAt, bridgeNowMs)

  // --- appearance -------------------------------------------------------
  public var themeMode: ThemeMode by mutableStateOf(persistence.themeMode)
    private set

  // --- home -------------------------------------------------------------
  public var editMode: Boolean by mutableStateOf(false)
    private set

  public val hiddenWidgets: SnapshotStateList<String> =
      persistence.hiddenWidgets.toMutableStateList()

  // --- apps -------------------------------------------------------------
  public var module: String by mutableStateOf("claude")
    private set

  public var appsView: AppsView by mutableStateOf(AppsView.Dashboards)
    private set

  public val installed: SnapshotStateList<String> =
      Derive.filterInstalledModules(
              persistence.installed,
              MockHost.gallery.map { it.id }.toSet(),
          )
          .toMutableStateList()

  /**
   * The pull request whose buttons are showing, as `repo#number`; null when none is.
   *
   * Approve, Merge and Auto-merge on every row put an orange Merge button under each PR on the
   * list, one mis-aimed thumb from a dialog nobody meant to open. The buttons appear under the one
   * row that was tapped.
   */
  public var expandedPr: String? by mutableStateOf(null)
    private set

  // --- remote -----------------------------------------------------------

  /** Which [RemoteSection]s are open, remembered across launches. */
  public var remoteOpenSections: Set<String> by mutableStateOf(persistence.remoteOpenSections)
    private set

  public fun isRemoteSectionOpen(id: String): Boolean = id in remoteOpenSections

  public fun toggleRemoteSection(id: String) {
    remoteOpenSections =
        if (id in remoteOpenSections) remoteOpenSections - id else remoteOpenSections + id
    persistence.remoteOpenSections = remoteOpenSections
  }

  // --- macros -----------------------------------------------------------
  public val userMacros: SnapshotStateList<Macro> = persistence.userMacros.toMutableStateList()
  public var macroEditorOpen: Boolean by mutableStateOf(false)
    private set

  /** Non-null when editing an existing user macro in `MacroEditor` instead of creating one. */
  public var editingMacroId: String? by mutableStateOf(null)
    private set

  private var macroDeleteArmedAtMs: Long? by mutableStateOf(null)

  public val isMacroDeleteArmed: Boolean
    get() = editingMacroId != null && Derive.isResetArmed(macroDeleteArmedAtMs, bridgeNowMs)

  public var macroName: String by mutableStateOf("")
    private set

  public var macroCommand: String by mutableStateOf("")
    private set

  public var macroKind: MacroKind by mutableStateOf(MacroKind.Ssh)
    private set

  public var macroConfirm: Boolean by mutableStateOf(false)
    private set

  // --- media ------------------------------------------------------------
  public var playing: Boolean by mutableStateOf(true)
    private set

  public var volume: Int by mutableStateOf(62)
    private set

  public var brightness: Int by mutableStateOf(80)
    private set

  public var mirror: Boolean by mutableStateOf(false)
    private set

  // --- trackpad and keys ------------------------------------------------
  /**
   * Whether the Mac is actually reachable.
   *
   * The trackpad's only honest indicator. Without it a connected pad and a dead one are visually
   * identical, and a swipe that does nothing leaves the user guessing between Bluetooth, the app
   * and themselves.
   */
  public var hidLink: HidLinkState by mutableStateOf(HidLinkState.Unavailable)
    private set

  private val bluetoothCoordinator =
      BluetoothReadinessCoordinator(
          persistence = persistence,
          bluetooth = bluetooth,
          onReconnect = ::reconnectHid,
      )

  public var bluetoothHidSupported: Boolean by mutableStateOf(bluetoothCoordinator.hidSupported)
    private set

  public var bluetoothHasAdapter: Boolean by mutableStateOf(bluetoothCoordinator.hasAdapter)
    private set

  public var bluetoothGranted: Boolean by mutableStateOf(bluetoothCoordinator.granted)
    private set

  public var bluetoothAsked: Boolean by mutableStateOf(bluetoothCoordinator.asked)
    private set

  public var bluetoothShouldShowRationale: Boolean by
      mutableStateOf(bluetoothCoordinator.shouldShowRationale)
    private set

  public var bluetoothEnabled: Boolean by mutableStateOf(bluetoothCoordinator.enabled)
    private set

  public var bluetoothHasPairedComputer: Boolean by
      mutableStateOf(bluetoothCoordinator.hasPairedComputer)
    private set

  /** Contextual banner shown above the Remote trackpad when HID cannot reach the Mac. */
  public val remoteBluetoothBanner: Derive.BluetoothBannerSpec?
    get() =
        Derive.remoteBluetoothBanner(
            connected = hidLink == HidLinkState.Connected,
            waitingForHost = hidLink == HidLinkState.WaitingForHost,
            hostName = hostShortName,
            hasAdapter = bluetoothHasAdapter,
            permissionGranted = bluetoothGranted,
            askedBefore = bluetoothAsked,
            shouldShowRationale = bluetoothShouldShowRationale,
            bluetoothEnabled = bluetoothEnabled,
            hasPairedComputer = bluetoothHasPairedComputer,
            hidSupported = bluetoothHidSupported,
        )

  /**
   * The trackpad caption.
   *
   * Derived, never assigned. It used to be set to live finger coordinates -- "412 · 380" -- which
   * are phone pixels: they correspond to nothing on the Mac and change while nobody is looking at
   * them. What the surface knows and the user cannot infer is whether it is connected.
   */
  public val pointerLabel: String
    get() =
        Derive.pointerCaption(
            connected = hidLink == HidLinkState.Connected,
            waitingForHost = hidLink == HidLinkState.WaitingForHost,
            hostName = hostShortName,
            pointerHint = POINTER_HINT,
            hasAdapter = bluetoothHasAdapter,
            permissionGranted = bluetoothGranted,
            bluetoothEnabled = bluetoothEnabled,
            hasPairedComputer = bluetoothHasPairedComputer,
            hidSupported = bluetoothHidSupported,
        )

  public var keyboardOpen: Boolean by mutableStateOf(false)
    private set

  /** Whether the trackpad tuning controls are showing. */
  public var tuningOpen: Boolean by mutableStateOf(false)
    private set

  /**
   * How the trackpad feels.
   *
   * Observable so the controls redraw, and written straight through to [Persistence] on every
   * change: this is tuned by feel, one tap at a time, and a setting that survived only until the
   * next launch would make the whole exercise pointless.
   */
  public var tuning: TrackpadTuning by mutableStateOf(persistence.trackpadTuning)
    private set

  // --- the Mac agent ------------------------------------------------------

  /** Stable UUID identifying this phone across multi-phone Mac links. */
  public val deviceId: String
    get() = persistence.deviceId

  private val defaultDeviceName: String
    get() = deviceModel.ifBlank { "Android" }

  /** User-editable phone name sent during Mac linking. */
  public var deviceNameDraft: String by
      mutableStateOf(persistence.deviceName.ifBlank { deviceModel.ifBlank { "Android" } })
    private set

  public val deviceName: String
    get() = persistence.deviceName.ifBlank { defaultDeviceName }

  public fun updateDeviceNameDraft(value: String) {
    deviceNameDraft = value
  }

  public fun saveDeviceName() {
    val next = deviceNameDraft.trim().ifBlank { defaultDeviceName }
    deviceNameDraft = next
    if (next == deviceName) return
    persistence.deviceName = next
    log("info", "phone · named \"$next\"")
    if (bridgeEnabled) bridge?.reconnect()
  }

  /** Where the selected agent is; blank means none and the dashboards stay simulated. */
  public val agentUrl: String
    get() = selectedHost?.url.orEmpty()

  /** Optional local-network fallback address for the selected host. */
  public val agentLanUrl: String
    get() = selectedHost?.lanBaseUrl.orEmpty()

  /** What the user is typing on the Hosts screen; applied by [applyAgentUrl], not per keystroke. */
  // Shown as what will be dialled, not as typed: a stray space the keyboard
  // inserted would otherwise sit in the field looking like a tolerated typo.
  public var agentUrlDraft: String by
      mutableStateOf(
          persistence.hosts.firstOrNull()?.url.orEmpty().let {
            if (it.isBlank()) it else AgentClient.normalize(it).substringAfter("://")
          })
    private set

  /** Optional LAN fallback URL draft typed on the Hosts screen. */
  public var agentLanUrlDraft: String by
      mutableStateOf(
          persistence.hosts.firstOrNull()?.lanBaseUrl.orEmpty().let {
            if (it.isBlank()) it else AgentClient.normalize(it).substringAfter("://")
          })
    private set

  /** The selected host's name, edited on the same plate as its address. */
  public var hostAliasDraft: String by
      mutableStateOf(persistence.hosts.firstOrNull()?.alias.orEmpty())
    private set

  /** The address typed into the "Add a Mac" row. Separate so it cannot overwrite the one above. */
  public var newHostDraft: String by mutableStateOf("")
    private set

  public var metricsSource: MetricsSource by
      mutableStateOf(
          if (persistence.hosts.isEmpty()) MetricsSource.Simulated else MetricsSource.Unreachable)
    private set

  /** The last reading the agent gave. Kept, frozen, while it is unreachable. */
  public var agentMetrics: AgentMetrics? by mutableStateOf(null)
    private set

  public var agentHost: AgentHost? by mutableStateOf(null)
    private set

  /** Why the last poll failed, for the Hosts screen. Blank while live. */
  public var agentError: String by mutableStateOf("")
    private set

  /**
   * The bearer token pairing issued. Blank means read-only.
   *
   * The whole act half of the contract hangs off this one string: with it the phone can run
   * commands, move the clipboard, set the volume and restart the machine; without it every one of
   * those says "not paired" rather than doing nothing quietly.
   */
  public val agentToken: String
    get() = selectedHost?.token.orEmpty()

  public val paired: Boolean
    get() = agentToken.isNotBlank()

  /**
   * A Mac is chosen but this phone holds no token for it, so anything that needs the act half of
   * the contract (macros, prompts, restart) would only log "not paired". Those controls disable on
   * this rather than looking live and doing nothing when tapped. With no Mac at all the app is in
   * its simulated demo and the controls stay as they are.
   */
  public val actsNeedPairing: Boolean
    get() = agentUrl.isNotBlank() && !paired

  /**
   * The Mac answered 401/403 to the token this phone held, and the token was dropped.
   *
   * Only changes the wording ("stopped accepting this phone" rather than "not paired"): a token
   * issued since makes [pairing] read Paired whatever this says, so a stale refusal can never
   * outlive the pairing that fixed it. Cleared anyway on success and on switching Macs.
   */
  public var pairRejected: Boolean by mutableStateOf(false)
    private set

  /** Whether this phone may act on the selected Mac, or only look. See [Derive.Pairing]. */
  public val pairing: Derive.Pairing
    get() =
        Derive.pairing(hasAgent = agentUrl.isNotBlank(), hasToken = paired, rejected = pairRejected)

  /** The Mac is configured but will refuse every change from this phone. */
  public val needsPairing: Boolean
    get() = Derive.needsPairing(pairing)

  /** The top-of-screen banner's label and body, or null. */
  public val pairingBanner: Pair<String, String>?
    get() = Derive.pairingBanner(pairing, hostShortName)

  /**
   * Bumped by "Pair now". The Hosts screen watches it and scrolls the pairing plate into view, so
   * the button lands on the code rather than at the top of a long settings page.
   */
  public var pairFocusRequest: Int by mutableStateOf(0)
    private set

  /** [pairCode] as the Mac's `pair` subcommand wants it: six digits, no space. */
  public val pairDigits: String
    get() = pairCode.filterNot { it.isWhitespace() }

  /** en0's address, kept because a sleeping Mac cannot be asked for it. */
  public val agentMac: String
    get() = selectedHost?.mac.orEmpty()

  // Each of the contract's read endpoints, exactly as it answered. Null means
  // "not asked yet"; an AgentList that says available:false carries the Mac's
  // own reason, and the screens print that instead of an empty list.
  public var agentProcesses: List<AgentProcess>? by mutableStateOf(null)
    private set

  public var agentOllama: AgentOllama? by mutableStateOf(null)
  public var agentOmlx: AgentOmlx? by mutableStateOf(null)
    private set

  /** Vitruvian Speaker on the Mac, from `/v1/speaker`; null until the first answer. */
  public var agentVitruvianSpeaker: AgentVitruvianSpeaker? by mutableStateOf(null)
    private set

  /** The default speaker's volume, from `/v1/speaker/volume`; null until asked. */
  public var agentSpeakerVolume: AgentSpeakerVolume? by mutableStateOf(null)
    private set

  /** A volume change is on its way; it takes seconds (Google reports ~3 s late). */
  public var speakerVolumeBusy: Boolean by mutableStateOf(false)
    private set

  /** An action is running on Vitruvian Speaker (discovery, voice preview, agent hook, etc.). */
  public var vitruvianSpeakerBusy: String? by mutableStateOf(null)
    private set

  /** Recent status notice from a Vitruvian Speaker action (success or failure). */
  public var vitruvianSpeakerNotice: Pair<String, StatusTone>? by mutableStateOf(null)
    private set

  /** Whether the Vitruvian Speaker "Settings" disclosure row is expanded; persisted per device. */
  public var vitruvianSpeakerSettingsExpanded: Boolean by
      mutableStateOf(persistence.vitruvianSpeakerSettingsExpanded)
    private set

  /**
   * Whether new Vitruvian Speaker announcements are mirrored as phone notifications; persisted per
   * device.
   */
  public var vitruvianSpeakerMirror: Boolean by mutableStateOf(persistence.vitruvianSpeakerMirror)
    private set

  /** Pure state for Vitruvian Speaker announcement notification mirroring on the selected host. */
  private var mirrorState: Derive.MirrorState = Derive.MirrorState()

  /** Inline errors keyed by Vitruvian Speaker control id ("mute", "quiet_hours", or row title). */
  public var vitruvianSpeakerErrors: Map<String, String> by mutableStateOf(emptyMap())
    private set

  /**
   * Epoch ms when "Sign in on Mac" was tapped; cleared once a poll reports
   * [AgentVitruvianSpeaker.signedIn] or after [Derive.SIGN_IN_TIMEOUT_MS].
   */
  public var vitruvianSpeakerSignInPendingSinceMs: Long? by mutableStateOf(null)
    private set

  /**
   * Epoch ms when "Grant…" was tapped; cleared once a poll reports
   * [AgentVitruvianSpeaker.hasChatAccess] or after [Derive.SIGN_IN_TIMEOUT_MS].
   */
  public var vitruvianSpeakerChatGrantPendingSinceMs: Long? by mutableStateOf(null)
    private set

  /**
   * True after tapping "Sign in on Mac" until the next poll reports
   * [AgentVitruvianSpeaker.signedIn] or the 5-minute timeout elapses.
   */
  public val vitruvianSpeakerSignInPending: Boolean
    get() =
        Derive.resolvePendingSignIn(
                vitruvianSpeakerSignInPendingSinceMs,
                signedIn = agentVitruvianSpeaker?.signedIn == true,
                nowMs = System.currentTimeMillis(),
            )
            .pending

  /**
   * True after tapping "Grant…" until the next poll reports [AgentVitruvianSpeaker.hasChatAccess]
   * or the 5-minute timeout elapses.
   */
  public val vitruvianSpeakerChatGrantPending: Boolean
    get() =
        Derive.resolvePendingSignIn(
                vitruvianSpeakerChatGrantPendingSinceMs,
                signedIn =
                    agentVitruvianSpeaker?.hasChatAccess == true ||
                        agentVitruvianSpeaker?.hasGoogleChatToken == true,
                nowMs = System.currentTimeMillis(),
            )
            .pending

  /** Whether Vitruvian Speaker controls that mutate Mac state should be enabled. */
  private val vitruvianSpeakerCanAct: Boolean
    get() = paired && isLive && !isOffline && !actsNeedPairing

  /**
   * True when the user tried to turn on announcement notifications and Android denied permission.
   */
  public var vitruvianSpeakerMirrorPermissionBlocked: Boolean by mutableStateOf(false)
    private set

  /** Monotonic/wall timestamp when "Reset settings" was first tapped (5 s confirmation window). */
  private var vitruvianSpeakerResetArmedAtMs: Long? by mutableStateOf(null)
  /** The speaker whose Remove was tapped once, and when; a second tap within the window removes. */
  private var speakerRemoveArmed: Pair<String, Long>? by mutableStateOf(null)

  private fun applyAgentVitruvianSpeaker(
      hs: AgentVitruvianSpeaker,
      nowMs: Long = System.currentTimeMillis(),
  ) {
    agentVitruvianSpeaker = hs
    observeVitruvianSpeakerMirror(hs)
    val next =
        Derive.updatePendingSignInOnPoll(
            signInPendingSinceMs = vitruvianSpeakerSignInPendingSinceMs,
            chatGrantPendingSinceMs = vitruvianSpeakerChatGrantPendingSinceMs,
            signedIn = hs.signedIn,
            hasChatAccess = hs.hasChatAccess,
            hasGoogleChatToken = hs.hasGoogleChatToken,
            nowMs = nowMs,
        )
    vitruvianSpeakerSignInPendingSinceMs = next.signIn.pendingSinceMs
    if (next.signIn.timedOut) {
      vitruvianSpeakerErrors =
          vitruvianSpeakerErrors + ("Google Home account" to Derive.SIGN_IN_TIMED_OUT_NOTE)
    } else if (hs.signedIn &&
        vitruvianSpeakerErrors["Google Home account"] == Derive.SIGN_IN_TIMED_OUT_NOTE) {
      clearVitruvianSpeakerError("Google Home account")
    }
    vitruvianSpeakerChatGrantPendingSinceMs = next.chatGrant.pendingSinceMs
    if (next.chatGrant.timedOut) {
      vitruvianSpeakerErrors =
          vitruvianSpeakerErrors + ("Google Chat account" to Derive.SIGN_IN_TIMED_OUT_NOTE)
    } else if ((hs.hasChatAccess || hs.hasGoogleChatToken) &&
        vitruvianSpeakerErrors["Google Chat account"] == Derive.SIGN_IN_TIMED_OUT_NOTE) {
      clearVitruvianSpeakerError("Google Chat account")
    }
  }

  /** The announce box on the Vitruvian Speaker dashboard. Cleared once the Mac has spoken it. */
  public var announceDraft: String by mutableStateOf("")
    private set

  /** Sony Google TV state from `GET /v1/tv`; null until the first answer. */
  public var agentTv: AgentTv? by mutableStateOf(null)
    private set

  /** Vitruvian Hub availability and profiles from `GET /v1/hub/status`; null until asked. */
  public var agentHubStatus: HubStatus? by mutableStateOf(null)
    private set

  /** Selected Hub profile or page query (`profile:<id>`, `pages:<ids>`, or blank for default). */
  public var hubShow: String by mutableStateOf(persistence.hubSelectedShow)
    private set

  /** Active Hub WebView bootstrap URL minted via `POST /v1/hub/session`. */
  public var hubSessionUrl: String? by mutableStateOf(null)
    private set

  /** Active macagent origin (`scheme://host:port`) used to constrain Hub navigation. */
  public var hubActiveOrigin: String? by mutableStateOf(null)
    private set

  public var hubLoading: Boolean by mutableStateOf(false)
    private set

  public var hubError: String? by mutableStateOf(null)
    private set

  public var hubSessionAuthError: Boolean by mutableStateOf(false)
    private set

  public var hubKeepScreenOn: Boolean by mutableStateOf(persistence.hubKeepScreenOn)
    private set

  public var hubDimOnSleep: Boolean by mutableStateOf(persistence.hubDimOnSleep)
    private set

  public var hubReloadNonce: Int by mutableStateOf(0)
    private set

  /** When the Hub screen last signed in again by itself; null since Hub was last opened. */
  private var hubLastAutoRenewAtMs: Long? = null

  /** URL draft for casting to SmartTube on the Sony TV dashboard. */
  public var tvCastDraft: String by mutableStateOf("")
    private set

  private var tvBusyAction: String? by mutableStateOf(null)
  private var tvLastFeedback: String by mutableStateOf("")
  private var tvLastFeedbackTone: TerminalTone by mutableStateOf(TerminalTone.Dim)
  private var tvReconnectCount: Int by mutableStateOf(0)

  public var agentTools: AgentTools? by mutableStateOf(null)
    private set

  public var agentAntigravity: AgentAntigravity? by mutableStateOf(null)
    private set

  /** The last PromQL reply, for the Grafana-panel module. */
  public var promqlResult: AgentPromql? by mutableStateOf(null)
    private set

  private var prometheusConfigured: Boolean? by mutableStateOf(null)

  public var agentVms: AgentList<AgentVm>? by mutableStateOf(null)
    private set

  public var agentContainers: AgentList<AgentContainer>? by mutableStateOf(null)
    private set

  public var agentK8s: AgentList<AgentNode>? by mutableStateOf(null)
    private set

  public var agentSessions: AgentSessions? by mutableStateOf(null)
    private set

  /** The Mac's real output volume. The only one of these controls that reads back. */
  public var agentAudio: AgentAudio? by mutableStateOf(null)
    private set

  /** Live Now Playing state from `GET /v1/media` (`mpriscontrol`). */
  public var agentMedia: AgentMediaState? by mutableStateOf(null)
    private set

  /** Active Keep Mac Awake assertion from `GET /v1/inhibit`. */
  public var agentInhibit: AgentInhibitState? by mutableStateOf(null)
    private set

  /** Auto-pause-media-on-call status from `GET /v1/pausemusic`. */
  public var agentPauseMusic: AgentPauseMusicState? by mutableStateOf(null)
    private set

  public var selectedMediaPlayerId: String by mutableStateOf("")
    private set

  public var audioDevicePickerOpen: Boolean by mutableStateOf(false)
    private set

  public var inhibitPending: Boolean by mutableStateOf(false)
    private set

  public var pauseMusicPending: Boolean by mutableStateOf(false)
    private set

  public var presenterOpen: Boolean by mutableStateOf(false)
    private set

  public var presenterGyroEnabled: Boolean by mutableStateOf(false)
    private set

  public var presenterSensitivity: Float by mutableStateOf(1.0f)
    private set

  public var presenterAutoInhibit: Boolean by mutableStateOf(true)
    private set

  public var presenterPointerVisible: Boolean by mutableStateOf(false)
    private set

  public var presenterPointerX: Float by mutableStateOf(0.5f)
    private set

  public var presenterPointerY: Float by mutableStateOf(0.5f)
    private set

  private var presenterMoveInFlight: Boolean = false
  private var presenterPendingDx: Float = 0f
  private var presenterPendingDy: Float = 0f

  // --- Slice 4: Input Fallback, Allow-listed Commands, SAF Folders, KDE LAN ---

  public var inputTransportMode: InputTransportMode by
      mutableStateOf(persistence.inputTransportMode)
    private set

  public val resolvedInputTransport: ResolvedInputTransport
    get() =
        Slice4Policy.resolveInputTransport(
            mode = inputTransportMode,
            hidConnected = hidLink == HidLinkState.Connected,
            agentPaired = paired || isDemoMode,
        )

  public var inputFallbackError: String by mutableStateOf("")
    private set

  public var agentCommands: AgentCommandsState? by mutableStateOf(null)
    private set

  public var runningCommandId: String? by mutableStateOf(null)
    private set

  public var lastCommandResult: AgentCommandRunResult? by mutableStateOf(null)
    private set

  public var safRoots: List<SafRootSummary> by mutableStateOf(saf?.roots() ?: emptyList())
    private set

  public var kdePeersState: AgentKdePeersState? by mutableStateOf(null)
    private set

  public var kdePairPendingId: String? by mutableStateOf(null)
    private set

  private var agentPointerInFlight: Boolean = false
  private var agentPointerDx: Float = 0f
  private var agentPointerDy: Float = 0f
  private var agentPointerButtons: Int = HidCodes.MOUSE_BUTTON_NONE

  // The v1.2 read surface.
  public var agentClaudeSessions: List<AgentClaudeSession>? by mutableStateOf(null)
    private set

  // --- v1.6: Claude Code permission prompts ---------------------------------

  /**
   * Whether the phone-approval hook is installed in Claude Code on the Mac, so its permission
   * prompts come to this phone first. The Mac's value, read back from `GET /v1/claude/permissions`
   * -- never what the phone last asked for.
   */
  public var claudeEnabled: Boolean by mutableStateOf(false)
    private set

  /**
   * The change on its way to the Mac: true installing, false removing, null when none is. The
   * toggle is disabled and says which while it is set.
   */
  public var claudeEnabledPending: Boolean? by mutableStateOf(null)
    private set

  /**
   * Why the last install or removal failed, verbatim from the Mac (`settings.json` is not valid
   * JSON, …). Blank when it did not. Shown under the toggle, which stays where the Mac left it.
   */
  public var claudeEnabledError: String by mutableStateOf("")
    private set

  /** How long the agent holds a prompt before the Mac's own dialog takes over, in seconds. */
  public var claudeWaitSeconds: Int by mutableStateOf(0)
    private set

  /**
   * Whether the agent has the questions endpoint (API v1.13). Null until it has been asked; false
   * after a 404, an agent older than v1.13 -- the section is then replaced by one line saying to
   * update it, and the transcript heuristic goes back to counting "waiting".
   */
  public var claudeApprovalsSupported: Boolean? by mutableStateOf(null)
    private set

  /** Why the last read of the prompts failed, blank when it did not. */
  public var claudeApprovalsError: String by mutableStateOf("")
    private set

  /**
   * Ids answered from here whose answer may not have reached a poll yet.
   *
   * A poll that left before the decision can come back after it still listing the prompt, and the
   * card would reappear for a second after the tap that removed it -- inviting a second tap that
   * earns a confusing 404. Pruned once the agent stops listing them.
   */
  private val claudeDecided = mutableSetOf<String>()

  /** Polls skipped since a 404, so an agent upgraded in place is noticed without a restart. */
  private var claudeUnsupportedSkips = 0

  // --- v1.13: every Claude question, drawn from the Mac's A2UI screens ------

  /** Every question the Mac holds for this phone, oldest first, permission prompts included. */
  public var claudeQuestions: List<ClaudeQuestion> by mutableStateOf(emptyList())
    private set

  /** Why the Mac refused a question's last answer, by question id: one line under its screen. */
  public var claudeQuestionErrors: Map<String, String> by mutableStateOf(emptyMap())
    private set

  /** Questions whose answer is on its way to the Mac; their buttons do nothing meanwhile. */
  public var claudeAnswering: Set<String> by mutableStateOf(emptySet())
    private set

  // --- v1.7: Antigravity parity ----------------------------------------------

  /** `/v1/antigravity/sessions`; null until it has answered. */
  public var agentAntigravitySessions: AgentAntigravitySessions? by mutableStateOf(null)
    private set

  /**
   * Whether the agent has the sessions endpoint. False after a 404 -- an agent older than v1.7 --
   * and the dashboard then shows what it always did.
   */
  public var antigravitySessionsSupported: Boolean? by mutableStateOf(null)
    private set

  /** The conversation Send continues; null starts a new one. */
  public var selectedAntigravityId: String? by mutableStateOf(null)
    private set

  /** The Antigravity prompt box. Its own, so typing on one dashboard does not fill the other. */
  public var antigravityPrompt: String by mutableStateOf("")
    private set

  /** This phone's exchanges with Antigravity. */
  public val antigravityTranscript: SnapshotStateList<TerminalLine> =
      emptyList<TerminalLine>().toMutableStateList()

  /** An Antigravity prompt is streaming; its Send button reads Stop. */
  public var antigravityRunning: Boolean by mutableStateOf(false)
    private set

  public var agentPrs: AgentList<AgentPr>? by mutableStateOf(null)
    private set

  /** ISO-8601 timestamp of the last successful metrics sample from the active Mac. */
  public var lastSampleAt: String by mutableStateOf("")
    private set

  public var agentArgo: AgentList<AgentArgoApp>? by mutableStateOf(null)
    private set

  /**
   * Whether the agent has anywhere to publish notifications. Null until `/healthz` has answered.
   */
  public var agentNotify: AgentNotifyStatus? by mutableStateOf(null)
    private set

  // --- phone notifications ----------------------------------------------

  /** Whether `POST_NOTIFICATIONS` (and app notifications in system Settings) is granted. */
  public var notificationsGranted: Boolean by
      mutableStateOf(notifier?.hasNotificationPermission() != false)
    private set

  /** Whether this install has already asked for `POST_NOTIFICATIONS` (or Settings blocked it). */
  public var notificationsAsked: Boolean by
      mutableStateOf(notifier?.hasAskedNotificationPermission() == true)
    private set

  /** Whether Android says a permission rationale applies (first runtime denial on API 33+). */
  public var notificationsShouldShowRationale: Boolean by
      mutableStateOf(notifier?.shouldShowNotificationRationale() == true)
    private set

  /** Specification for the Settings screen's "Notifications" row. */
  public val notificationsRowSpec: Derive.NotificationsRowSpec
    get() =
        Derive.notificationsRowSpec(
            granted = notificationsGranted,
            asked = notificationsAsked,
            shouldShowRationale = notificationsShouldShowRationale,
        )

  /** Inline warning and action for the Phone Bridge row when notifications are off. */
  public val bridgeNotificationSpec: Derive.BridgeNotificationSpec?
    get() =
        Derive.bridgeNotificationSpec(
            bridgeEnabled = bridgeEnabled,
            granted = notificationsGranted,
            asked = notificationsAsked,
            shouldShowRationale = notificationsShouldShowRationale,
        )

  // --- the phone bridge -------------------------------------------------

  /** Whether the bridge service should be running. Off until someone turns it on. */
  public var bridgeEnabled: Boolean by mutableStateOf(persistence.bridgeEnabled)
    private set

  /** Whether the outbound link to the Mac agent is up right now. */
  public var bridgeLinked: Boolean by mutableStateOf(false)
    private set

  /**
   * What the link is doing when it is not up: "connecting…", "not paired", the socket's own error.
   *
   * Shown verbatim on the plate, because "not linked" with no reason is the state nobody can fix.
   */
  public var bridgeLinkStatus: String by mutableStateOf("off")
    private set

  /**
   * Why the bridge is on and still not linked, judged from the phone's side as well as the
   * service's. Reachability counts only once a poll has actually failed (`agentError` is blank
   * until then), so a cold start does not flash "not answering" before the first reply.
   */
  public val bridgeProblem: Derive.BridgeProblem
    get() =
        Derive.bridgeProblem(
            enabled = bridgeEnabled && bridgeAvailable,
            linked = bridgeLinked,
            pairing = pairing,
            reachable = isLive || agentError.isBlank(),
            linkStatus = bridgeLinkStatus,
        )

  /** [bridgeProblem] in a sentence, or null when there is nothing to say. */
  public val bridgeProblemText: String?
    get() = Derive.bridgeProblemText(bridgeProblem, hostShortName, bridgeLinkStatus)

  /** When the trust window shuts, epoch millis; 0 means it was never opened. */
  public var trustUntil: Long by mutableStateOf(0L)
    private set

  /** The outbound call waiting for an answer, if any. */
  public var pendingApproval: BridgePending? by mutableStateOf(null)
    private set

  /** The last [BridgePolicy.AUDIT_LIMIT] tool calls, newest first. */
  public var bridgeAudit: List<BridgeAuditEntry> by mutableStateOf(emptyList())
    private set

  // --- announcement voice -----------------------------------------------

  /** Whether this build can list on-device voices at all (false in previews and tests). */
  public val phoneVoicesAvailable: Boolean
    get() = phoneVoices != null

  /** The on-device voices, in picker order. Empty until [refreshPhoneVoices] has run. */
  public var phoneVoiceOptions: List<PhoneVoiceOption> by mutableStateOf(emptyList())
    private set

  /** The saved choice; empty means automatic. */
  public var phoneVoice: String by mutableStateOf(persistence.phoneVoice)
    private set

  /** True while the voice list is loading. */
  public var phoneVoicesLoading: Boolean by mutableStateOf(false)
    private set

  /** The voice whose sample is playing, if any. */
  public var phoneVoicePreviewing: String? by mutableStateOf(null)
    private set

  /** One line under the picker: why a sample did not play, or that a download started. */
  public var phoneVoiceNote: String? by mutableStateOf(null)
    private set

  /** The voice announcements use right now, for the picker's check mark. */
  public val phoneVoiceInUse: String?
    get() = BridgePolicy.voiceInUse(phoneVoiceOptions, phoneVoice)

  private var phoneVoicesRefresh: kotlinx.coroutines.Job? = null
  private var phoneVoicesRefreshToken = 0

  /**
   * Loads the voice list. Called when the Phone Bridge page shows, and after a pick. A new refresh
   * cancels the one before it, so an older, slower answer can never overwrite a newer one.
   */
  public fun refreshPhoneVoices() {
    val voices = phoneVoices ?: return
    phoneVoicesRefresh?.cancel()
    val token = ++phoneVoicesRefreshToken
    phoneVoicesLoading = true
    phoneVoicesRefresh =
        scope.launch {
          try {
            phoneVoiceOptions = BridgePolicy.sortVoicesForPicker(voices.list())
          } finally {
            // Only the newest refresh clears the spinner; a cancelled one leaves it to that.
            if (token == phoneVoicesRefreshToken) phoneVoicesLoading = false
          }
        }
  }

  /**
   * Picks [name] for announcements, or automatic for an empty name. A voice that is not on the
   * phone yet starts downloading now; until it finishes, announcements keep using one that is.
   */
  public fun selectPhoneVoice(name: String) {
    val voices = phoneVoices ?: return
    phoneVoice = name
    persistence.phoneVoice = name
    val option = phoneVoiceOptions.firstOrNull { it.name == name }
    phoneVoiceNote = null
    log("info", "voice · ${name.ifEmpty { "automatic" }}")
    scope.launch {
      voices.choiceChanged(name)
      if (option?.status == BridgePolicy.MlKitVoiceStatus.Downloadable) {
        val started = voices.download(name)
        phoneVoiceNote =
            if (started) "Downloading. Announcements switch to it when it finishes."
            else "Already downloading. Announcements switch to it when it finishes."
      }
      // The list now reports the download (the tool tracks it), so this cannot undo the change.
      refreshPhoneVoices()
    }
  }

  /** Plays a sample of [name]. One at a time; a sample never plays over an announcement. */
  public fun previewPhoneVoice(name: String) {
    val voices = phoneVoices ?: return
    if (phoneVoicePreviewing != null) return
    phoneVoicePreviewing = name
    scope.launch {
      phoneVoiceNote = voices.preview(name)
      phoneVoicePreviewing = null
    }
  }

  /** Every permission the bridge's tools need, with its state. Refreshed when the screen shows. */
  public var bridgePermissions: List<BridgePermissionState> by mutableStateOf(emptyList())
    private set

  /** Current enablement/selection status of the opt-in Remote Keyboard IME. */
  public var imeStatus: ImeStatus by mutableStateOf(ime?.status() ?: ImeStatus())
    private set

  /**
   * The clock the trust countdown is read against.
   *
   * Held as state and advanced by the tick rather than read from `System` inside the getter: a
   * value Compose cannot observe would leave "59 min left" on screen until something unrelated
   * caused a recomposition, which is the same failure as a stopped clock.
   */
  public var bridgeNowMs: Long by mutableStateOf(System.currentTimeMillis())
    private set

  /**
   * Which session a supplemental instruction would be resumed into.
   *
   * Null means none picked, and Send then falls back to a NEW `claude -p` run rather than guessing
   * a session -- sending an instruction into someone else's half-finished conversation because it
   * happened to be first in the list is the failure worth avoiding here.
   */
  public var selectedSessionId: String? by mutableStateOf(null)
    private set

  // --- screen peek ------------------------------------------------------
  //
  // Every capture is a tap. There is no timer here on purpose: a remote that
  // silently re-screenshots someone's Mac once a second is a different piece
  // of software from one that shows a still when asked.

  public var peekOpen: Boolean by mutableStateOf(false)
    private set

  /** The last JPEG the Mac sent, undecoded. Null until one arrives. */
  public var peekImage: ByteArray? by mutableStateOf(null)
    private set

  public var peekLoading: Boolean by mutableStateOf(false)
    private set

  /**
   * Why there is no picture, in the Mac's own words.
   *
   * Almost always "Screen Recording is not granted to the agent" plus the exact path through System
   * Settings -- which is the entire value of the field: no network error message would tell anyone
   * how to fix it, and a blank plate would tell them nothing at all.
   */
  public var peekReason: String by mutableStateOf("")
    private set

  /**
   * The part of the display the plate is showing. [Derive.PeekRegion.Full] until a pinch; the agent
   * crops the native capture to it, which is what makes zoom show detail instead of blur.
   */
  public var peekRegion: Derive.PeekRegion by mutableStateOf(Derive.PeekRegion.Full)
    private set

  /**
   * Whether a streamed command is in flight, and what it is.
   *
   * The pair the Stop button hangs off. Without it a four-minute build and a command that died
   * instantly look identical: output stops in both cases, and only one of them is still running.
   */
  public var commandRunning: Boolean by mutableStateOf(false)
    private set

  public var runningLabel: String by mutableStateOf("")
    private set

  /** The open connection, so Stop can close it. Closing IS the cancellation. */
  private var runningHandle: ExecStreamHandle? = null

  /**
   * Whether the activity is on screen.
   *
   * Decides whether a finished command deserves a notification (telling someone who is watching the
   * output that the output has arrived is noise), and what the poll asks the Mac for: off screen,
   * only whether it still answers. Snapshot state so the poll wakes when it flips.
   */
  public var foreground: Boolean by mutableStateOf(true)
    private set

  /**
   * GPU and Neural Engine power, in watts, from `tools/ops/macos-power-agent` via Prometheus.
   *
   * Watts, not percent. There is no "GPU load" figure on Apple silicon that a process can read
   * without root, and the number this replaced was a random walk drawn as a percentage meter -- the
   * most confidently wrong thing on the screen. Null means no Prometheus is configured.
   */
  public var gpuWatts: Double? by mutableStateOf(null)
    private set

  public var aneWatts: Double? by mutableStateOf(null)
    private set

  /** Why there is no power reading, when there is none. */
  public var powerQueryReason: String by mutableStateOf("")
    private set

  public var typed: String by mutableStateOf("")
    private set

  // --- agent and console ------------------------------------------------
  public var prompt: String by mutableStateOf("")
    private set

  public var command: String by mutableStateOf("")
    private set

  // Seeded with the canned demo ONLY while no agent is configured. With a
  // real Mac behind the console, a transcript that opens on a conversation
  // nobody had and a terminal showing commands nobody ran is the exact kind
  // of pretending the LIVE tag promises not to do.
  private val demo: Boolean = false

  public val terminal: SnapshotStateList<TerminalLine> =
      (if (demo) MockHost.initialTerminal else emptyList()).toMutableStateList()
  public val agentTranscript: SnapshotStateList<TerminalLine> =
      (if (demo) MockHost.initialAgentTranscript else emptyList()).toMutableStateList()
  public var agentPaused: Boolean by mutableStateOf(false)
    private set

  /** Commands actually run from this phone, newest first. Persisted. */
  private val ranCommands: SnapshotStateList<String> =
      persistence.recentCommands.toMutableStateList()

  /**
   * The chips under the console input.
   *
   * Real history once there is any; the canned list only while there is none, because an empty row
   * of chips teaches nobody what the console is for.
   */
  public val recentCommands: List<String>
    get() =
        when {
          ranCommands.isNotEmpty() -> ranCommands.toList()
          // Canned examples only in explicit demo mode: on a real Mac or fresh
          // install a chip labelled "recent" must never invent commands.
          isDemoMode -> MockHost.recentCommands
          else -> emptyList()
        }

  // Same rule as the terminal: the demo event stream only when there is no
  // real Mac to produce one.
  public val logs: SnapshotStateList<LogEntry> =
      (if (demo)
              listOf(
                  LogEntry("04:37:02", "ok", "brew · all formulae up to date"),
                  LogEntry("04:36:51", "info", "git · working tree clean on main"),
                  LogEntry("04:36:44", "info", "claude code · session 2 resumed"),
                  LogEntry("04:35:10", "ok", "antigravity · build #412 green"),
                  LogEntry("04:31:00", "info", "atlas · connected over your network (4 ms)"),
              )
          else emptyList())
          .toMutableStateList()

  // --- clipboard and power ---------------------------------------------
  public var clipboard: String by mutableStateOf("")
    private set

  public var dialog: DialogKind? by mutableStateOf(null)
    private set

  public var confirmText: String by mutableStateOf("")
    private set

  // --- PromQL panel -----------------------------------------------------
  // This Mac's own power series: a handful of results, and the metric the
  // dashboards already depend on. The old default matched every CPU on
  // every node in the lab and came back larger than the proxy allows.
  public var promql: String by mutableStateOf("mac_soc_power_watts")
    private set

  public var promqlStatus: String by mutableStateOf("Run a query to fill this panel")
    private set

  // --- live series ------------------------------------------------------
  public val cpu: SnapshotStateList<Int> = List(SERIES_LENGTH) { 0 }.toMutableStateList()
  public val net: SnapshotStateList<Int> = List(SERIES_LENGTH) { 0 }.toMutableStateList()
  public var gpu: Int by mutableStateOf(31)
    private set

  public var ane: Int by mutableStateOf(12)
    private set

  public var temperature: Int by mutableStateOf(48)
    private set

  public var fanRpm: Int by mutableStateOf(1200)
    private set

  public var powerDraw: Int by mutableStateOf(18)
    private set

  // --- derived ----------------------------------------------------------

  /** Active screen without silently redirecting unpaired tabs to Settings. */
  public val effectiveScreen: Screen
    get() = screen

  public val isOffline: Boolean
    get() = connection == Connection.Offline

  public val isUnpaired: Boolean
    get() = !isDemoMode && (connection == Connection.Unpaired || hosts.isEmpty())

  /**
   * [connection] as the shell shows it: [Connection.NotPaired] whenever a configured Mac holds no
   * token for this phone. Derived, not stored, so it can never disagree with the token.
   */
  public val shellConnection: Connection
    get() =
        if (connection == Connection.Connected && needsPairing) Connection.NotPaired else connection

  /**
   * The Hosts list, one row per saved Mac.
   *
   * The mock pair is shown only while nothing real is saved -- that is the app with no Mac yet, and
   * it is the one case where a simulated host is honest. The moment a real one exists, `forge`
   * disappears entirely rather than sitting under it looking like a second machine that is asleep.
   *
   * Only the SELECTED host is polled, so only it can claim live or unreachable. The others say
   * "saved", which is all this phone actually knows about them.
   */
  public val hostRows: List<Host>
    get() =
        when {
          isDemoMode -> MockHost.hosts
          isUnpaired -> emptyList()
          else -> hosts.map(::hostRow)
        }

  private fun hostRow(entry: AgentHostEntry): Host {
    val current = entry.id == selectedHost?.id
    val live = agentHost.takeIf { current }
    val address = AgentClient.normalize(entry.url).substringAfter("://")
    val lanAddress =
        entry.lanBaseUrl
            ?.takeIf { it.isNotBlank() }
            ?.let { AgentClient.normalize(it).substringAfter("://") }
    val addrSummary = if (lanAddress != null) "$address · LAN $lanAddress" else address
    val displayName =
        Derive.displayHostName(entry.alias, entry.url, live?.hostname).ifBlank { address }
    return Host(
        id = entry.id,
        name = if (live != null) "$displayName · ${live.chip}" else displayName,
        subtitle =
            if (live != null)
                "$addrSummary · macOS ${live.osVersion} · ${Format.memoryBytes(live.memoryBytes)}"
            else addrSummary,
        // Live but unpaired is amber, not green: the numbers are real, the
        // switches are not. Asking is neutral; offline/unreachable is red.
        tone =
            when {
              !current -> StatusTone.Neutral
              hostPhase == Derive.HostPhase.Asking -> StatusTone.Neutral
              hostPhase == Derive.HostPhase.Offline -> StatusTone.Crit
              hostPhase == Derive.HostPhase.Live && needsPairing -> StatusTone.Warn
              hostPhase == Derive.HostPhase.Live -> StatusTone.Ok
              else -> StatusTone.Neutral
            },
        tag =
            when {
              !current -> "saved"
              hostPhase == Derive.HostPhase.Asking -> "asking…"
              hostPhase == Derive.HostPhase.Offline -> "unreachable"
              hostPhase == Derive.HostPhase.Live && needsPairing -> "not paired"
              hostPhase == Derive.HostPhase.Live -> "live"
              else -> "saved"
            },
        tagTone =
            when {
              !current -> TagTone.Outline
              hostPhase == Derive.HostPhase.Asking -> TagTone.Neutral
              hostPhase == Derive.HostPhase.Offline -> TagTone.Sanguine
              hostPhase == Derive.HostPhase.Live && needsPairing -> TagTone.Warn
              hostPhase == Derive.HostPhase.Live -> TagTone.Ok
              else -> TagTone.Outline
            },
    )
  }

  /** The short name the top bar and rail show - `atlas`, not the full row title. */
  public val hostShortName: String
    get() =
        when {
          isDemoMode -> MockHost.hosts.first().name.substringBefore(" · ")
          isUnpaired -> "no host"
          hosts.isEmpty() -> "no host"
          else -> {
            val host = selectedHost
            if (host != null) {
              Derive.displayHostName(host.alias, host.url, agentHost?.hostname).ifBlank {
                "no host"
              }
            } else {
              agentHost?.hostname?.let(Format::shortHost)?.ifBlank { null } ?: "no host"
            }
          }
        }

  public val aboutMacHelperLine: String?
    get() =
        AppInfo.macHelperLine(
            isLive = metricsSource == MetricsSource.Live,
            agentVersion = agentHost?.agentVersion,
            shortHostName = hostShortName,
        )

  /**
   * The alias, or the Mac's hostname cut down to something readable.
   *
   * `James-MacBook-Pro.local` becomes `james-macbook-pro`: the domain says nothing a chip has room
   * for, and the capitals are Apple's, not the user's. Blank when no agent has answered yet, which
   * is what sends [hostShortName] to the host list for a name.
   */
  private fun shortHostName(): String {
    val host = selectedHost
    if (host != null) {
      return Derive.displayHostName(host.alias, host.url, agentHost?.hostname)
    }
    return agentHost?.hostname?.let(Format::shortHost).orEmpty()
  }

  /**
   * True when a Mac is configured/paired and its agent is currently unreachable (either forced
   * offline or after a poll has failed). Before the first poll after launch (`agentError` is
   * blank), the Mac is not yet known to be unreachable.
   */
  private val isMacOffline: Boolean
    get() =
        connection == Connection.Offline ||
            (!isUnpaired &&
                hosts.isNotEmpty() &&
                metricsSource == MetricsSource.Unreachable &&
                agentError.isNotBlank())

  private fun noMacStreamLine(nothingRan: Boolean = false): String =
      Derive.noMacLine(
          paired = !isUnpaired && hosts.isNotEmpty(),
          offline = isMacOffline,
          hostName = hostShortName,
          lastSeenAgoSec = Format.secondsAgo(lastSampleAt, System.currentTimeMillis()),
          nothingRan = nothingRan,
      )

  /** The chip's text: the short name, suffixed when unreachable or still asking. */
  public val hostChipText: String
    get() =
        when {
          isDemoMode -> hostShortName
          isUnpaired -> "no host"
          hostPhase == Derive.HostPhase.Asking -> "$hostShortName · asking…"
          isOffline -> "$hostShortName · offline"
          shellConnection == Connection.NotPaired -> "$hostShortName · not paired"
          else -> hostShortName
        }

  public val hostTone: StatusTone
    get() =
        when {
          hostPhase == Derive.HostPhase.Demo -> StatusTone.Neutral
          hostPhase == Derive.HostPhase.Asking -> StatusTone.Neutral
          shellConnection == Connection.Connected -> StatusTone.Ok
          shellConnection == Connection.Offline -> StatusTone.Crit
          shellConnection == Connection.Unpaired -> StatusTone.Neutral
          shellConnection == Connection.NotPaired -> StatusTone.Warn
          else -> StatusTone.Neutral
        }

  public val connectionWord: String
    get() =
        when {
          hostPhase == Derive.HostPhase.Demo -> "demo"
          hostPhase == Derive.HostPhase.Asking -> "asking…"
          else ->
              when (shellConnection) {
                Connection.Connected -> "connected"
                Connection.Offline -> "unreachable"
                Connection.Unpaired -> "unpaired"
                Connection.NotPaired -> Derive.connectionWord(pairing, "connected")
              }
        }

  /** The line under the host name on Home: real when the agent has answered, the mock otherwise. */
  public val hostSubline: String
    get() {
      val h = agentHost
      val uptimeDays = agentMetrics?.uptimeSeconds?.let { it / SECONDS_PER_DAY }
      return Derive.hostSummarySubline(
          phase = hostPhase,
          osVersion = h?.osVersion,
          agentVersion = h?.agentVersion,
          uptimeDays = uptimeDays,
          lastSeen = lastSeenLabel,
      )
    }

  public val metricsTagLabel: String
    get() = Derive.sourceBadgeLabel(hostPhase, needsPairing)

  public val metricsTagTone: TagTone
    get() =
        when (hostPhase) {
          Derive.HostPhase.Live -> if (needsPairing) TagTone.Warn else TagTone.Ok
          Derive.HostPhase.Offline -> TagTone.Sanguine
          Derive.HostPhase.Asking -> TagTone.Neutral
          Derive.HostPhase.Demo -> TagTone.Outline
          Derive.HostPhase.Unpaired -> TagTone.Outline
        }

  /** The host part of the configured agent URL, for display. */
  private fun agentHostLabel(): String =
      AgentClient.normalize(agentUrl).substringAfter("://").substringBefore('/')

  /**
   * Whether what is on screen came from the Mac.
   *
   * The single switch every "live or mock" decision below turns on. Unreachable is deliberately NOT
   * live: the last reading stays frozen on screen and tagged, but nothing derives new claims from
   * it -- a process list from four minutes ago presented as the process list is a lie with a
   * timestamp.
   */
  public val isLive: Boolean
    get() = metricsSource == MetricsSource.Live

  // --- the Mac screen, live or mock -------------------------------------
  //
  // Each pair is (rows, notice). A non-null notice means the agent could not
  // produce the list and said why; the screen prints the reason IN PLACE OF
  // the rows, which is the contract's own rule. A list that is merely empty
  // is still shown as empty -- "no containers running" is a real answer.

  public val processes: List<Process>
    get() {
      if (isDemoMode) return MockHost.processes
      if (!isLive) return emptyList()
      return agentProcesses.orEmpty().map {
        Process(
            name = it.name,
            cpu = it.cpuPercent.roundToInt(),
            memory = Format.memoryBytes(it.memoryBytes),
        )
      }
    }

  public val processesNotice: Notice?
    get() =
        when {
          isDemoMode -> null
          hostPhase == Derive.HostPhase.Offline ->
              Notice("$hostShortName isn't answering", lastSeenLabel.ifBlank { "unreachable" })
          hostPhase == Derive.HostPhase.Asking -> Notice("Checking…", "asking $hostShortName")
          isLive && agentProcesses == null ->
              Notice("Sampling…", "the Mac helper is taking its first reading")
          else -> null
        }

  public val vms: List<Vm>
    get() {
      if (isDemoMode) return MockHost.vms
      val live = agentVms
      if (!isLive || live == null || !live.available) return emptyList()
      return live.items.map { vm ->
        val running = vm.status.equals("Running", ignoreCase = true)
        Vm(
            name = vm.name,
            subtitle =
                Format.parts(
                    vm.arch, "${vm.cpus} cpu", Format.memoryBytes(vm.memoryBytes), vm.vmType),
            tone = if (running) StatusTone.Ok else StatusTone.Warn,
            tag = vm.status.lowercase(Locale.ROOT),
            tagTone = if (running) TagTone.Ok else TagTone.Warn,
        )
      }
    }

  public val vmsNotice: Notice?
    get() =
        when {
          isDemoMode -> null
          hostPhase == Derive.HostPhase.Offline ->
              Notice("$hostShortName isn't answering", lastSeenLabel.ifBlank { "unreachable" })
          hostPhase == Derive.HostPhase.Asking -> Notice("Checking…", "asking $hostShortName")
          else -> liveNotice(agentVms, "limactl")
        }

  public val containers: List<Container>
    get() {
      if (isDemoMode) return MockHost.containers
      val live = agentContainers
      if (!isLive || live == null || !live.available) return emptyList()
      // Pause sandboxes gone and a pod's containers on one row; see
      // Derive.groupContainers for why the raw `docker ps` list was unreadable.
      return Derive.groupContainers(live.items, { it.name }, { it.image }).map { group ->
        if (!group.pod) {
          val c = group.members.single()
          Container(c.name, c.image, c.status)
        } else {
          Container(
              name = group.title,
              // The workloads by their own names -- the second field of
              // `k8s_<container>_<pod>_...` -- rather than a list of images.
              subtitle =
                  group.members.joinToString(", ") { c ->
                    c.name.split('_').getOrElse(1) { c.name }
                  },
              trailing = group.members.first().status,
          )
        }
      }
    }

  /** Pause sandboxes left out of [containers], so the list can say it hid them. */
  public val hiddenPauseContainers: Int
    get() {
      val live = agentContainers
      if (!isLive || live == null || !live.available) return 0
      return Derive.pauseCount(live.items, { it.name }, { it.image })
    }

  public val containersNotice: Notice?
    get() =
        when {
          isDemoMode -> null
          hostPhase == Derive.HostPhase.Offline ->
              Notice("$hostShortName isn't answering", lastSeenLabel.ifBlank { "unreachable" })
          hostPhase == Derive.HostPhase.Asking -> Notice("Checking…", "asking $hostShortName")
          else -> liveNotice(agentContainers, "docker / podman")
        }

  /**
   * The K3s nodes, which used to share a section with the Lima VMs.
   *
   * They are separate endpoints with separate failure modes: `limactl` can be missing while
   * `kubectl` works, and one list showing both could only report the worse of the two.
   */
  public val nodes: List<Vm>
    get() {
      val live = agentK8s
      if (!isLive || live == null || !live.available) return emptyList()
      return live.items.map { node ->
        Vm(
            name = node.name,
            subtitle = "${node.roles.joinToString(", ").ifBlank { "no role" }} · ${node.version}",
            tone = if (node.ready) StatusTone.Ok else StatusTone.Crit,
            tag = if (node.ready) "ready" else "not ready",
            tagTone = if (node.ready) TagTone.Ok else TagTone.Sanguine,
        )
      }
    }

  public val nodesNotice: Notice?
    get() =
        when {
          isDemoMode -> Notice("No cluster behind this screen", "simulated")
          hostPhase == Derive.HostPhase.Offline ->
              Notice("$hostShortName isn't answering", lastSeenLabel.ifBlank { "unreachable" })
          hostPhase == Derive.HostPhase.Asking -> Notice("Checking…", "asking $hostShortName")
          else -> liveNotice(agentK8s, "kubectl")
        }

  public val macDeveloperTools: Derive.MacDeveloperToolsSpec
    get() =
        Derive.macDeveloperTools(
            isDemoMode = isDemoMode,
            availableTools = agentTools?.tools?.filterValues { it.available }?.keys.orEmpty(),
            containersAvailable = agentContainers?.available,
            vmsAvailable = agentVms?.available,
            k8sAvailable = agentK8s?.available,
            prometheusReported = prometheusConfigured == true,
        )

  /** The section header, which carries the count and so must not invent one. */
  public val containersLabel: String
    get() {
      if (isDemoMode) return "Docker · ${MockHost.containers.size} containers"
      val live = agentContainers
      if (!isLive || live == null) return "Containers"
      if (!live.available) return "Containers · unavailable"
      val runtime = live.detail.ifBlank { "containers" }
      return "$runtime · ${live.items.size} running"
    }

  /**
   * GPU and Neural Engine, as the Mac can actually report them.
   *
   * A percentage meter is deliberately absent here. Watts are not a fraction of anything the phone
   * knows, and the meter that used to sit under these numbers was drawing a random walk.
   */
  public val gpuPlate: HonestMetric
    get() = powerPlate("GPU", gpu, "Metal · 2 clients", gpuWatts)

  public val anePlate: HonestMetric
    get() = powerPlate("Neural Engine", ane, "ollama · llama3.3", aneWatts)

  private fun powerPlate(
      label: String,
      simulated: Int,
      simulatedSub: String,
      watts: Double?,
  ): HonestMetric =
      when {
        isDemoMode -> HonestMetric(label, "$simulated%", simulatedSub, simulated)
        hostPhase == Derive.HostPhase.Asking && agentMetrics == null ->
            HonestMetric(label, "—", "asking…", null)
        hostPhase == Derive.HostPhase.Offline && watts == null ->
            HonestMetric(
                label,
                "—",
                Derive.unansweredHostLine(hostShortName, lastSeenLabel),
                null,
                stale = true,
            )
        watts != null ->
            HonestMetric(
                label,
                Format.watts(watts),
                Derive.readingSubline("power, not load", isStaleReading, lastSeenLabel),
                null,
                stale = isStaleReading,
            )
        else ->
            HonestMetric(
                label,
                "n/a",
                powerQueryReason.ifBlank { POWER_UNAVAILABLE },
                null,
                stale = isStaleReading,
            )
      }

  /**
   * Thermals on the Mac screen, mirroring the Home widget rather than contradicting it.
   *
   * Two tiles claiming different temperatures for one machine is worse than one tile saying it
   * cannot read the SoC, which is the truth: there is no die temperature and no fan speed without
   * root, so this reports throttling state and the battery's own sensor.
   *
   * What it no longer does is say so HERE. Five plates each carrying their own "n/a" turned the
   * screen into a list of apologies; [computeFootnote] says it once, at the bottom, and every plate
   * above it just shows what it has.
   */
  public val thermalPlate: HonestMetric
    get() {
      if (isDemoMode) {
        return HonestMetric(
            "Thermals",
            "$temperature°",
            "fans $fanRpm rpm",
            temperature,
            warn = temperature > THERMAL_WARN_C,
        )
      }
      val m =
          agentMetrics
              ?: return HonestMetric(
                  label = "Thermals",
                  value = "—",
                  sub =
                      if (hostPhase == Derive.HostPhase.Offline)
                          Derive.unansweredHostLine(hostShortName, lastSeenLabel)
                      else "asking…",
                  percent = null,
                  stale = isStaleReading,
              )
      return HonestMetric(
          label = "Thermals",
          value = if (m.throttled) "${m.cpuSpeedLimitPercent}%" else "ok",
          sub =
              Derive.readingSubline(
                  Derive.batteryTemperatureLabel(m.batteryTemperatureC),
                  isStaleReading,
                  lastSeenLabel,
              ),
          percent = if (m.throttled) 100 - m.cpuSpeedLimitPercent else null,
          warn = m.throttled,
          stale = isStaleReading,
      )
    }

  /**
   * The line under the CPU spark.
   *
   * `top` reports one busy figure for the machine, not a P/E split -- that needs `powermetrics` and
   * root. The line said "P-cores 34% · E-cores 12%" for numbers nothing had ever measured, and then
   * said "P/E split n/a", which was true but is [computeFootnote]'s job. What it carries now is
   * what this Mac actually reports: the load average and how many cores are sharing it.
   */
  public val cpuBreakdown: String
    get() {
      if (isDemoMode) return "P-cores 34% · E-cores 12%"
      val m =
          agentMetrics
              ?: return when (hostPhase) {
                Derive.HostPhase.Offline -> Derive.unansweredHostLine(hostShortName, lastSeenLabel)
                else -> "asking…"
              }
      val cores = agentHost?.cores?.takeIf { it > 0 }?.let { "$it cores" }
      return Derive.readingSubline(
          Format.parts("load ${"%.2f".format(m.load1)}", cores),
          isStaleReading,
          lastSeenLabel,
      )
    }

  /**
   * The one place the Mac screen admits what it cannot read.
   *
   * Every figure named here needs root (`powermetrics`), an SMC reader, or a second sampling call
   * the agent does not make. Each used to be an "n/a" on the plate it belonged to; five of those
   * across one screen read as a broken app rather than an honest one, and the honesty was harder to
   * find, not easier. Null when nothing is being measured at all -- the simulated screen has a
   * bigger caveat than this one, and it is already tagged.
   */
  public val computeFootnote: String?
    get() =
        if (isDemoMode || agentMetrics == null) null
        else "Not readable without root: SoC temperature, fans, P/E split, disk throughput."

  public val memoryPlate: HonestMetric
    get() {
      if (isDemoMode) {
        return HonestMetric(
            "Memory pressure", "$MEMORY_PERCENT%", "26.4 / 64 GB · swap 0 B", MEMORY_PERCENT)
      }
      val m =
          agentMetrics
              ?: return HonestMetric(
                  label = "Memory pressure",
                  value = "—",
                  sub =
                      if (hostPhase == Derive.HostPhase.Offline)
                          Derive.unansweredHostLine(hostShortName, lastSeenLabel)
                      else "asking…",
                  percent = null,
                  stale = isStaleReading,
              )
      val pressure = m.memoryFreePercent?.let { (100 - it).coerceIn(0, 100) }
      return HonestMetric(
          label = "Memory pressure",
          value = pressure?.let { "$it%" } ?: "—",
          sub =
              Derive.readingSubline(
                  Format.parts(
                      Format.memoryPair(m.memoryUsedBytes, m.memoryTotalBytes),
                      m.swapUsedBytes?.let { "swap ${Format.formatBytes(it)}" },
                      m.memoryFreePercent?.let { "kernel free $it%" }
                          ?: "update the Mac helper for pressure",
                  ),
                  isStaleReading,
                  lastSeenLabel,
              ),
          percent = pressure,
          warn = pressure?.let { Derive.isMemoryWarn(it) } ?: false,
          stale = isStaleReading,
      )
    }

  /**
   * app / wired / compressed / cached, which `vm_stat` gives and this agent does not read.
   *
   * Empty while live rather than one line saying so: that sentence was the fourth "not read" on the
   * screen, and it now lives once in [computeFootnote].
   */
  public val memoryBreakdown: List<String>
    get() =
        if (isDemoMode) listOf("app 18.1 GB", "wired 4.2 GB", "compressed 2.1 GB", "cached 12 GB")
        else emptyList()

  public val batteryPlate: HonestMetric
    get() {
      if (isDemoMode) {
        return HonestMetric("Battery", "$BATTERY_PERCENT%", "$powerDraw W · on AC", BATTERY_PERCENT)
      }
      val m =
          agentMetrics
              ?: return HonestMetric(
                  label = "Battery",
                  value = "—",
                  sub =
                      if (hostPhase == Derive.HostPhase.Offline)
                          Derive.unansweredHostLine(hostShortName, lastSeenLabel)
                      else "asking…",
                  percent = null,
                  stale = isStaleReading,
              )
      if (!m.batteryPresent) {
        return HonestMetric(
            label = "Battery",
            value = "n/a",
            sub = Derive.readingSubline("no battery", isStaleReading, lastSeenLabel),
            percent = null,
            stale = isStaleReading,
        )
      }
      return HonestMetric(
          label = "Battery",
          value = "${m.batteryPercent}%",
          // On AC the battery's own draw is 0 by definition; the adapter's
          // figure (API v1.5.1) is the one that says anything there.
          sub =
              Derive.readingSubline(
                  Derive.batteryPowerLabel(m.onAc, m.charging, m.drawWatts, m.systemWatts),
                  isStaleReading,
                  lastSeenLabel,
              ),
          percent = m.batteryPercent,
          warn = !m.onAc && m.batteryPercent < BATTERY_WARN_PERCENT,
          stale = isStaleReading,
      )
    }

  public val diskPlate: HonestMetric
    get() {
      if (isDemoMode) {
        return HonestMetric(
            "Disk · Macintosh HD", "1.21 / 2 TB", "R 42 MB/s · W 8 MB/s", DISK_PERCENT)
      }
      val m =
          agentMetrics
              ?: return HonestMetric(
                  label = "Disk",
                  value = "—",
                  sub =
                      if (hostPhase == Derive.HostPhase.Offline)
                          Derive.unansweredHostLine(hostShortName, lastSeenLabel)
                      else "asking…",
                  percent = null,
                  stale = isStaleReading,
              )
      val used = m.diskUsedPercent.roundToInt()
      val fill = Derive.diskFill(m.diskUsedPercent)
      return HonestMetric(
          label = "Disk",
          value = "$used%",
          // How full, then how much room is left, which is the question anyone
          // actually has. The data volume since API v1.5.1: `/` is the sealed
          // system snapshot and read 1% on a disk that was 90% full.
          sub =
              Derive.readingSubline(
                  Format.parts(
                      if (m.diskTotalBytes > 0) Format.bytesPair(m.diskUsedBytes, m.diskTotalBytes)
                      else
                          m.diskUsedBytes
                              .takeIf { it > 0 }
                              ?.let { "${Format.formatBytes(it)} used" },
                      m.diskAvailableBytes
                          .takeIf { it > 0 }
                          ?.let { "${Format.formatBytes(it)} free" },
                  ),
                  isStaleReading,
                  lastSeenLabel,
              ),
          percent = used,
          warn = fill == Derive.Fill.Warn,
          crit = fill == Derive.Fill.Crit,
          stale = isStaleReading,
      )
    }

  /** What the console is actually talking to. */
  public val consoleSubtitle: String
    get() =
        when {
          agentUrl.isBlank() -> "No Mac connected"
          else -> "Runs on your Mac"
        }

  /** Where a PromQL query would go, named rather than asserted. */
  public val promqlSource: String
    get() =
        when {
          agentUrl.isBlank() -> "source · none · configure the Mac helper in Settings"
          else -> "source · ${agentHostLabel()} · via the Mac helper"
        }

  /** The Mac screen's header line. */
  public val computeSubline: String
    get() {
      if (isDemoMode) return "Apple M4 Max · 16c CPU · 40c GPU · 64 GB"
      val h =
          agentHost
              ?: return if (hostPhase == Derive.HostPhase.Offline)
                  Derive.unansweredHostLine(hostShortName, lastSeenLabel)
              else "asking…"
      return Derive.readingSubline(
          Format.parts(h.model, h.chip, "${h.cores} cores", Format.memoryBytes(h.memoryBytes)),
          isStaleReading,
          lastSeenLabel,
      )
    }

  // --- media --------------------------------------------------------------

  /**
   * What is playing, when anything can say so.
   *
   * Nothing can. macOS exposes no now-playing information to a shell without private frameworks or
   * an extra helper, so the plate says that in as many words rather than keeping a track title that
   * was invented in a mock. The transport buttons underneath are real HID and stay.
   */
  public val activeMediaPlayer: AgentMediaPlayer?
    get() {
      if (isDemoMode) return null
      val m = agentMedia ?: return null
      val players = m.players
      if (players.isEmpty()) return null
      return players.firstOrNull { it.id == selectedMediaPlayerId }
          ?: players.firstOrNull { it.id == m.activePlayer }
          ?: players.firstOrNull()
    }

  public val isMediaPlaying: Boolean
    get() = if (isDemoMode) playing else activeMediaPlayer?.playing ?: false

  public val mediaProgress: Float?
    get() {
      if (isDemoMode) return TRACK_PERCENT / 100f
      val p = activeMediaPlayer ?: return null
      if (p.durationMs <= 0L) return null
      return Slice3Policy.mediaProgressFraction(p.positionMs, p.durationMs)
    }

  public val mediaTitle: String
    get() =
        when {
          isDemoMode -> if (playing) "Ambient Works 85–92" else "Paused"
          activeMediaPlayer != null ->
              activeMediaPlayer!!.title.ifBlank { activeMediaPlayer!!.name }
          agentMedia != null -> agentMedia!!.reason.ifBlank { "No active player" }
          else -> "Now playing · n/a"
        }

  public val mediaArtworkBase64: String?
    get() = if (isDemoMode) null else activeMediaPlayer?.artworkBase64

  public val mediaArtworkMime: String?
    get() = if (isDemoMode) null else activeMediaPlayer?.artworkMime

  public val mediaSub: String
    get() {
      if (isDemoMode) return "2:41 / 4:03"
      val p = activeMediaPlayer
      if (p == null) {
        return if (agentMedia != null)
            "Start Spotify, Music, a browser, IINA, VLC, or QuickTime on your Mac"
        else "no public API without extra tools"
      }
      val who = listOf(p.artist, p.album).filter { it.isNotBlank() }.joinToString(" · ")
      val time =
          if (p.durationMs > 0L) {
            "${Slice3Policy.formatMediaDurationMs(p.positionMs)} / ${Slice3Policy.formatMediaDurationMs(p.durationMs)}"
          } else {
            ""
          }
      return listOf(who, time).filter { it.isNotBlank() }.joinToString(" · ").ifBlank { p.name }
    }

  /** The volume the MAC reports, not the one we guessed. Null when nothing has said. */
  public val volumeValue: String
    get() {
      if (isDemoMode) return "$volume%"
      val a = agentAudio ?: return "n/a"
      return if (a.muted) "muted" else "${a.volumePercent}%"
    }

  public val volumeFraction: Float?
    get() = if (isDemoMode) volume / 100f else agentAudio?.let { it.volumePercent / 100f }

  /**
   * Brightness has no read source at all.
   *
   * There is no `pmset`-style display brightness the agent could read on an external or built-in
   * panel without extra tooling, so the keys stay -- they work over HID -- and the number goes
   * away, because the local guess was drifting further from the real value with every press.
   */
  public val brightnessValue: String
    get() = if (isDemoMode) "$brightness%" else "n/a"

  public val brightnessFraction: Float?
    get() = if (isDemoMode) brightness / 100f else null

  /**
   * A list's absence, as a headline and the tool's own words.
   *
   * The title comes from [headline], which is given the reason: Docker's socket error has a
   * recognisable shape worth naming, most tools' do not. The raw reason goes underneath, clipped to
   * one line -- nothing is hidden, it is just no longer the headline.
   */
  private fun <T> liveNotice(
      list: AgentList<T>?,
      tool: String,
  ): Notice? =
      when {
        !isLive -> null
        list == null -> Notice("Checking…", "")
        !list.available -> {
          val (headline, detail) = Derive.macToolNoticeLines(tool, list.reason)
          Notice(headline, detail)
        }
        else -> null
      }

  /** User macros come first, so a just-saved one is where the author left it. */
  public val macros: List<Macro>
    get() = if (isDemoMode) userMacros + MockHost.builtInMacros else userMacros.toList()

  public val widgets: List<Widget>
    get() {
      val raw =
          when {
            isDemoMode -> simulatedWidgets
            agentMetrics != null -> liveWidgets(agentMetrics!!)
            else -> emptyList()
          }
      return raw.filterNot { it.id in hiddenWidgets }
    }

  /**
   * Widgets from a real reading.
   *
   * Every figure the agent marks unavailable is labelled so on the widget rather than left as a
   * plausible-looking zero: there is no SoC temperature and no fan speed without root, so the
   * thermal tile shows throttling state and the battery's own sensor instead.
   */
  private fun liveWidgets(m: AgentMetrics): List<Widget> {
    val h = agentHost
    val stale = isStaleReading
    val seen = lastSeenLabel
    val pressure = m.memoryFreePercent?.let { (100 - it).coerceIn(0, 100) }
    val cpuValue = if (m.cpuReady) "${m.cpuBusyPercent.roundToInt()}%" else "…"
    val cpuSub =
        when {
          !m.cpuReady -> "sampling…"
          h != null -> "${h.chip} · ${h.cores} cores"
          else -> "load ${"%.2f".format(m.load1)}"
        }
    val thermalValue = if (m.throttled) "${m.cpuSpeedLimitPercent}%" else "ok"
    val thermalSub = Derive.batteryTemperatureLabel(m.batteryTemperatureC)
    val batValue = if (m.batteryPresent) "${m.batteryPercent}%" else "n/a"
    val batSub =
        when {
          !m.batteryPresent -> "no battery"
          else -> Derive.batteryPowerLabel(m.onAc, m.charging, m.drawWatts, m.systemWatts)
        }
    return listOf(
        Widget(
            id = "cpu",
            label = "CPU",
            value = cpuValue,
            sub = Derive.readingSubline(cpuSub, stale, seen),
            percent = if (m.cpuReady) m.cpuBusyPercent.roundToInt() else 0,
            stale = stale,
        ),
        Widget(
            id = "mem",
            label = "Memory pressure",
            value = pressure?.let { "$it%" } ?: "—",
            sub =
                Derive.readingSubline(
                    "${Format.memoryPair(m.memoryUsedBytes, m.memoryTotalBytes)} used",
                    stale,
                    seen,
                ),
            percent = pressure ?: 0,
            warn = pressure?.let { Derive.isMemoryWarn(it) } ?: false,
            stale = stale,
        ),
        Widget(
            id = "temp",
            label = "Thermals",
            value = thermalValue,
            sub = Derive.readingSubline(thermalSub, stale, seen),
            percent = if (m.throttled) 100 - m.cpuSpeedLimitPercent else 0,
            warn = m.throttled,
            stale = stale,
        ),
        Widget(
            id = "bat",
            label = "Battery",
            value = batValue,
            sub = Derive.readingSubline(batSub, stale, seen),
            percent = if (m.batteryPresent) m.batteryPercent else 0,
            warn = m.batteryPresent && !m.onAc && m.batteryPercent < BATTERY_WARN_PERCENT,
            stale = stale,
        ),
    )
  }

  private val simulatedWidgets: List<Widget>
    get() =
        listOf(
            Widget("cpu", "CPU", "${cpu.last()}%", "M4 Max · 16 cores", cpu.last()),
            Widget("mem", "Memory pressure", "$MEMORY_PERCENT%", "26.4 / 64 GB", MEMORY_PERCENT),
            Widget(
                id = "temp",
                label = "Thermals",
                value = "$temperature°",
                sub = "fans $fanRpm rpm",
                percent = temperature,
                warn = temperature > THERMAL_WARN_C,
            ),
            Widget("bat", "Battery", "$BATTERY_PERCENT%", "$powerDraw W · on AC", BATTERY_PERCENT),
        )

  /** True once at least one "Running now" source has answered for the current host. */
  private val hasRunningNowReading: Boolean
    get() =
        agentClaudeSessions != null ||
            agentVms != null ||
            agentContainers != null ||
            agentK8s != null

  /** Empty-list message under Home's "Running now" heading when [runningNow] is empty. */
  public val runningNowEmpty: String?
    get() =
        if (runningNow.isEmpty()) Derive.runningNowEmptyMessage(hostPhase, hasRunningNowReading)
        else null

  /** Single offline row shown in lists when a saved Mac stops answering. */
  private fun offlineRunningItem(): RunningItem =
      RunningItem(
          moduleId = "",
          title = Derive.unansweredHostLine(hostShortName),
          subtitle = lastSeenLabel.ifBlank { "no reply from Mac" },
          tone = StatusTone.Crit,
          tag = "unreachable",
          tagTone = TagTone.Sanguine,
      )

  /**
   * What is actually running, when the Mac can say.
   *
   * Every row here is derived from an endpoint, and a row whose endpoint said `available:false`
   * carries that reason as its subtitle instead of a count. Antigravity has no source on this
   * machine at all, so in live mode it is absent rather than green -- an item nobody is measuring
   * should not be sitting in a list called "Running now".
   */
  public val runningNow: List<RunningItem>
    get() {
      if (isDemoMode) return MockHost.runningNow
      if (hostPhase == Derive.HostPhase.Offline) return listOf(offlineRunningItem())
      if (!isLive) return emptyList()
      val rows = mutableListOf<RunningItem>()
      agentClaudeSessions?.let { sessions ->
        val real = claudeRealPending
        val waiting =
            Derive.claudeWaitingCount(real, sessions.count { Derive.claudeWaiting(it.state) })
        val idle = sessions.isEmpty()
        rows +=
            RunningItem(
                moduleId = "claude",
                title = "Claude Code",
                // Prompts the phone can answer are the reason to look, so they
                // take the line. Otherwise the dashboard's own sentence, from
                // the same function, so the two screens cannot disagree about
                // one Mac.
                subtitle =
                    if (real != null && real > 0) Derive.claudeWaitingLine(real)
                    else
                        Derive.claudeSummary(
                            sessions.size, waiting, agentSessions?.runningProcesses),
                tone =
                    when {
                      waiting > 0 -> StatusTone.Warn
                      idle -> StatusTone.Neutral
                      else -> StatusTone.Run
                    },
                tag =
                    when {
                      real != null && real > 0 -> Derive.claudeWaitingTag(real)
                      waiting > 0 -> "waiting"
                      idle -> "idle"
                      else -> "running"
                    },
                tagTone =
                    when {
                      waiting > 0 -> TagTone.Warn
                      idle -> TagTone.Neutral
                      else -> TagTone.Accent
                    },
            )
      }
      agentPrs?.let { list ->
        val states =
            list.items.map {
              Derive.prCheck(it.isDraft, it.checksSuccess, it.checksFailure, it.checksPending)
            }
        val green = states.count { it == Derive.PrCheck.Green }
        val red = states.count { it == Derive.PrCheck.Red }
        rows +=
            RunningItem(
                moduleId = "prs",
                title = "Pull requests",
                subtitle =
                    if (list.available) "${list.items.size} open · $green green · $red red"
                    // gh missing, or logged out, in gh's own words.
                    else Format.clip(list.reason.ifBlank { "gh said nothing about why" }),
                tone =
                    when {
                      !list.available -> StatusTone.Neutral
                      red > 0 -> StatusTone.Crit
                      else -> StatusTone.Ok
                    },
                tag =
                    when {
                      !list.available -> "no source"
                      red > 0 -> "$red red"
                      else -> "${list.items.size} open"
                    },
                tagTone =
                    when {
                      !list.available -> TagTone.Outline
                      red > 0 -> TagTone.Sanguine
                      else -> TagTone.Ok
                    },
            )
      }
      agentAntigravity?.let { ag ->
        rows +=
            RunningItem(
                moduleId = "antigravity",
                title = "Antigravity",
                subtitle =
                    if (ag.available) "v${ag.version} · ${ag.models.size} models" else ag.reason,
                tone = if (ag.available) StatusTone.Ok else StatusTone.Neutral,
                tag = if (ag.available) "ready" else "no source",
                tagTone = if (ag.available) TagTone.Ok else TagTone.Outline,
            )
      }
      agentOllama?.let { o ->
        val loaded = o.running.size
        rows +=
            RunningItem(
                moduleId = "ollama",
                title = "Ollama",
                subtitle =
                    if (o.available) "${o.models.size} models · $loaded loaded" else o.reason,
                tone = if (!o.available) StatusTone.Neutral else StatusTone.Ok,
                tag =
                    when {
                      !o.available -> "no source"
                      loaded > 0 -> "$loaded loaded"
                      else -> "idle"
                    },
                tagTone =
                    when {
                      !o.available -> TagTone.Outline
                      loaded > 0 -> TagTone.Ok
                      else -> TagTone.Neutral
                    },
            )
      }
      agentOmlx?.let { x ->
        val modelCount = x.models.size
        val reqs = x.stats?.requests
        rows +=
            RunningItem(
                moduleId = "omlx",
                title = "oMLX",
                subtitle =
                    if (x.available) {
                      Format.parts(
                          "$modelCount ${if (modelCount == 1) "model" else "models"}",
                          reqs?.let { "${Format.compactCount(it)} reqs" },
                          x.endpoint.ifBlank { null },
                      )
                    } else {
                      x.reason
                    },
                tone = if (!x.available) StatusTone.Neutral else StatusTone.Ok,
                tag =
                    when {
                      !x.available -> "no source"
                      modelCount > 0 -> "$modelCount ${if (modelCount == 1) "model" else "models"}"
                      else -> "idle"
                    },
                tagTone =
                    when {
                      !x.available -> TagTone.Outline
                      modelCount > 0 -> TagTone.Ok
                      else -> TagTone.Neutral
                    },
            )
      }
      agentVms?.let { v ->
        val running = v.items.count { it.status.equals("Running", ignoreCase = true) }
        val stopped = v.items.size - running
        rows +=
            RunningItem(
                moduleId = "lima",
                title = "Lima VMs",
                subtitle = if (v.available) "$running running · $stopped stopped" else v.reason,
                tone =
                    when {
                      !v.available -> StatusTone.Neutral
                      stopped > 0 -> StatusTone.Warn
                      else -> StatusTone.Ok
                    },
                tag =
                    when {
                      !v.available -> "no source"
                      stopped > 0 -> "$stopped down"
                      else -> "ready"
                    },
                tagTone =
                    when {
                      !v.available -> TagTone.Outline
                      stopped > 0 -> TagTone.Warn
                      else -> TagTone.Ok
                    },
            )
      }
      agentK8s?.let { k ->
        val ready = k.items.count { it.ready }
        val outOfSync =
            agentArgo?.takeIf { it.available }?.items?.count { !Derive.argoOk(it.sync, it.health) }
        rows +=
            RunningItem(
                moduleId = "homelab",
                title = "Homelab · K3s",
                subtitle =
                    if (k.available)
                        Format.parts(
                            "$ready/${k.items.size} nodes ready",
                            k.detail.ifBlank { null },
                            // ArgoCD as a clause on the row that already
                            // exists rather than a second cluster row: it is
                            // the same cluster, and two rows for it would
                            // read as two of them.
                            when {
                              outOfSync == null -> null
                              outOfSync > 0 -> "$outOfSync out of sync"
                              else ->
                                  "${agentArgo?.items?.size ?: 0} app" +
                                      "${plural(agentArgo?.items?.size ?: 0)} synced"
                            },
                        )
                    else k.reason,
                tone =
                    when {
                      !k.available -> StatusTone.Neutral
                      (outOfSync ?: 0) > 0 -> StatusTone.Warn
                      ready == k.items.size && ready > 0 -> StatusTone.Ok
                      else -> StatusTone.Warn
                    },
                tag =
                    when {
                      !k.available -> "no source"
                      (outOfSync ?: 0) > 0 -> "$outOfSync drifted"
                      else -> "$ready/${k.items.size}"
                    },
                tagTone =
                    when {
                      !k.available -> TagTone.Outline
                      (outOfSync ?: 0) > 0 -> TagTone.Warn
                      ready == k.items.size && ready > 0 -> TagTone.Ok
                      else -> TagTone.Warn
                    },
            )
      }
      agentContainers?.let { c ->
        rows +=
            RunningItem(
                moduleId = "docker",
                title =
                    if (c.available)
                        c.detail.ifBlank { "Containers" }.replaceFirstChar { it.uppercase() }
                    else Format.containerTitle(c.reason),
                subtitle =
                    if (c.available) "${c.items.size} container${plural(c.items.size)}"
                    // The runtime's own sentence, cut to one line: the full
                    // Docker socket error is three times the width of a row.
                    else Format.clip(c.reason),
                tone = if (c.available) StatusTone.Ok else StatusTone.Neutral,
                tag = if (c.available) "${c.items.size}" else "no source",
                tagTone = if (c.available) TagTone.Ok else TagTone.Outline,
            )
      }
      agentVitruvianSpeaker?.let { hs ->
        val hasCatalog = Derive.hasVitruvianSpeakerCatalog(hs.available, hs.catalog)
        val health = speakerHealth(hs)
        rows +=
            RunningItem(
                moduleId = "speaker",
                title = "Vitruvian Speaker",
                // Where it will speak is the thing to know at a glance; the
                // reason replaces it when there is nothing to speak through.
                subtitle =
                    if (hasCatalog)
                        if (speakerSilent(hs)) Derive.NO_OUTPUTS
                        else
                            Format.parts(
                                speakerOutputs(hs),
                                // Speech length lives on the dashboard: with it, this
                                // line ran past one row and cut "quiet hours" off.
                                if (hs.pauseMedia) "pauses media" else null,
                                if (hs.quietHoursEnabled) "quiet hours" else null,
                            )
                    // The sentence itself lives once, in the Vitruvian Speaker area.
                    else "settings unavailable",
                tone =
                    when {
                      !hasCatalog -> StatusTone.Warn
                      health == Derive.SpeakerHealth.Ok -> StatusTone.Ok
                      health == Derive.SpeakerHealth.Off -> StatusTone.Neutral
                      else -> StatusTone.Warn
                    },
                tag = speakerStatus(hs),
                tagTone =
                    if (hasCatalog && health == Derive.SpeakerHealth.Ok) TagTone.Ok
                    else TagTone.Outline,
            )
      }
      agentHubStatus?.let { hs ->
        rows +=
            RunningItem(
                moduleId = "hub",
                title = "Vitruvian Hub",
                subtitle =
                    if (hs.available) {
                      "${hs.profiles.size} profile${plural(hs.profiles.size)} · ${hs.pages.size} page${plural(hs.pages.size)}"
                    } else {
                      hs.reason.ifBlank { "not running" }
                    },
                tone = if (hs.available) StatusTone.Ok else StatusTone.Neutral,
                tag = if (hs.available) "ready" else "offline",
                tagTone = if (hs.available) TagTone.Ok else TagTone.Outline,
            )
      }
      return Derive.visibleRunningNow(
          rows,
          galleryIds = MockHost.gallery.map { it.id }.toSet(),
          shownIds = effectiveInstalled,
          moduleId = { it.moduleId },
          tag = { it.tag },
      )
    }

  private val knownModuleIds: Set<String> = MockHost.gallery.map { it.id }.toSet()

  private fun dashboardFor(id: String): ModuleDashboard {
    if (id == "speaker") {
      if (isLive || !isDemoMode) {
        return vitruvianSpeakerDashboard()
      }
      return simulatedVitruvianSpeakerDashboard()
    }
    if (isDemoMode) {
      return when (id) {
        "prs" -> simulatedPrsDashboard()
        "tv" -> simulatedTvDashboard()
        "hub" -> simulatedHubDashboard()
        else ->
            MockHost.dashboards(agentTranscript.toList(), !agentPaused)[id] ?: unwiredDashboard(id)
      }
    }
    if (!isLive) {
      return offlineDashboard(liveDashboard(id) ?: unwiredDashboard(id), noMacStreamLine())
    }
    return liveDashboard(id) ?: unwiredDashboard(id)
  }

  /**
   * A module page for a paired Mac that is not answering: whatever the Mac last said, marked
   * offline, with [line] (from [noMacLine]) as the only stream line, so nothing on it reads as a
   * fresh answer. Demo data is never shown for a paired Mac.
   */
  private fun offlineDashboard(base: ModuleDashboard, line: String): ModuleDashboard =
      base.copy(
          status = "${hostShortName} isn't answering",
          statusTone = StatusTone.Warn,
          lines = listOf(TerminalLine(" ", line, TerminalTone.Warn)),
          cursor = false,
          prompts = false,
          composer = null,
          quick = emptyList(),
      )

  /** The modules that have a real source on this machine. */
  private fun liveDashboard(id: String): ModuleDashboard? =
      when (id) {
        "claude" -> claudeDashboard()
        "prs" -> prsDashboard()
        "lima" -> limaDashboard()
        "homelab" -> homelabDashboard()
        "docker" -> dockerDashboard()
        "ollama" -> ollamaDashboard()
        "omlx" -> omlxDashboard()
        "speaker" -> vitruvianSpeakerDashboard()
        "tv" -> tvDashboard()
        "hub" -> hubDashboard()
        "antigravity" -> antigravityDashboard()
        "grafana" -> grafanaDashboard()
        else -> null
      }

  /** The sessions the agent inferred, newest state first-hand rather than the phone's guess. */
  private fun claudeDashboard(): ModuleDashboard {
    val sessions = agentClaudeSessions.orEmpty()
    val processes = agentSessions?.runningProcesses ?: 0
    val real = claudeRealPending
    val waiting = Derive.claudeWaitingCount(real, sessions.count { Derive.claudeWaiting(it.state) })
    val selected = selectedSession
    return ModuleDashboard(
        id = "claude",
        name = "Claude Code",
        // The same sentence Home's "Running now" row prints.
        meta =
            Format.parts(
                Derive.claudeSummary(sessions.size, waiting, agentSessions?.runningProcesses),
                shortHostName().ifBlank { null },
            ),
        status =
            when {
              waiting > 0 -> "$waiting waiting"
              processes > 0 -> "running"
              else -> "idle"
            },
        statusTone =
            when {
              waiting > 0 -> StatusTone.Warn
              processes > 0 -> StatusTone.Run
              else -> StatusTone.Neutral
            },
        metrics =
            listOf(
                ModuleMetric("Sessions", "${sessions.size}", "recent transcripts"),
                // The tile that earns the module: a session blocked on a
                // permission prompt is one nobody is watching, and it is the
                // only number here that asks the user to do something.
                // Measured when the agent can say (the prompts it holds for
                // this phone); the transcript guess otherwise, and labelled so.
                ModuleMetric(
                    "Waiting",
                    "$waiting",
                    if (real == null) "guessed from transcripts" else "for you, here"),
                ModuleMetric(
                    "Processes",
                    agentSessions?.let { "${it.runningProcesses}" } ?: "…",
                    "live claude binaries"),
            ),
        streamLabel =
            if (selected != null) "Session · ${sessionName(selected)}"
            else "Transcript · this phone",
        lines = transcriptLines(selected),
        cursor = !agentPaused,
        prompts = true,
        markdown = true,
        listLabel = "Sessions",
        rows = sessions.map(::claudeSessionRow),
    )
  }

  /** The selected session, or null when nothing is selected or the selection has gone away. */
  private val selectedSession: AgentClaudeSession?
    get() = agentClaudeSessions?.firstOrNull { it.sessionId == selectedSessionId }

  /**
   * What the stream pane shows.
   *
   * With a session selected: what that session last said, from the Mac, above this phone's own
   * exchanges with it. The two are labelled separately because they came from different places --
   * the first is the transcript on the Mac, the rest is what was typed here.
   */
  private fun transcriptLines(session: AgentClaudeSession?): List<TerminalLine> {
    if (session == null) return agentTranscript.toList()
    val head = mutableListOf<TerminalLine>()
    head += TerminalLine(" ", "last from ${sessionName(session)}", TerminalTone.Dim)
    when {
      session.lastText.isNotBlank() ->
          head += TerminalLine("‹", session.lastText, TerminalTone.Text)
      session.lastTool.isNotBlank() ->
          head += TerminalLine("‹", "tool · ${session.lastTool}", TerminalTone.Dim)
      else -> head += TerminalLine("‹", "nothing parseable in the last records", TerminalTone.Dim)
    }
    return head + agentTranscript.toList()
  }

  /**
   * One Claude Code session as a row.
   *
   * The home directory is INFERRED rather than assumed: the agent's session path runs through
   * `~/.claude/projects`, so everything before that is the home directory on the machine that
   * answered -- no `/Users/<name>` guess, which is wrong the moment the Mac has two accounts.
   */
  private fun claudeSessionRow(session: AgentClaudeSession): ModuleRow {
    val look = Derive.sessionLook(session.state)
    return ModuleRow(
        title = sessionName(session),
        // What it is doing, in its own words. A path here would repeat the
        // title; the last thing it said is the only thing that distinguishes
        // two sessions in the same repository.
        subtitle =
            when {
              // Markers stripped: a one-line row cannot draw bold, and
              // "**Gist**" as literal text was the first thing on it.
              session.lastText.isNotBlank() -> Format.clip(Markdown.plain(session.lastText))
              session.lastTool.isNotBlank() -> "tool · ${session.lastTool}"
              else -> session.cwd.ifBlank { session.project }
            },
        // The raw timestamp survives only when it cannot be read as a time;
        // an unparseable date shown as "just now" would be an invention.
        trailing =
            Format.relativeTime(session.lastActive, System.currentTimeMillis()).ifBlank {
              session.lastActive
            },
        tone = lookTone(look),
        tag = Derive.claudeStateLabel(session.state),
        tagTone = lookTagTone(look),
        selected = session.sessionId == selectedSessionId,
        onSelect = { selectSession(session.sessionId) },
    )
  }

  /** A session row's dot, the same for Claude and Antigravity. */
  private fun lookTone(look: Derive.SessionLook): StatusTone =
      when (look) {
        Derive.SessionLook.Waiting -> StatusTone.Warn
        Derive.SessionLook.Working -> StatusTone.Run
        Derive.SessionLook.Idle -> StatusTone.Ok
        Derive.SessionLook.Other -> StatusTone.Neutral
      }

  /** A session row's tag colour: amber only for the state that needs a person. */
  private fun lookTagTone(look: Derive.SessionLook): TagTone =
      when (look) {
        Derive.SessionLook.Waiting -> TagTone.Warn
        Derive.SessionLook.Working -> TagTone.Accent
        Derive.SessionLook.Idle -> TagTone.Neutral
        Derive.SessionLook.Other -> TagTone.Outline
      }

  /** The project's own name -- the last segment of its path -- not the whole path. */
  private fun sessionName(session: AgentClaudeSession): String {
    val source = session.cwd.ifBlank { session.project }
    val home = Format.homeFor(session.path) ?: Format.homeFor(source)
    return Format.shortPath(source, home).name.ifBlank { session.project.ifBlank { "session" } }
  }

  /**
   * Open pull requests, as the Mac's own `gh` sees them.
   *
   * The counts are of PRs, not of checks: "3 green" means three pull requests whose every finished
   * check passed, which is the question being asked. Summing check counts across PRs would give a
   * number in the hundreds that answers nothing.
   */
  private fun prsDashboard(): ModuleDashboard {
    val list = agentPrs
    val available = list?.available == true
    val prs = list?.items.orEmpty()
    val states =
        prs.map { Derive.prCheck(it.isDraft, it.checksSuccess, it.checksFailure, it.checksPending) }
    val green = states.count { it == Derive.PrCheck.Green }
    val red = states.count { it == Derive.PrCheck.Red }
    val pending = states.count { it == Derive.PrCheck.Pending }
    return ModuleDashboard(
        id = "prs",
        name = "Pull requests",
        meta = "gh search prs --author @me --state open",
        status =
            when {
              !available -> "no source"
              red > 0 -> "$red failing"
              else -> "${prs.size} open"
            },
        statusTone =
            when {
              !available -> StatusTone.Neutral
              red > 0 -> StatusTone.Crit
              else -> StatusTone.Ok
            },
        metrics =
            listOf(
                ModuleMetric("Open", if (available) "${prs.size}" else "n/a", "yours, plus extras"),
                ModuleMetric("Green", if (available) "$green" else "n/a", "all checks passed"),
                ModuleMetric("Red", if (available) "$red" else "n/a", "a check failed"),
                ModuleMetric("Waiting", if (available) "$pending" else "n/a", "checks running"),
            ),
        streamLabel = "gh",
        lines =
            summaryLines("gh search prs --author @me --state open", list) {
              "${it.repo}#${it.number}  ${Format.clip(it.title)}"
            },
        cursor = false,
        prompts = false,
        listLabel = "Open pull requests",
        rows = prs.mapIndexed { index, pr -> prRow(pr, states[index]) },
    )
  }

  private fun prRow(pr: AgentPr, check: Derive.PrCheck): ModuleRow =
      ModuleRow(
          title = Derive.prTitle(pr.repo, pr.number, pr.title),
          titleLines = 2,
          subtitle =
              Format.parts(
                  pr.author.ifBlank { null },
                  "${pr.headRef} → ${pr.baseRef}",
                  Format.relativeTime(pr.updatedAt, System.currentTimeMillis()).ifBlank {
                    pr.updatedAt.ifBlank { null }
                  },
              ),
          // The merge state, not a second copy of the check state: `BLOCKED`
          // with every check green is the case worth seeing, and it is
          // GitHub's own word for it.
          trailing = pr.mergeState.lowercase(Locale.ROOT).ifBlank { "—" },
          tone =
              when (check) {
                Derive.PrCheck.Red -> StatusTone.Crit
                Derive.PrCheck.Green -> StatusTone.Ok
                Derive.PrCheck.Pending -> StatusTone.Run
                else -> StatusTone.Neutral
              },
          tag = check.label,
          tagTone =
              when (check) {
                Derive.PrCheck.Red -> TagTone.Sanguine
                Derive.PrCheck.Green -> TagTone.Ok
                Derive.PrCheck.Pending -> TagTone.Accent
                else -> TagTone.Outline
              },
          // Hidden until the row is tapped: see [expandedPr].
          actions = if (expandedPr == prKey(pr)) prActions(pr) else emptyList(),
          selected = expandedPr == prKey(pr),
          onSelect = { togglePr(pr) },
      )

  private fun prKey(pr: AgentPr): String = "${pr.repo}#${pr.number}"

  /** Shows one PR's buttons, or hides them when it was the one showing. */
  public fun togglePr(pr: AgentPr) {
    val key = prKey(pr)
    expandedPr = if (expandedPr == key) null else key
  }

  /**
   * What can be done to a pull request from a phone.
   *
   * Merge is the one that goes through the confirmation dialog: everything else here is reversible
   * from the GitHub UI in a tap, and a merge is not. Ready is offered only on a draft, because `gh
   * pr ready` on an already-ready PR is an error message rather than an action.
   */
  private fun prActions(pr: AgentPr): List<RowAction> = buildList {
    add(RowAction("Approve", enabled = paired) { prAction(pr, "approve") })
    add(
        RowAction("Merge", enabled = paired, danger = true) {
          openDialog(DialogKind.MergePr(pr.repo, pr.number, pr.title))
        })
    add(
        RowAction(if (pr.autoMerge) "Auto-merge ✓" else "Auto-merge", enabled = paired) {
          prAction(pr, "auto_merge")
        })
    if (pr.isDraft) add(RowAction("Ready", enabled = paired) { prAction(pr, "ready") })
  }

  /**
   * The pull-request module in simulated mode.
   *
   * Two invented rows would be indistinguishable from two real ones, so there are none: the plate
   * says what the module needs and that nothing here is measuring it.
   */
  private fun simulatedPrsDashboard(): ModuleDashboard {
    val offline = isMacOffline
    val hasMac = !isUnpaired && hosts.isNotEmpty()
    val line = noMacStreamLine(nothingRan = true)
    return ModuleDashboard(
        id = "prs",
        name = "Pull requests",
        meta = "gh · on the Mac",
        status =
            when {
              offline -> "$hostShortName isn't answering"
              hasMac -> "asking…"
              else -> "simulated · no Mac"
            },
        statusTone = if (offline) StatusTone.Warn else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric(
                    "Open", "n/a", if (hasMac) "waiting for the Mac" else "needs a paired Mac"),
                ModuleMetric(
                    "Green", "n/a", if (hasMac) "waiting for the Mac" else "needs a paired Mac"),
                ModuleMetric(
                    "Red", "n/a", if (hasMac) "waiting for the Mac" else "needs a paired Mac"),
            ),
        streamLabel = "gh",
        lines =
            listOf(
                TerminalLine("$", "gh search prs --author @me --state open", TerminalTone.Text),
                TerminalLine(" ", line, if (offline) TerminalTone.Warn else TerminalTone.Dim)),
        cursor = false,
        prompts = false,
        listLabel = "Open pull requests",
        rows =
            listOf(
                ModuleRow(
                    if (offline) "$hostShortName isn't answering"
                    else "Nothing to show without a Mac",
                    if (offline) line else "pair one and this lists your open PRs",
                    "n/a",
                    if (offline) StatusTone.Warn else StatusTone.Neutral,
                )),
    )
  }

  private fun limaDashboard(): ModuleDashboard {
    val v = agentVms
    val running = v?.items?.count { it.status.equals("Running", ignoreCase = true) } ?: 0
    val available = v?.available == true
    return ModuleDashboard(
        id = "lima",
        name = "Lima VMs",
        meta = "limactl list",
        status = if (available) "$running of ${v?.items?.size ?: 0} running" else "no source",
        statusTone = if (available) StatusTone.Ok else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric(
                    "Running", if (available) "$running" else "n/a", "of ${v?.items?.size ?: 0}"),
                ModuleMetric(
                    "vCPU",
                    if (available) "${v?.items?.sumOf { it.cpus } ?: 0}" else "n/a",
                    "allocated"),
                ModuleMetric(
                    "Memory",
                    if (available) Format.formatBytes(v?.items?.sumOf { it.memoryBytes } ?: 0L)
                    else "n/a",
                    "allocated"),
            ),
        streamLabel = "limactl list",
        lines = summaryLines("limactl list", v) { "${it.name}  ${it.status}  ${it.arch}" },
        cursor = false,
        prompts = false,
        listLabel = "Instances",
        rows =
            v?.items?.map { vm ->
              ModuleRow(
                  vm.name,
                  Format.parts(vm.arch, "${vm.cpus} cpu", Format.memoryBytes(vm.memoryBytes)),
                  vm.status.lowercase(Locale.ROOT),
                  if (vm.status.equals("Running", ignoreCase = true)) StatusTone.Ok
                  else StatusTone.Warn,
              )
            } ?: emptyList(),
    )
  }

  private fun homelabDashboard(): ModuleDashboard {
    val k = agentK8s
    val ready = k?.items?.count { it.ready } ?: 0
    val total = k?.items?.size ?: 0
    val available = k?.available == true
    val argo = agentArgo
    val argoAvailable = argo?.available == true
    val apps = argo?.items.orEmpty()
    val synced = apps.count { it.sync.equals("Synced", ignoreCase = true) }
    val healthy = apps.count { it.health.equals("Healthy", ignoreCase = true) }
    return ModuleDashboard(
        id = "homelab",
        name = "Homelab · K3s",
        meta = if (available) "kubectl · ${k?.detail}" else "kubectl",
        status = if (available) "$ready/$total ready" else "no source",
        statusTone =
            when {
              !available -> StatusTone.Neutral
              ready == total && total > 0 -> StatusTone.Ok
              else -> StatusTone.Warn
            },
        metrics =
            listOf(
                ModuleMetric("Nodes", if (available) "$ready/$total" else "n/a", "ready / total"),
                ModuleMetric("Context", k?.detail?.ifBlank { "n/a" } ?: "n/a", "kubectl context"),
                ModuleMetric("Apps", if (argoAvailable) "${apps.size}" else "n/a", "ArgoCD"),
                ModuleMetric("Synced", if (argoAvailable) "$synced" else "n/a", "of ${apps.size}"),
                ModuleMetric(
                    "Healthy", if (argoAvailable) "$healthy" else "n/a", "of ${apps.size}"),
            ),
        streamLabel = "kubectl get nodes",
        lines =
            summaryLines("kubectl get nodes", k) {
              "${it.name}  ${if (it.ready) "Ready" else "NotReady"}  ${it.version}"
            },
        cursor = false,
        prompts = false,
        listLabel = "Nodes · ArgoCD",
        rows =
            (k?.items?.map { node ->
              ModuleRow(
                  node.name,
                  "${node.roles.joinToString(",").ifBlank { "no role" }} · ${node.version}",
                  if (node.ready) "ready" else "not ready",
                  if (node.ready) StatusTone.Ok else StatusTone.Crit,
              )
            } ?: emptyList()) + argoRows(),
    )
  }

  /**
   * The ArgoCD half of the homelab list.
   *
   * Broken first, and the healthy remainder as ONE row. Fifty applications in a phone-height list
   * is a scroll nobody performs, and the three that are out of sync were in the middle of it. When
   * kubectl cannot answer this is a single row carrying the cluster's own reason -- not an empty
   * space, which reads as "no applications".
   */
  private fun argoRows(): List<ModuleRow> {
    val argo = agentArgo ?: return emptyList()
    if (!argo.available) {
      return listOf(
          ModuleRow(
              title = "ArgoCD is not readable",
              subtitle = Format.clip(argo.reason.ifBlank { "kubectl said nothing about why" }),
              trailing = "n/a",
              tone = StatusTone.Neutral,
          ))
    }
    if (argo.items.isEmpty()) {
      return listOf(
          ModuleRow("No ArgoCD applications", "kubectl returned none", "0", StatusTone.Neutral))
    }
    val split = Derive.splitArgo(argo.items) { Derive.argoOk(it.sync, it.health) }
    val rows =
        split.attention.map { app ->
          ModuleRow(
              title = app.name,
              subtitle =
                  Format.parts(
                      "${app.sync.lowercase(Locale.ROOT)} · ${app.health.lowercase(Locale.ROOT)}",
                      app.namespace,
                      app.revision.ifBlank { null },
                      app.message.ifBlank { null }?.let(Format::clip),
                  ),
              trailing = app.revision.ifBlank { "—" },
              tone =
                  if (app.health.equals("Degraded", ignoreCase = true)) StatusTone.Crit
                  else StatusTone.Warn,
              tag = app.sync.lowercase(Locale.ROOT),
              tagTone = TagTone.Warn,
              actions =
                  listOf(
                      RowAction(
                          label = "Sync",
                          enabled = paired,
                          onClick = { openDialog(DialogKind.SyncApp(app.name, app.namespace)) },
                      )),
          )
        }
    if (split.restCount == 0) return rows
    return rows +
        ModuleRow(
            title = Derive.collapsedArgoLabel(split.restCount),
            subtitle = "nothing to do on these",
            trailing = "${split.restCount}",
            tone = StatusTone.Ok,
        )
  }

  /**
   * Why a module cannot mean anything on this Mac, or null if it can. Only answered while live and
   * only once the agent has said which tools exist; before that the gallery stays quiet rather than
   * guessing.
   */
  public fun moduleUnavailableReason(id: String): String? {
    if (id == "hub") {
      if (agentUrl.isBlank()) return null
      val hs = agentHubStatus ?: return null
      return if (hs.available) null else hs.reason.ifBlank { "Vitruvian Hub is not running" }
    }
    val entry = MockHost.gallery.firstOrNull { it.id == id } ?: return null
    val needs = entry.requires ?: return null
    val tools = agentTools ?: return null
    if (agentUrl.isBlank()) return null
    val tool = tools.tools[needs] ?: return null
    return if (tool.available) null else "$needs is not on this Mac"
  }

  // --- Vitruvian Speaker ---------------------------------------------------------

  /**
   * The Mac's speaker, from the agent's reading of Vitruvian Speaker's own config file.
   *
   * The controls are rows, not a new widget: the same list the Hosts screen and the PR module use,
   * with the selected speaker carrying the accent rule and the switches as row buttons. One
   * selection idiom and one button idiom in the app, not three.
   */
  private fun vitruvianSpeakerDashboard(): ModuleDashboard {
    val offline = isMacOffline
    val hs = agentVitruvianSpeaker
    val available = hs?.available == true
    val busy = vitruvianSpeakerBusy
    val status =
        when {
          busy != null -> "Working · $busy…"
          offline -> "$hostShortName isn't answering"
          hs == null -> "asking…"
          else -> speakerStatus(hs)
        }
    val tone =
        when {
          busy != null -> StatusTone.Warn
          offline -> StatusTone.Warn
          hs == null -> StatusTone.Neutral
          else ->
              when (speakerHealth(hs)) {
                Derive.SpeakerHealth.Ok -> StatusTone.Ok
                Derive.SpeakerHealth.Off -> StatusTone.Neutral
                Derive.SpeakerHealth.Problem -> StatusTone.Warn
              }
        }
    val hasCatalog = hs != null && Derive.hasVitruvianSpeakerCatalog(hs.available, hs.catalog)
    val missingMessage =
        if (hs != null && !hasCatalog) Derive.missingCatalogMessage(hs.reason) else null
    val selected = hs?.targets?.firstOrNull { it.selected }
    val selectedDisplay = selected?.let { Derive.phoneWording(it.displayLine.ifBlank { it.name }) }
    val head = TerminalLine("$", "Vitruvian Speaker · last spoken", TerminalTone.Text)
    val lines = buildList {
      add(head)
      if (offline) {
        add(TerminalLine(" ", noMacStreamLine(nothingRan = false), TerminalTone.Warn))
      }
      vitruvianSpeakerNotice?.let { (msg, nTone) ->
        val lineTone =
            when (nTone) {
              StatusTone.Ok -> TerminalTone.Ok
              StatusTone.Warn -> TerminalTone.Warn
              StatusTone.Crit -> TerminalTone.Err
              else -> TerminalTone.Dim
            }
        add(TerminalLine("!", msg, lineTone))
      }
      when {
        hs == null -> if (!offline) add(TerminalLine(" ", "asking…", TerminalTone.Dim))
        // No catalog: the one sentence is the Vitruvian Speaker row below; the stream stays quiet.
        !hasCatalog -> Unit
        hs.last == null ->
            if (!offline) add(TerminalLine(" ", "nothing spoken yet", TerminalTone.Dim))
        else -> {
          add(
              TerminalLine(
                  " ",
                  "${hs.last.target} · ${hs.last.source} · " +
                      Format.relativeTime(hs.last.at, System.currentTimeMillis()).ifBlank {
                        hs.last.at
                      },
                  TerminalTone.Dim))
          add(TerminalLine("›", hs.last.text, TerminalTone.Ok))
        }
      }
    }
    val newest = Derive.newestBroadcast(hs?.recent.orEmpty(), hs?.last)
    val canSpeak = vitruvianSpeakerCanAct && available && hs!!.installed
    val canReplay = canSpeak && Derive.isReplayable(newest)
    val placement = Derive.CatalogPlacement()
    return ModuleDashboard(
        id = "speaker",
        name = "Vitruvian Speaker",
        meta =
            when {
              hasCatalog ->
                  speakerOutputs(hs!!).ifBlank { hs.structureName.ifBlank { "Vitruvian Speaker" } }
              else -> "on the Mac"
            },
        metaWarn = hasCatalog && speakerSilent(hs!!),
        status = status,
        statusTone =
            if (hs != null && !hasCatalog && !offline && busy == null) StatusTone.Warn else tone,
        metrics =
            listOf(
                ModuleMetric(
                    if (hasCatalog) Derive.catalogLabel(hs!!.catalog, "default_target")
                    else "Speaker",
                    if (hasCatalog) (selectedDisplay ?: "none") else "n/a",
                    selected?.room?.takeIf { hasCatalog && it.isNotBlank() }
                        ?: if (hasCatalog) "pick one below" else "unavailable",
                    onClick = if (hasCatalog) ::expandVitruvianSpeakerSettings else null),
                agentSpeakerVolume.let { v ->
                  ModuleMetric(
                      if (hasCatalog) Derive.catalogLabel(hs!!.catalog, "speaker_volume")
                      else "Volume",
                      when {
                        !hasCatalog -> "n/a"
                        speakerVolumeBusy -> "…"
                        v == null -> if (!offline) "asking…" else "n/a"
                        else -> Derive.speakerVolumeLabel(v.available, v.online, v.muted, v.percent)
                      },
                      if (hasCatalog && v != null && !v.available) Format.clip(v.reason, 40)
                      else "of the speaker",
                      onClick = if (hasCatalog) ::expandVitruvianSpeakerSettings else null)
                },
                ModuleMetric(
                    if (hasCatalog) Derive.catalogLabel(hs!!.catalog, "speech_length") else "Speak",
                    if (hasCatalog)
                        Derive.catalogChoiceLabel(hs!!.catalog, "speech_length", hs.speechLength)
                    else "n/a",
                    "of each reply"),
                ModuleMetric(
                    "Quiet hours",
                    when {
                      !hasCatalog -> "n/a"
                      hs!!.quietHoursEnabled -> "${hs.quietHoursStart}–${hs.quietHoursEnd}"
                      else -> "off"
                    },
                    Derive.quietHoursMetricSub(
                        enabled = hasCatalog && hs!!.quietHoursEnabled,
                        active = hasCatalog && hs!!.quietHoursActive,
                        start = hs?.quietHoursStart.orEmpty()),
                    onClick = if (hasCatalog) ::expandVitruvianSpeakerSettings else null),
            ),
        streamLabel = "Last announcement",
        lines = lines,
        cursor = false,
        prompts = false,
        listLabel = "Controls and speakers",
        rows =
            when {
              hs == null -> emptyList()
              !hasCatalog ->
                  listOf(
                      ModuleRow(
                          title = missingMessage!!,
                          subtitle = "",
                          trailing = "",
                          tone = StatusTone.Warn,
                          titleLines = 3,
                      ))
              else -> vitruvianSpeakerRows(hs, placement)
            },
        extraLists =
            if (!hasCatalog) emptyList()
            else
                vitruvianSpeakerExtraLists(hs!!, placement)
                    // Every list is still built (so placement sees every drawn key), but with
                    // Settings collapsed only the broadcasts stay on screen (UAT 2026-11-12).
                    .filter {
                      vitruvianSpeakerSettingsExpanded || it.label == RECENT_BROADCASTS_LABEL
                    }
                    .map { list ->
                      list.copy(
                          rows =
                              list.rows.map { r ->
                                r.copy(error = vitruvianSpeakerErrors[r.title] ?: r.error)
                              })
                    },
        composer =
            ModuleComposer(
                placeholder = "Announce on ${selectedDisplay ?: "the speaker"}…",
                buttonLabel = "Say it",
                value = announceDraft,
                enabled = vitruvianSpeakerCanAct && available && announceDraft.isNotBlank(),
                onValueChange = ::updateAnnounceDraft,
                onSubmit = ::announce,
                controlId = VitruvianSpeakerControls.SAY,
            ),
        quick = vitruvianSpeakerQuick(hs),
        streamActions =
            listOf(
                RowAction(
                    "Replay",
                    enabled = canReplay,
                    error = vitruvianSpeakerErrors["replay"],
                    controlId = VitruvianSpeakerControls.REPLAY,
                ) {
                  if (newest != null) {
                    replayAnnouncement(newest.text, newest.id, controlId = "replay")
                  }
                },
                RowAction(
                    "Test",
                    enabled = canSpeak,
                    error = vitruvianSpeakerErrors["test"],
                    controlId = VitruvianSpeakerControls.SAY,
                ) {
                  testVitruvianSpeaker()
                },
            ),
    )
  }

  public fun toggleVitruvianSpeakerSettings() {
    vitruvianSpeakerSettingsExpanded = !vitruvianSpeakerSettingsExpanded
    persistence.vitruvianSpeakerSettingsExpanded = vitruvianSpeakerSettingsExpanded
  }

  public fun expandVitruvianSpeakerSettings() {
    if (!vitruvianSpeakerSettingsExpanded) {
      vitruvianSpeakerSettingsExpanded = true
      persistence.vitruvianSpeakerSettingsExpanded = true
    }
  }

  private fun speakerTargetChoices(
      hs: AgentVitruvianSpeaker,
      errorKey: String = "default_target",
  ): List<RowAction> {
    val catalogChoices = Derive.catalogChoices(hs.catalog, "default_target")
    if (catalogChoices.isNotEmpty()) {
      val selectedKey = hs.targets.firstOrNull { it.selected }?.key ?: hs.defaultTarget
      return catalogChoices.map { ch ->
        val isSelected = ch.value == selectedKey
        RowAction(
            ch.label,
            enabled = vitruvianSpeakerCanAct && !isSelected,
            selected = isSelected,
            controlId = VitruvianSpeakerControls.SET_DEFAULT_SPEAKER,
        ) {
          setVitruvianSpeaker("speaker ${ch.label}", defaultTarget = ch.value, controlId = errorKey)
        }
      }
    }
    return hs.targets.map { t ->
      val label = Derive.phoneWording(t.displayLine.ifBlank { t.name })
      RowAction(
          label,
          enabled = vitruvianSpeakerCanAct && !t.selected,
          selected = t.selected,
          controlId = VitruvianSpeakerControls.SET_DEFAULT_SPEAKER,
      ) {
        setVitruvianSpeaker("speaker $label", defaultTarget = t.key, controlId = errorKey)
      }
    }
  }

  private fun vitruvianSpeakerQuick(hs: AgentVitruvianSpeaker?): List<QuickAction> {
    val hasCatalog = hs != null && Derive.hasVitruvianSpeakerCatalog(hs.available, hs.catalog)
    val available = hs?.available == true
    val installed = hs?.installed == true
    val v = agentSpeakerVolume
    val selected = hs?.targets?.firstOrNull { it.selected }
    val newest = Derive.newestBroadcast(hs?.recent.orEmpty(), hs?.last)
    val roomChoices = if (hasCatalog) speakerTargetChoices(hs!!, errorKey = "room") else emptyList()
    val specs =
        Derive.vitruvianSpeakerQuickActions(
            hasCatalog = hasCatalog,
            paired = vitruvianSpeakerCanAct,
            available = available,
            installed = installed,
            volumeAvailable = v?.available == true,
            volumeOnline = v?.online == true,
            muted = v?.muted == true,
            percent = v?.percent ?: 0,
            volumeBusy = speakerVolumeBusy,
            quietEnabled = hs?.quietHoursEnabled == true,
            quietActive = hs?.quietHoursActive == true,
            quietStart = hs?.quietHoursStart.orEmpty(),
            quietEnd = hs?.quietHoursEnd.orEmpty(),
            targetName =
                selected?.let { Derive.phoneWording(it.displayLine.ifBlank { it.name }) }.orEmpty(),
            targetRoom = selected?.room.orEmpty(),
            targetType = selected?.type.orEmpty(),
            hasRoomChoices = roomChoices.any { it.enabled },
            hasReplay = Derive.isReplayable(newest),
            replayTarget = newest?.target,
            snoozeUntil = hs?.snoozeUntil,
        )
    return specs.map { spec ->
      when (spec.id) {
        "mute" ->
            QuickAction(
                label = spec.label,
                secondary = spec.secondary,
                enabled = spec.enabled,
                active = spec.active,
                onClick = { setSpeakerVolume(muted = !(v?.muted == true), controlId = "mute") },
                contentDescription = spec.contentDescription,
                error = vitruvianSpeakerErrors["mute"],
                controlId = VitruvianSpeakerControls.MUTE,
            )
        "quiet_hours" ->
            QuickAction(
                label = spec.label,
                secondary = spec.secondary,
                enabled = spec.enabled,
                active = spec.active,
                onClick = {
                  val next = !(hs?.quietHoursEnabled == true)
                  setVitruvianSpeaker(
                      "quiet hours ${if (next) "on" else "off"}",
                      quietHoursEnabled = next,
                      controlId = "quiet_hours")
                },
                contentDescription = spec.contentDescription,
                error = vitruvianSpeakerErrors["quiet_hours"],
                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
            )
        "room" ->
            QuickAction(
                label = spec.label,
                secondary = spec.secondary,
                enabled = spec.enabled,
                active = spec.active,
                onClick = {},
                contentDescription = spec.contentDescription,
                error = vitruvianSpeakerErrors["room"],
                choices = roomChoices,
                choiceTitle =
                    hs?.catalog
                        ?.let { Derive.catalogLabel(it, "default_target") }
                        .orEmpty()
                        .ifBlank { "Speaker" },
                controlId = VitruvianSpeakerControls.SET_DEFAULT_SPEAKER,
            )
        "replay" ->
            QuickAction(
                label = spec.label,
                secondary = spec.secondary,
                enabled = spec.enabled,
                active = spec.active,
                onClick = {
                  if (newest != null) {
                    replayAnnouncement(newest.text, newest.id, controlId = "replay")
                  }
                },
                contentDescription = spec.contentDescription,
                error = vitruvianSpeakerErrors["replay"],
                controlId = VitruvianSpeakerControls.REPLAY,
            )
        "snooze" ->
            QuickAction(
                label = spec.label,
                secondary = spec.secondary,
                enabled = spec.enabled,
                active = spec.active,
                onClick = {
                  if (spec.active) {
                    setVitruvianSpeaker(
                        "resume announcements", snoozeUntil = "", controlId = "snooze")
                  } else {
                    setVitruvianSpeaker("snooze 30m", snoozeMinutes = 30, controlId = "snooze")
                  }
                },
                contentDescription = spec.contentDescription,
                error = vitruvianSpeakerErrors["snooze"],
                controlId = VitruvianSpeakerControls.SNOOZE,
            )
        else ->
            QuickAction(
                label = spec.label,
                secondary = spec.secondary,
                enabled = spec.enabled,
                active = spec.active,
                contentDescription = spec.contentDescription,
                error = vitruvianSpeakerErrors[spec.id],
            )
      }
    }
  }

  private fun vitruvianSpeakerRows(
      hs: AgentVitruvianSpeaker,
      placement: Derive.CatalogPlacement,
  ): List<ModuleRow> {
    val disclosure =
        ModuleRow(
            title = "Settings",
            subtitle = "voices, chat apps, door, diagnostics",
            trailing = if (vitruvianSpeakerSettingsExpanded) "hide" else "show",
            tone = StatusTone.Neutral,
            onSelect = ::toggleVitruvianSpeakerSettings,
        )
    val settingsRows = vitruvianSpeakerSettingsRows(hs, placement)
    if (!vitruvianSpeakerSettingsExpanded) return listOf(disclosure)
    return listOf(disclosure) +
        settingsRows.map { row -> row.copy(error = vitruvianSpeakerErrors[row.title] ?: row.error) }
  }

  private fun vitruvianSpeakerMirrorRow(): ModuleRow {
    val spec =
        Derive.mirrorRowSpec(
            mirrorEnabled = vitruvianSpeakerMirror,
            permissionGranted = notificationsGranted,
            permissionBlocked = vitruvianSpeakerMirrorPermissionBlocked,
        )
    return ModuleRow(
        title = "Show announcements as notifications",
        subtitle = "While Vitruvian Remote is running",
        trailing = spec.trailing,
        tone = if (spec.checked) StatusTone.Ok else StatusTone.Neutral,
        error = spec.error,
        toggle =
            RowToggle(checked = spec.checked, enabled = true) { next ->
              updateVitruvianSpeakerMirror(next)
            },
        actions =
            if (spec.showOpenSettings) {
              listOf(
                  RowAction(spec.actionLabel, enabled = true) {
                    notifier?.openNotificationSettings()
                  })
            } else {
              emptyList()
            },
    )
  }

  /** One tap-to-pick action per choice Vitruvian Speaker lists for [key]. */
  private fun catalogChoiceActions(
      hs: AgentVitruvianSpeaker,
      key: String,
      current: String,
      apply: (value: String, label: String) -> Unit,
  ): List<RowAction> =
      Derive.catalogChoices(hs.catalog, key).map { ch ->
        val isCurrent = ch.value == current
        RowAction(
            ch.label,
            enabled = vitruvianSpeakerCanAct && !isCurrent,
            selected = isCurrent,
            controlId = VitruvianSpeakerControls.CATALOG_SETTING,
        ) {
          apply(ch.value, ch.label)
        }
      }

  /** The − / + buttons for a number setting, from Vitruvian Speaker's own min, max and step. */
  private fun catalogStepActions(
      hs: AgentVitruvianSpeaker,
      key: String,
      current: Double,
      enabled: Boolean = true,
      controlId: String = VitruvianSpeakerControls.CATALOG_SETTING,
      apply: (Double) -> Unit,
  ): List<RowAction> {
    val limits = Derive.catalogLimits(hs.catalog, key) ?: return emptyList()
    val spec = Derive.catalogStepper(current, limits, vitruvianSpeakerCanAct && enabled)
    return listOf(
        RowAction(spec.minusLabel, enabled = spec.minusEnabled, controlId = controlId) {
          apply(spec.minusNext)
        },
        RowAction(spec.plusLabel, enabled = spec.plusEnabled, controlId = controlId) {
          apply(spec.plusNext)
        },
    )
  }

  private fun vitruvianSpeakerSettingsRows(
      hs: AgentVitruvianSpeaker,
      placement: Derive.CatalogPlacement,
  ): List<ModuleRow> {
    // Every label, choice list, limit and show/hide rule below is Vitruvian Speaker's own, from the
    // catalog it sent (`settings[]`); the phone keeps none of them.
    val catalog = hs.catalog
    fun shown(key: String) = Derive.catalogShown(catalog, key)
    fun lbl(key: String) = Derive.catalogLabel(catalog, key).ifBlank { key }
    fun err(key: String) = Derive.settingError(vitruvianSpeakerErrors, key)
    fun <T> placed(key: String, build: () -> T): T? = placement.placed(key, build)

    val enabledRow =
        placed("enabled") {
          if (!hs.enabled) {
            ModuleRow(
                title = lbl("enabled"),
                error = err("enabled"),
                subtitle = "replies stay silent · automatic broadcasts are off",
                trailing = "off",
                tone = StatusTone.Neutral,
                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                toggle =
                    RowToggle(checked = false, enabled = vitruvianSpeakerCanAct) {
                      setVitruvianSpeaker("broadcasting on", enabled = true)
                    },
            )
          } else {
            ModuleRow(
                title = lbl("enabled"),
                error = err("enabled"),
                subtitle = "replies are read aloud",
                trailing = "on",
                tone = StatusTone.Ok,
                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                toggle =
                    RowToggle(checked = true, enabled = vitruvianSpeakerCanAct) {
                      setVitruvianSpeaker("broadcasting off", enabled = false)
                    },
            )
          }
        }
    val detailRows = buildList {
      val geminiVoiceName = Derive.catalogChoiceLabel(catalog, "gemini_voice", hs.geminiVoice)
      // Which speaker: default picker plus a row per speaker so any speaker can be removed.
      fun addSpeakerRow(visible: Boolean = true) {
        val defaultTargetRow =
            placed("default_target") {
              if (!visible || hs.targets.isEmpty()) null
              else {
                val current = hs.targets.firstOrNull { it.selected }
                ModuleRow(
                    title = lbl("default_target"),
                    error = err("default_target"),
                    subtitle =
                        current?.let {
                          if (it.type == "Structure") "every speaker at once"
                          else "${it.room} · ${it.type}"
                        } ?: "no speaker picked",
                    trailing =
                        current?.let { Derive.phoneWording(it.displayLine.ifBlank { it.name }) }
                            ?: "None",
                    tone = if (current != null) StatusTone.Ok else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.SET_DEFAULT_SPEAKER,
                    choices = speakerTargetChoices(hs),
                )
              }
            }
        if (!visible) return
        if (hs.targets.isEmpty()) {
          add(
              ModuleRow(
                  "No speakers found yet",
                  "open Vitruvian Speaker on the Mac and run Find speakers",
                  "",
                  StatusTone.Warn))
          return
        }
        defaultTargetRow?.let(::add)
        val wireTargets =
            hs.targets.map { t ->
              VitruvianSpeakerTargetWire(
                  key = t.key,
                  name = t.name,
                  room = t.room,
                  type = t.type,
                  selected = t.selected,
                  displayLine = t.displayLine,
              )
            }
        Derive.speakerRowSpecs(wireTargets, canAct = vitruvianSpeakerCanAct).forEach { spec ->
          add(
              ModuleRow(
                  title = spec.title,
                  subtitle = spec.subtitle,
                  trailing = spec.trailing,
                  tone = if (spec.selected) StatusTone.Ok else StatusTone.Neutral,
                  selected = spec.selected,
                  actions =
                      listOf(
                          RowAction(
                              if (isSpeakerRemoveArmed(spec.key)) "Confirm" else "Remove",
                              enabled = spec.removeEnabled,
                              danger = isSpeakerRemoveArmed(spec.key),
                              controlId = VitruvianSpeakerControls.REMOVE_SPEAKER,
                          ) {
                            onTapRemoveSpeaker(spec.key, spec.name, spec.title)
                          }),
              ))
        }
      }
      // The outputs, from an agent that can switch them (v1.8+); an older
      // one gets no switches rather than ones that would be refused. All off
      // is kept -- the user asked for it -- and the rows turn amber to say
      // nothing will be spoken.
      val speakHome = hs.speakHome
      val speakLocal = hs.speakLocal
      val voiceSectionShown = shown("gemini_voice")
      fun addGeminiApiKeyRow() {
        val hasKey = hs.hasGeminiKey
        add(
            ModuleRow(
                title = "Gemini API key",
                subtitle = if (hasKey) "API key saved on Mac" else "Tap to paste Gemini API key",
                trailing = if (hasKey) "saved" else "missing",
                tone = if (hasKey) StatusTone.Ok else StatusTone.Warn,
                controlId = VitruvianSpeakerControls.SAVE_GEMINI_KEY,
                textPrompt =
                    RowTextPrompt(
                        title = "Gemini API key",
                        hasValue = hasKey,
                        placeholder = "AIzaSy...",
                        secret = true,
                        submitLabel = "Save Key",
                        enabled = vitruvianSpeakerCanAct,
                        clearAction =
                            if (hasKey) {
                              RowAction(
                                  "Clear Key",
                                  enabled = vitruvianSpeakerCanAct,
                                  danger = true,
                                  controlId = VitruvianSpeakerControls.CLEAR_GEMINI_KEY,
                              ) {
                                setVitruvianSpeaker("clear Gemini API key", geminiApiKey = "")
                              }
                            } else null,
                        onSubmit = { key ->
                          setVitruvianSpeaker("save Gemini API key", geminiApiKey = key)
                        },
                    ),
            ))
      }
      if (speakHome != null && speakLocal != null) {
        val silent = !speakHome && !speakLocal && hs.speakPhone != true
        placed("speak_home") {
              if (shown("speak_home"))
                  ModuleRow(
                      title = lbl("speak_home"),
                      error = err("speak_home"),
                      subtitle =
                          if (speakHome) "announcements play on Google Home"
                          else "Google Home stays quiet",
                      trailing = if (speakHome) "on" else "off",
                      tone =
                          when {
                            silent -> StatusTone.Warn
                            speakHome -> StatusTone.Ok
                            else -> StatusTone.Neutral
                          },
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      toggle =
                          RowToggle(checked = speakHome, enabled = vitruvianSpeakerCanAct) { next ->
                            setVitruvianSpeaker(
                                "home speakers ${if (next) "on" else "off"}", speakHome = next)
                          },
                  )
              else null
            }
            ?.let(::add)
        if (speakHome) {
          val accountSpec =
              Derive.googleHomeAccountRow(
                  signedIn = hs.signedIn,
                  accountEmail = hs.accountEmail,
                  hasAntigravityTokens = hs.hasAntigravityTokens,
                  signInPending = vitruvianSpeakerSignInPending,
                  canAct = vitruvianSpeakerCanAct,
                  installed = hs.installed,
                  signInPendingSinceMs = vitruvianSpeakerSignInPendingSinceMs,
                  nowMs = System.currentTimeMillis(),
              )
          add(
              ModuleRow(
                  title = "Google Home account",
                  subtitle = accountSpec.subtitle,
                  trailing = accountSpec.trailing,
                  tone = if (accountSpec.healthy) StatusTone.Ok else StatusTone.Neutral,
                  error = vitruvianSpeakerErrors["Google Home account"] ?: accountSpec.inlineNote,
                  actions =
                      buildList {
                        if (accountSpec.showSignOut) {
                          add(
                              RowAction(
                                  "Sign out",
                                  enabled = accountSpec.signOutEnabled,
                                  controlId = VitruvianSpeakerControls.SIGN_OUT,
                              ) {
                                setVitruvianSpeaker(
                                    "sign out", signOut = true, controlId = "Google Home account")
                              })
                        }
                        if (accountSpec.showSignIn) {
                          add(
                              RowAction(
                                  "Sign in on Mac",
                                  enabled = accountSpec.signInEnabled,
                                  controlId = VitruvianSpeakerControls.SIGN_IN,
                              ) {
                                setVitruvianSpeaker(
                                    "sign in on Mac",
                                    signIn = true,
                                    controlId = "Google Home account")
                              })
                        }
                        if (accountSpec.showImportLogin) {
                          add(
                              RowAction(
                                  "Import login",
                                  enabled = accountSpec.importLoginEnabled,
                                  controlId = VitruvianSpeakerControls.IMPORT_ANTIGRAVITY,
                              ) {
                                setVitruvianSpeaker(
                                    "import antigravity",
                                    importAntigravity = true,
                                    controlId = "Google Home account")
                              })
                        }
                      },
              ))
          add(
              ModuleRow(
                  title = "Find speakers",
                  subtitle =
                      if (hs.targets.isEmpty()) "0 speakers discovered"
                      else "${hs.targets.size} speakers discovered",
                  // The button says it; "discover" beside it only narrowed the title.
                  trailing = "",
                  actions =
                      listOf(
                          RowAction(
                              "Find speakers",
                              enabled = vitruvianSpeakerCanAct,
                              controlId = VitruvianSpeakerControls.FIND_SPEAKERS,
                          ) {
                            setVitruvianSpeaker("discover", discover = true)
                          }),
              ))
          Derive.homePickerSpec(
                  homes = hs.homes,
                  structureId = hs.structureId,
                  structureName = hs.structureName,
                  canAct = vitruvianSpeakerCanAct,
              )
              ?.let { homeSpec ->
                add(
                    ModuleRow(
                        title = "Home structure",
                        subtitle = "Google Home structure",
                        trailing = homeSpec.trailing,
                        controlId = VitruvianSpeakerControls.CHOOSE_HOME,
                        choices =
                            homeSpec.choices.map { h ->
                              RowAction(
                                  h.name,
                                  enabled = h.enabled,
                                  selected = h.selected,
                                  controlId = VitruvianSpeakerControls.CHOOSE_HOME,
                              ) {
                                setVitruvianSpeaker(
                                    "switch to ${h.name}",
                                    structureId = h.id,
                                    controlId = "Home structure",
                                )
                              }
                            },
                    ))
              }
          addSpeakerRow(visible = true)
        } else {
          addSpeakerRow(visible = false)
        }
        placed("home_cast_voice") {
              if (shown("home_cast_voice"))
                  ModuleRow(
                      title = lbl("home_cast_voice"),
                      error = err("home_cast_voice"),
                      subtitle =
                          if (hs.homeCastVoice) "streams Gemini voice to Google Home"
                          else "Google Home speaks with its own cloud voice",
                      trailing = if (hs.homeCastVoice) "on" else "off",
                      tone = if (hs.homeCastVoice) StatusTone.Ok else StatusTone.Neutral,
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      toggle =
                          RowToggle(checked = hs.homeCastVoice, enabled = vitruvianSpeakerCanAct) {
                              next ->
                            setVitruvianSpeaker(
                                "cast selected voice ${if (next) "on" else "off"}",
                                homeCastVoice = next)
                          },
                  )
              else null
            }
            ?.let(::add)
        placed("speak_local") {
              if (shown("speak_local"))
                  ModuleRow(
                      title = lbl("speak_local"),
                      error = err("speak_local"),
                      // The Apple voice is chosen on the Mac; Gemini TTS voice can be switched
                      // below.
                      subtitle =
                          Derive.macVoiceLabel(
                              hs.localVoiceName,
                              hs.localVoice,
                              hs.localEngine,
                              geminiVoiceName,
                              hs.hasGeminiKey),
                      trailing = if (speakLocal) "on" else "off",
                      tone =
                          when {
                            silent -> StatusTone.Warn
                            speakLocal -> StatusTone.Ok
                            else -> StatusTone.Neutral
                          },
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      toggle =
                          RowToggle(checked = speakLocal, enabled = vitruvianSpeakerCanAct) { next
                            ->
                            setVitruvianSpeaker(
                                "this Mac ${if (next) "on" else "off"}", speakLocal = next)
                          },
                  )
              else null
            }
            ?.let(::add)
        placed("local_voice") {
              if (shown("local_voice"))
                  ModuleRow(
                      title = lbl("local_voice"),
                      error = err("local_voice"),
                      subtitle = hs.localVoiceName.ifBlank { "System default" },
                      trailing = hs.localVoiceName.ifBlank { "default" },
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      actions =
                          listOf(
                              RowAction(
                                  "Preview",
                                  enabled = vitruvianSpeakerCanAct,
                                  controlId = VitruvianSpeakerControls.VOICE_PREVIEW,
                              ) {
                                setVitruvianSpeaker("preview voice", previewVoice = true)
                              }),
                      choices =
                          // Vitruvian Speaker's catalog lists the voices itself. Only a catalog
                          // entry
                          // with no choices falls back to `available_voices` (the same list, older
                          // shape).
                          if (Derive.catalogChoices(catalog, "local_voice").isNotEmpty())
                              catalogChoiceActions(hs, "local_voice", hs.localVoice) { id, label ->
                                setVitruvianSpeaker("Mac voice $label", localVoice = id)
                              }
                          else
                              hs.availableVoices.map { v ->
                                val current = v.id == hs.localVoice
                                RowAction(
                                    v.name,
                                    enabled = vitruvianSpeakerCanAct && !current,
                                    selected = current,
                                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                                ) {
                                  setVitruvianSpeaker("Mac voice ${v.name}", localVoice = v.id)
                                }
                              },
                  )
              else null
            }
            ?.let(::add)
        val speakPhone = hs.speakPhone
        val phoneConnected = hs.phoneConnected || bridgeLinked
        placed("speak_phone") {
              if (speakPhone != null && shown("speak_phone"))
                  ModuleRow(
                      title = lbl("speak_phone"),
                      error = err("speak_phone"),
                      subtitle =
                          Derive.phoneVoiceLabel(
                              hs.localEngine,
                              geminiVoiceName,
                              hs.hasGeminiKey,
                              phoneConnected,
                              hs.phoneHeadphonesOnly),
                      trailing = if (speakPhone) "on" else "off",
                      tone =
                          when {
                            silent -> StatusTone.Warn
                            speakPhone && !phoneConnected -> StatusTone.Warn
                            speakPhone -> StatusTone.Ok
                            else -> StatusTone.Neutral
                          },
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      toggle =
                          RowToggle(checked = speakPhone, enabled = vitruvianSpeakerCanAct) { next
                            ->
                            setVitruvianSpeaker(
                                "this phone ${if (next) "on" else "off"}", speakPhone = next)
                          },
                  )
              else null
            }
            ?.let(::add)
        placed("phone_pause_media") {
              if (speakPhone == true && shown("phone_pause_media"))
                  ModuleRow(
                      title = lbl("phone_pause_media"),
                      error = err("phone_pause_media"),
                      subtitle =
                          if (hs.phonePauseMedia) "pauses phone audio while speaking"
                          else "phone media keeps playing",
                      trailing = if (hs.phonePauseMedia) "on" else "off",
                      tone = if (hs.phonePauseMedia) StatusTone.Ok else StatusTone.Neutral,
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      toggle =
                          RowToggle(
                              checked = hs.phonePauseMedia, enabled = vitruvianSpeakerCanAct) { next
                                ->
                                setVitruvianSpeaker(
                                    "phone pause media ${if (next) "on" else "off"}",
                                    phonePauseMedia = next)
                              },
                  )
              else null
            }
            ?.let(::add)
        placed("phone_headphones_only") {
              if (speakPhone == true && shown("phone_headphones_only"))
                  ModuleRow(
                      title = lbl("phone_headphones_only"),
                      error = err("phone_headphones_only"),
                      subtitle =
                          if (hs.phoneHeadphonesOnly)
                              "only speaks into wired or Bluetooth headphones"
                          else "speaks on phone speaker or headphones",
                      trailing = if (hs.phoneHeadphonesOnly) "on" else "off",
                      tone = if (hs.phoneHeadphonesOnly) StatusTone.Ok else StatusTone.Neutral,
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      toggle =
                          RowToggle(
                              checked = hs.phoneHeadphonesOnly, enabled = vitruvianSpeakerCanAct) {
                                  next ->
                                setVitruvianSpeaker(
                                    "phone headphones only ${if (next) "on" else "off"}",
                                    phoneHeadphonesOnly = next)
                              },
                  )
              else null
            }
            ?.let(::add)
        // The local engine and its voice only matter when something speaks with them.
        val engineShown = shown("local_engine")
        placed("local_engine") {
              if (engineShown)
                  ModuleRow(
                      title = lbl("local_engine"),
                      error = err("local_engine"),
                      subtitle =
                          if (hs.localEngine == "gemini" && !hs.hasGeminiKey)
                              "needs Gemini API key on the Mac"
                          else "how This Mac synthesizes speech",
                      trailing = Derive.catalogChoiceLabel(catalog, "local_engine", hs.localEngine),
                      tone =
                          if (hs.localEngine == "gemini" && !hs.hasGeminiKey) StatusTone.Warn
                          else StatusTone.Neutral,
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      choices =
                          catalogChoiceActions(hs, "local_engine", hs.localEngine) { wire, label ->
                            setVitruvianSpeaker("local engine $label", localEngine = wire)
                          },
                  )
              else null
            }
            ?.let(::add)
        placed("gemini_voice") {
              if (engineShown && voiceSectionShown)
                  ModuleRow(
                      title = lbl("gemini_voice"),
                      error = err("gemini_voice"),
                      subtitle = "Gemini TTS voice",
                      trailing = geminiVoiceName,
                      tone = StatusTone.Neutral,
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                      choices =
                          catalogChoiceActions(hs, "gemini_voice", hs.geminiVoice) { voice, label ->
                            setVitruvianSpeaker("Gemini voice $label", geminiVoice = voice)
                          },
                  )
              else null
            }
            ?.let(::add)
        if (engineShown && voiceSectionShown) {
          addGeminiApiKeyRow()
        }
      } else {
        // An agent too old to switch outputs always speaks on the home speaker.
        addSpeakerRow(visible = true)
      }
      // Vitruvian Speaker's own explanation of where it speaks and how, word for word.
      Derive.outputsSummary(hs.outputsFooter)?.let { footer ->
        add(
            ModuleRow(
                title = footer,
                subtitle = Derive.outputsSummary(hs.outputsLabel).orEmpty(),
                trailing = "",
                tone = StatusTone.Neutral,
                titleLines = 6,
            ))
      }
      // How much to say bounds chat announcements and typed announcements as well as coding agents.
      placed("speech_length") {
            if (shown("speech_length"))
                ModuleRow(
                    title = lbl("speech_length"),
                    error = err("speech_length"),
                    subtitle = "of each reply, read aloud",
                    trailing = Derive.catalogChoiceLabel(catalog, "speech_length", hs.speechLength),
                    tone = StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    choices =
                        catalogChoiceActions(hs, "speech_length", hs.speechLength) { wire, label ->
                          setVitruvianSpeaker("say $label", speechLength = wire)
                        },
                )
            else null
          }
          ?.let(::add)
      // How announcements are phrased: only coding-agent replies are rewritten,
      // so with every coding agent off these shape nothing.
      placed("announcement_style") {
            if (shown("announcement_style"))
                ModuleRow(
                    title = lbl("announcement_style"),
                    error = err("announcement_style"),
                    subtitle =
                        if (hs.announcementStyle == "custom")
                            Format.clip(
                                hs.customStylePrompt.ifBlank { "no instruction set on the Mac" },
                                60)
                        else "how announcements are phrased before speaking",
                    trailing =
                        Derive.catalogChoiceLabel(
                            catalog, "announcement_style", hs.announcementStyle),
                    tone =
                        if (hs.announcementStyle == "custom" && hs.customStylePrompt.isBlank())
                            StatusTone.Warn
                        else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    choices =
                        catalogChoiceActions(hs, "announcement_style", hs.announcementStyle) {
                            wire,
                            label ->
                          setVitruvianSpeaker("style $label", announcementStyle = wire)
                        },
                )
            else null
          }
          ?.let(::add)
      // Each row below is shown by its own key, not by the row above it.
      placed("custom_style_prompt") {
            if (shown("custom_style_prompt"))
                ModuleRow(
                    title = lbl("custom_style_prompt"),
                    error = err("custom_style_prompt"),
                    subtitle = hs.customStylePrompt.ifBlank { "Tap to set rewrite prompt" },
                    trailing = if (hs.customStylePrompt.isNotBlank()) "set" else "none",
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    textPrompt =
                        RowTextPrompt(
                            title = lbl("custom_style_prompt"),
                            initialValue = hs.customStylePrompt,
                            placeholder = "e.g. Speak like a pirate.",
                            clearLabel = if (hs.customStylePrompt.isNotBlank()) "Clear" else null,
                            enabled = vitruvianSpeakerCanAct,
                            onClear =
                                if (hs.customStylePrompt.isNotBlank()) {
                                  {
                                    setVitruvianSpeaker(
                                        "clear custom style prompt", customStylePrompt = "")
                                  }
                                } else null,
                            onSubmit = { text ->
                              setVitruvianSpeaker("custom style prompt", customStylePrompt = text)
                            },
                        ),
                )
            else null
          }
          ?.let(::add)
      val styleModelShown = shown("style_model")
      placed("style_model") {
            if (styleModelShown)
                ModuleRow(
                    title = lbl("style_model"),
                    error = err("style_model"),
                    subtitle =
                        if (hs.styleModel == "gemini" && !hs.hasGeminiKey)
                            "needs Gemini API key on the Mac"
                        else
                            "rewrites announcements into ${Derive.catalogChoiceLabel(catalog, "announcement_style", hs.announcementStyle)}",
                    trailing = Derive.catalogChoiceLabel(catalog, "style_model", hs.styleModel),
                    tone =
                        if (hs.styleModel == "gemini" && !hs.hasGeminiKey) StatusTone.Warn
                        else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    choices =
                        catalogChoiceActions(hs, "style_model", hs.styleModel) { wire, label ->
                          setVitruvianSpeaker("style model $label", styleModel = wire)
                        },
                )
            else null
          }
          ?.let(::add)
      // The key row is the phone's own (Vitruvian Speaker never lists it); it appears when Gemini
      // does the rewriting and the voice section has not already shown it.
      if (styleModelShown && hs.styleModel == "gemini" && !voiceSectionShown) {
        addGeminiApiKeyRow()
      }
      // The speaker's own volume. −10 / +10 rather than a slider: each change
      // is a round trip to Google that takes seconds to confirm.
      placed("speaker_volume") {
            val v = agentSpeakerVolume?.takeIf { shown("speaker_volume") } ?: return@placed null
            val usable = vitruvianSpeakerCanAct && v.available && v.online && !speakerVolumeBusy
            ModuleRow(
                title = lbl("speaker_volume"),
                error = err("speaker_volume"),
                subtitle =
                    when {
                      speakerVolumeBusy -> "changing… Google confirms in a few seconds"
                      !v.available -> Format.clip(v.reason, 60)
                      !v.online -> "${v.speaker} is offline"
                      else -> v.speaker
                    },
                // "…" while changing, like the Volume plate: the old level is
                // not the answer any more, and the new one is not confirmed yet.
                trailing =
                    if (speakerVolumeBusy) "…"
                    else Derive.speakerVolumeLabel(v.available, v.online, v.muted, v.percent),
                tone = if (v.available && v.online) StatusTone.Ok else StatusTone.Neutral,
                controlId = VitruvianSpeakerControls.VOLUME,
                actions =
                    if (!v.available) emptyList()
                    else
                        catalogStepActions(
                            hs,
                            "speaker_volume",
                            v.percent.toDouble(),
                            enabled = usable && !v.muted,
                            controlId = VitruvianSpeakerControls.VOLUME,
                        ) { next ->
                          setSpeakerVolume(percent = next.toInt())
                        } +
                            RowAction(
                                if (v.muted) "Unmute" else "Mute",
                                enabled = usable,
                                controlId = VitruvianSpeakerControls.MUTE,
                            ) {
                              setSpeakerVolume(muted = !v.muted)
                            },
                choices =
                    if (usable)
                        Derive.catalogChoices(catalog, "speaker_volume").map { ch ->
                          val current = ch.value.toIntOrNull() == v.percent
                          RowAction(
                              ch.label,
                              enabled = vitruvianSpeakerCanAct && !current,
                              selected = current,
                              controlId = VitruvianSpeakerControls.VOLUME,
                          ) {
                            ch.value.toIntOrNull()?.let { setSpeakerVolume(percent = it) }
                          }
                        }
                    else emptyList(),
            )
          }
          ?.let(::add)
      // Announce at a set volume: the speaker is set to one level for each
      // announcement and put back after, on the Mac.
      val announceVolInline =
          placed("announce_volume") {
            if (hs.announceVolumeEnabled && shown("announce_volume")) {
              val step =
                  catalogStepActions(hs, "announce_volume", hs.announceVolume.toDouble()) { next ->
                    setVitruvianSpeaker(
                        "announce at ${next.toInt()}%", announceVolume = next.toInt())
                  }
              val choices =
                  Derive.catalogChoices(catalog, "announce_volume").map { ch ->
                    val current = ch.value.toIntOrNull() == hs.announceVolume
                    RowAction(
                        ch.label,
                        enabled = vitruvianSpeakerCanAct && !current,
                        selected = current,
                        controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    ) {
                      ch.value.toIntOrNull()?.let {
                        setVitruvianSpeaker("announce volume ${ch.label}", announceVolume = it)
                      }
                    }
                  }
              step to choices
            } else {
              emptyList<RowAction>() to emptyList<RowAction>()
            }
          }
      placed("announce_volume_enabled") {
            if (shown("announce_volume_enabled"))
                ModuleRow(
                    title = lbl("announce_volume_enabled"),
                    error = err("announce_volume_enabled"),
                    subtitle =
                        if (hs.announceVolumeEnabled)
                            "each announcement at ${hs.announceVolume}%, then back"
                        else "announcements use the speaker's own volume",
                    trailing = if (hs.announceVolumeEnabled) "${hs.announceVolume}%" else "off",
                    tone = if (hs.announceVolumeEnabled) StatusTone.Ok else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    toggle =
                        RowToggle(
                            checked = hs.announceVolumeEnabled, enabled = vitruvianSpeakerCanAct) {
                                next ->
                              setVitruvianSpeaker(
                                  "announce volume ${if (next) "on" else "off"}",
                                  announceVolumeEnabled = next)
                            },
                    actions = announceVolInline?.first.orEmpty(),
                    choices = announceVolInline?.second.orEmpty(),
                )
            else null
          }
          ?.let(::add)
      // Pause what the Mac is playing while the speaker talks. The margin is
      // the one knob worth having here: whether it resumes too early is heard
      // in the room, not seen at the Mac.
      val pauseMarginInline =
          placed("pause_media_extra_seconds") {
            if (hs.pauseMedia && shown("pause_media_extra_seconds")) {
              val step =
                  catalogStepActions(hs, "pause_media_extra_seconds", hs.pauseMediaExtraSeconds) {
                      next ->
                    setVitruvianSpeaker(
                        "${lbl("pause_media_extra_seconds")} ${Format.decimal(next)} s",
                        pauseMediaExtraSeconds = next)
                  }
              val choices =
                  Derive.catalogChoices(catalog, "pause_media_extra_seconds").map { ch ->
                    val current = ch.value.toDoubleOrNull() == hs.pauseMediaExtraSeconds
                    RowAction(
                        ch.label,
                        enabled = vitruvianSpeakerCanAct && !current,
                        selected = current,
                        controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    ) {
                      ch.value.toDoubleOrNull()?.let {
                        setVitruvianSpeaker(
                            "${lbl("pause_media_extra_seconds")} ${ch.label}",
                            pauseMediaExtraSeconds = it)
                      }
                    }
                  }
              step to choices
            } else {
              emptyList<RowAction>() to emptyList<RowAction>()
            }
          }
      placed("pause_media") {
            if (shown("pause_media"))
                ModuleRow(
                    title = lbl("pause_media"),
                    error = err("pause_media"),
                    // One line on a folded phone: the margin is the part worth
                    // reading, so it is the whole subtitle. "YouTube and other players
                    // on the Mac · " in front of it pushed the number into an ellipsis.
                    subtitle =
                        if (hs.pauseMedia)
                            "${lbl("pause_media_extra_seconds")} ${Format.decimal(hs.pauseMediaExtraSeconds)} s"
                        else "Mac media keeps playing over the speaker",
                    trailing = if (hs.pauseMedia) "on" else "off",
                    tone = if (hs.pauseMedia) StatusTone.Ok else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    toggle =
                        RowToggle(checked = hs.pauseMedia, enabled = vitruvianSpeakerCanAct) { next
                          ->
                          setVitruvianSpeaker(
                              "pause media ${if (next) "on" else "off"}", pauseMedia = next)
                        },
                    actions =
                        buildList {
                          addAll(pauseMarginInline?.first.orEmpty())
                          if (hs.pauseMedia) {
                            add(
                                RowAction(
                                    "Test",
                                    enabled = vitruvianSpeakerCanAct,
                                    controlId = VitruvianSpeakerControls.TEST_MEDIA_PAUSE,
                                ) {
                                  setVitruvianSpeaker("test media pause", testMediaPause = true)
                                })
                          }
                        },
                    choices = pauseMarginInline?.second.orEmpty(),
                )
            else null
          }
          ?.let(::add)
      placed("quiet_hours_enabled") {
            if (shown("quiet_hours_enabled"))
                ModuleRow(
                    title = lbl("quiet_hours_enabled"),
                    error = err("quiet_hours_enabled"),
                    subtitle =
                        Derive.quietHoursSubtitle(
                            enabled = hs.quietHoursEnabled,
                            active = hs.quietHoursActive,
                            start = hs.quietHoursStart,
                            end = hs.quietHoursEnd),
                    trailing = if (hs.quietHoursEnabled) "on" else "off",
                    tone =
                        if (hs.quietHoursEnabled && hs.quietHoursActive) StatusTone.Warn
                        else if (hs.quietHoursEnabled) StatusTone.Ok else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    toggle =
                        RowToggle(
                            checked = hs.quietHoursEnabled, enabled = vitruvianSpeakerCanAct) { next
                              ->
                              setVitruvianSpeaker(
                                  "quiet hours ${if (next) "on" else "off"}",
                                  quietHoursEnabled = next)
                            },
                )
            else null
          }
          ?.let(::add)
      placed("quiet_hours_start") {
            if (shown("quiet_hours_start"))
                ModuleRow(
                    title = lbl("quiet_hours_start"),
                    error = err("quiet_hours_start"),
                    subtitle = "starts at ${hs.quietHoursStart}",
                    trailing = hs.quietHoursStart,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    choices =
                        catalogChoiceActions(hs, "quiet_hours_start", hs.quietHoursStart) { t, label
                          ->
                          setVitruvianSpeaker("quiet hours from $label", quietHoursStart = t)
                        },
                )
            else null
          }
          ?.let(::add)
      placed("quiet_hours_end") {
            if (shown("quiet_hours_end"))
                ModuleRow(
                    title = lbl("quiet_hours_end"),
                    error = err("quiet_hours_end"),
                    subtitle = "ends at ${hs.quietHoursEnd}",
                    trailing = hs.quietHoursEnd,
                    controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    choices =
                        catalogChoiceActions(hs, "quiet_hours_end", hs.quietHoursEnd) { t, label ->
                          setVitruvianSpeaker("quiet hours until $label", quietHoursEnd = t)
                        },
                )
            else null
          }
          ?.let(::add)
      add(
          ModuleRow(
              title = "Speak clipboard",
              subtitle = "reads text on the Mac clipboard aloud",
              trailing = "",
              actions =
                  listOf(
                      RowAction(
                          "Speak",
                          enabled = vitruvianSpeakerCanAct,
                          controlId = VitruvianSpeakerControls.SPEAK_CLIPBOARD,
                      ) {
                        setVitruvianSpeaker("speak clipboard", speakClipboard = true)
                      }),
          ))
      add(vitruvianSpeakerMirrorRow())
      val doorOptions =
          Derive.doorSwitchOptions(
              activeDoor = hs.activeDoor,
              appInstalled = hs.appInstalled,
              extensionInstalled = hs.extensionInstalled,
              canAct = vitruvianSpeakerCanAct,
              copySupported = Derive.supportsDoorCopy(hs.vitruvianSpeakerVersion),
          )
      if (doorOptions.isNotEmpty()) {
        add(
            ModuleRow(
                title = "Vitruvian Speaker door",
                subtitle =
                    if (hs.activeDoor == "extension") "running as Vitruvian extension"
                    else "running as standalone app",
                trailing = hs.activeDoor,
                controlId = VitruvianSpeakerControls.DOOR_SWITCH,
                choices =
                    doorOptions.map { opt ->
                      if (opt.copy) {
                        RowAction(
                            opt.label,
                            enabled = opt.enabled,
                            selected = opt.selected,
                            controlId = VitruvianSpeakerControls.DOOR_COPY_SETTINGS,
                        ) {
                          setVitruvianSpeaker(
                              "door ${opt.targetDoor} (copy)",
                              activeDoor = opt.targetDoor,
                              copy = true,
                              controlId = "Vitruvian Speaker door",
                          )
                        }
                      } else {
                        RowAction(
                            opt.label,
                            enabled = opt.enabled,
                            selected = opt.selected,
                            controlId = VitruvianSpeakerControls.DOOR_SWITCH,
                        ) {
                          setVitruvianSpeaker(
                              "door ${opt.targetDoor}",
                              activeDoor = opt.targetDoor,
                              controlId = "Vitruvian Speaker door",
                          )
                        }
                      }
                    },
            ))
      }
      add(
          ModuleRow(
              title = "Settings & diagnostics",
              subtitle =
                  if (hs.vitruvianSpeakerVersion.isNotBlank())
                      "Vitruvian Speaker v${hs.vitruvianSpeakerVersion}"
                  else "Vitruvian Speaker",
              trailing = "",
          ))
    }
    // Broadcasting off: nothing else on this plate changes what is heard, so
    // the master switch (plus phone-side notification mirror) is the whole plate.
    if (!hs.enabled) {
      return listOfNotNull(enabledRow, vitruvianSpeakerMirrorRow())
    }
    return listOfNotNull(enabledRow) + detailRows
  }

  private fun isSpeakerRemoveArmed(key: String, nowMs: Long = System.currentTimeMillis()): Boolean =
      speakerRemoveArmed?.takeIf { it.first == key }?.let { Derive.isResetArmed(it.second, nowMs) }
          ?: false

  /** Remove asks twice, like Reset: removing a speaker can't be undone from the phone. */
  public fun onTapRemoveSpeaker(
      key: String,
      name: String,
      rowTitle: String,
      nowMs: Long = System.currentTimeMillis(),
  ) {
    val armedAt = speakerRemoveArmed?.takeIf { it.first == key }?.second
    val result = Derive.tapReset(armedAt, nowMs)
    if (result.shouldReset) {
      speakerRemoveArmed = null
      setVitruvianSpeaker("remove speaker $name", removeTarget = key, controlId = rowTitle)
    } else {
      val stamp = result.nextArmedAtMs ?: nowMs
      speakerRemoveArmed = key to stamp
      scope.launch {
        delay(Derive.RESET_CONFIRM_WINDOW_MS)
        if (speakerRemoveArmed == key to stamp) speakerRemoveArmed = null
      }
    }
  }

  public fun onTapResetVitruvianSpeaker(nowMs: Long = System.currentTimeMillis()) {
    val result = Derive.tapReset(vitruvianSpeakerResetArmedAtMs, nowMs)
    vitruvianSpeakerResetArmedAtMs = result.nextArmedAtMs
    if (result.shouldReset) {
      setVitruvianSpeaker(
          "reset settings", resetSettings = true, controlId = "Reset Vitruvian Speaker")
    } else {
      val armedStamp = result.nextArmedAtMs
      scope.launch {
        delay(Derive.RESET_CONFIRM_WINDOW_MS)
        if (vitruvianSpeakerResetArmedAtMs == armedStamp) {
          vitruvianSpeakerResetArmedAtMs = null
        }
      }
    }
  }

  private fun resetVitruvianSpeakerModuleRow(nowMs: Long = System.currentTimeMillis()): ModuleRow {
    val spec =
        Derive.resetVitruvianSpeakerRow(
            armedAtMs = vitruvianSpeakerResetArmedAtMs,
            nowMs = nowMs,
            canAct = vitruvianSpeakerCanAct,
            busy = vitruvianSpeakerBusy != null,
        )
    return ModuleRow(
        title = spec.title,
        subtitle = spec.subtitle,
        trailing = "",
        tone = if (spec.armed) StatusTone.Warn else StatusTone.Neutral,
        actions =
            listOf(
                RowAction(
                    label = spec.actionLabel,
                    enabled = spec.enabled,
                    danger = spec.danger,
                    controlId = VitruvianSpeakerControls.RESET,
                ) {
                  onTapResetVitruvianSpeaker()
                }),
    )
  }

  /**
   * The senders Vitruvian Speaker speaks for (agent v1.10), and its recent broadcasts.
   *
   * Each sender list appears only when the Mac sent every switch in it: an older agent gets no
   * switches rather than ones it would refuse. Every switch sits under Broadcasting -- with that
   * off nothing is spoken, so the sender lists are not drawn at all; the master switch is the
   * plate.
   */
  /**
   * Beeper's or Courier's networks as rows, as Vitruvian Speaker's Settings has them
   * ([Derive.chatNetworkRow]), then where the others will show while the monitor has not listed
   * them.
   */
  private fun chatNetworkRows(
      app: String,
      networks: List<AgentBeeperNetwork>,
      listed: Boolean?,
  ): List<ModuleRow> = buildList {
    networks.forEach { net ->
      val row = Derive.chatNetworkRow(app, net)
      val baseRow =
          ModuleRow(
              title = row.title,
              subtitle = row.subtitle,
              trailing = row.trailing,
              tone = if (row.on) StatusTone.Ok else StatusTone.Neutral,
              toggle =
                  when (row.switch) {
                    Derive.NetworkSwitch.None -> null
                    Derive.NetworkSwitch.Mute ->
                        RowToggle(checked = row.on, enabled = vitruvianSpeakerCanAct) { next ->
                          val what = "$app ${net.name} ${if (next) "on" else "muted"}"
                          if (app == "Courier")
                              setVitruvianSpeaker(
                                  what, courierNetworkKey = net.key, courierNetworkReading = next)
                          else
                              setVitruvianSpeaker(
                                  what, beeperNetworkKey = net.key, beeperNetworkReading = next)
                        }
                    Derive.NetworkSwitch.ReadAnyway ->
                        RowToggle(checked = row.on, enabled = vitruvianSpeakerCanAct) { next ->
                          setVitruvianSpeaker(
                              "Courier ${net.name} ${if (next) "also read here" else "read directly"}",
                              courierReadAnywayKey = net.key,
                              courierReadAnywayOn = next)
                        }
                  },
          )
      add(
          when {
            row.switch == Derive.NetworkSwitch.Mute && app == "Courier" ->
                baseRow.copy(controlId = VitruvianSpeakerControls.COURIER_NETWORK)
            row.switch == Derive.NetworkSwitch.Mute ->
                baseRow.copy(controlId = VitruvianSpeakerControls.BEEPER_NETWORK)
            row.switch == Derive.NetworkSwitch.ReadAnyway ->
                baseRow.copy(controlId = VitruvianSpeakerControls.COURIER_READ_ANYWAY)
            else -> baseRow
          })
    }
    Derive.networksLaterLine(app, listed)?.let {
      add(
          ModuleRow(
              title = "$app · Networks", subtitle = it, trailing = "", tone = StatusTone.Neutral))
    }
  }

  private fun vitruvianSpeakerExtraLists(
      hs: AgentVitruvianSpeaker,
      placement: Derive.CatalogPlacement,
  ): List<ModuleList> = buildList {
    val catalog = hs.catalog
    fun lbl(key: String) = Derive.catalogLabel(catalog, key).ifBlank { key }
    fun <T> placed(key: String, build: () -> T): T? = placement.placed(key, build)

    // A switch for the Vitruvian Speaker setting [key]: titled with the catalog's label, its inline
    // error read by that key, and null (so not added) when the catalog says it is not shown.
    fun sourceRow(
        key: String,
        on: Boolean,
        onLine: String,
        offLine: String,
        set: (Boolean) -> Unit,
    ): ModuleRow? =
        if (!Derive.catalogShown(catalog, key)) null
        else
            ModuleRow(
                title = lbl(key),
                error = Derive.settingError(vitruvianSpeakerErrors, key),
                subtitle = if (on) onLine else offLine,
                trailing = if (on) "on" else "off",
                tone = if (on) StatusTone.Ok else StatusTone.Neutral,
                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                toggle =
                    RowToggle(checked = on, enabled = vitruvianSpeakerCanAct) { next -> set(next) },
            )

    // Lets `add(sourceRow(...))` skip a switch the catalog hides.
    fun MutableList<ModuleRow>.add(row: ModuleRow?) {
      if (row != null) add(row)
    }

    val claude = hs.announceClaudeCode
    val antigravity = hs.announceAntigravity
    val opencode = hs.announceOpenCode
    val codex = hs.announceCodex
    if (claude != null && antigravity != null) {
      add(
          ModuleList(
              "Coding agents",
              buildList {
                add(
                    placed("announce_claude_code") {
                      sourceRow(
                          "announce_claude_code",
                          claude,
                          "its replies are read aloud",
                          "its replies stay silent") {
                            setVitruvianSpeaker(
                                "Claude Code ${if (it) "on" else "off"}", announceClaudeCode = it)
                          }
                    })
                add(
                    placed("announce_antigravity") {
                      sourceRow(
                          "announce_antigravity",
                          antigravity,
                          "its replies are read aloud",
                          "its replies stay silent") {
                            setVitruvianSpeaker(
                                "Antigravity ${if (it) "on" else "off"}", announceAntigravity = it)
                          }
                    })
                if (opencode != null) {
                  add(
                      placed("announce_opencode") {
                        sourceRow(
                            "announce_opencode",
                            opencode,
                            "its replies are read aloud",
                            "its replies stay silent") {
                              setVitruvianSpeaker(
                                  "OpenCode ${if (it) "on" else "off"}", announceOpenCode = it)
                            }
                      })
                }
                if (codex != null) {
                  add(
                      placed("announce_codex") {
                        sourceRow(
                            "announce_codex",
                            codex,
                            "its replies are read aloud",
                            "its replies stay silent") {
                              setVitruvianSpeaker(
                                  "Codex ${if (it) "on" else "off"}", announceCodex = it)
                            }
                      })
                }
                // Hidden on a Mac too old to label announcements (the catalog lacks it).
                if (Derive.catalogShown(hs.catalog, "announce_source")) {
                  add(
                      placed("announce_source") {
                        ModuleRow(
                            title = lbl("announce_source"),
                            error = Derive.settingError(vitruvianSpeakerErrors, "announce_source"),
                            subtitle =
                                "starts each announcement with the app, or app and session, it came from",
                            trailing =
                                Derive.catalogChoiceLabel(
                                    hs.catalog, "announce_source", hs.announceSource),
                            tone = StatusTone.Neutral,
                            choices =
                                catalogChoiceActions(hs, "announce_source", hs.announceSource) {
                                    wire,
                                    label ->
                                  setVitruvianSpeaker(
                                      "Say who it's from: $label", announceSource = wire)
                                },
                        )
                      })
                }
                hs.agents.forEach { a ->
                  val slug = a.canonicalSlug
                  // Vitruvian Speaker installs a hook for each of these (CodingAgent.supportsHook).
                  val supportsHook = slug in Derive.hookAgentSlugs
                  val agentName =
                      when (slug) {
                        "claude-code" -> "Claude Code"
                        "antigravity" -> "Antigravity"
                        "opencode" -> "OpenCode"
                        "codex" -> "Codex"
                        else -> a.agent
                      }
                  val actions = mutableListOf<RowAction>()
                  if (supportsHook) {
                    val hookSpec =
                        Derive.agentHookRowSpec(
                            status = a,
                            installed = hs.installed,
                            appInstalled = hs.appInstalled,
                            extensionInstalled = hs.extensionInstalled,
                            canAct = vitruvianSpeakerCanAct,
                            busy = vitruvianSpeakerBusy != null,
                        )
                    if (hookSpec.showDisableRival) {
                      actions.add(
                          RowAction(
                              "Turn off duplicate",
                              enabled = hookSpec.removeOrRivalEnabled,
                              controlId = VitruvianSpeakerControls.HOOK_TURN_OFF_RIVAL,
                          ) {
                            setVitruvianSpeaker(
                                "turn off duplicate $agentName hook",
                                agentHookAction = "disable-rival:$slug",
                                controlId = "$agentName hook",
                            )
                          })
                    }
                    if (hookSpec.showUpdate) {
                      actions.add(
                          RowAction(
                              "Update hook",
                              enabled = hookSpec.installOrUpdateEnabled,
                              controlId = VitruvianSpeakerControls.HOOK_UPDATE,
                          ) {
                            setVitruvianSpeaker(
                                "update $agentName hook",
                                agentHookAction = "install:$slug",
                                controlId = "$agentName hook",
                            )
                          })
                    }
                    if (hookSpec.showInstall) {
                      actions.add(
                          RowAction(
                              "Install hook",
                              enabled = hookSpec.installOrUpdateEnabled,
                              controlId = VitruvianSpeakerControls.HOOK_INSTALL,
                          ) {
                            setVitruvianSpeaker(
                                "install $agentName hook",
                                agentHookAction = "install:$slug",
                                controlId = "$agentName hook",
                            )
                          })
                    }
                    if (hookSpec.showRemove) {
                      actions.add(
                          RowAction(
                              hookSpec.removeLabel,
                              enabled = hookSpec.removeOrRivalEnabled,
                              controlId = VitruvianSpeakerControls.HOOK_REMOVE,
                          ) {
                            setVitruvianSpeaker(
                                "remove $agentName hook",
                                agentHookAction = "remove:$slug",
                                controlId = "$agentName hook",
                            )
                          })
                    }
                    add(
                        ModuleRow(
                            title = "$agentName hook",
                            subtitle = hookSpec.subtitle,
                            trailing = hookSpec.trailing,
                            tone =
                                when {
                                  hookSpec.warn -> StatusTone.Warn
                                  hookSpec.healthy -> StatusTone.Ok
                                  else -> StatusTone.Neutral
                                },
                            actions = actions,
                        ))
                  } else {
                    if (!a.configuredByInstruction) {
                      actions.add(
                          RowAction(
                              "Add instruction",
                              enabled = vitruvianSpeakerCanAct && vitruvianSpeakerBusy == null,
                              controlId = VitruvianSpeakerControls.HOOK_ADD_INSTRUCTION,
                          ) {
                            setVitruvianSpeaker(
                                "add instruction to $agentName",
                                agentHookAction = "add-instruction:$slug",
                                controlId = "$agentName instruction",
                            )
                          })
                      add(
                          ModuleRow(
                              title = "$agentName instruction",
                              subtitle = "Not configured",
                              trailing = "none",
                              tone = StatusTone.Neutral,
                              actions = actions,
                          ))
                    } else {
                      add(
                          ModuleRow(
                              title = "$agentName instruction",
                              subtitle = "instruction in AGENTS.md / GEMINI.md",
                              trailing = "configured",
                              tone = StatusTone.Ok,
                              actions = emptyList(),
                          ))
                    }
                  }
                }
                if (hs.legacyLaunchAgent) {
                  val legacySpec =
                      Derive.legacyLaunchAgentRow(
                          canAct = vitruvianSpeakerCanAct, busy = vitruvianSpeakerBusy != null)
                  add(
                      ModuleRow(
                          title = legacySpec.title,
                          subtitle = legacySpec.subtitle,
                          trailing = legacySpec.trailing,
                          tone = StatusTone.Warn,
                          actions =
                              listOf(
                                  RowAction(
                                      legacySpec.actionLabel,
                                      enabled = legacySpec.actionEnabled,
                                      controlId = VitruvianSpeakerControls.REMOVE_LEGACY_AGENT,
                                  ) {
                                    setVitruvianSpeaker(
                                        "stop and remove old chat monitor",
                                        agentHookAction = "remove-legacy-agent",
                                        controlId = legacySpec.title,
                                    )
                                  }),
                      ))
                }
              }))
    }
    val slack = hs.slackEnabled
    val googleChat = hs.googleChatEnabled
    val beeper = hs.beeperEnabled
    if (slack != null && googleChat != null && beeper != null) {
      add(
          ModuleList(
              "Chat apps",
              buildList {
                val courier = hs.courierEnabled
                val anyChat = slack || googleChat || beeper || courier == true
                val monitorRunning = hs.monitorRunning
                val runtimeError = Derive.chatDiagnosticError(hs.chatRuntimeError)
                val pollRel = Format.relativeTime(hs.lastPollAt, System.currentTimeMillis())
                val showMonitorToggle =
                    Derive.showsChatMonitorControl(
                        ownerRunning = hs.ownerRunning,
                        anySourceEnabled = anyChat,
                    )
                val monitorRow =
                    ModuleRow(
                        title = "Chat monitor",
                        subtitle =
                            Derive.chatMonitorSubtitle(
                                monitorRunning,
                                pollRel,
                                ownerRunning = hs.ownerRunning,
                                anySourceEnabled = anyChat,
                            ),
                        trailing = if (monitorRunning) "running" else "stopped",
                        tone =
                            when {
                              runtimeError != null -> StatusTone.Warn
                              monitorRunning -> StatusTone.Ok
                              else -> StatusTone.Neutral
                            },
                        toggle =
                            if (showMonitorToggle) {
                              RowToggle(
                                  checked = monitorRunning, enabled = vitruvianSpeakerCanAct) { next
                                    ->
                                    setVitruvianSpeaker(
                                        "${if (next) "Start" else "Stop"} chat monitor",
                                        chatMonitorAction = if (next) "start" else "stop",
                                    )
                                  }
                            } else null,
                    )
                add(
                    when {
                      !showMonitorToggle -> monitorRow
                      monitorRunning ->
                          monitorRow.copy(controlId = VitruvianSpeakerControls.STOP_CHAT_MONITOR)
                      else ->
                          monitorRow.copy(controlId = VitruvianSpeakerControls.START_CHAT_MONITOR)
                    })
                if (runtimeError != null) {
                  add(
                      ModuleRow(
                          title = "Chat monitor error",
                          subtitle = runtimeError,
                          trailing = "error",
                          tone = StatusTone.Warn,
                      ))
                }
                add(
                    placed("slack_enabled") {
                      sourceRow(
                          "slack_enabled", slack, "new messages are read aloud", "not watched") {
                            setVitruvianSpeaker(
                                "Slack ${if (it) "on" else "off"}", slackEnabled = it)
                          }
                    })
                if (slack) {
                  val hasToken = hs.hasSlackToken == true
                  add(
                      ModuleRow(
                          title = "Slack user token",
                          subtitle = Derive.slackTokenSubtitle(hasToken, hs.slackIdentity),
                          trailing = if (hasToken) "saved" else "missing",
                          tone = if (hasToken) StatusTone.Ok else StatusTone.Warn,
                          controlId = VitruvianSpeakerControls.SAVE_SLACK_TOKEN,
                          textPrompt =
                              RowTextPrompt(
                                  title = "Slack User Token",
                                  hasValue = hasToken,
                                  placeholder = "xoxp-...",
                                  secret = true,
                                  submitLabel = "Save Token",
                                  enabled = vitruvianSpeakerCanAct,
                                  clearAction =
                                      if (hasToken) {
                                        RowAction(
                                            "Clear Token",
                                            enabled = vitruvianSpeakerCanAct,
                                            danger = true,
                                            controlId = VitruvianSpeakerControls.CLEAR_SLACK_TOKEN,
                                        ) {
                                          setVitruvianSpeaker("clear Slack token", slackToken = "")
                                        }
                                      } else null,
                                  onSubmit = { token ->
                                    setVitruvianSpeaker("save Slack token", slackToken = token)
                                  },
                              ),
                      ))
                }
                add(
                    placed("google_chat_enabled") {
                      sourceRow(
                          "google_chat_enabled",
                          googleChat,
                          "new messages are read aloud",
                          "not watched") {
                            setVitruvianSpeaker(
                                "Google Chat ${if (it) "on" else "off"}", googleChatEnabled = it)
                          }
                    })
                val currentSource = hs.googleChatSource ?: "auto"
                add(
                    placed("google_chat_source") {
                      if (googleChat && Derive.catalogShown(hs.catalog, "google_chat_source"))
                          ModuleRow(
                              title = lbl("google_chat_source"),
                              error =
                                  Derive.settingError(vitruvianSpeakerErrors, "google_chat_source"),
                              subtitle =
                                  Derive.googleChatSourceSubtitle(
                                      Derive.catalogChoiceLabel(
                                              hs.catalog,
                                              "google_chat_source",
                                              hs.activeGoogleChatBackend)
                                          .takeIf { hs.activeGoogleChatBackend.isNotBlank() }
                                          .orEmpty(),
                                      monitorRunning),
                              trailing =
                                  Derive.catalogChoiceLabel(
                                      hs.catalog, "google_chat_source", currentSource),
                              tone = StatusTone.Neutral,
                              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                              choices =
                                  catalogChoiceActions(hs, "google_chat_source", currentSource) {
                                      src,
                                      label ->
                                    setVitruvianSpeaker(
                                        "Google Chat source $label", googleChatSource = src)
                                  },
                          )
                      else null
                    })
                val chatDiag =
                    if (googleChat)
                        Derive.googleChatAccountDiag(
                            source = currentSource,
                            activeBackend = hs.activeGoogleChatBackend,
                            accountEmail = hs.accountEmail,
                            gwsAccount = hs.gwsAccount,
                            hasChatAccess = hs.hasChatAccess,
                            gwsInstalled = hs.gwsInstalled,
                            grantPending = vitruvianSpeakerChatGrantPending,
                            canAct = vitruvianSpeakerCanAct,
                            installed = hs.installed,
                            grantPendingSinceMs = vitruvianSpeakerChatGrantPendingSinceMs,
                            nowMs = System.currentTimeMillis(),
                        )
                    else null
                val gwsPrompt =
                    placed("gws_account") {
                      if (chatDiag != null &&
                          chatDiag.showGwsPrompt &&
                          Derive.catalogShown(hs.catalog, "gws_account")) {
                        RowTextPrompt(
                            title = lbl("gws_account"),
                            initialValue = hs.gwsAccount,
                            placeholder = "you@gmail.com",
                            submitLabel = "Save account",
                            enabled = chatDiag.gwsPromptEnabled,
                            clearAction =
                                if (hs.gwsAccount.isNotBlank()) {
                                  RowAction(
                                      "Clear",
                                      enabled = chatDiag.gwsPromptEnabled,
                                      danger = true,
                                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                                  ) {
                                    setVitruvianSpeaker(
                                        "clear gws account",
                                        gwsAccount = "",
                                        controlId = "Google Chat account")
                                  }
                                } else null,
                            onSubmit = { acct ->
                              setVitruvianSpeaker(
                                  "gws account $acct",
                                  gwsAccount = acct,
                                  controlId = "Google Chat account")
                            },
                        )
                      } else null
                    }
                if (chatDiag != null) {
                  add(
                      ModuleRow(
                          title = "Google Chat account",
                          subtitle = chatDiag.subtitle,
                          trailing = chatDiag.trailing,
                          tone = if (chatDiag.healthy) StatusTone.Ok else StatusTone.Warn,
                          error =
                              vitruvianSpeakerErrors["Google Chat account"] ?: chatDiag.inlineNote,
                          controlId =
                              if (gwsPrompt != null) VitruvianSpeakerControls.CATALOG_SETTING
                              else null,
                          actions =
                              buildList {
                                if (chatDiag.showGrant) {
                                  add(
                                      RowAction(
                                          "Grant…",
                                          enabled = chatDiag.grantEnabled,
                                          controlId = VitruvianSpeakerControls.GRANT_GOOGLE_CHAT,
                                      ) {
                                        setVitruvianSpeaker(
                                            "grant Google Chat",
                                            grantChat = true,
                                            controlId = "Google Chat account")
                                      })
                                }
                                if (chatDiag.showDisconnect) {
                                  add(
                                      RowAction(
                                          "Disconnect",
                                          enabled = chatDiag.disconnectEnabled,
                                          controlId =
                                              VitruvianSpeakerControls.DISCONNECT_GOOGLE_CHAT,
                                      ) {
                                        setVitruvianSpeaker(
                                            "disconnect Google Chat",
                                            disconnectChat = true,
                                            controlId = "Google Chat account")
                                      })
                                }
                              },
                          textPrompt = gwsPrompt,
                      ))
                }
                add(
                    placed("beeper_enabled") {
                      sourceRow(
                          "beeper_enabled", beeper, "new messages are read aloud", "not watched") {
                            setVitruvianSpeaker(
                                "Beeper ${if (it) "on" else "off"}", beeperEnabled = it)
                          }
                    })
                if (beeper) {
                  val hasToken = hs.hasBeeperToken == true
                  add(
                      ModuleRow(
                          title = "Beeper access token",
                          subtitle =
                              if (hasToken) "Token saved on Mac"
                              else "Tap to paste Beeper access token",
                          trailing = if (hasToken) "saved" else "missing",
                          tone = if (hasToken) StatusTone.Ok else StatusTone.Warn,
                          controlId = VitruvianSpeakerControls.SAVE_BEEPER_TOKEN,
                          textPrompt =
                              RowTextPrompt(
                                  title = "Beeper Access Token",
                                  hasValue = hasToken,
                                  placeholder = "Paste access token",
                                  secret = true,
                                  submitLabel = "Save Token",
                                  enabled = vitruvianSpeakerCanAct,
                                  clearAction =
                                      if (hasToken) {
                                        RowAction(
                                            "Clear Token",
                                            enabled = vitruvianSpeakerCanAct,
                                            danger = true,
                                            controlId = VitruvianSpeakerControls.CLEAR_BEEPER_TOKEN,
                                        ) {
                                          setVitruvianSpeaker(
                                              "clear Beeper token", beeperToken = "")
                                        }
                                      } else null,
                                  onSubmit = { token ->
                                    setVitruvianSpeaker("save Beeper token", beeperToken = token)
                                  },
                              ),
                      ))
                }
                add(
                    placed("beeper_announce") {
                      if (beeper && Derive.catalogShown(hs.catalog, "beeper_announce"))
                          ModuleRow(
                              title = lbl("beeper_announce"),
                              error =
                                  Derive.settingError(vitruvianSpeakerErrors, "beeper_announce"),
                              subtitle = "which Beeper messages are read aloud",
                              trailing =
                                  Derive.catalogChoiceLabel(
                                      hs.catalog, "beeper_announce", hs.beeperAnnounce),
                              tone = StatusTone.Neutral,
                              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                              choices =
                                  catalogChoiceActions(hs, "beeper_announce", hs.beeperAnnounce) {
                                      wire,
                                      label ->
                                    setVitruvianSpeaker(
                                        "Beeper announce $label", beeperAnnounce = wire)
                                  },
                          )
                      else null
                    })
                if (beeper) {
                  addAll(chatNetworkRows("Beeper", hs.beeperNetworks, hs.beeperNetworksListed))
                }
                // Placed here, not in "Other settings": two rows both titled "Address" there
                // gave no clue which app each belonged to (UAT 2026-11-12).
                add(
                    placed("beeper_address") {
                      catalogRowFor(hs, "beeper_address", "where Beeper Desktop's API answers")
                    })
                if (Derive.showsCourierRow(courier)) {
                  val courierOn = courier == true
                  val hasToken = hs.hasCourierToken
                  add(
                      placed("courier_enabled") {
                        if (Derive.catalogShown(hs.catalog, "courier_enabled"))
                            ModuleRow(
                                title = lbl("courier_enabled"),
                                error =
                                    Derive.settingError(vitruvianSpeakerErrors, "courier_enabled"),
                                subtitle =
                                    when {
                                      courierOn -> "new messages are read aloud"
                                      hasToken -> "not watched"
                                      else -> "needs a token on the Mac first"
                                    },
                                trailing = if (courierOn) "on" else "off",
                                tone = if (courierOn) StatusTone.Ok else StatusTone.Neutral,
                                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                                toggle =
                                    RowToggle(
                                        checked = courierOn,
                                        enabled =
                                            vitruvianSpeakerCanAct &&
                                                Derive.courierSwitchEnabled(hasToken, courierOn)) {
                                          setVitruvianSpeaker(
                                              "Courier ${if (it) "on" else "off"}",
                                              courierEnabled = it)
                                        },
                            )
                        else null
                      })
                  if (courierOn || !hasToken) {
                    val courierSpec =
                        Derive.courierTokenRow(hasToken = hasToken, canAct = vitruvianSpeakerCanAct)
                    add(
                        ModuleRow(
                            title = courierSpec.title,
                            subtitle = courierSpec.subtitle,
                            trailing = courierSpec.trailing,
                            tone = if (courierSpec.healthy) StatusTone.Ok else StatusTone.Warn,
                            controlId = VitruvianSpeakerControls.SAVE_COURIER_TOKEN,
                            textPrompt =
                                RowTextPrompt(
                                    title = courierSpec.promptTitle,
                                    hasValue = hasToken,
                                    placeholder = courierSpec.placeholder,
                                    secret = true,
                                    submitLabel = courierSpec.submitLabel,
                                    enabled = courierSpec.promptEnabled,
                                    clearAction =
                                        courierSpec.clearLabel?.let { clearLbl ->
                                          RowAction(
                                              clearLbl,
                                              enabled = courierSpec.promptEnabled,
                                              danger = true,
                                              controlId =
                                                  VitruvianSpeakerControls.CLEAR_COURIER_TOKEN,
                                          ) {
                                            setVitruvianSpeaker(
                                                "clear Courier token",
                                                courierToken = "",
                                                controlId = courierSpec.title)
                                          }
                                        },
                                    onSubmit = { token ->
                                      setVitruvianSpeaker(
                                          "save Courier token",
                                          courierToken = token,
                                          controlId = courierSpec.title)
                                    },
                                ),
                        ))
                  }
                  add(
                      placed("courier_announce") {
                        if (courierOn && Derive.catalogShown(hs.catalog, "courier_announce"))
                            ModuleRow(
                                title = lbl("courier_announce"),
                                error =
                                    Derive.settingError(vitruvianSpeakerErrors, "courier_announce"),
                                subtitle = "which Courier messages are read aloud",
                                trailing =
                                    Derive.catalogChoiceLabel(
                                        hs.catalog, "courier_announce", hs.courierAnnounce),
                                tone = StatusTone.Neutral,
                                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                                choices =
                                    catalogChoiceActions(
                                        hs, "courier_announce", hs.courierAnnounce) { wire, label ->
                                          setVitruvianSpeaker(
                                              "Courier announce $label", courierAnnounce = wire)
                                        },
                            )
                        else null
                      })
                  if (courierOn) {
                    addAll(chatNetworkRows("Courier", hs.courierNetworks, hs.courierNetworksListed))
                  }
                  add(
                      placed("courier_address") {
                        catalogRowFor(hs, "courier_address", "where Courier's API answers")
                      })
                }
                add(
                    placed("poll_interval_seconds") {
                      if (anyChat && Derive.catalogShown(hs.catalog, "poll_interval_seconds")) {
                        val interval =
                            hs.pollInterval
                                ?: Derive.catalogLimits(hs.catalog, "poll_interval_seconds")
                                    ?.defaultValue
                                    ?.toInt()
                                ?: 0
                        ModuleRow(
                            title = lbl("poll_interval_seconds"),
                            error =
                                Derive.settingError(
                                    vitruvianSpeakerErrors, "poll_interval_seconds"),
                            subtitle = "how often chat apps are checked",
                            trailing = "$interval s",
                            tone = StatusTone.Neutral,
                            controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                            actions =
                                catalogStepActions(
                                    hs, "poll_interval_seconds", interval.toDouble()) { next ->
                                      setVitruvianSpeaker(
                                          "poll interval ${next.toInt()}s",
                                          pollInterval = next.toInt())
                                    },
                        )
                      } else null
                    })
                val muteOwn = hs.muteOwnMessages
                if (muteOwn != null) {
                  add(
                      placed("mute_own_messages") {
                        if (anyChat)
                            sourceRow(
                                "mute_own_messages",
                                muteOwn,
                                "messages from your own account stay silent",
                                "your own messages are read aloud too") {
                                  setVitruvianSpeaker(
                                      "skip own messages ${if (it) "on" else "off"}",
                                      muteOwnMessages = it)
                                }
                        else null
                      })
                }
              }))
    }
    val oauthSetup =
        Derive.googleCloudOAuthSpec(
            customClientId = hs.customOAuthClientId,
            hasCustomSecret = hs.hasCustomOAuthSecret,
            canAct = vitruvianSpeakerCanAct,
        )
    val (clientIdSpec, secretSpec) =
        Derive.oauthSectionRows(hs.customOAuthClientId, hs.hasCustomOAuthSecret)
    val clientId = hs.customOAuthClientId.trim()
    add(
        ModuleList(
            "Google Cloud OAuth",
            listOf(
                ModuleRow(
                    title = oauthSetup.setupTitle,
                    subtitle = oauthSetup.setupSubtitle,
                    trailing = "",
                    tone = StatusTone.Neutral,
                    actions =
                        listOf(
                            RowAction(
                                oauthSetup.setupActionLabel, enabled = oauthSetup.promptsEnabled) {
                                  openGoogleCloudConsole(controlId = oauthSetup.setupTitle)
                                }),
                ),
                ModuleRow(
                    title = clientIdSpec.title,
                    subtitle = clientIdSpec.subtitle,
                    trailing = clientIdSpec.trailing,
                    tone = if (clientIdSpec.healthy) StatusTone.Ok else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.SAVE_OAUTH_CLIENT,
                    textPrompt =
                        RowTextPrompt(
                            title = clientIdSpec.title,
                            initialValue = clientId,
                            placeholder = "...apps.googleusercontent.com",
                            submitLabel = "Save Client ID",
                            enabled = vitruvianSpeakerCanAct && clientIdSpec.enabled,
                            clearAction =
                                if (clientIdSpec.hasValue) {
                                  RowAction(
                                      "Clear",
                                      enabled = vitruvianSpeakerCanAct && clientIdSpec.enabled,
                                      danger = true,
                                      controlId = VitruvianSpeakerControls.CLEAR_OAUTH_CLIENT,
                                  ) {
                                    setVitruvianSpeaker("clear OAuth client ID", oauthClientId = "")
                                  }
                                } else null,
                            onSubmit = { text ->
                              setVitruvianSpeaker("save OAuth client ID", oauthClientId = text)
                            },
                        ),
                ),
                ModuleRow(
                    title = secretSpec.title,
                    subtitle = secretSpec.subtitle,
                    trailing = secretSpec.trailing,
                    tone = if (secretSpec.healthy) StatusTone.Ok else StatusTone.Neutral,
                    controlId = VitruvianSpeakerControls.SAVE_OAUTH_CLIENT,
                    textPrompt =
                        RowTextPrompt(
                            title = secretSpec.title,
                            hasValue = secretSpec.hasValue,
                            placeholder = "Paste client secret",
                            secret = true,
                            submitLabel = "Save Secret",
                            enabled = vitruvianSpeakerCanAct && secretSpec.enabled,
                            clearAction =
                                if (secretSpec.hasValue) {
                                  RowAction(
                                      "Clear Secret",
                                      enabled = vitruvianSpeakerCanAct && secretSpec.enabled,
                                      danger = true,
                                      controlId = VitruvianSpeakerControls.CLEAR_OAUTH_CLIENT,
                                  ) {
                                    setVitruvianSpeaker(
                                        "clear OAuth client secret", oauthClientSecret = "")
                                  }
                                } else null,
                            onSubmit = { secret ->
                              setVitruvianSpeaker(
                                  "save OAuth client secret", oauthClientSecret = secret)
                            },
                        ),
                ),
            )))
    val genericRows =
        Derive.genericVitruvianSpeakerRows(
            catalog = hs.catalog,
            canAct = vitruvianSpeakerCanAct,
            errors = vitruvianSpeakerErrors,
            drawnKeys = placement.drawnKeys,
            genericSettingsSupported = hs.genericSettings,
        )
    if (genericRows.isNotEmpty()) {
      add(ModuleList("Other settings", genericRows.map(::genericSettingModuleRow)))
    }
    // An agent older than v1.10 sends only `last`: a one-row list, still replayable.
    val recent = hs.recent.ifEmpty { listOfNotNull(hs.last) }
    if (recent.isNotEmpty()) {
      // Replay is `VitruvianSpeaker --say`, which needs the app on this Mac.
      val canReplay = vitruvianSpeakerCanAct && hs.installed
      add(
          ModuleList(
              RECENT_BROADCASTS_LABEL,
              recent.map { b ->
                ModuleRow(
                    title = b.text,
                    subtitle =
                        Format.parts(
                            b.target,
                            b.source,
                            Format.relativeTime(b.at, System.currentTimeMillis()).ifBlank { b.at }),
                    trailing = "",
                    tone = StatusTone.Neutral,
                    titleLines = 2,
                    actions =
                        listOf(
                            RowAction(
                                "Replay",
                                enabled = canReplay,
                                controlId = VitruvianSpeakerControls.REPLAY,
                            ) {
                              replayAnnouncement(b.text, b.id)
                            }),
                    onSelect = if (canReplay) ({ replayAnnouncement(b.text, b.id) }) else null,
                )
              }))
    }
    add(ModuleList("Reset Vitruvian Speaker", listOf(resetVitruvianSpeakerModuleRow())))
  }

  /**
   * The generic control for one catalog setting, drawn inside a hand-designed section with a
   * subtitle that gives it context. Null when the catalog hides it or the helper can't set it.
   */
  private fun catalogRowFor(hs: AgentVitruvianSpeaker, key: String, subtitle: String): ModuleRow? =
      Derive.genericVitruvianSpeakerRows(
              catalog = hs.catalog,
              canAct = vitruvianSpeakerCanAct,
              errors = vitruvianSpeakerErrors,
              drawnKeys = hs.catalog.settings.map { it.key }.toSet() - key,
              genericSettingsSupported = hs.genericSettings,
          )
          .firstOrNull()
          ?.let { genericSettingModuleRow(it.copy(subtitle = subtitle)) }

  private fun genericSettingModuleRow(row: Derive.GenericSettingRow): ModuleRow {
    val tone = if (row.healthy) StatusTone.Ok else StatusTone.Neutral
    return when (val c = row.control) {
      is Derive.GenericSettingControl.Toggle ->
          ModuleRow(
              title = row.title,
              subtitle = row.subtitle,
              trailing = row.trailing,
              tone = tone,
              error = row.error,
              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
              toggle =
                  RowToggle(checked = c.checked, enabled = c.enabled) { next ->
                    setVitruvianSpeaker(
                        "set ${row.key}",
                        settings = mapOf(row.key to next),
                        controlId = row.key,
                    )
                  },
          )
      is Derive.GenericSettingControl.Choices ->
          ModuleRow(
              title = row.title,
              subtitle = row.subtitle,
              trailing = row.trailing,
              tone = tone,
              error = row.error,
              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
              choices =
                  c.options.map { opt ->
                    val current = opt.value == c.current
                    RowAction(
                        opt.label,
                        enabled = c.enabled && !current,
                        selected = current,
                        controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                    ) {
                      setVitruvianSpeaker(
                          "set ${row.key} ${opt.label}",
                          settings = mapOf(row.key to opt.value),
                          controlId = row.key,
                      )
                    }
                  },
          )
      is Derive.GenericSettingControl.NumberStepper -> {
        fun wireNumber(v: Double): Any = if (c.isInteger && v % 1.0 == 0.0) v.toLong() else v
        ModuleRow(
            title = row.title,
            subtitle = row.subtitle,
            trailing = row.trailing,
            tone = tone,
            error = row.error,
            controlId = VitruvianSpeakerControls.CATALOG_SETTING,
            actions =
                c.stepper
                    ?.let { s ->
                      listOf(
                          RowAction(
                              s.minusLabel,
                              enabled = s.minusEnabled,
                              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                          ) {
                            setVitruvianSpeaker(
                                "set ${row.key}",
                                settings = mapOf(row.key to wireNumber(s.minusNext)),
                                controlId = row.key,
                            )
                          },
                          RowAction(
                              s.plusLabel,
                              enabled = s.plusEnabled,
                              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                          ) {
                            setVitruvianSpeaker(
                                "set ${row.key}",
                                settings = mapOf(row.key to wireNumber(s.plusNext)),
                                controlId = row.key,
                            )
                          },
                      )
                    }
                    .orEmpty(),
            choices =
                c.options.map { opt ->
                  val current = opt.value.toDoubleOrNull() == c.current
                  RowAction(
                      opt.label,
                      enabled = c.enabled && !current,
                      selected = current,
                      controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                  ) {
                    opt.value.toDoubleOrNull()?.let { next ->
                      setVitruvianSpeaker(
                          "set ${row.key} ${opt.label}",
                          settings = mapOf(row.key to wireNumber(next)),
                          controlId = row.key,
                      )
                    }
                  }
                },
        )
      }
      is Derive.GenericSettingControl.TextPrompt ->
          ModuleRow(
              title = row.title,
              subtitle = row.subtitle,
              trailing = row.trailing,
              tone = tone,
              error = row.error,
              controlId = VitruvianSpeakerControls.CATALOG_SETTING,
              textPrompt =
                  RowTextPrompt(
                      title = row.title,
                      initialValue = c.value,
                      submitLabel = "Save",
                      enabled = c.enabled,
                      clearAction =
                          if (c.hasValue) {
                            RowAction(
                                "Clear",
                                enabled = c.enabled,
                                danger = true,
                                controlId = VitruvianSpeakerControls.CATALOG_SETTING,
                            ) {
                              setVitruvianSpeaker(
                                  "clear ${row.key}",
                                  settings = mapOf(row.key to ""),
                                  controlId = row.key,
                              )
                            }
                          } else null,
                      onSubmit = { text ->
                        setVitruvianSpeaker(
                            "set ${row.key}",
                            settings = mapOf(row.key to text),
                            controlId = row.key,
                        )
                      },
                  ),
          )
    }
  }

  // The same status, health and outputs line on Home's "Running now" row and
  // the dashboard header. An agent older than v1.8 does not send the outputs:
  // read as the app's defaults (home only), which is what that Mac does.
  private fun speakerStatus(hs: AgentVitruvianSpeaker): String =
      Derive.vitruvianSpeakerStatus(
          hs.available,
          hs.installed,
          hs.signedIn,
          hs.enabled,
          hs.appRunning,
          speakHome = hs.speakHome ?: true,
          speakLocal = hs.speakLocal ?: false,
          speakPhone = hs.speakPhone ?: false)

  private fun speakerHealth(hs: AgentVitruvianSpeaker): Derive.SpeakerHealth =
      Derive.vitruvianSpeakerHealth(
          hs.available,
          hs.installed,
          hs.signedIn,
          hs.enabled,
          speakHome = hs.speakHome ?: true,
          speakLocal = hs.speakLocal ?: false,
          speakPhone = hs.speakPhone ?: false)

  /** Vitruvian Speaker's own line for where it speaks, "Your phone" shown as "This phone". */
  private fun speakerOutputs(hs: AgentVitruvianSpeaker): String =
      Derive.outputsSummary(hs.outputsLabel).orEmpty()

  private fun speakerSilent(hs: AgentVitruvianSpeaker): Boolean =
      hs.speakHome == false && hs.speakLocal == false && hs.speakPhone != true

  /** The Vitruvian Speaker module with no Mac: says what it needs, invents no speakers. */
  private fun simulatedVitruvianSpeakerDashboard(): ModuleDashboard {
    val offline = isMacOffline
    val hasMac = !isUnpaired && hosts.isNotEmpty()
    return ModuleDashboard(
        id = "speaker",
        name = "Vitruvian Speaker",
        meta = "on the Mac",
        status =
            when {
              offline -> "$hostShortName isn't answering"
              hasMac -> "asking…"
              else -> "simulated · no Mac"
            },
        statusTone = if (offline) StatusTone.Warn else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric("Speaker", "n/a", "needs a paired Mac"),
                ModuleMetric("Says", "n/a", "needs a paired Mac"),
                ModuleMetric("Quiet hours", "n/a", "needs a paired Mac"),
            ),
        streamLabel = "Last announcement",
        lines =
            listOf(
                TerminalLine("$", "GET /v1/speaker", TerminalTone.Text),
                TerminalLine(
                    " ",
                    noMacStreamLine(nothingRan = false),
                    if (offline) TerminalTone.Warn else TerminalTone.Dim)),
        cursor = false,
        prompts = false,
        listLabel = "Controls and speakers",
        rows =
            listOf(
                ModuleRow(
                    "Nothing to show without a Mac",
                    "pair one that has Vitruvian Speaker set up",
                    "n/a",
                    StatusTone.Neutral)),
        quick = vitruvianSpeakerQuick(null),
        streamActions =
            listOf(
                RowAction("Replay", enabled = false) {},
                RowAction("Test", enabled = false) {},
            ),
    )
  }

  private fun clearVitruvianSpeakerError(controlId: String) {
    if (controlId in vitruvianSpeakerErrors) {
      vitruvianSpeakerErrors = vitruvianSpeakerErrors - controlId
    }
  }

  private fun recordVitruvianSpeakerError(controlId: String, what: String, error: Throwable) {
    val detail =
        when (error) {
          is AgentRequestException -> error.detail.ifBlank { error.message }
          else -> error.message
        }
    val msg =
        Derive.vitruvianSpeakerInlineError(
            what = what,
            reason = detail,
            authFailed = error is AgentAuthException,
        )
    vitruvianSpeakerErrors = vitruvianSpeakerErrors + (controlId to msg)
  }

  private fun applyMirrorDecision(decision: Derive.MirrorDecision, persistToggle: Boolean) {
    mirrorState = decision.state
    if (persistToggle) {
      vitruvianSpeakerMirror = decision.enabled
      persistence.vitruvianSpeakerMirror = decision.enabled
    }
    when (val action = decision.action) {
      Derive.MirrorNotificationAction.None -> Unit
      is Derive.MirrorNotificationAction.Post ->
          notifier?.notifyAnnouncement(action.id, action.text)
      is Derive.MirrorNotificationAction.Update ->
          notifier?.notifyAnnouncement(action.id, action.text)
      is Derive.MirrorNotificationAction.Cancel -> notifier?.cancelAnnouncement(action.id)
    }
  }

  public fun updateVitruvianSpeakerMirror(on: Boolean) {
    val currentHs = agentVitruvianSpeaker
    if (!on) {
      vitruvianSpeakerMirrorPermissionBlocked = false
      applyMirrorDecision(
          Derive.mirrorToggle(
              requestedOn = false,
              state = mirrorState,
              available = currentHs?.available == true,
              recent = currentHs?.recent.orEmpty(),
              last = currentHs?.last,
          ),
          persistToggle = true,
      )
      return
    }
    requestNotificationsPermission { granted, shouldShowRationale ->
      vitruvianSpeakerMirrorPermissionBlocked =
          Derive.isNotificationPermissionBlocked(granted, shouldShowRationale)
      val hs = agentVitruvianSpeaker
      applyMirrorDecision(
          Derive.mirrorToggle(
              requestedOn = true,
              permissionGranted = granted,
              state = mirrorState,
              available = hs?.available == true,
              recent = hs?.recent.orEmpty(),
              last = hs?.last,
          ),
          persistToggle = true,
      )
    }
  }

  /** Mirrors a new announcement to a phone notification when the setting is on. */
  private fun observeVitruvianSpeakerMirror(hs: AgentVitruvianSpeaker) {
    refreshNotificationPermission()
    val granted = notificationsGranted
    applyMirrorDecision(
        Derive.observeMirrorAnnouncement(
            state = mirrorState,
            mirrorEnabled = vitruvianSpeakerMirror,
            permissionGranted = granted,
            available = hs.available,
            recent = hs.recent,
            last = hs.last,
        ),
        persistToggle = false,
    )
  }

  /**
   * Opens the Google Cloud Credentials console in the phone's browser so custom OAuth desktop
   * client credentials can be created and pasted into the OAuth Client ID / Secret rows.
   */
  private fun openGoogleCloudConsole(controlId: String = "Set up in Google Cloud") {
    val opened = openUrl?.invoke(Derive.GOOGLE_CLOUD_CONSOLE_URL) == true
    if (opened) {
      clearVitruvianSpeakerError(controlId)
      vitruvianSpeakerNotice = "✓ speaker · opened Google Cloud Console" to StatusTone.Ok
      log("info", "speaker · opened Google Cloud Console")
    } else {
      val msg =
          Derive.vitruvianSpeakerInlineError(
              what = "open Google Cloud Console",
              reason = "could not open browser",
          )
      vitruvianSpeakerErrors = vitruvianSpeakerErrors + (controlId to msg)
      log("warn", "speaker · could not open Google Cloud Console")
    }
  }

  /**
   * One change to Vitruvian Speaker's settings. The reply is the Mac's state read back, so the
   * dashboard shows what the file now says; a refused change (an unknown speaker, say) surfaces as
   * a log line and leaves the plate as it was.
   */
  private fun setVitruvianSpeaker(
      what: String,
      enabled: Boolean? = null,
      defaultTarget: String? = null,
      speechLength: String? = null,
      quietHoursEnabled: Boolean? = null,
      quietHoursStart: String? = null,
      quietHoursEnd: String? = null,
      snoozeUntil: String? = null,
      snoozeMinutes: Int? = null,
      customStylePrompt: String? = null,
      localVoice: String? = null,
      previewVoice: Boolean = false,
      pauseMedia: Boolean? = null,
      pauseMediaExtraSeconds: Double? = null,
      testMediaPause: Boolean = false,
      announceVolumeEnabled: Boolean? = null,
      announceVolume: Int? = null,
      speakHome: Boolean? = null,
      speakLocal: Boolean? = null,
      localEngine: String? = null,
      geminiVoice: String? = null,
      announcementStyle: String? = null,
      styleModel: String? = null,
      homeCastVoice: Boolean? = null,
      activeDoor: String? = null,
      copy: Boolean? = null,
      discover: Boolean = false,
      structureId: String? = null,
      removeTarget: String? = null,
      signIn: Boolean = false,
      signOut: Boolean = false,
      importAntigravity: Boolean = false,
      grantChat: Boolean = false,
      disconnectChat: Boolean = false,
      speakClipboard: Boolean = false,
      googleChatSource: String? = null,
      gwsAccount: String? = null,
      pollInterval: Int? = null,
      slackToken: String? = null,
      beeperToken: String? = null,
      courierToken: String? = null,
      geminiApiKey: String? = null,
      chatMonitorAction: String? = null,
      agentHookAction: String? = null,
      oauthClientId: String? = null,
      oauthClientSecret: String? = null,
      resetSettings: Boolean = false,
      announceClaudeCode: Boolean? = null,
      announceAntigravity: Boolean? = null,
      announceOpenCode: Boolean? = null,
      announceCodex: Boolean? = null,
      slackEnabled: Boolean? = null,
      googleChatEnabled: Boolean? = null,
      beeperEnabled: Boolean? = null,
      beeperAnnounce: String? = null,
      muteOwnMessages: Boolean? = null,
      beeperNetworkKey: String? = null,
      beeperNetworkReading: Boolean? = null,
      speakPhone: Boolean? = null,
      phonePauseMedia: Boolean? = null,
      phoneHeadphonesOnly: Boolean? = null,
      courierEnabled: Boolean? = null,
      announceSource: String? = null,
      courierAnnounce: String? = null,
      courierNetworkKey: String? = null,
      courierNetworkReading: Boolean? = null,
      courierReadAnywayKey: String? = null,
      courierReadAnywayOn: Boolean? = null,
      settings: Map<String, Any>? = null,
      controlId: String? = null,
  ) {
    val key =
        controlId
            ?: when {
              !settings.isNullOrEmpty() -> settings.keys.first()
              enabled != null -> "enabled"
              defaultTarget != null || removeTarget != null -> "default_target"
              discover -> "Find speakers"
              structureId != null -> "Google Home"
              signIn || signOut || importAntigravity -> "Google Home account"
              grantChat || disconnectChat -> "Google Chat account"
              oauthClientId != null || oauthClientSecret != null -> "OAuth client"
              speakHome != null -> "speak_home"
              speakLocal != null -> "speak_local"
              speakPhone != null -> "speak_phone"
              phonePauseMedia != null -> "phone_pause_media"
              phoneHeadphonesOnly != null -> "phone_headphones_only"
              localEngine != null -> "local_engine"
              geminiVoice != null -> "gemini_voice"
              geminiApiKey != null -> "Gemini API key"
              localVoice != null || previewVoice -> "local_voice"
              homeCastVoice != null -> "home_cast_voice"
              speechLength != null -> "speech_length"
              announcementStyle != null -> "announcement_style"
              styleModel != null -> "style_model"
              customStylePrompt != null -> "custom_style_prompt"
              announceVolumeEnabled != null -> "announce_volume_enabled"
              announceVolume != null -> "announce_volume"
              pauseMedia != null || testMediaPause -> "pause_media"
              pauseMediaExtraSeconds != null -> "pause_media_extra_seconds"
              quietHoursEnabled != null -> "quiet_hours_enabled"
              quietHoursStart != null -> "quiet_hours_start"
              quietHoursEnd != null -> "quiet_hours_end"
              snoozeUntil != null || snoozeMinutes != null -> "snooze"
              speakClipboard -> "Speak clipboard"
              activeDoor != null -> "Vitruvian Speaker door"
              resetSettings -> "Reset Vitruvian Speaker"
              announceClaudeCode != null -> "announce_claude_code"
              announceAntigravity != null -> "announce_antigravity"
              announceOpenCode != null -> "announce_opencode"
              announceCodex != null -> "announce_codex"
              announceSource != null -> "announce_source"
              chatMonitorAction != null -> "Chat monitor"
              slackEnabled != null -> "slack_enabled"
              slackToken != null -> "Slack user token"
              googleChatEnabled != null -> "google_chat_enabled"
              googleChatSource != null -> "google_chat_source"
              gwsAccount != null -> "gws_account"
              beeperEnabled != null -> "beeper_enabled"
              beeperToken != null -> "Beeper access token"
              beeperAnnounce != null -> "beeper_announce"
              courierEnabled != null -> "courier_enabled"
              courierToken != null -> "Courier token"
              courierAnnounce != null -> "courier_announce"
              muteOwnMessages != null -> "mute_own_messages"
              pollInterval != null -> "poll_interval_seconds"
              else -> what
            }
    val client = actClient("speaker · $what") ?: return
    vitruvianSpeakerBusy = what
    vitruvianSpeakerNotice = null
    scope.launch {
      try {
        runCatching {
              client.setVitruvianSpeaker(
                  enabled = enabled,
                  defaultTarget = defaultTarget,
                  speechLength = speechLength,
                  quietHoursEnabled = quietHoursEnabled,
                  quietHoursStart = quietHoursStart,
                  quietHoursEnd = quietHoursEnd,
                  snoozeUntil = snoozeUntil,
                  snoozeMinutes = snoozeMinutes,
                  customStylePrompt = customStylePrompt,
                  localVoice = localVoice,
                  previewVoice = previewVoice,
                  pauseMedia = pauseMedia,
                  pauseMediaExtraSeconds = pauseMediaExtraSeconds,
                  testMediaPause = testMediaPause,
                  announceVolumeEnabled = announceVolumeEnabled,
                  announceVolume = announceVolume,
                  speakHome = speakHome,
                  speakLocal = speakLocal,
                  localEngine = localEngine,
                  geminiVoice = geminiVoice,
                  announcementStyle = announcementStyle,
                  styleModel = styleModel,
                  homeCastVoice = homeCastVoice,
                  activeDoor = activeDoor,
                  copy = copy,
                  discover = discover,
                  structureId = structureId,
                  removeTarget = removeTarget,
                  signIn = signIn,
                  signOut = signOut,
                  importAntigravity = importAntigravity,
                  grantChat = grantChat,
                  disconnectChat = disconnectChat,
                  speakClipboard = speakClipboard,
                  googleChatSource = googleChatSource,
                  gwsAccount = gwsAccount,
                  pollInterval = pollInterval,
                  slackToken = slackToken,
                  beeperToken = beeperToken,
                  courierToken = courierToken,
                  geminiApiKey = geminiApiKey,
                  chatMonitorAction = chatMonitorAction,
                  agentHookAction = agentHookAction,
                  oauthClientId = oauthClientId,
                  oauthClientSecret = oauthClientSecret,
                  resetSettings = resetSettings,
                  announceClaudeCode = announceClaudeCode,
                  announceAntigravity = announceAntigravity,
                  announceOpenCode = announceOpenCode,
                  announceCodex = announceCodex,
                  announceSource = announceSource,
                  slackEnabled = slackEnabled,
                  googleChatEnabled = googleChatEnabled,
                  beeperEnabled = beeperEnabled,
                  beeperAnnounce = beeperAnnounce,
                  muteOwnMessages = muteOwnMessages,
                  beeperNetworkKey = beeperNetworkKey,
                  beeperNetworkReading = beeperNetworkReading,
                  speakPhone = speakPhone,
                  phonePauseMedia = phonePauseMedia,
                  phoneHeadphonesOnly = phoneHeadphonesOnly,
                  courierEnabled = courierEnabled,
                  courierAnnounce = courierAnnounce,
                  courierNetworkKey = courierNetworkKey,
                  courierNetworkReading = courierNetworkReading,
                  courierReadAnywayKey = courierReadAnywayKey,
                  courierReadAnywayOn = courierReadAnywayOn,
                  settings = settings,
              )
            }
            .onSuccess {
              clearVitruvianSpeakerError(key)
              if (signOut) {
                vitruvianSpeakerSignInPendingSinceMs = null
                vitruvianSpeakerChatGrantPendingSinceMs = null
              }
              if (disconnectChat) {
                vitruvianSpeakerChatGrantPendingSinceMs = null
              }
              val nowMs = System.currentTimeMillis()
              applyAgentVitruvianSpeaker(it, nowMs)
              if (signIn && !it.signedIn) {
                vitruvianSpeakerSignInPendingSinceMs = nowMs
              }
              if (grantChat && !it.hasChatAccess) {
                vitruvianSpeakerChatGrantPendingSinceMs = nowMs
              }
              val isAccountAuthAction =
                  signIn ||
                      signOut ||
                      importAntigravity ||
                      grantChat ||
                      disconnectChat ||
                      gwsAccount != null
              if (!isAccountAuthAction) {
                vitruvianSpeakerNotice = "✓ speaker · $what" to StatusTone.Ok
              }
              log("info", "speaker · $what")
              // A different speaker has a different volume; show it now.
              if (defaultTarget != null && !speakerVolumeBusy) {
                runCatching { client.vitruvianSpeakerVolume() }
                    .onSuccess { v -> agentSpeakerVolume = v }
              }
            }
            .onFailure {
              recordVitruvianSpeakerError(key, what, it)
              val isSignInGrantOrDisconnect =
                  signIn || signOut || importAntigravity || grantChat || disconnectChat
              if (!isSignInGrantOrDisconnect) {
                // The same plain sentence the row shows, not the helper's raw wrapper
                // ("agent: set structure failed: exit status 1"); the log keeps the raw text.
                vitruvianSpeakerNotice =
                    "✗ " +
                        Derive.vitruvianSpeakerInlineError(
                            what = what,
                            reason = it.message,
                            authFailed = it is AgentAuthException,
                        ) to StatusTone.Crit
              }
              actFailed("speaker · $what", it)
            }
      } finally {
        vitruvianSpeakerBusy = null
      }
    }
  }

  /**
   * Changes the default speaker's volume (or mutes it) and shows what Google reports afterwards --
   * which takes seconds, so the row says so meanwhile rather than showing the old level.
   */
  private fun setSpeakerVolume(
      percent: Int? = null,
      muted: Boolean? = null,
      controlId: String = "speaker_volume",
  ) {
    // The speaker's live volume is the device's 0-100, not a Vitruvian Speaker setting: clamp it
    // here.
    val sent = percent?.let(Derive::clampSpeakerVolume)
    val what = if (sent != null) "volume $sent%" else if (muted == true) "mute" else "unmute"
    val client = actClient("speaker · $what") ?: return
    speakerVolumeBusy = true
    scope.launch {
      runCatching { client.setVitruvianSpeakerVolume(sent, muted) }
          .onSuccess { v ->
            agentSpeakerVolume = v
            if (v.available) {
              clearVitruvianSpeakerError(controlId)
              if (controlId != "speaker_volume") clearVitruvianSpeakerError("speaker_volume")
              if (controlId != "mute") clearVitruvianSpeakerError("mute")
              log("info", "speaker · $what")
            } else {
              val err =
                  Derive.vitruvianSpeakerInlineError(
                      what = what, reason = v.reason.ifBlank { "speaker refused" })
              vitruvianSpeakerErrors = vitruvianSpeakerErrors + (controlId to err)
              log("warn", "speaker · $what · ${v.reason.ifBlank { "refused" }}")
            }
          }
          .onFailure {
            recordVitruvianSpeakerError(controlId, what, it)
            actFailed("speaker · $what", it)
          }
      speakerVolumeBusy = false
    }
  }

  public fun updateAnnounceDraft(value: String) {
    announceDraft = value
  }

  /** Speaks the draft on the Mac's default speaker, through `VitruvianSpeaker --say`. */
  public fun announce() {
    val text = announceDraft.trim()
    if (text.isEmpty()) return
    val client = actClient("speaker · say") ?: return
    scope.launch {
      runCatching { client.vitruvianSpeakerSay(text) }
          .onSuccess { result ->
            if (result.ok) {
              announceDraft = ""
              log("info", "speaker · said \"${Format.clip(text, 60)}\"")
              // The history file now has this at the top; show it without
              // waiting for the slow poll.
              runCatching { client.vitruvianSpeaker() }.onSuccess { applyAgentVitruvianSpeaker(it) }
            } else {
              log("warn", "speaker · not spoken · ${result.output.ifBlank { "no reason given" }}")
            }
          }
          .onFailure { actFailed("speaker · say", it) }
    }
  }

  /** Speaks "Test from your phone" on the Mac's default speaker, from the stream plate header. */
  public fun testVitruvianSpeaker(controlId: String = "test") {
    val text = "Test from your phone"
    val client = actClient("speaker · test") ?: return
    scope.launch {
      runCatching { client.vitruvianSpeakerSay(text) }
          .onSuccess { result ->
            if (result.ok) {
              clearVitruvianSpeakerError(controlId)
              log("info", "speaker · said \"$text\"")
              runCatching { client.vitruvianSpeaker() }.onSuccess { applyAgentVitruvianSpeaker(it) }
            } else {
              val err =
                  Derive.vitruvianSpeakerInlineError(
                      what = "test", reason = result.output.ifBlank { "not spoken" })
              vitruvianSpeakerErrors = vitruvianSpeakerErrors + (controlId to err)
              log("warn", "speaker · not spoken · ${result.output.ifBlank { "no reason given" }}")
            }
          }
          .onFailure {
            recordVitruvianSpeakerError(controlId, "test", it)
            actFailed("speaker · test", it)
          }
    }
  }

  /**
   * Speaks a recent broadcast again, through the same `VitruvianSpeaker --say` as the Say box: the
   * master switch holds, quiet hours do not. The Mac lists it again in its history.
   */
  public fun replayAnnouncement(
      text: String,
      id: String? = null,
      controlId: String = "replay",
  ) {
    val line = text.trim()
    // A blank broadcast with no id has nothing to replay; sending it would
    // ask the Mac to speak an empty line.
    if (line.isEmpty() && id.isNullOrBlank()) return
    val client = actClient("speaker · replay") ?: return
    scope.launch {
      runCatching { client.vitruvianSpeakerSay(line, replay = true, replayId = id) }
          .onSuccess { result ->
            if (result.ok) {
              clearVitruvianSpeakerError(controlId)
              log("info", "speaker · replayed \"${Format.clip(line, 60)}\"")
              runCatching { client.vitruvianSpeaker() }.onSuccess { applyAgentVitruvianSpeaker(it) }
            } else {
              val err =
                  Derive.vitruvianSpeakerInlineError(
                      what = "replay", reason = result.output.ifBlank { "not spoken" })
              vitruvianSpeakerErrors = vitruvianSpeakerErrors + (controlId to err)
              log("warn", "speaker · not replayed · ${result.output.ifBlank { "no reason given" }}")
            }
          }
          .onFailure {
            recordVitruvianSpeakerError(controlId, "replay", it)
            actFailed("speaker · replay", it)
          }
    }
  }

  // --- Sony Google TV ------------------------------------------------------

  /** Sony Google TV dashboard driven over wireless ADB (`GET /v1/tv`, `POST /v1/tv/act`). */
  private fun tvDashboard(): ModuleDashboard {
    val tv = agentTv
    val address = tv?.address?.ifBlank { TvWire.DEFAULT_ADDRESS } ?: TvWire.DEFAULT_ADDRESS
    val status =
        if (tv == null) "asking…"
        else Derive.tvStatus(tv.available, tv.connected, tv.awake, tv.dreaming)
    val tone =
        when {
          tv == null -> StatusTone.Neutral
          !tv.available || !tv.connected -> StatusTone.Warn
          tv.dreaming -> StatusTone.Run
          tv.awake -> StatusTone.Ok
          else -> StatusTone.Neutral
        }
    val canAct = paired && tv?.available == true && tvBusyAction == null
    val isReconnecting = tvBusyAction == "reconnect"
    val isAwakeOrDreaming = tv?.connected == true && (tv.awake || tv.dreaming)
    val head = TerminalLine("$", "adb -s $address shell", TerminalTone.Text)
    val baseLines =
        when {
          tv == null -> listOf(head, TerminalLine(" ", "asking…", TerminalTone.Dim))
          !tv.available ->
              listOf(
                  head,
                  TerminalLine(
                      " ",
                      tv.reason.ifBlank { "adb is not installed on this Mac" },
                      TerminalTone.Warn))
          !tv.connected ->
              listOf(
                  head,
                  TerminalLine(
                      " ",
                      tv.reason.ifBlank { "could not connect to $address" },
                      TerminalTone.Warn))
          else ->
              listOf(
                  head,
                  TerminalLine(
                      " ",
                      "${tv.foreground} · ${if (tv.dreaming) "Dreaming" else if (tv.awake) "Awake" else "Standby"} · ${tv.memAvailableMb} MB free",
                      TerminalTone.Ok))
        }
    val lines =
        if (tvLastFeedback.isNotBlank()) {
          baseLines + TerminalLine("›", tvLastFeedback, tvLastFeedbackTone)
        } else {
          baseLines
        }

    val rows = buildList {
      if (tv == null) {
        add(ModuleRow("Asking the Mac…", "GET /v1/tv", "", StatusTone.Neutral))
      } else {
        if (!tv.available) {
          add(
              ModuleRow(
                  "ADB unavailable on Mac",
                  tv.reason.ifBlank { "Install android-platform-tools on the Mac" },
                  "no adb",
                  StatusTone.Warn))
        }
        add(
            ModuleRow(
                title = "Power",
                subtitle =
                    when {
                      isAwakeOrDreaming -> "TV is on · ${tv.foreground}"
                      tv.connected -> "TV is in standby"
                      else -> "Wake or sleep Sony TV over ADB"
                    },
                trailing = if (isAwakeOrDreaming) "on" else "standby",
                tone = if (isAwakeOrDreaming) StatusTone.Ok else StatusTone.Neutral,
                toggle =
                    RowToggle(checked = isAwakeOrDreaming, enabled = canAct) {
                      actTv("toggle power", action = "toggle_power")
                    },
                actions =
                    listOf(
                        RowAction("4K Aerials", enabled = canAct) {
                          actTv("start 4K aerials", action = "start_aerial")
                        }),
            ))
        add(
            ModuleRow(
                title = "TV ADB address",
                subtitle =
                    when {
                      isReconnecting -> "$address · disconnecting & reconnecting over ADB…"
                      !tv.connected && tv.reason.isNotBlank() -> "$address · ${tv.reason}"
                      else -> address
                    },
                trailing =
                    when {
                      isReconnecting -> "reconnecting…"
                      tv.connected -> "connected"
                      else -> "offline"
                    },
                tone =
                    when {
                      isReconnecting -> StatusTone.Run
                      tv.connected -> StatusTone.Ok
                      else -> StatusTone.Warn
                    },
                actions =
                    listOf(
                        RowAction(
                            if (isReconnecting) "Reconnecting…" else "Reconnect",
                            enabled = canAct) {
                              actTv("reconnect TV", action = "reconnect")
                            }),
                textPrompt =
                    RowTextPrompt(
                        title = "Sony TV ADB Address",
                        initialValue = address,
                        hasValue = address.isNotBlank(),
                        placeholder = TvWire.DEFAULT_ADDRESS,
                        submitLabel = "Save Address",
                        onSubmit = { next ->
                          actTv(
                              "address ${next.trim()}",
                              action = "set_address",
                              address = next.trim())
                        },
                    ),
            ))
        add(
            ModuleRow(
                title = "Trim cache",
                subtitle =
                    if (tv.memAvailableMb > 0) "${tv.memAvailableMb} MB available · pm trim-caches"
                    else "Free cached app data on TV",
                trailing = if (tv.memAvailableMb > 0) "${tv.memAvailableMb} MB" else "",
                tone = StatusTone.Neutral,
                actions =
                    listOf(
                        RowAction("Trim", enabled = canAct) {
                          actTv("trim caches", action = "trim_caches")
                        }),
            ))
      }
    }

    val extraLists =
        if (tv == null) emptyList()
        else
            listOf(
                ModuleList(
                    "Apps",
                    listOf(
                            Triple("Projectivy", "projectivy", "Projectivy Home"),
                            Triple("SmartTube 4K", "smarttube", "SmartTube 4K"),
                            Triple("Disney+", "disney", "Disney+"),
                            Triple("Netflix", "netflix", "Netflix"),
                        )
                        .map { (label, target, fgName) ->
                          val active = tv.connected && tv.foreground == fgName
                          ModuleRow(
                              title = label,
                              subtitle =
                                  if (active) "Currently in foreground" else "Launch on Sony TV",
                              trailing = if (active) "active" else "",
                              tone = if (active) StatusTone.Ok else StatusTone.Neutral,
                              actions =
                                  listOf(
                                      RowAction("Launch", enabled = canAct, selected = active) {
                                        actTv(
                                            "launch $label", action = "launch_app", target = target)
                                      }),
                          )
                        }),
                ModuleList(
                    "HDMI Inputs",
                    listOf(
                        ModuleRow(
                            title = "HDMI passthrough",
                            subtitle = "Switch Sony Bravia external input",
                            trailing = "",
                            tone = StatusTone.Neutral,
                            actions =
                                listOf("1", "2", "3", "4").map { port ->
                                  RowAction("HDMI $port", enabled = canAct) {
                                    actTv("HDMI $port", action = "hdmi", target = port)
                                  }
                                },
                        ))),
                ModuleList(
                    "Remote & Volume",
                    listOf(
                        ModuleRow(
                            title = "Volume & playback",
                            subtitle = "Audio level and media transport",
                            trailing = "",
                            tone = StatusTone.Neutral,
                            actions =
                                listOf(
                                    RowAction("Vol -", enabled = canAct) {
                                      actTv("volume down", action = "key", target = "volume_down")
                                    },
                                    RowAction("Mute", enabled = canAct) {
                                      actTv("mute", action = "key", target = "mute")
                                    },
                                    RowAction("Vol +", enabled = canAct) {
                                      actTv("volume up", action = "key", target = "volume_up")
                                    },
                                    RowAction("Play/Pause", enabled = canAct) {
                                      actTv("play/pause", action = "key", target = "play_pause")
                                    },
                                ),
                        ),
                        ModuleRow(
                            title = "D-Pad navigation",
                            subtitle = "Directional pad and select",
                            trailing = "",
                            tone = StatusTone.Neutral,
                            actions =
                                listOf(
                                    RowAction("Up", enabled = canAct) {
                                      actTv("up", action = "key", target = "up")
                                    },
                                    RowAction("Down", enabled = canAct) {
                                      actTv("down", action = "key", target = "down")
                                    },
                                    RowAction("Left", enabled = canAct) {
                                      actTv("left", action = "key", target = "left")
                                    },
                                    RowAction("Right", enabled = canAct) {
                                      actTv("right", action = "key", target = "right")
                                    },
                                    RowAction("Select", enabled = canAct) {
                                      actTv("select", action = "key", target = "select")
                                    },
                                ),
                        ),
                        ModuleRow(
                            title = "System navigation",
                            subtitle = "Home and Back keys",
                            trailing = "",
                            tone = StatusTone.Neutral,
                            actions =
                                listOf(
                                    RowAction("Home", enabled = canAct) {
                                      actTv("home", action = "key", target = "home")
                                    },
                                    RowAction("Back", enabled = canAct) {
                                      actTv("back", action = "key", target = "back")
                                    },
                                ),
                        ),
                    )),
            )

    return ModuleDashboard(
        id = "tv",
        name = "Sony TV",
        meta = Format.parts(address, shortHostName().ifBlank { null }),
        status = status,
        statusTone = tone,
        metrics =
            listOf(
                ModuleMetric(
                    "Status",
                    when {
                      tv == null -> "…"
                      !tv.available -> "no adb"
                      !tv.connected -> "offline"
                      tv.dreaming -> "Dreaming"
                      tv.awake -> "Awake"
                      else -> "Standby"
                    },
                    address),
                ModuleMetric(
                    "Foreground",
                    tv?.foreground ?: "…",
                    if (tv?.connected == true) "active window" else "adb status"),
                ModuleMetric(
                    "Memory",
                    if (tv != null && tv.connected && tv.memAvailableMb > 0)
                        "${tv.memAvailableMb} MB"
                    else "—",
                    "available RAM"),
            ),
        streamLabel = "ADB · $address",
        lines = lines,
        cursor = false,
        prompts = false,
        composer =
            ModuleComposer(
                placeholder = "Paste YouTube / video URL to cast to SmartTube…",
                buttonLabel = "Cast",
                value = tvCastDraft,
                enabled = canAct && tvCastDraft.trim().isNotEmpty(),
                onValueChange = ::updateTvCastDraft,
                onSubmit = ::castTvUrl,
            ),
        listLabel = "Power & Quick Actions",
        rows = rows,
        extraLists = extraLists,
    )
  }

  /** The Sony TV module with no Mac configured. */
  private fun simulatedTvDashboard(): ModuleDashboard {
    val offline = isMacOffline
    val hasMac = !isUnpaired && hosts.isNotEmpty()
    return ModuleDashboard(
        id = "tv",
        name = "Sony TV",
        meta = "via ADB on the Mac",
        status =
            when {
              offline -> "$hostShortName isn't answering"
              hasMac -> "asking…"
              else -> "simulated · no Mac"
            },
        statusTone = if (offline) StatusTone.Warn else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric("Status", "n/a", "needs a paired Mac"),
                ModuleMetric("Foreground", "n/a", "needs a paired Mac"),
                ModuleMetric("Memory", "n/a", "needs a paired Mac"),
            ),
        streamLabel = "ADB · ${TvWire.DEFAULT_ADDRESS}",
        lines =
            listOf(
                TerminalLine("$", "GET /v1/tv", TerminalTone.Text),
                TerminalLine(
                    " ",
                    noMacStreamLine(nothingRan = false),
                    if (isMacOffline) TerminalTone.Warn else TerminalTone.Dim)),
        cursor = false,
        prompts = false,
        listLabel = "Power & Quick Actions",
        rows =
            listOf(
                ModuleRow(
                    "Nothing to show without a Mac",
                    "pair one that has adb installed on the LAN",
                    "n/a",
                    StatusTone.Neutral)),
    )
  }

  /** Vitruvian Hub module dashboard card for Apps -> Dashboards. */
  private fun hubDashboard(): ModuleDashboard {
    val status = agentHubStatus
    if (status == null) {
      return simulatedHubDashboard()
          .copy(
              status = if (isLive) "asking…" else "$hostShortName isn't answering",
              statusTone = if (isLive) StatusTone.Neutral else StatusTone.Warn,
          )
    }
    val profileCount = status.profiles.size
    val pageCount = status.pages.size
    val rows = buildList {
      status.profiles.forEach { profile ->
        val selected = hubShow == "profile:${profile.id}"
        add(
            ModuleRow(
                title = profile.name.ifBlank { profile.id },
                subtitle = "profile:${profile.id}",
                trailing = "",
                tone = if (selected) StatusTone.Ok else StatusTone.Neutral,
                tag = if (selected) "selected" else "profile",
                tagTone = if (selected) TagTone.Ok else TagTone.Outline,
                selected = selected,
                onSelect = { selectHubShow("profile:${profile.id}") },
            ),
        )
      }
      status.pages.forEach { page ->
        val selected = hubShow == "pages:${page.id}"
        add(
            ModuleRow(
                title = page.name.ifBlank { page.id },
                subtitle = "pages:${page.id}",
                trailing = "",
                tone = if (selected) StatusTone.Ok else StatusTone.Neutral,
                tag = if (selected) "selected" else "page",
                tagTone = if (selected) TagTone.Ok else TagTone.Outline,
                selected = selected,
                onSelect = { selectHubShow("pages:${page.id}") },
            ),
        )
      }
      if (isEmpty()) {
        add(
            ModuleRow(
                title = if (status.available) "Default layout" else "Hub unavailable",
                subtitle = status.reason.ifBlank { "no saved profiles reported" },
                trailing = "",
                tone = if (status.available) StatusTone.Ok else StatusTone.Neutral,
                tag = if (status.available) "ready" else "offline",
                tagTone = if (status.available) TagTone.Ok else TagTone.Outline,
            ),
        )
      }
    }
    return ModuleDashboard(
        id = "hub",
        name = "Vitruvian Hub",
        meta = "DashHub touch dashboard",
        status =
            if (status.available) "ready · ${Derive.hubShowLabel(hubShow, status)}"
            else status.reason.ifBlank { "not running" },
        statusTone = if (status.available) StatusTone.Ok else StatusTone.Warn,
        metrics =
            listOf(
                ModuleMetric(
                    "Status",
                    if (status.available) "ready" else "offline",
                    if (status.available) "via $hostShortName"
                    else status.reason.ifBlank { "stopped" },
                ),
                ModuleMetric("Profiles", "$profileCount", "DashHub views"),
                ModuleMetric("Pages", "$pageCount", "available pages"),
            ),
        streamLabel = "Hub · /hub",
        lines =
            listOf(
                TerminalLine("$", "GET /v1/hub/status", TerminalTone.Text),
                TerminalLine(
                    " ",
                    if (status.available) {
                      "$profileCount profile${plural(profileCount)} · $pageCount page${plural(pageCount)}"
                    } else {
                      status.reason.ifBlank { "DashHub server is not running on $hostShortName" }
                    },
                    if (status.available) TerminalTone.Ok else TerminalTone.Warn,
                ),
            ),
        cursor = false,
        prompts = false,
        listLabel = "Profiles & Pages",
        rows = rows,
    )
  }

  private fun simulatedHubDashboard(): ModuleDashboard {
    val offline = isMacOffline
    val hasMac = !isUnpaired && hosts.isNotEmpty()
    return ModuleDashboard(
        id = "hub",
        name = "Vitruvian Hub",
        meta = "DashHub touch dashboard",
        status =
            when {
              offline -> "$hostShortName isn't answering"
              hasMac -> "asking…"
              else -> "simulated · no Mac"
            },
        statusTone = if (offline) StatusTone.Warn else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric("Status", "n/a", "needs a paired Mac"),
                ModuleMetric("Profiles", "0", "pair a Mac first"),
                ModuleMetric("Pages", "0", "pair a Mac first"),
            ),
        streamLabel = "Hub · /hub",
        lines =
            listOf(
                TerminalLine("$", "GET /v1/hub/status", TerminalTone.Text),
                TerminalLine(
                    " ",
                    noMacStreamLine(nothingRan = false),
                    if (isMacOffline) TerminalTone.Warn else TerminalTone.Dim,
                ),
            ),
        cursor = false,
        prompts = false,
        listLabel = "Profiles & Pages",
        rows =
            listOf(
                ModuleRow(
                    "Pair a Mac to open Vitruvian Hub",
                    "casts your DashHub dashboard fullscreen on this phone",
                    "n/a",
                    StatusTone.Neutral,
                ),
            ),
    )
  }

  public fun updateTvCastDraft(value: String) {
    tvCastDraft = value
  }

  public fun castTvUrl() {
    val url = tvCastDraft.trim()
    if (url.isEmpty()) return
    val client = actClient("tv · cast URL") ?: return
    scope.launch {
      runCatching { client.actTv(action = "cast_url", url = url) }
          .onSuccess { st ->
            agentTv = st
            tvCastDraft = ""
            log("info", "tv · cast ${Format.clip(url, 48)} to SmartTube")
          }
          .onFailure { actFailed("tv · cast URL", it) }
    }
  }

  private fun actTv(
      what: String,
      action: String,
      target: String = "",
      url: String = "",
      address: String = "",
  ) {
    val client = actClient("tv · $what") ?: return
    tvBusyAction = action
    tvLastFeedback = "running: $what…"
    tvLastFeedbackTone = TerminalTone.Dim
    scope.launch {
      val startedAt = System.currentTimeMillis()
      val result = runCatching {
        client.actTv(action = action, target = target, url = url, address = address)
      }
      val elapsed = System.currentTimeMillis() - startedAt
      if (elapsed < 400L) {
        kotlinx.coroutines.delay(400L - elapsed)
      }
      tvBusyAction = null
      result
          .onSuccess { st ->
            agentTv = st
            if (action == "reconnect" || action == "set_address") {
              tvReconnectCount += 1
              if (st.connected) {
                tvLastFeedback = "connected to ${st.address} (#$tvReconnectCount)"
                tvLastFeedbackTone = TerminalTone.Ok
              } else {
                tvLastFeedback =
                    "reconnect #$tvReconnectCount sent to ${st.address} → still offline (${st.reason.ifBlank { "no answer" }})"
                tvLastFeedbackTone = TerminalTone.Warn
              }
            } else {
              tvLastFeedback = "$what → ok (${st.foreground})"
              tvLastFeedbackTone = TerminalTone.Ok
            }
            log("info", "tv · $what")
          }
          .onFailure {
            tvLastFeedback = "$what failed: ${failureText(it)}"
            tvLastFeedbackTone = TerminalTone.Err
            actFailed("tv · $what", it)
          }
    }
  }

  /**
   * Antigravity, the way Claude Code's dashboard works (API v1.7): its conversations and a prompt
   * box that continues the selected one (or starts one). The version, models and agents it always
   * showed stay. An agent without the sessions endpoint gets exactly the old dashboard.
   *
   * No permission prompts here: in agy 1.2.11 a hook's "allow" does not skip agy's own prompt, and
   * a headless run still refuses a command that needs permission, so there is nothing the phone
   * could approve. Such a command is refused and the reply says so.
   */
  private fun antigravityDashboard(): ModuleDashboard {
    val old = antigravityModelsDashboard()
    if (antigravitySessionsSupported == false) return old
    val ag = agentAntigravity
    val available = ag?.available == true
    val list = agentAntigravitySessions
    val sessions = list?.sessions.orEmpty()
    val selected = selectedAntigravitySession
    return old.copy(
        meta =
            Format.parts(
                    if (available)
                        Derive.antigravitySummary(
                            ag?.version.orEmpty(),
                            ag?.models?.size ?: 0,
                            list?.let { sessions.size })
                    else null,
                    shortHostName().ifBlank { null },
                )
                .ifBlank { old.meta },
        streamLabel =
            if (selected != null) "Conversation · ${antigravitySessionName(selected)}"
            else "Transcript · this phone",
        lines = antigravityLines(selected),
        cursor = antigravityRunning,
        markdown = true,
        composer =
            ModuleComposer(
                placeholder =
                    Derive.antigravityPlaceholder(selected?.let(::antigravitySessionName)),
                buttonLabel = if (antigravityRunning) "Stop" else "Send",
                value = antigravityPrompt,
                enabled = antigravityRunning || antigravityPrompt.isNotBlank(),
                onValueChange = ::updateAntigravityPrompt,
                onSubmit = if (antigravityRunning) ::stopCommand else ::sendAntigravityPrompt,
            ),
        listLabel = "Sessions",
        rows =
            when {
              list == null ->
                  listOf(
                      ModuleRow("Asking the Mac…", "agy's conversations", "", StatusTone.Neutral))
              !list.available ->
                  listOf(
                      ModuleRow(
                          "No conversations",
                          Format.clip(list.reason.ifBlank { "the Mac helper did not say why" }),
                          "",
                          StatusTone.Neutral))
              sessions.isEmpty() ->
                  listOf(
                      ModuleRow("No conversations yet", "Send starts one", "0", StatusTone.Neutral))
              else -> sessions.map(::antigravitySessionRow)
            },
        extraLists =
            listOf(
                ModuleList("Models", antigravityModelRows(ag)),
                ModuleList("Agents", old.rows),
            ),
    )
  }

  private val selectedAntigravitySession: AgentAntigravitySession?
    get() = agentAntigravitySessions?.sessions?.firstOrNull { it.id == selectedAntigravityId }

  /** A conversation's name: agy's title, else its first words, else its project. */
  private fun antigravitySessionName(session: AgentAntigravitySession): String =
      Format.clip(
          session.title
              .ifBlank { session.preview }
              .ifBlank { session.project }
              .ifBlank { "untitled" })

  /** The selected conversation's last words on the Mac, above this phone's own exchanges. */
  private fun antigravityLines(session: AgentAntigravitySession?): List<TerminalLine> {
    if (session == null) return antigravityTranscript.toList()
    val head = mutableListOf<TerminalLine>()
    head += TerminalLine(" ", "last from ${antigravitySessionName(session)}", TerminalTone.Dim)
    head +=
        if (session.preview.isNotBlank()) TerminalLine("‹", session.preview, TerminalTone.Text)
        else TerminalLine("‹", "no preview from agy", TerminalTone.Dim)
    return head + antigravityTranscript.toList()
  }

  private fun antigravitySessionRow(session: AgentAntigravitySession): ModuleRow {
    val look = Derive.sessionLook(session.state)
    return ModuleRow(
        title = antigravitySessionName(session),
        subtitle =
            Format.parts(
                session.project.ifBlank { null },
                if (session.steps > 0) "${session.steps} step${plural(session.steps)}" else null,
            ),
        trailing =
            Format.relativeTime(session.updatedAt, System.currentTimeMillis()).ifBlank {
              session.updatedAt
            },
        tone = lookTone(look),
        tag = Derive.claudeStateLabel(session.state),
        tagTone = lookTagTone(look),
        selected = session.id == selectedAntigravityId,
        onSelect = { selectAntigravitySession(session.id) },
    )
  }

  private fun antigravityModelRows(ag: AgentAntigravity?): List<ModuleRow> =
      when {
        ag == null -> listOf(ModuleRow("Asking…", "agy models", "", StatusTone.Neutral))
        !ag.available -> listOf(ModuleRow("No models", ag.reason, "", StatusTone.Neutral))
        ag.models.isEmpty() ->
            listOf(ModuleRow("No models", "agy models printed nothing", "0", StatusTone.Neutral))
        else ->
            ag.models.map { (id, label) -> ModuleRow(label.ifBlank { id }, id, "", StatusTone.Ok) }
      }

  /** Picks the conversation Send continues; tapping the selected one clears it. */
  public fun selectAntigravitySession(id: String) {
    selectedAntigravityId = if (selectedAntigravityId == id) null else id
  }

  public fun updateAntigravityPrompt(value: String) {
    antigravityPrompt = value
  }

  /**
   * Send, on the Antigravity module: `agy -p` on the Mac, continuing the selected conversation or
   * starting a new one, with its output streamed here line by line. Stop hangs up, which is what
   * makes the agent kill agy -- the same machinery as the console.
   */
  public fun sendAntigravityPrompt() {
    val text = antigravityPrompt.trim()
    if (text.isEmpty()) return
    val session = selectedAntigravitySession
    val conversation = session?.id.orEmpty()
    val name = session?.let(::antigravitySessionName)
    // Held by identity, as on Claude's: removed when the first line lands.
    val placeholder = TerminalLine(" ", "thinking…", TerminalTone.Dim)
    var first = true
    val finish = {
      antigravityTranscript.remove(placeholder)
      antigravityRunning = false
    }
    stream(
        what = "antigravity · prompt",
        kind = ExecKind.Shell,
        command = text,
        run = { client, handle, onLine ->
          client.antigravityResume(conversation, text, handle, onLine)
        },
        onLine = { pipe, line ->
          if (first) {
            first = false
            antigravityTranscript.remove(placeholder)
          }
          antigravityTranscript.add(
              TerminalLine(
                  " ", line, if (pipe == "stderr") TerminalTone.Warn else TerminalTone.Dim))
        },
        onEnd = { result ->
          finish()
          when {
            result.cancelled ->
                antigravityTranscript.add(TerminalLine(" ", "stopped", TerminalTone.Warn))
            result.exitCode != 0 ->
                antigravityTranscript.add(
                    TerminalLine(" ", "agy exited ${result.exitCode}", TerminalTone.Err))
          }
          // A new conversation shows up in the list on the next read; ask now.
          refreshAntigravitySessions()
        },
        onError = {
          finish()
          antigravityTranscript.add(TerminalLine(" ", failureText(it), TerminalTone.Err))
          actFailed("antigravity · prompt", it)
        },
    ) {
      antigravityTranscript.add(TerminalLine("›", text, TerminalTone.Text))
      if (name == null) {
        antigravityTranscript.add(TerminalLine(" ", "new conversation", TerminalTone.Dim))
      }
      antigravityTranscript.add(placeholder)
      antigravityPrompt = ""
      antigravityRunning = true
      log("info", "antigravity · prompt → ${name ?: "new conversation"}")
    }
  }

  /** One read of the conversations, off the poll's schedule. */
  private fun refreshAntigravitySessions() {
    if (agentUrl.isBlank()) return
    val client = hostClient()
    scope.launch { pollAntigravitySessions(client) }
  }

  private suspend fun pollAntigravitySessions(client: AgentClient) {
    runCatching { client.antigravitySessions() }
        .onSuccess {
          agentAntigravitySessions = it
          antigravitySessionsSupported = true
        }
        .onFailure { e ->
          if (e is AgentNotFoundException) {
            if (antigravitySessionsSupported != false) {
              log("info", "antigravity · this Mac helper predates sessions and prompts")
            }
            antigravitySessionsSupported = false
            agentAntigravitySessions = null
          }
        }
  }

  /** What the dashboard showed before v1.7: the models listing and the agents. */
  private fun antigravityModelsDashboard(): ModuleDashboard {
    val ag = agentAntigravity
    val available = ag?.available == true
    val head = TerminalLine("$", "agy models", TerminalTone.Text)
    val lines =
        when {
          ag == null -> listOf(head, TerminalLine(" ", "asking…", TerminalTone.Dim))
          !ag.available -> listOf(head, TerminalLine(" ", ag.reason, TerminalTone.Warn))
          else ->
              listOf(head) +
                  ag.models.map { (id, label) ->
                    TerminalLine(" ", "$id  $label", TerminalTone.Dim)
                  }
        }
    return ModuleDashboard(
        id = "antigravity",
        name = "Antigravity",
        meta = "agy models · agy agents",
        status = if (available) "v${ag?.version}" else "no source",
        statusTone = if (available) StatusTone.Ok else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric(
                    "Version",
                    if (available) ag?.version.orEmpty() else "n/a",
                    "as agy reports it"),
                ModuleMetric(
                    "Models", if (available) "${ag?.models?.size ?: 0}" else "n/a", "it can run"),
                ModuleMetric(
                    "Agents", if (available) "${ag?.agents?.size ?: 0}" else "n/a", "configured"),
            ),
        streamLabel = "agy models",
        lines = lines,
        cursor = false,
        prompts = false,
        listLabel = "Agents",
        rows =
            if (ag?.agents.isNullOrEmpty())
                listOf(
                    ModuleRow(
                        "No agents configured",
                        "agy agents printed nothing",
                        "0",
                        StatusTone.Neutral))
            else ag!!.agents.map { ModuleRow(it, "agy agent", "ok", StatusTone.Ok) },
    )
  }

  private fun grafanaDashboard(): ModuleDashboard {
    val r = promqlResult
    val head = TerminalLine("$", promql, TerminalTone.Text)
    val lines =
        when {
          r == null -> listOf(head, TerminalLine(" ", promqlStatus, TerminalTone.Dim))
          !r.available -> listOf(head, TerminalLine(" ", r.reason, TerminalTone.Warn))
          else ->
              listOf(
                  head,
                  TerminalLine(" ", "${r.resultType} · ${r.seriesCount} series", TerminalTone.Ok))
        }
    val name = { labels: Map<String, String> ->
      labels["instance"]
          ?: labels["__name__"]
          ?: labels.entries.firstOrNull()?.let { "${it.key}=${it.value}" }
          ?: "series"
    }
    return ModuleDashboard(
        id = "grafana",
        name = "Grafana panel",
        meta = "PromQL, run on the Mac",
        status = if (r?.available == true) "${r.seriesCount} series" else promqlStatus,
        statusTone = if (r?.available == true) StatusTone.Ok else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric(
                    "Series",
                    if (r?.available == true) "${r.seriesCount}" else "n/a",
                    r?.resultType.orEmpty().ifBlank { "run a query" }),
                ModuleMetric(
                    "First value",
                    r?.firstValue?.let { "%.4g".format(it) } ?: "n/a",
                    "newest sample"),
                // The value slot is one short line of 26 sp display type;
                // a metric name is longer than that every time, so the
                // query goes in the sub-line and the value names the kind.
                ModuleMetric("Query", "PromQL", promql),
            ),
        streamLabel = "query",
        lines = lines,
        cursor = false,
        prompts = false,
        listLabel = "Series",
        rows =
            r?.series?.take(SERIES_ROWS)?.map { s ->
              ModuleRow(
                  name(s.labels),
                  s.labels
                      .filterKeys { it != "instance" && it != "__name__" }
                      .entries
                      .take(3)
                      .joinToString(" · ") { "${it.key}=${it.value}" }
                      .ifBlank { "no other labels" },
                  s.value?.let { "%.4g".format(it) } ?: "n/a",
                  StatusTone.Ok)
            } ?: emptyList(),
    )
  }

  private fun ollamaDashboard(): ModuleDashboard {
    val o = agentOllama
    val available = o?.available == true
    val loaded = o?.running?.size ?: 0
    val models = o?.models ?: emptyList()
    val head = TerminalLine("$", "ollama ps", TerminalTone.Text)
    val lines =
        when {
          o == null -> listOf(head, TerminalLine(" ", "asking…", TerminalTone.Dim))
          !o.available -> listOf(head, TerminalLine(" ", o.reason, TerminalTone.Warn))
          o.running.isEmpty() ->
              listOf(head, TerminalLine(" ", "no model loaded", TerminalTone.Dim))
          else ->
              listOf(head) +
                  o.running.map {
                    TerminalLine(
                        " ",
                        "${it.name}  ${it.processor}  ctx ${it.context}  ${it.until}",
                        TerminalTone.Ok)
                  }
        }
    return ModuleDashboard(
        id = "ollama",
        name = "Ollama",
        meta = "ollama list · ollama ps",
        status =
            when {
              !available -> "no source"
              loaded > 0 -> "$loaded loaded"
              else -> "idle"
            },
        statusTone = if (available) StatusTone.Ok else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric("Models", if (available) "${models.size}" else "n/a", "installed"),
                ModuleMetric("Loaded", if (available) "$loaded" else "n/a", "in memory now"),
                ModuleMetric(
                    "On disk",
                    if (available) Format.formatBytes(models.sumOf { it.sizeBytes }) else "n/a",
                    "all models"),
            ),
        streamLabel = "ollama ps",
        lines = lines,
        cursor = false,
        prompts = false,
        listLabel = "Models",
        rows =
            models.map { m ->
              val running = o?.running?.any { it.name == m.name } == true
              ModuleRow(
                  m.name,
                  Format.parts(Format.formatBytes(m.sizeBytes), m.modified),
                  if (running) "loaded" else "on disk",
                  if (running) StatusTone.Ok else StatusTone.Neutral,
              )
            },
    )
  }

  private fun omlxDashboard(): ModuleDashboard {
    val x = agentOmlx
    val available = x?.available == true
    val models = x?.models ?: emptyList()
    val stats = x?.stats
    val endpoint = x?.endpoint?.ifBlank { null }
    val head =
        TerminalLine(
            "$",
            "GET ${endpoint ?: "http://127.0.0.1:8000"}/v1/models",
            TerminalTone.Text,
        )
    val lines =
        when {
          x == null -> listOf(head, TerminalLine(" ", "asking…", TerminalTone.Dim))
          !x.available ->
              listOf(
                  head,
                  TerminalLine(" ", x.reason.ifBlank { "oMLX unavailable" }, TerminalTone.Warn),
              )
          else ->
              buildList {
                add(head)
                if (endpoint != null) {
                  add(TerminalLine(" ", "endpoint  $endpoint", TerminalTone.Ok))
                }
                if (stats != null) {
                  add(
                      TerminalLine(
                          " ",
                          "requests  ${stats.requests}  prompt ${Format.compactCount(stats.promptTokens)}  completion ${Format.compactCount(stats.completionTokens)}  cache ${Format.decimal(stats.cacheHitRate * 100.0)}%",
                          TerminalTone.Text,
                      ))
                } else {
                  add(TerminalLine(" ", "stats.json unavailable", TerminalTone.Dim))
                }
                if (models.isEmpty()) {
                  add(TerminalLine(" ", "no models discovered", TerminalTone.Dim))
                }
              }
        }
    return ModuleDashboard(
        id = "omlx",
        name = "oMLX",
        meta = endpoint ?: "oMLX · /v1/models",
        status =
            when {
              !available -> "no source"
              models.isNotEmpty() -> "${models.size} ${if (models.size == 1) "model" else "models"}"
              else -> "idle"
            },
        statusTone = if (available) StatusTone.Ok else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric(
                    "Models",
                    if (available) "${models.size}" else "n/a",
                    if (available) Derive.omlxModelSummary(models) else "unavailable",
                ),
                ModuleMetric(
                    "Requests",
                    if (available && stats != null) Format.compactCount(stats.requests) else "n/a",
                    if (available && stats != null) {
                      "${Format.compactCount(stats.promptTokens + stats.completionTokens)} tokens"
                    } else {
                      "stats unavailable"
                    },
                ),
                ModuleMetric(
                    "Cache hit",
                    if (available && stats != null) {
                      "${Format.decimal(stats.cacheHitRate * 100.0)}%"
                    } else {
                      "n/a"
                    },
                    if (available && stats != null) "KV prompt cache" else "stats unavailable",
                ),
            ),
        streamLabel = "oMLX server",
        lines = lines,
        cursor = false,
        prompts = false,
        listLabel = "Models",
        rows =
            models.map { m ->
              val typeLabel = Derive.omlxModelTypeLabel(m.modelType)
              val ctxLabel =
                  if (m.maxModelLen > 0L) "ctx ${Format.compactCount(m.maxModelLen)}" else null
              ModuleRow(
                  m.id,
                  Format.parts(typeLabel, ctxLabel),
                  Derive.omlxModelTag(m.modelType),
                  StatusTone.Ok,
              )
            },
    )
  }

  private fun dockerDashboard(): ModuleDashboard {
    val c = agentContainers
    val available = c?.available == true
    val runtime = c?.detail?.ifBlank { "docker" } ?: "docker"
    return ModuleDashboard(
        id = "docker",
        name = "Docker",
        meta = "$runtime ps",
        status = if (available) "${c?.items?.size ?: 0} running" else "no source",
        statusTone = if (available) StatusTone.Ok else StatusTone.Neutral,
        metrics =
            listOf(
                ModuleMetric(
                    "Containers",
                    if (available) "${c?.items?.size ?: 0}" else "n/a",
                    "running now"),
                ModuleMetric("Runtime", if (available) runtime else "n/a", "docker or podman"),
                ModuleMetric("CPU", "n/a", "needs docker stats"),
            ),
        streamLabel = "$runtime ps",
        lines = summaryLines("$runtime ps", c) { "${it.name}  ${it.image}  ${it.status}" },
        cursor = false,
        prompts = false,
        listLabel = "Containers",
        // The Mac screen's grouping: no pause sandboxes, one row per pod.
        rows = containers.map { ModuleRow(it.name, it.subtitle, it.trailing, StatusTone.Ok) },
    )
  }

  /**
   * The dashboard for a module with nothing behind it on this Mac.
   *
   * Says exactly that, and names the source the gallery advertises, so the reason it is empty is on
   * the screen rather than in someone's head. The alternative -- keeping the mock -- puts invented
   * build numbers next to real ones and nothing distinguishes them.
   */
  private fun unwiredDashboard(id: String): ModuleDashboard {
    val entry = MockHost.gallery.firstOrNull { it.id == id }
    return ModuleDashboard(
        id = id,
        name = entry?.name ?: id,
        meta = entry?.subtitle.orEmpty(),
        status = moduleUnavailableReason(id) ?: "no data source yet",
        statusTone = StatusTone.Neutral,
        metrics = listOf(ModuleMetric("Source", entry?.source ?: "unknown", "what it would use")),
        streamLabel = "Stream",
        lines = emptyList(),
        cursor = false,
        prompts = false,
        listLabel = entry?.name ?: id,
        rows =
            listOf(
                ModuleRow(
                    moduleUnavailableReason(id) ?: "Not wired to this Mac yet",
                    if (moduleUnavailableReason(id) != null)
                        "install it on the Mac and it will show up here"
                    else "this Mac helper version doesn't support it yet",
                    "n/a",
                    StatusTone.Neutral,
                )),
    )
  }

  /** A command line plus one line per row, or the reason there are none. */
  private fun <T> summaryLines(
      command: String,
      list: AgentList<T>?,
      row: (T) -> String,
  ): List<TerminalLine> {
    val head = TerminalLine("$", command, TerminalTone.Text)
    if (list == null) return listOf(head, TerminalLine(" ", "asking…", TerminalTone.Dim))
    if (!list.available) {
      return listOf(head, TerminalLine(" ", list.reason, TerminalTone.Warn))
    }
    if (list.items.isEmpty()) {
      return listOf(head, TerminalLine(" ", "no rows", TerminalTone.Dim))
    }
    return listOf(head) + list.items.map { TerminalLine(" ", row(it), TerminalTone.Dim) }
  }

  public val effectiveInstalled: Set<String>
    get() =
        when {
          isDemoMode -> MockHost.demoInstalled
          persistence.hasSavedInstalled -> installed.toSet()
          else ->
              buildSet {
                addAll(
                    Derive.discoveredModuleIds(
                        MockHost.discoveryRules(),
                        agentTools?.tools?.filterValues { it.available }?.keys.orEmpty(),
                    ))
                if (agentHubStatus?.available == true) add("hub")
              }
        }

  /** Only installed modules that actually ship a dashboard get a chip. */
  public val moduleChips: List<GalleryEntry>
    get() {
      val visible =
          Derive.visibleModuleIds(
                  MockHost.gallery.map { it.id }, effectiveInstalled, knownModuleIds)
              .toSet()
      return MockHost.gallery.filter { it.id in visible }
    }

  public val currentModule: ModuleDashboard
    get() = dashboardFor(currentModuleId)

  /**
   * The id [currentModule] resolves to, without building every dashboard to find out: the poll
   * reads this on each pass and on every change of state.
   */
  private val currentModuleId: String
    get() = if (MockHost.gallery.any { it.id == module }) module else "claude"

  /**
   * The memory bar, filled from the pressure figure above it rather than from a constant.
   *
   * It used to be a fixed 7-on, 2-warn pattern sitting directly under a percentage it never
   * matched: the number could read 41% or 88% and the bar looked identical.
   */
  public val memorySegments: List<SegState>
    get() {
      val pressure = (memoryPlate.percent ?: 0).coerceIn(0, 100)
      val lit = MEMORY_SEGMENTS * pressure / 100
      val warnFrom = MEMORY_SEGMENTS * MEMORY_WARN_PERCENT / 100
      return List(MEMORY_SEGMENTS) { index ->
        when {
          index >= lit -> SegState.Empty
          index >= warnFrom -> SegState.Warn
          else -> SegState.On
        }
      }
    }

  public val networkDown: String
    get() = "${(net.last() * DOWN_FACTOR).roundToInt()} Mb/s"

  public val networkUp: String
    get() = "${(net.last() * UP_FACTOR).roundToInt()} Mb/s"

  /**
   * The network plate's heading, naming the interface the rates are for. It said "en0" on every
   * Mac, including the ones whose traffic goes over en9 or a Thunderbolt dock.
   */
  public val networkLabel: String
    get() {
      if (isDemoMode) return "Network · en0"
      val iface = agentMetrics?.networkInterface.orEmpty()
      return if (iface.isBlank()) "Network" else "Network · $iface"
    }

  public val networkSubline: String
    get() =
        when {
          isDemoMode -> "↓ $networkDown ↑ $networkUp"
          agentMetrics == null ->
              if (hostPhase == Derive.HostPhase.Offline)
                  Derive.unansweredHostLine(hostShortName, lastSeenLabel)
              else "asking…"
          else ->
              Derive.readingSubline("↓ $networkDown ↑ $networkUp", isStaleReading, lastSeenLabel)
        }

  /**
   * The PromQL panel's own rows, for the Mac screen.
   *
   * Empty until a query has come back, which is what keeps the dashed placeholder on screen. There
   * is still no chart here -- the panel shows the series and their newest values, which is what the
   * reply actually contains.
   */
  public val promqlPanelRows: List<PanelRow>
    get() {
      val result = promqlResult ?: return emptyList()
      if (!result.available) return emptyList()
      return result.series.take(PANEL_ROWS).map { series ->
        PanelRow(
            name =
                series.labels["instance"]
                    ?: series.labels["__name__"]
                    ?: series.labels.entries.firstOrNull()?.let { "${it.key}=${it.value}" }
                    ?: "series",
            value = series.value?.let { "%.4g".format(it) } ?: "n/a",
        )
      }
    }

  /** The dialog currently open, resolved to its copy. */
  public val dialogSpec: DialogSpec?
    get() = dialog?.let { DialogSpec.of(it, wakeOnLan, confirmDestructive, hostShortName) }

  /** A destructive dialog's action stays disabled until the word is typed exactly. */
  public val dialogBlocked: Boolean
    get() {
      val word = dialogSpec?.word ?: return false
      return confirmText.trim().lowercase(Locale.ROOT) != word
    }

  public val macroSaveBlocked: Boolean
    get() = macroName.isBlank() || macroCommand.isBlank()

  // --- the tick ---------------------------------------------------------

  /**
   * Advances the live series until cancelled.
   *
   * A random walk clamped to plausible bounds, matching the prototype's shape; the point of the
   * motion is that the dashboards read as live, not that the numbers mean anything yet.
   */
  public suspend fun runMetrics(): Unit = coroutineScope {
    // Whatever changes what is on screen -- a tab, a module, the gallery, the
    // app going to the background and back -- wakes the loop at once, so a
    // module that has just opened is asked for now rather than at the next tick.
    launch {
      snapshotFlow { pollView }.distinctUntilChanged().drop(1).collect { pollWake.trySend(Unit) }
    }
    var last = monotonicMs()
    var pairAskMs = 0L
    while (true) {
      val live = agentUrl.isNotBlank()
      val wait =
          if (live) Derive.pollWaitMs(pollView, refreshMillis, monotonicMs(), lastFetched)
          else TICK_MS
      val woken = withTimeoutOrNull(wait) { pollWake.receive() } != null
      val now = monotonicMs()
      val elapsed = now - last
      last = now
      // Counted from the time actually elapsed rather than from a wall clock:
      // the code's five minutes are five minutes of this loop, which is the
      // only thing that can ask the Mac for the token. Asked at most once a
      // tick, however often the loop wakes.
      pairAskMs += elapsed
      val ask = pairAskMs >= (if (live) refreshMillis else TICK_MS)
      if (ask) pairAskMs = 0
      tickPairing(elapsed, ask)
      // The trust countdown reads against this, so it advances with the rest
      // of the screen instead of freezing at whatever it said when the last
      // tool ran.
      bridgeNowMs = System.currentTimeMillis()
      if (!live) {
        // The simulated walk runs ONLY while demo mode is active.
        if (isDemoMode && !woken) advance()
      } else {
        pollAgent(now)
      }
    }
  }

  /** Woken when what is on screen changes, so the newly visible is fetched now. */
  private val pollWake = Channel<Unit>(Channel.CONFLATED)

  /** When each source was last asked for, on [monotonicMs]. Cleared with the host. */
  private val lastFetched = HashMap<Derive.PollSource, Long>()

  /** What was on screen at the last pass that reached the Mac; what comes on screen is due now. */
  private var lastVisible: Map<Derive.PollSource, Long>? = null

  private fun monotonicMs(): Long = System.nanoTime() / NANOS_PER_MS

  /**
   * What is on screen, as far as the poll is concerned. See [Derive.pollCadences] for what each
   * screen and module draws, and so asks for.
   */
  private val pollView: Derive.PollView
    get() =
        Derive.PollView(
            page =
                when (effectiveScreen) {
                  Screen.Home -> Derive.PollPage.Home
                  Screen.Remote -> Derive.PollPage.Remote
                  Screen.Mac -> Derive.PollPage.Mac
                  Screen.Apps -> Derive.PollPage.Apps
                  Screen.Hub -> Derive.PollPage.Apps
                  Screen.Console -> Derive.PollPage.Console
                  Screen.Hosts -> Derive.PollPage.Hosts
                  Screen.PhoneBridge -> Derive.PollPage.Hosts
                  Screen.About -> Derive.PollPage.Hosts
                },
            module = if (effectiveScreen == Screen.Hub) "hub" else currentModuleId,
            appsDashboards = appsView == AppsView.Dashboards,
            foreground = foreground,
            antigravitySessionsSupported = antigravitySessionsSupported != false,
        )

  /**
   * How often to ask, honouring the Hosts screen's setting.
   *
   * Only when an agent is configured. The simulated walk keeps its own cadence: the setting is
   * about how hard to lean on a real machine, and there is nothing to lean on otherwise.
   */
  private val refreshMillis: Long
    get() =
        refreshInterval
            .filter { it.isDigit() }
            .toLongOrNull()
            ?.times(1000L)
            ?.coerceAtLeast(MIN_POLL_MS) ?: TICK_MS

  /**
   * Runs the pairing code's clock down, and offers the code to the Mac while it lasts.
   *
   * The phone polls rather than the Mac pushing, because the Mac has nowhere to push to: the agent
   * is a server on the tailnet and the phone is not. A 403 is the ordinary answer until someone
   * runs the `pair` subcommand, so it is not logged -- it would be a warning every tick for as long
   * as the code is on screen.
   */
  private suspend fun tickPairing(elapsedMs: Long, ask: Boolean) {
    if (pairMillisLeft > 0) pairMillisLeft = (pairMillisLeft - elapsedMs).coerceAtLeast(0)
    if (pairMillisLeft <= 0) qrPairPending = false
    // Already paired only stops the tick when no QR pairing is in flight: a
    // scan replaces the token, but only once the new one is in hand.
    if (!ask ||
        agentUrl.isBlank() ||
        (paired && !qrPairPending && !repairing) ||
        pairMillisLeft <= 0)
        return
    val token = runCatching { hostClient("").pair(pairCode) }.getOrNull() ?: return
    repairing = false
    pairScanError = null
    // That code is spent; the next Re-pair starts from a fresh one.
    regeneratePairCode()
    updateSelected { it.copy(token = token) }
    pairRejected = false
    log("ok", "pairing · paired with ${agentHost?.hostname ?: agentHostLabel()}")
    // The bridge re-reads the token only between attempts, up to a minute
    // apart; dial now so "not linked · not paired" clears with the pairing.
    if (bridgeEnabled) bridge?.reconnect()
  }

  private fun advance() {
    cpu.removeAt(0)
    cpu.add((cpu.last() + walk(CPU_STEP)).coerceIn(CPU_MIN, CPU_MAX))
    net.removeAt(0)
    net.add((net.last() + walk(NET_STEP)).coerceIn(NET_MIN, NET_MAX))
    gpu = (gpu + walk(GPU_STEP)).coerceIn(GPU_MIN, GPU_MAX)
    ane = (ane + walk(ANE_STEP)).coerceIn(0, ANE_MAX)
    temperature = (temperature + walk(TEMP_STEP)).coerceIn(TEMP_MIN, TEMP_MAX)
    fanRpm = FAN_BASE + temperature * FAN_PER_DEGREE
    powerDraw = DRAW_BASE + cpu.last() / DRAW_DIVISOR
  }

  private fun walk(step: Int): Int = ((random.nextDouble() - 0.5) * step).roundToInt()

  private val navTracker = ScreenNavigationTracker()

  // --- actions ----------------------------------------------------------

  private fun currentNavState(): Derive.NavState =
      Derive.NavState(
          current = screen.name,
          backStack = navBackStack,
          aboutSubPage = aboutPage.takeIf { it != AboutPage.Main }?.name,
      )

  private fun applyNavState(next: Derive.NavState) {
    val targetScreen = Screen.entries.firstOrNull { it.name == next.current } ?: Screen.Home
    val targetAbout =
        next.aboutSubPage?.let { name -> AboutPage.entries.firstOrNull { it.name == name } }
            ?: AboutPage.Main
    navBackStack = next.backStack
    aboutPage = targetAbout
    versionCopied = false
    navTracker.go(targetScreen)
    screen = targetScreen
  }

  public val canGoBack: Boolean
    get() = Derive.canGoBack(currentNavState(), isUnpaired)

  public fun navigateBack(): Boolean {
    val next = Derive.popNav(currentNavState(), isUnpaired) ?: return false
    applyNavState(next)
    return true
  }

  public fun go(target: Screen) {
    applyNavState(Derive.navigateToScreen(currentNavState(), target.name, isUnpaired))
  }

  public fun openAbout() {
    applyNavState(Derive.navigateToAboutSubPage(currentNavState(), null, isUnpaired))
  }

  public fun openAboutPage(page: AboutPage) {
    applyNavState(
        Derive.navigateToAboutSubPage(
            currentNavState(),
            page.takeIf { it != AboutPage.Main }?.name,
            isUnpaired,
        ),
    )
  }

  public fun openPhoneBridge() {
    applyNavState(Derive.navigateToScreen(currentNavState(), Screen.PhoneBridge.name, isUnpaired))
  }

  public fun backFromAbout() {
    navigateBack()
  }

  public fun copyVersionInfo() {
    val text = AppInfo.versionCopyLine(appVersion, androidRelease, deviceModel)
    phoneClipboard?.write(text)
    versionCopied = true
  }

  public fun clearVersionCopied() {
    versionCopied = false
  }

  public fun openExternalUrl(url: String): Boolean {
    return if (openUrl?.invoke(url) == true) {
      fallbackUrl = null
      true
    } else {
      fallbackUrl = url
      false
    }
  }

  public fun copyFallbackUrl() {
    val url = fallbackUrl ?: return
    phoneClipboard?.write(url)
  }

  public fun dismissFallbackUrl() {
    fallbackUrl = null
  }

  /**
   * Checks the feed when About opens, at most once an hour unless the last check failed. Only here,
   * never in the background: the request is visible and asked for.
   */
  public fun checkForUpdatesIfStale(nowMs: Long = System.currentTimeMillis()) {
    if (updates == null) return
    val stale = nowMs - lastUpdateCheckMs >= UPDATE_CHECK_INTERVAL_MS
    if (UpdateUi.shouldRecheck(update, stale)) checkForUpdates()
  }

  public fun checkForUpdates() {
    val port = updates ?: return
    if (update.busy) return
    update = UpdateUi.Checking
    scope.launch {
      val found =
          try {
            port.check()
          } catch (e: CancellationException) {
            throw e
          } catch (e: Exception) {
            UpdateCheck.Failed("Couldn't check for updates. Try again later.")
          }
      lastUpdateCheckMs = System.currentTimeMillis()
      update = UpdateUi.from(found)
    }
  }

  /** The Update button: asks for "Install unknown apps" first if it is off, then installs. */
  public fun installUpdate() {
    val port = updates ?: return
    val release = update.release ?: return
    if (update.busy) return
    if (!port.canInstall()) {
      update = UpdateUi.NeedsPermission(release)
      return
    }
    update = UpdateUi.Downloading(release, 0f)
    var shown = 0
    scope.launch {
      val failure =
          try {
            port.downloadAndInstall(release) { fraction ->
              val percent = (fraction * 100).toInt()
              if (percent != shown) {
                shown = percent
                scope.launch {
                  if (update is UpdateUi.Downloading)
                      update = UpdateUi.Downloading(release, fraction)
                }
              }
            }
          } catch (e: CancellationException) {
            throw e
          } catch (e: Exception) {
            // Never left on "Downloading": say so, and Try again works.
            "The update didn't install. Nothing changed; try again."
          }
      update =
          if (failure == null) {
            // The receiver may already have moved it on (to Confirm, or Failed).
            if (update is UpdateUi.Downloading) UpdateUi.Installing(release) else update
          } else {
            UpdateUi.Failed(failure, release)
          }
    }
  }

  public fun allowUpdateInstalls() {
    updates?.openInstallPermission()
  }

  public fun confirmUpdateInstall() {
    updates?.confirmPendingInstall()
  }

  /** Back from Settings with "Install unknown apps" now on: carry on with the update. */
  public fun onAppResumed() {
    val port = updates ?: return
    if (update is UpdateUi.NeedsPermission && port.canInstall()) installUpdate()
  }

  public fun updateSendCrashReports(enabled: Boolean) {
    sendCrashReports = enabled
    persistence.sendCrashReports = enabled
    onCrashReportsChanged?.invoke(enabled)
  }

  public fun updateClipboardSyncEnabled(enabled: Boolean) {
    clipboardSyncEnabled = enabled
    persistence.clipboardSyncEnabled = enabled
  }

  public fun updateNotificationMirrorEnabled(enabled: Boolean) {
    notificationMirrorEnabled = enabled
    persistence.notificationMirrorEnabled = enabled
  }

  public fun updateNotificationFilterMode(mode: NotificationFilterMode) {
    notificationFilterMode = mode
    persistence.notificationFilterMode = mode
  }

  public fun updateNotificationFilterPackageDraft(value: String) {
    notificationFilterPackageDraft = value
  }

  public fun addNotificationFilterPackage() {
    val pkg = CommsPolicy.parsePackageToken(notificationFilterPackageDraft) ?: return
    val next = notificationFilterPackages + pkg
    notificationFilterPackages = next
    persistence.notificationFilterPackages = next
    notificationFilterPackageDraft = ""
  }

  public fun removeNotificationFilterPackage(pkg: String) {
    val next = notificationFilterPackages - pkg
    notificationFilterPackages = next
    persistence.notificationFilterPackages = next
  }

  public fun updateTelephonyMirrorEnabled(enabled: Boolean) {
    telephonyMirrorEnabled = enabled
    persistence.telephonyMirrorEnabled = enabled
  }

  public fun updateSmsMirrorEnabled(enabled: Boolean) {
    smsMirrorEnabled = enabled
    persistence.smsMirrorEnabled = enabled
  }

  public fun restoreScreen(savedName: String?) {
    val restored = navTracker.restoreScreen(savedName) ?: return
    screen = restored
  }

  public fun openModule(id: String) {
    module = id
    appsView = AppsView.Dashboards
    go(Screen.Apps)
  }

  public val hubOptions: List<Pair<String, String>>
    get() = Derive.hubTargetOptions(agentHubStatus)

  public val hubSelectedLabel: String
    get() = Derive.hubShowLabel(hubShow, agentHubStatus)

  public fun openHub(show: String? = null) {
    if (!show.isNullOrBlank()) {
      hubShow = show
      persistence.hubSelectedShow = show
    }
    hubError = null
    hubSessionAuthError = false
    hubLastAutoRenewAtMs = null
    go(Screen.Hub)
    if (agentUrl.isNotBlank() && paired) {
      loadHubSession()
    }
  }

  /**
   * The Hub page reported that the Mac helper no longer knows its session.
   *
   * The helper keeps Hub sessions in memory, so restarting it (an update, or Atrium restarting its
   * tools) forgets them all; the page then got a `401`/`403` and would show the raw error. This
   * drops the dead page and signs in again with a fresh session, at most once per
   * [HubWire.AUTO_RENEW_COOLDOWN_MS]. A second failure inside that window is not a restart, so it
   * stops and shows a card with Retry instead of minting sessions in a loop. A report while a new
   * session is already being fetched is the same failure arriving twice and is ignored.
   *
   * Returns true when it started signing in again.
   */
  public fun renewExpiredHubSession(nowMs: Long = System.currentTimeMillis()): Boolean {
    if (hubSessionUrl == null || hubLoading) return false
    hubSessionUrl = null
    hubActiveOrigin = null
    if (!HubWire.mayAutoRenew(hubLastAutoRenewAtMs, nowMs)) {
      hubError =
          "Your Vitruvian Hub session on $hostShortName ended again right after signing in. " +
              "Retry to sign in again."
      return false
    }
    hubLastAutoRenewAtMs = nowMs
    log("info", "hub · session expired on $hostShortName, signing in again")
    loadHubSession()
    return true
  }

  public fun closeHub() {
    if (effectiveScreen == Screen.Hub) {
      if (!navigateBack()) go(Screen.Apps)
    }
  }

  public fun selectHubShow(show: String) {
    hubShow = show
    persistence.hubSelectedShow = show
    if (effectiveScreen == Screen.Hub && agentUrl.isNotBlank() && paired) {
      loadHubSession()
    }
  }

  public fun updateHubKeepScreenOn(enabled: Boolean) {
    hubKeepScreenOn = enabled
    persistence.hubKeepScreenOn = enabled
  }

  public fun updateHubDimOnSleep(enabled: Boolean) {
    hubDimOnSleep = enabled
    persistence.hubDimOnSleep = enabled
  }

  public fun reloadHub() {
    if (hubSessionUrl == null) {
      loadHubSession()
    } else {
      hubReloadNonce += 1
    }
  }

  public fun loadHubSession() {
    if (isUnpaired || agentUrl.isBlank()) {
      hubSessionUrl = null
      hubActiveOrigin = null
      hubLoading = false
      hubError = null
      hubSessionAuthError = false
      return
    }
    if (!paired) {
      hubSessionUrl = null
      hubActiveOrigin = null
      hubLoading = false
      hubError = Derive.notPairedText(hostShortName)
      hubSessionAuthError = false
      return
    }
    val client = hostClient()
    hubLoading = true
    hubError = null
    hubSessionAuthError = false
    scope.launch {
      val status = runCatching { client.hubStatus() }.getOrNull()
      if (status != null) {
        agentHubStatus = status
        if (!status.available) {
          hubSessionUrl = null
          hubActiveOrigin = null
          hubError = status.reason.ifBlank { "Vitruvian Hub is not running on $hostShortName" }
          hubLoading = false
          return@launch
        }
      }
      runCatching { client.hubSession() }
          .onSuccess { session ->
            val origin = client.activeBaseUrl()
            hubActiveOrigin = origin
            val bootstrapPath =
                session.bootstrapUrl.ifBlank { "/hub?_vhub_session=${session.sessionToken}" }
            hubSessionUrl = HubWire.bootstrapUrl(origin, bootstrapPath, hubShow)
            hubError = null
            hubSessionAuthError = false
          }
          .onFailure { error ->
            if (error is AgentAuthException) {
              hubSessionAuthError = true
              actFailed("hub", error)
            }
            hubSessionUrl = null
            hubActiveOrigin = null
            hubError = failureText(error)
          }
      hubLoading = false
    }
  }

  /**
   * Opens a module's dashboard/settings page from the gallery (installing it first if needed and
   * expanding Vitruvian Speaker's settings when configuring Vitruvian Speaker).
   */
  public fun configureModule(id: String) {
    if (MockHost.gallery.none { it.id == id }) return
    if (id !in effectiveInstalled) {
      if (moduleUnavailableReason(id) != null) return
      if (!persistence.hasSavedInstalled) {
        installed.clear()
        installed.addAll(effectiveInstalled)
      }
      installed.add(id)
      persistence.installed = installed.toList()
    }
    if (id == "speaker") {
      expandVitruvianSpeakerSettings()
    }
    openModule(id)
  }

  /**
   * A module named by a deep link. Only a module the gallery knows: a link naming anything else
   * still opened Apps, and that is as far as it should go.
   */
  public fun openLinkedModule(id: String) {
    if (MockHost.gallery.any { it.id == id }) openModule(id)
  }

  public fun selectModule(id: String) {
    module = id
    // The panel module is the query's table; open it and the query runs.
    if (id == "grafana" && promqlResult == null && agentUrl.isNotBlank()) runPromql()
  }

  public fun showAppsView(view: AppsView) {
    appsView = view
  }

  public fun toggleDock() {
    dockOpen = !dockOpen
    persistence.dockOpen = dockOpen
  }

  public fun toggleEditMode() {
    editMode = !editMode
  }

  public val hiddenWidgetOptions: List<Derive.HomeWidgetOption>
    get() = Derive.hiddenWidgetOptions(hiddenWidgets.toSet())

  public fun hideWidget(id: String) {
    if (id !in hiddenWidgets) {
      hiddenWidgets.add(id)
      persistence.hiddenWidgets = hiddenWidgets.toList()
    }
  }

  public fun showWidget(id: String) {
    if (hiddenWidgets.remove(id)) {
      persistence.hiddenWidgets = hiddenWidgets.toList()
    }
  }

  public fun restoreWidgets() {
    hiddenWidgets.clear()
    persistence.hiddenWidgets = emptyList()
  }

  /**
   * Switches Macs.
   *
   * Everything derived from the old host is dropped, not carried over: the process list, the VMs,
   * the container list and the last metrics all belonged to a different machine, and leaving them
   * on screen under a new name is the most convincing lie this app could tell.
   */
  public fun selectHost(id: String) {
    if (id == selectedHostId) return
    val entry = hosts.firstOrNull { it.id == id } ?: return
    demoMode = false
    connection = Connection.Connected
    metricsSource = MetricsSource.Unreachable
    selectedHostId = id
    persistence.selectedHostId = id
    // A QR code belongs to the Mac it was scanned for, not whichever is next.
    qrPairPending = false
    repairing = false
    agentUrlDraft =
        entry.url.let { if (it.isBlank()) it else AgentClient.normalize(it).substringAfter("://") }
    agentLanUrlDraft =
        entry.lanBaseUrl.orEmpty().let {
          if (it.isBlank()) it else AgentClient.normalize(it).substringAfter("://")
        }
    hostAliasDraft = entry.alias
    resetHostSnapshots()
    log("info", "host · switched to ${entry.alias.ifBlank { entry.url }}")
  }

  /** Adds a Mac and switches to it. Pairing is per host, so the new one starts unpaired. */
  public fun addHost(url: String, lanBaseUrl: String? = null) {
    val trimmed = url.trim()
    val trimmedLan = lanBaseUrl?.trim()?.takeIf { it.isNotBlank() }
    val primary = trimmed.ifBlank { trimmedLan.orEmpty() }
    if (primary.isBlank()) return
    val secondaryLan = if (trimmed.isBlank()) null else trimmedLan
    val entry =
        AgentHostEntry(
            id = "host-${java.util.UUID.randomUUID()}",
            alias = HostCodec.aliasFor(primary),
            url = primary,
            token = "",
            mac = "",
            lanBaseUrl = secondaryLan,
        )
    hosts = hosts + entry
    persistence.hosts = hosts
    newHostDraft = ""
    selectedHostId = entry.id
    persistence.selectedHostId = entry.id
    agentUrlDraft = AgentClient.normalize(entry.url).substringAfter("://")
    agentLanUrlDraft =
        entry.lanBaseUrl?.let { AgentClient.normalize(it).substringAfter("://") }.orEmpty()
    hostAliasDraft = entry.alias
    demoMode = false
    connection = Connection.Connected
    metricsSource = MetricsSource.Unreachable
    hostResponded = false
    resetHostSnapshots()
    regeneratePairCode()
    log("info", "host · added ${entry.alias} · ${AgentClient.normalize(entry.url)}")
  }

  /**
   * Forgets one Mac, and its token with it.
   *
   * The token goes because a phone with no host holding a key that still opens it is the worst of
   * both. Removing the selected one falls back to whatever is left, or to the simulated state.
   */
  public fun enterDemo() {
    demoMode = true
    hostResponded = false
    connection = Connection.Connected
    metricsSource = MetricsSource.Simulated
    agentError = ""
    clipboard = "https://example.com/docs/getting-started"
    terminal.clear()
    terminal.addAll(MockHost.initialTerminal)
    agentTranscript.clear()
    agentTranscript.addAll(MockHost.initialAgentTranscript)
    cpu.clear()
    cpu.addAll(List(SERIES_LENGTH) { 18 + (12 * abs(sin(it / 3.0))).roundToInt() })
    net.clear()
    net.addAll(List(SERIES_LENGTH) { 10 + (40 * abs(sin(it / 2.2))).roundToInt() })
    log("info", "demo · simulated dashboard loaded")
    go(Screen.Home)
  }

  public fun exitDemo() {
    demoMode = false
    hostResponded = false
    connection = if (hosts.isEmpty()) Connection.Unpaired else Connection.Connected
    metricsSource = MetricsSource.Simulated
    clipboard = ""
    terminal.clear()
    agentTranscript.clear()
    cpu.clear()
    cpu.addAll(List(SERIES_LENGTH) { 0 })
    net.clear()
    net.addAll(List(SERIES_LENGTH) { 0 })
    navBackStack = emptyList()
    aboutPage = AboutPage.Main
    versionCopied = false
    screen = Screen.Hosts
  }

  public fun forgetHost(id: String) {
    val entry = hosts.firstOrNull { it.id == id } ?: return
    hosts = hosts.filterNot { it.id == id }
    persistence.hosts = hosts
    demoMode = false
    if (hosts.isEmpty() || id == selectedHostId) {
      val next = hosts.firstOrNull()
      selectedHostId = next?.id.orEmpty()
      persistence.selectedHostId = selectedHostId
      agentUrlDraft =
          next?.url.orEmpty().let {
            if (it.isBlank()) it else AgentClient.normalize(it).substringAfter("://")
          }
      agentLanUrlDraft =
          next?.lanBaseUrl.orEmpty().let {
            if (it.isBlank()) it else AgentClient.normalize(it).substringAfter("://")
          }
      hostAliasDraft = next?.alias.orEmpty()
      // Before the log line, not after: the reset clears the event stream,
      // which belonged to the Mac that was just forgotten.
      resetHostSnapshots()
      regeneratePairCode()
      when (Derive.afterForgetHost(hosts.size)) {
        Derive.PollOutcome.Unpaired -> {
          connection = Connection.Unpaired
          metricsSource = MetricsSource.Simulated
        }
        else -> {
          connection = Connection.Connected
          metricsSource = MetricsSource.Unreachable
        }
      }
    }
    if (hosts.isNotEmpty()) {
      log("info", "host · forgot ${entry.alias.ifBlank { entry.url }}")
    }
  }

  public fun updateHostAliasDraft(value: String) {
    hostAliasDraft = value
  }

  public fun updateNewHostDraft(value: String) {
    newHostDraft = value
  }

  /** Adds the Mac typed into the "Add a Mac" row. */
  public fun addTypedHost() {
    addHost(newHostDraft)
  }

  /** Rewrites the selected entry in place, in state and on disk together. */
  private fun updateSelected(transform: (AgentHostEntry) -> AgentHostEntry) {
    val current = selectedHost ?: return
    hosts = hosts.map { if (it.id == current.id) transform(it) else it }
    persistence.hosts = hosts
  }

  public fun updateThemeMode(mode: ThemeMode) {
    themeMode = mode
    persistence.themeMode = mode
  }

  public fun updateWakeOnLan(value: Boolean) {
    wakeOnLan = value
    persistence.wakeOnLan = value
  }

  public fun updateConfirmDestructive(value: Boolean) {
    confirmDestructive = value
    persistence.confirmDestructive = value
  }

  public fun updateRefreshInterval(value: String) {
    val normalized = Derive.normalizeRefreshInterval(value)
    refreshInterval = normalized
    persistence.refreshInterval = normalized
    pollWake.trySend(Unit)
  }

  /**
   * Pairs with the Mac a confirmed QR code named.
   *
   * Reuses the host if this phone already knows that address -- a rotated token is the usual reason
   * to scan again -- and adds it otherwise. The code is the Mac's, not one this phone invented: the
   * Mac already opened its pairing window for it, so the ordinary pairing tick claims the token on
   * its next pass.
   */
  public fun pairFromQr(link: PairLink) {
    demoMode = false
    val target = AgentClient.normalize(link.url)
    val existing = hosts.firstOrNull { AgentClient.normalize(it.url) == target }
    if (existing != null) {
      selectHost(existing.id)
    } else {
      addHost(link.url, lanBaseUrl = link.lanBaseUrl)
    }
    val name = link.name
    val lan = link.lanBaseUrl?.takeIf { it.isNotBlank() }
    // The old token stays until the new one arrives: a QR scanned while the
    // Mac is unreachable must not cost a pairing that was working.
    if (name.isNotBlank() || lan != null) {
      updateSelected {
        it.copy(
            alias = if (name.isNotBlank()) name else it.alias,
            lanBaseUrl = lan ?: it.lanBaseUrl,
        )
      }
    }
    qrPairPending = true
    if (name.isNotBlank()) hostAliasDraft = name
    if (lan != null) agentLanUrlDraft = AgentClient.normalize(lan).substringAfter("://")
    pairCode = formatPairCode(link.code.toInt())
    pairMillisLeft = PAIR_TTL_MS
    savePairCode()
    pairScanError = null
    go(Screen.Hosts)
    log("info", "pairing · from QR · ${name.ifBlank { target }}")
  }

  public fun regeneratePairCode() {
    // A new code is this phone's own again, not the Mac's from a QR.
    qrPairPending = false
    pairCode = formatPairCode(random.nextInt(PAIR_CODE_BOUND))
    pairMillisLeft = PAIR_TTL_MS
    savePairCode()
  }

  private fun savePairCode() {
    persistence.pairCode = pairCode
    persistence.pairCodeExpiresAt = System.currentTimeMillis() + pairMillisLeft
  }

  /** "Re-pair" on a paired Mac: show the ways to pair, and offer the code while it shows. */
  public fun startRepair() {
    repairing = true
    pairScanError = null
    if (pairMillisLeft <= 0) regeneratePairCode()
  }

  /** Backs out of re-pairing; the token held all along still works. */
  public fun cancelRepair() {
    repairing = false
    pairScanError = null
  }

  /**
   * What the in-app scanner read. A pairing QR asks before it pairs, exactly as one opened from the
   * camera app does; anything else says so on the pairing card rather than vanishing.
   */
  public fun onPairScanText(text: String) {
    pairScanNote = null
    val link = DeepLink.pairingScan(text)
    if (link == null) {
      pairScanError =
          "That QR code isn't a Vitruvian Remote pairing code. On your Mac, click Vitruvian " +
              "Remote in the menu bar, choose Pair with QR Code, and scan the code it shows."
      log("warn", "pairing · scanned a QR code that is not a pairing code")
      // A scan can start from the no-Mac screen; the reason lives on the pairing card.
      openPairing()
      return
    }
    pairScanError = null
    openDialog(DialogKind.PairFromQr(link))
  }

  /** A scan was asked for: clears the last attempt's message. */
  public fun onPairScanStarted() {
    pairScanError = null
    pairScanNote = null
  }

  /** The scanner is being downloaded; it opens by itself when ready. */
  public fun onPairScanPreparing() {
    pairScanNote = "Getting the QR scanner ready. It opens by itself in a moment."
    log("info", "pairing · downloading the QR scanner")
  }

  public fun onPairScanCancelled() {
    pairScanNote = null
  }

  /** This phone cannot get Google's scanner at all -- no Play Store, usually. */
  public fun onPairScanUnavailable() {
    pairScanNote = null
    pairScanError =
        "This phone can't download Google's QR scanner. Scan the Mac's code with your camera " +
            "app instead, or pair with a code below."
    log("warn", "pairing · the QR scanner is not available on this phone")
    openPairing()
  }

  /** The scanner could not run at all -- Play services missing or broken, usually. */
  public fun onPairScanFailed(reason: String) {
    pairScanNote = null
    pairScanError = "The QR scanner didn't open ($reason). You can pair with a code instead."
    log("warn", "pairing · scanner failed · $reason")
    openPairing()
  }

  /**
   * The setup left after pairing: the permissions the useful parts need. Shown on Settings until
   * each is granted or the person closes it, because a fresh install (or the one-time reinstall
   * onto a new signing key) starts with every one of them off and nothing else says so.
   */
  public var setupChecklistDismissed: Boolean by mutableStateOf(persistence.setupChecklistDismissed)
    private set

  public val setupChecklistVisible: Boolean
    get() =
        paired &&
            !setupChecklistDismissed &&
            (!notificationsGranted ||
                (bluetoothHidSupported && bluetoothHasAdapter && !bluetoothGranted) ||
                !bridgeEnabled)

  public fun dismissSetupChecklist() {
    setupChecklistDismissed = true
    persistence.setupChecklistDismissed = true
  }

  /** Asks for `BLUETOOTH_CONNECT`, which the keyboard and trackpad need. */
  public fun requestBluetoothPermission() {
    bluetoothCoordinator.requestPermission()
    syncBluetoothState()
  }

  public fun toggleModule(id: String) {
    val name = MockHost.gallery.firstOrNull { it.id == id }?.name ?: return
    val currentlyInstalled = effectiveInstalled
    moduleUnavailableReason(id)?.let { why ->
      if (id !in currentlyInstalled) {
        log("warn", "module · $name · $why")
        return
      }
    }
    if (!persistence.hasSavedInstalled) {
      installed.clear()
      installed.addAll(currentlyInstalled)
    }
    if (id in installed) {
      installed.remove(id)
      log("info", "module · $name removed")
    } else {
      installed.add(id)
      log("ok", "module · $name installed")
    }
    persistence.installed = installed.toList()
  }

  public fun openInstallGuide() {
    if (openExternalUrl(INSTALL_GUIDE_URL)) {
      log("info", "pairing · opened install guide (${AppInfo.setupGuideURL})")
    } else {
      log("warn", "pairing · could not open browser; showing ${AppInfo.setupGuideURL}")
    }
  }

  /**
   * Runs a macro on the Mac.
   *
   * This used to print `ok — done` unconditionally, which was a lie in the one case that matters:
   * when nothing ran. Now either the command's real output lands in the console, or the log says
   * the phone is not paired and nothing else happens.
   */
  public fun runMacro(macro: Macro) {
    stream(
        what = "macro · ${macro.label}",
        kind = execKind(macro.kind),
        command = macro.command,
        onLine = { stream, text -> emit(terminalLine(stream, text)) },
        onEnd = { result -> emit(exitLine(result)) },
        onError = { emitFailure("macro · ${macro.label}", it) },
    ) {
      emit(TerminalLine("$", macro.command, TerminalTone.Text))
    }
  }

  /** How a macro's kind reaches the contract's `kind` field. */
  private fun execKind(kind: MacroKind): ExecKind =
      when (kind) {
        MacroKind.Ssh -> ExecKind.Shell
        MacroKind.AppleScript -> ExecKind.AppleScript
        MacroKind.Shortcut -> ExecKind.Shortcut
      }

  public fun openMacroEditor() {
    editingMacroId = null
    macroDeleteArmedAtMs = null
    macroName = ""
    macroCommand = ""
    macroKind = MacroKind.Ssh
    macroConfirm = false
    macroEditorOpen = true
  }

  public fun editMacro(id: String) {
    val macro = userMacros.firstOrNull { it.id == id } ?: return
    editingMacroId = macro.id
    macroDeleteArmedAtMs = null
    macroName = macro.label
    macroCommand = macro.command
    macroKind = macro.kind
    macroConfirm = macro.confirm
    macroEditorOpen = true
  }

  public fun closeMacroEditor() {
    macroEditorOpen = false
    editingMacroId = null
    macroDeleteArmedAtMs = null
    macroName = ""
    macroCommand = ""
    macroKind = MacroKind.Ssh
    macroConfirm = false
  }

  public fun updateMacroName(value: String) {
    macroName = value
  }

  public fun updateMacroCommand(value: String) {
    macroCommand = value
  }

  public fun updateMacroKind(value: MacroKind) {
    macroKind = value
  }

  public fun updateMacroConfirm(value: Boolean) {
    macroConfirm = value
  }

  public fun saveMacro() {
    if (macroSaveBlocked) return
    val editId = editingMacroId
    val saved =
        Macro(
            id = editId ?: "u${System.currentTimeMillis()}",
            label = macroName.trim(),
            command = macroCommand.trim(),
            kind = macroKind,
            confirm = macroConfirm,
        )
    if (editId != null) {
      val idx = userMacros.indexOfFirst { it.id == editId }
      if (idx >= 0) userMacros[idx] = saved else userMacros.add(0, saved)
      log("ok", "macro · \"${saved.label}\" updated")
    } else {
      userMacros.add(0, saved)
      log("ok", "macro · \"${saved.label}\" saved")
    }
    persistence.userMacros = userMacros.toList()
    macroEditorOpen = false
    editingMacroId = null
    macroDeleteArmedAtMs = null
    macroName = ""
    macroCommand = ""
    macroConfirm = false
  }

  public fun tapDeleteEditingMacro(nowMs: Long = System.currentTimeMillis()) {
    val editId = editingMacroId ?: return
    bridgeNowMs = nowMs
    val result = Derive.tapReset(macroDeleteArmedAtMs, nowMs)
    macroDeleteArmedAtMs = result.nextArmedAtMs
    if (!result.shouldReset) return
    val removed = userMacros.firstOrNull { it.id == editId }
    userMacros.removeAll { it.id == editId }
    persistence.userMacros = userMacros.toList()
    if (removed != null) log("info", "macro · \"${removed.label}\" deleted")
    macroEditorOpen = false
    editingMacroId = null
    macroDeleteArmedAtMs = null
    macroName = ""
    macroCommand = ""
    macroConfirm = false
  }

  // --- controls ---------------------------------------------------------
  //
  // Each of these drives the real Mac when a Bluetooth host is connected, and
  // falls back to the mock when it is not. The local state still moves either
  // way: a keyboard is write-only, so the Mac never tells us its real volume
  // and the slider is our best guess rather than a reading. Worth remembering
  // before anyone treats these numbers as telemetry.

  public fun togglePlay() {
    if (!isDemoMode && paired && (agentMedia?.available == true || hid == null)) {
      mediaAction("play_pause")
      return
    }
    playing = !playing
    sendHid(HidAction.PlayPause)
  }

  public fun previousTrack() {
    if (!isDemoMode && paired && (agentMedia?.available == true || hid == null)) {
      mediaAction("prev")
      return
    }
    log("info", "media · previous")
    sendHid(HidAction.PreviousTrack)
  }

  public fun nextTrack() {
    if (!isDemoMode && paired && (agentMedia?.available == true || hid == null)) {
      mediaAction("next")
      return
    }
    log("info", "media · next")
    sendHid(HidAction.NextTrack)
  }

  /**
   * Volume up or down.
   *
   * The key press is the real mechanism and needs no pairing -- it is HID, like every other button
   * on this plate. What changed is where the NUMBER comes from: the local guess still moves so the
   * bar responds instantly, but once an agent is live the displayed percent is whatever `/v1/audio`
   * last said, and the guess is invisible. Two keys pressed on the Mac itself used to leave this
   * slider permanently wrong with no way to notice.
   */
  public fun nudgeVolume(delta: Int) {
    volume = (volume + delta).coerceIn(0, 100)
    if (!isDemoMode && paired && hid == null) {
      val base = agentAudio?.volumePercent ?: volume
      val target = (base + delta).coerceIn(0, 100)
      val client = actClient("audio")
      if (client != null) {
        scope.launch {
          runCatching { client.setAudio(volumePercent = target) }
              .onSuccess { agentAudio = it }
              .onFailure { e -> log("warn", "audio · ${e.message ?: "volume failed"}") }
        }
        return
      }
    }
    sendHid(if (delta >= 0) HidAction.VolumeUp else HidAction.VolumeDown)
  }

  public fun nudgeBrightness(delta: Int) {
    brightness = (brightness + delta).coerceIn(0, 100)
    sendHid(if (delta >= 0) HidAction.BrightnessUp else HidAction.BrightnessDown)
  }

  /**
   * Mission Control, Spaces and friends: the chords the Vitruvian Deck board already proves work.
   */
  public fun sendMacChord(action: HidAction) {
    if (resolvedInputTransport == ResolvedInputTransport.Agent && action is HidAction.Key) {
      val spec = Slice4Policy.macKeyForHidUsage(action.modifiers, action.usage)
      if (spec != null) {
        sendAgentKey(spec)
        log("info", "desktop · ${desktopLabel(action)} (agent)")
        return
      }
    }
    sendHid(action)
    log("info", "desktop · ${desktopLabel(action)}")
  }

  public fun updateInputTransportMode(mode: InputTransportMode) {
    inputTransportMode = mode
    persistence.inputTransportMode = mode
    inputFallbackError = ""
    log("info", "input · transport ${mode.label}")
  }

  private fun sendAgentPointerBatch(dx: Float, dy: Float, buttons: Int) {
    if (isDemoMode) {
      inputFallbackError = ""
      return
    }
    val client = actClient("input") ?: return
    agentPointerDx = Slice4Policy.clampPointerDelta(agentPointerDx + dx)
    agentPointerDy = Slice4Policy.clampPointerDelta(agentPointerDy + dy)
    agentPointerButtons = buttons
    if (agentPointerInFlight) return
    agentPointerInFlight = true
    scope.launch {
      try {
        while (agentPointerDx != 0f || agentPointerDy != 0f) {
          val sendDx = agentPointerDx
          val sendDy = agentPointerDy
          agentPointerDx = 0f
          agentPointerDy = 0f
          runCatching { client.inputPointer(dx = sendDx, dy = sendDy) }
              .onSuccess { inputFallbackError = "" }
              .onFailure { e ->
                inputFallbackError = failureText(e)
                agentPointerDx = 0f
                agentPointerDy = 0f
                log("warn", "input · $inputFallbackError")
                return@launch
              }
        }
      } finally {
        agentPointerInFlight = false
      }
    }
  }

  private fun sendAgentPointerAction(button: String, action: String) {
    if (isDemoMode) {
      inputFallbackError = ""
      return
    }
    val client = actClient("input") ?: return
    scope.launch {
      runCatching { client.inputPointer(button = button, action = action) }
          .onSuccess { inputFallbackError = "" }
          .onFailure { e ->
            inputFallbackError = failureText(e)
            log("warn", "input · $inputFallbackError")
          }
    }
  }

  private fun sendAgentScroll(scrollDy: Float) {
    if (isDemoMode) {
      inputFallbackError = ""
      return
    }
    val client = actClient("input") ?: return
    val clamped = Slice4Policy.clampScrollDelta(scrollDy)
    if (clamped == 0f) return
    scope.launch {
      runCatching { client.inputPointer(scrollDy = clamped) }
          .onSuccess { inputFallbackError = "" }
          .onFailure { e ->
            inputFallbackError = failureText(e)
            log("warn", "input · $inputFallbackError")
          }
    }
  }

  public fun sendAgentKey(spec: MacKeySpec) {
    if (isDemoMode) {
      inputFallbackError = ""
      return
    }
    val client = actClient("input") ?: return
    scope.launch {
      runCatching { client.inputKey(spec.key, spec.modifiers) }
          .onSuccess { inputFallbackError = "" }
          .onFailure { e ->
            inputFallbackError = failureText(e)
            log("warn", "input · $inputFallbackError")
          }
    }
  }

  /**
   * A readable name for the Console log.
   *
   * Matched on identity rather than switched on a label the UI passes in, so the log cannot drift
   * from what was actually sent.
   */
  private fun desktopLabel(action: HidAction): String =
      when (action) {
        HidAction.MissionControl -> "mission control"
        HidAction.AppExpose -> "app exposé"
        HidAction.ShowDesktop -> "show desktop"
        HidAction.Launchpad -> "launchpad"
        HidAction.SpaceLeft -> "space left"
        HidAction.SpaceRight -> "space right"
        HidAction.Spotlight -> "spotlight"
        HidAction.ScreenshotFull -> "screenshot"
        HidAction.ScreenshotRegion -> "screenshot · region"
        HidAction.ScreenshotUi -> "screenshot · capture ui"
        HidAction.CmdTab -> "switch app"
        HidAction.CycleWindows -> "cycle windows"
        HidAction.CloseWindow -> "close window"
        HidAction.MinimiseWindow -> "minimise"
        HidAction.HideApp -> "hide app"
        HidAction.Fullscreen -> "fullscreen"
        HidAction.ForceQuit -> "force quit"
        HidAction.DisplaySleepChord -> "sleep the display"
        HidAction.LockScreen -> "lock the screen"
        else -> "key"
      }

  private fun sendHid(action: HidAction) {
    val sender = hid ?: return
    if (!sender.send(action)) {
      // The press is the retry: ask the link to come back now rather than
      // waiting for the user to leave the app and return. The Remote screen
      // shows the link state above the trackpad, so this is not silent.
      sender.reconnect()
      log("warn", "bluetooth · not connected to $hostShortName · reconnecting")
    }
  }

  /**
   * Toggles display mirroring with Cmd+F1.
   *
   * Real, and free: it is a key press, so it works with no agent and no pairing. The switch stays
   * local because HID is write-only -- macOS never tells us which way the toggle landed, so what
   * the switch shows is what we asked for, and the log says exactly what was sent.
   */
  public fun toggleMirror() {
    mirror = !mirror
    sendHid(HidAction.MirrorDisplays)
    log("info", "display · sent ⌘F1")
  }

  /**
   * Relative movement, already a delta.
   *
   * The gesture layer reports deltas, so there is nothing to subtract here. Long moves are still
   * split across reports because one report carries only -127..127 per axis.
   */
  public fun movePointerBy(dx: Float, dy: Float, buttons: Int = HidCodes.MOUSE_BUTTON_NONE) {
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      val scaledX = dx * tuning.pointerGain
      val scaledY = dy * tuning.pointerGain
      if (scaledX != 0f || scaledY != 0f) {
        sendAgentPointerBatch(scaledX, scaledY, buttons)
      }
      return
    }
    var remainingX = (dx * tuning.pointerGain).roundToInt()
    var remainingY = (dy * tuning.pointerGain).roundToInt()
    if (remainingX == 0 && remainingY == 0) return
    val sender = hid ?: return
    while (remainingX != 0 || remainingY != 0) {
      val stepX = remainingX.coerceIn(-127, 127)
      val stepY = remainingY.coerceIn(-127, 127)
      sender.sendPointer(stepX, stepY, buttons)
      remainingX -= stepX
      remainingY -= stepY
    }
  }

  /** Scroll from a delta, accumulating sub-notch movement. */
  public fun scrollByDelta(dy: Float): Boolean {
    val delta = -dy / tuning.scrollDivisor + scrollRemainder
    val notches = delta.toInt()
    scrollRemainder = delta - notches
    if (notches == 0) return false
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      sendAgentScroll(notches.toFloat())
      return true
    }
    return hid?.sendPointer(dx = 0, dy = 0, wheel = notches) ?: false
  }

  /** True while a hold-to-drag is armed, so movement carries the button down. */
  private var dragging = false

  /**
   * Presses and HOLDS the left button.
   *
   * Not a click: the button stays down until [endDrag], so the moves in between are a drag on the
   * Mac rather than a pointer move. This is the one place a button is deliberately left pressed.
   */
  public fun beginDrag(): Boolean {
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      dragging = true
      sendAgentPointerAction(button = "left", action = "down")
      return true
    }
    val sender = hid ?: return false
    if (!sender.sendPointer(dx = 0, dy = 0, buttons = HidCodes.MOUSE_BUTTON_LEFT)) {
      log("warn", "bluetooth · no host connected")
      return false
    }
    dragging = true
    return true
  }

  /** Movement with the button still down. */
  public fun dragBy(dx: Float, dy: Float) {
    if (!dragging) return
    movePointerBy(dx, dy, HidCodes.MOUSE_BUTTON_LEFT)
  }

  /**
   * Lifts the button.
   *
   * Runs even if the drag never armed cleanly. A button left down on the Mac turns every later
   * pointer move into a selection, and nothing in the UI would ever lift it.
   */
  public fun endDrag() {
    if (!dragging) return
    dragging = false
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      sendAgentPointerAction(button = "left", action = "up")
      return
    }
    hid?.sendPointer(dx = 0, dy = 0, buttons = HidCodes.MOUSE_BUTTON_NONE)
  }

  /** Returns false when nothing was sent, so the caller can skip the haptic. */
  public fun click(): Boolean {
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      sendAgentPointerAction(button = "left", action = "click")
      return true
    }
    return tapButton(HidCodes.MOUSE_BUTTON_LEFT)
  }

  public fun rightClick(): Boolean {
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      sendAgentPointerAction(button = "right", action = "click")
      return true
    }
    return tapButton(HidCodes.MOUSE_BUTTON_RIGHT)
  }

  /** Scrolls the Mac. Positive scrolls up, matching the wheel axis. */
  public fun scroll(amount: Int) {
    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      sendAgentScroll(amount.toFloat())
      return
    }
    hid?.sendPointer(dx = 0, dy = 0, wheel = amount)
  }

  /**
   * Where the two-finger gesture last was, so scrolling is sent as a delta like pointer movement.
   */

  /**
   * Leftover sub-notch movement, so slow scrolling accumulates instead of rounding away to zero.
   */
  private var scrollRemainder = 0f

  /**
   * Press and release one mouse button in place.
   *
   * The release is mandatory: a button left down on the host makes the next pointer movement a
   * drag, and there is nothing in the UI that would ever lift it again.
   */
  private fun tapButton(button: Int): Boolean {
    val sender = hid ?: return false
    if (!sender.sendPointer(dx = 0, dy = 0, buttons = button)) {
      log("warn", "bluetooth · no host connected")
      return false
    }
    sender.sendPointer(dx = 0, dy = 0, buttons = HidCodes.MOUSE_BUTTON_NONE)
    return true
  }

  /** Called by the transport whenever the Bluetooth link changes. */
  public fun onHidLinkChanged(link: HidLinkState) {
    hidLink = link
    refreshBluetoothStatus()
  }

  private fun syncBluetoothState() {
    bluetoothHidSupported = bluetoothCoordinator.hidSupported
    bluetoothHasAdapter = bluetoothCoordinator.hasAdapter
    bluetoothGranted = bluetoothCoordinator.granted
    bluetoothAsked = bluetoothCoordinator.asked
    bluetoothShouldShowRationale = bluetoothCoordinator.shouldShowRationale
    bluetoothEnabled = bluetoothCoordinator.enabled
    bluetoothHasPairedComputer = bluetoothCoordinator.hasPairedComputer
  }

  /** Re-reads Bluetooth adapter/permission/bond status without prompting the user. */
  public fun refreshBluetoothStatus() {
    bluetoothCoordinator.refresh()
    syncBluetoothState()
  }

  /**
   * Refreshes Bluetooth status when the Remote screen becomes visible. Permission prompts are never
   * auto-launched here; only tapping the banner action requests permission.
   */
  public fun onRemoteScreenVisited() {
    bluetoothCoordinator.onRemoteScreenVisited()
    syncBluetoothState()
    if (!isDemoMode && paired) {
      scope.launch { refreshRemoteExtras() }
    }
  }

  private suspend fun refreshRemoteExtras() {
    if (agentUrl.isBlank() || !paired) return
    val client = hostClient()
    runCatching { client.audio() }.onSuccess { agentAudio = it }
    runCatching { client.media() }
        .onSuccess { media ->
          agentMedia = media
          if (selectedMediaPlayerId.isNotBlank() &&
              media.players.none { it.id == selectedMediaPlayerId }) {
            selectedMediaPlayerId = media.activePlayer
          }
        }
    runCatching { client.inhibit() }.onSuccess { agentInhibit = it }
    runCatching { client.pauseMusic() }.onSuccess { agentPauseMusic = it }
    runCatching { client.commands() }.onSuccess { agentCommands = it }
    runCatching { client.kdePeers() }.onSuccess { kdePeersState = it }
  }

  public fun refreshCommands() {
    if (isDemoMode) return
    val client = actClient("commands") ?: return
    scope.launch {
      runCatching { client.commands() }
          .onSuccess { agentCommands = it }
          .onFailure { e -> log("warn", "commands · ${failureText(e)}") }
    }
  }

  public fun runConfiguredCommand(id: String) {
    if (isDemoMode) {
      lastCommandResult =
          AgentCommandRunResult(
              id = id,
              name = id,
              exitCode = 0,
              stdout = "ok (demo)",
              stderr = "",
              timedOut = false,
              durationMs = 12,
          )
      log("ok", "command · ran $id (demo)")
      return
    }
    if (runningCommandId != null) return
    val client = actClient("commands") ?: return
    runningCommandId = id
    scope.launch {
      try {
        runCatching { client.runConfiguredCommand(id) }
            .onSuccess { res ->
              lastCommandResult = res
              log(
                  if (res.exitCode == 0) "ok" else "warn",
                  "command · ${res.name.ifBlank { res.id }} exited ${res.exitCode}",
              )
            }
            .onFailure { e -> log("warn", "command · ${failureText(e)}") }
      } finally {
        runningCommandId = null
      }
    }
  }

  public fun refreshSafRoots() {
    safRoots = saf?.roots() ?: emptyList()
  }

  public fun addSafFolder() {
    saf?.requestAddFolder()
  }

  public fun revokeSafFolder(rootId: String) {
    val port = saf ?: return
    if (port.revokeFolder(rootId)) {
      safRoots = port.roots()
      log("info", "phone bridge · revoked folder $rootId")
    }
  }

  public fun refreshKdePeers() {
    if (isDemoMode) return
    val client = actClient("kdeconnect") ?: return
    scope.launch {
      runCatching { client.kdePeers() }
          .onSuccess { kdePeersState = it }
          .onFailure { e -> log("warn", "kdeconnect · ${failureText(e)}") }
    }
  }

  public fun kdePairAction(deviceId: String, action: String) {
    if (isDemoMode || kdePairPendingId != null) return
    val client = actClient("kdeconnect") ?: return
    kdePairPendingId = deviceId
    scope.launch {
      try {
        runCatching { client.kdePair(deviceId, action) }
            .onSuccess {
              log("ok", "kdeconnect · $action $deviceId")
              runCatching { client.kdePeers() }.onSuccess { kdePeersState = it }
            }
            .onFailure { e -> log("warn", "kdeconnect · ${failureText(e)}") }
      } finally {
        kdePairPendingId = null
      }
    }
  }

  public fun selectMediaPlayer(playerId: String) {
    selectedMediaPlayerId = playerId
  }

  public fun mediaAction(action: String, positionMs: Long? = null) {
    if (isDemoMode) {
      when (action) {
        "play" -> playing = true
        "pause",
        "stop" -> playing = false
        "play_pause" -> playing = !playing
      }
      log("info", "media · $action")
      return
    }
    val targetPlayer = activeMediaPlayer?.id?.takeIf { it.isNotBlank() }
    val client = actClient("media") ?: return
    scope.launch {
      runCatching {
            client.mediaControl(action = action, player = targetPlayer, positionMs = positionMs)
          }
          .onSuccess { updated ->
            agentMedia = updated
            log("info", "media · $action")
          }
          .onFailure { e -> log("warn", "media · ${e.message ?: "failed"}") }
    }
  }

  public fun seekRelativeMedia(deltaMs: Long) {
    val player = activeMediaPlayer ?: return
    if (!player.canSeek) return
    val target = (player.positionMs + deltaMs).coerceIn(0L, player.durationMs.coerceAtLeast(0L))
    mediaAction(action = "seek", positionMs = target)
  }

  public fun seekMediaFraction(fraction: Float) {
    val player = activeMediaPlayer ?: return
    if (!player.canSeek || player.durationMs <= 0L) return
    val target = (fraction.coerceIn(0f, 1f) * player.durationMs).toLong()
    mediaAction(action = "seek", positionMs = target)
  }

  public fun toggleMacMute() {
    if (isDemoMode) {
      volume = if (volume == 0) 62 else 0
      return
    }
    val nextMuted = !(agentAudio?.muted ?: false)
    val client = actClient("audio") ?: return
    scope.launch {
      runCatching { client.setAudio(muted = nextMuted) }
          .onSuccess { updated ->
            agentAudio = updated
            log("info", if (updated.muted) "audio · muted" else "audio · unmuted")
          }
          .onFailure { e -> log("warn", "audio · ${e.message ?: "mute failed"}") }
    }
  }

  public fun updateAudioDevicePickerOpen(open: Boolean) {
    audioDevicePickerOpen = open
  }

  public fun selectAudioDevice(deviceId: String) {
    audioDevicePickerOpen = false
    if (isDemoMode) return
    val client = actClient("audio") ?: return
    scope.launch {
      runCatching { client.setAudioDevice(deviceId) }
          .onSuccess { updated ->
            agentAudio = updated
            val label = updated.devices.firstOrNull { it.isDefault }?.name ?: deviceId
            log("ok", "audio · output set to $label")
          }
          .onFailure { e -> log("warn", "audio · ${e.message ?: "device switch failed"}") }
    }
  }

  public fun toggleKeepAwake() {
    if (isDemoMode) {
      val next = !(agentInhibit?.active ?: false)
      agentInhibit =
          AgentInhibitState(
              active = next,
              reasons = if (next) listOf("vitruvian-remote") else emptyList(),
              expiresAt = null,
          )
      return
    }
    if (inhibitPending) return
    val client = actClient("keep awake") ?: return
    val next = !(agentInhibit?.active ?: false)
    inhibitPending = true
    scope.launch {
      try {
        runCatching {
              client.setInhibit(
                  enabled = next,
                  reason = "vitruvian-remote",
                  ttlSeconds = Slice3Policy.DEFAULT_INHIBIT_TTL_SECONDS,
              )
            }
            .onSuccess { updated ->
              agentInhibit = updated
              log(
                  "ok",
                  if (updated.active) "power · keeping $hostShortName awake"
                  else "power · normal sleep restored",
              )
            }
            .onFailure { e -> log("warn", "keep awake · ${e.message ?: "failed"}") }
      } finally {
        inhibitPending = false
      }
    }
  }

  public fun openPresenter() {
    presenterOpen = true
    if (!isDemoMode &&
        paired &&
        agentUrl.isNotBlank() &&
        presenterAutoInhibit &&
        agentInhibit?.active != true) {
      val client = hostClient()
      scope.launch {
        runCatching {
              client.setInhibit(
                  enabled = true,
                  reason = "presenter",
                  ttlSeconds = Slice3Policy.DEFAULT_INHIBIT_TTL_SECONDS,
              )
            }
            .onSuccess { agentInhibit = it }
      }
    }
  }

  public fun closePresenter() {
    presenterOpen = false
    presenterGyroEnabled = false
    presenterPointerVisible = false
    presenterPendingDx = 0f
    presenterPendingDy = 0f
    if (!isDemoMode && paired && agentUrl.isNotBlank()) {
      val client = hostClient()
      scope.launch {
        runCatching { client.presenter(action = "pointer_hide") }
        if (presenterAutoInhibit && agentInhibit?.reasons?.contains("presenter") == true) {
          runCatching { client.setInhibit(enabled = false, reason = "presenter") }
              .onSuccess { agentInhibit = it }
        }
      }
    }
  }

  public fun togglePresenterGyro() {
    presenterGyroEnabled = !presenterGyroEnabled
  }

  public fun nudgePresenterSensitivity(delta: Float) {
    presenterSensitivity = (presenterSensitivity + delta).coerceIn(0.4f, 2.5f)
  }

  public fun togglePresenterAutoInhibit() {
    presenterAutoInhibit = !presenterAutoInhibit
  }

  public fun presenterAction(action: String) {
    if (isDemoMode) {
      if (action == "pointer_hide") presenterPointerVisible = false
      log("info", "presenter · $action")
      return
    }
    val client = actClient("presenter") ?: return
    scope.launch {
      runCatching { client.presenter(action = action) }
          .onSuccess { st ->
            presenterPointerVisible = st.pointerVisible
            presenterPointerX = st.x
            presenterPointerY = st.y
            if (action != "pointer_move") {
              log("info", "presenter · $action")
            }
          }
          .onFailure { e -> log("warn", "presenter · ${e.message ?: "failed"}") }
    }
  }

  public fun presenterMoveBy(dx: Float, dy: Float) {
    if (!dx.isFinite() || !dy.isFinite() || (dx == 0f && dy == 0f)) return
    presenterPointerVisible = true
    presenterPointerX = (presenterPointerX + dx).coerceIn(0f, 1f)
    presenterPointerY = (presenterPointerY + dy).coerceIn(0f, 1f)
    if (isDemoMode || !paired || agentUrl.isBlank()) return
    val client = hostClient()
    presenterPendingDx += dx
    presenterPendingDy += dy
    if (presenterMoveInFlight) return
    presenterMoveInFlight = true
    scope.launch {
      try {
        while (presenterPendingDx != 0f || presenterPendingDy != 0f) {
          val sendDx = presenterPendingDx
          val sendDy = presenterPendingDy
          presenterPendingDx = 0f
          presenterPendingDy = 0f
          runCatching { client.presenter(action = "pointer_move", dx = sendDx, dy = sendDy) }
              .onSuccess { st ->
                presenterPointerVisible = st.pointerVisible
                presenterPointerX = st.x
                presenterPointerY = st.y
              }
        }
      } finally {
        presenterMoveInFlight = false
      }
    }
  }

  public fun togglePauseOnCall() {
    if (isDemoMode) {
      val next = !(agentPauseMusic?.enabled ?: false)
      agentPauseMusic =
          AgentPauseMusicState(
              enabled = next,
              resumeAfterCall = true,
              pausedByCall = false,
              pausedPlayers = emptyList(),
              lastCallState = "",
          )
      return
    }
    if (pauseMusicPending) return
    val client = actClient("pause on call") ?: return
    val next = !(agentPauseMusic?.enabled ?: false)
    pauseMusicPending = true
    scope.launch {
      try {
        runCatching { client.setPauseMusic(enabled = next) }
            .onSuccess { updated ->
              agentPauseMusic = updated
              log(
                  "ok",
                  if (updated.enabled) "media · pause Mac music on call enabled"
                  else "media · pause Mac music on call disabled",
              )
            }
            .onFailure { e -> log("warn", "pause on call · ${e.message ?: "failed"}") }
      } finally {
        pauseMusicPending = false
      }
    }
  }

  /** Dispatches the action button of the Remote screen's Bluetooth readiness banner. */
  public fun performBluetoothBannerAction(action: Derive.BluetoothBannerAction) {
    bluetoothCoordinator.performBannerAction(action)
    syncBluetoothState()
  }

  public fun openBluetoothAppSettings() {
    bluetoothCoordinator.openAppSettings()
  }

  public fun requestEnableBluetooth() {
    bluetoothCoordinator.requestEnableBluetooth()
  }

  public fun openSystemBluetoothSettings() {
    bluetoothCoordinator.openBluetoothSettings()
  }

  /** The Reconnect button above the trackpad. */
  public fun reconnectHid() {
    hid?.reconnect()
    log("info", "bluetooth · reconnecting to $hostShortName")
  }

  public fun toggleKeyboard() {
    keyboardOpen = !keyboardOpen
  }

  public fun toggleTuning() {
    tuningOpen = !tuningOpen
  }

  /** Nudge by whole steps so the value always lands on the grid the bounds are defined on. */
  public fun nudgePointerSpeed(steps: Int) {
    updateTuning(
        tuning.copy(
            pointerPercent =
                TrackpadTuning.clampPercent(
                    tuning.pointerPercent + steps * TrackpadTuning.PERCENT_STEP)))
  }

  public fun nudgeScrollSpeed(steps: Int) {
    updateTuning(
        tuning.copy(
            scrollPercent =
                TrackpadTuning.clampPercent(
                    tuning.scrollPercent + steps * TrackpadTuning.PERCENT_STEP)))
  }

  public fun nudgeDragHold(steps: Int) {
    updateTuning(
        tuning.copy(
            dragHoldMillis =
                TrackpadTuning.clampDragHold(
                    tuning.dragHoldMillis + steps * TrackpadTuning.DRAG_HOLD_STEP_MILLIS)))
  }

  /** Back to the shipped values, for when tuning has gone somewhere unusable. */
  public fun resetTuning() {
    updateTuning(TrackpadTuning())
    log("info", "trackpad · feel reset to defaults")
  }

  private fun updateTuning(next: TrackpadTuning) {
    if (next == tuning) return
    tuning = next
    persistence.trackpadTuning = next
  }

  public fun updateAgentUrlDraft(value: String) {
    agentUrlDraft = value
  }

  public fun updateAgentLanUrlDraft(value: String) {
    agentLanUrlDraft = value
  }

  /**
   * Names the selected Mac, or clears the name.
   *
   * Applied on a button for the same reason the URL is: every keystroke would otherwise rename the
   * machine in the top bar, the rail and three screen headers at once.
   */
  public fun saveHostAlias() {
    val next = hostAliasDraft.trim()
    if (next == selectedHost?.alias.orEmpty()) return
    updateSelected { it.copy(alias = next) }
    log("info", if (next.isBlank()) "host · name cleared" else "host · now called \"$next\"")
  }

  /**
   * Points the app at an agent, or at none.
   *
   * Applied on a button rather than per keystroke: a URL typed one character at a time is a dozen
   * unreachable hosts in a row, and each would have logged a warning.
   */
  /** Whether two typed or saved agent addresses name the same agent, scheme and port defaulted. */
  private fun sameAgentAddress(a: String, b: String): Boolean =
      if (a.isBlank() || b.isBlank()) a.isBlank() == b.isBlank()
      else AgentClient.normalize(a) == AgentClient.normalize(b)

  public fun applyAgentUrl() {
    val rawPrimary = agentUrlDraft.trim()
    val rawLan = agentLanUrlDraft.trim()
    val next = rawPrimary.ifBlank { rawLan }
    val nextLan = if (rawPrimary.isBlank()) "" else rawLan
    // Nothing saved yet: Connect on an empty list is how the first Mac is
    // added, so it means the same thing as the Add row.
    if (selectedHost == null) {
      if (next.isNotBlank()) addHost(next, lanBaseUrl = nextLan.ifBlank { null })
      return
    }
    // A new primary address is a different machine until proven otherwise: the token
    // paired with the old one would only ever come back 403. Compared normalized: the
    // field shows "100.64.0.13:7411" while a QR-paired host is saved as
    // "http://100.64.0.13:7411", and tapping Connect on that unchanged field must not
    // throw away the pairing the scan just made.
    val current = selectedHost?.url.orEmpty()
    val changed = sameAgentAddress(next, current).not()
    updateSelected {
      it.copy(
          url = if (changed) next else it.url,
          lanBaseUrl = nextLan.ifBlank { null },
          token = if (changed) "" else it.token,
      )
    }
    agentUrlDraft = if (next.isNotBlank()) AgentClient.normalize(next).substringAfter("://") else ""
    agentLanUrlDraft =
        if (nextLan.isNotBlank()) AgentClient.normalize(nextLan).substringAfter("://") else ""
    if (changed) regeneratePairCode()
    demoMode = false
    hostResponded = false
    if (next.isNotBlank()) {
      connection = Connection.Connected
      metricsSource = MetricsSource.Unreachable
    }
    resetHostSnapshots()
    if (next.isBlank()) {
      connection = if (hosts.isEmpty()) Connection.Unpaired else Connection.Connected
      log("info", "Mac helper · none configured")
    } else {
      log("info", "Mac helper · ${AgentClient.normalize(next)}")
    }
  }

  /**
   * Everything derived from a host, dropped.
   *
   * Called whenever the app starts pointing somewhere else. The tag goes back to asking rather than
   * live, because not a single byte has come back from the new address yet.
   */
  private fun resetHostSnapshots() {
    // A refusal belongs to the Mac that made it.
    pairRejected = false
    hostResponded = false
    agentMetrics = null
    lastSampleAt = ""
    agentHost = null
    agentNotify = null
    agentError = ""
    agentProcesses = null
    agentVms = null
    agentOllama = null
    agentOmlx = null
    agentTools = null
    agentAntigravity = null
    promqlResult = null
    prometheusConfigured = null
    agentContainers = null
    agentK8s = null
    agentSessions = null
    agentAudio = null
    gpuWatts = null
    aneWatts = null
    powerQueryReason = ""
    agentClaudeSessions = null
    agentPrs = null
    claudeEnabled = false
    claudeEnabledPending = null
    claudeEnabledError = ""
    claudeWaitSeconds = 0
    claudeApprovalsSupported = null
    claudeApprovalsError = ""
    claudeDecided.clear()
    claudeQuestions = emptyList()
    claudeQuestionErrors = emptyMap()
    claudeAnswering = emptySet()
    agentAntigravitySessions = null
    antigravitySessionsSupported = null
    selectedAntigravityId = null
    agentArgo = null
    agentVitruvianSpeaker = null
    mirrorState = Derive.MirrorState()
    agentSpeakerVolume = null
    vitruvianSpeakerNotice = null
    vitruvianSpeakerErrors = emptyMap()
    vitruvianSpeakerMirrorPermissionBlocked = false
    vitruvianSpeakerResetArmedAtMs = null
    vitruvianSpeakerSignInPendingSinceMs = null
    vitruvianSpeakerChatGrantPendingSinceMs = null
    agentTv = null
    agentHubStatus = null
    hubSessionUrl = null
    hubActiveOrigin = null
    hubLoading = false
    hubError = null
    hubSessionAuthError = false
    hubLastAutoRenewAtMs = null
    tvCastDraft = ""
    tvBusyAction = null
    tvLastFeedback = ""
    tvLastFeedbackTone = TerminalTone.Dim
    tvReconnectCount = 0
    sawUnreachable = false
    // Everything due immediately: the new host's PRs, sessions and speaker are
    // a different machine's, and waiting a cadence to find that out would show
    // the old Mac's for that long.
    lastFetched.clear()
    if (agentUrl.isNotBlank()) {
      // The demo lines were seeded for a phone with no Mac. Now there is one.
      terminal.clear()
      agentTranscript.clear()
      logs.clear()
    }
    // Unreachable until proven otherwise: the tag must not say "live" before a
    // single byte has come back from THIS host.
    metricsSource = if (agentUrl.isBlank()) MetricsSource.Simulated else MetricsSource.Unreachable
  }

  /**
   * Forget the agent, and the token with it.
   *
   * Leaving the token behind would be the worst of both: a phone with no host, holding a key that
   * still opens it. The next pairing issues a fresh one anyway.
   */
  public fun forgetAgent() {
    val current = selectedHost ?: return
    forgetHost(current.id)
  }

  public fun requestForgetAgent() {
    val current = selectedHost ?: return
    val displayName = current.alias.ifBlank { current.url.ifBlank { "this Mac" } }
    dialog = DialogKind.ForgetHost(id = current.id, name = displayName)
  }

  /** Whether the selected Mac has dropped out since it was last live, so "back" means something. */
  private var sawUnreachable = false

  /**
   * One pass of the poll: whatever on screen is due, and nothing else.
   *
   * Metrics are the connection's heartbeat. Failure freezes the numbers where they are and says so;
   * it does NOT resume the simulated walk, because motion over a stale reading is the most
   * misleading thing a dashboard can do. The rest is asked for only while the Mac is answering: a
   * pass that finds it unreachable leaves them due, so they come back with it.
   */
  private suspend fun pollAgent(nowMs: Long) {
    val client = hostClient()
    val view = pollView
    val due = Derive.pollDue(view, refreshMillis, nowMs, lastFetched, lastVisible)
    if (Derive.PollSource.Metrics in due) {
      lastFetched[Derive.PollSource.Metrics] = nowMs
      val result = runCatching {
        // Host identity changes rarely; refresh it now and then so a renamed
        // machine or an upgraded agent shows up without a restart.
        if (agentHost == null || Derive.PollSource.Host in due) {
          lastFetched[Derive.PollSource.Host] = nowMs
          val h = client.host()
          agentHost = h
          if (h.macAddress.isNotBlank() && h.macAddress != agentMac) {
            updateSelected { entry -> entry.copy(mac = h.macAddress) }
          }
        }
        client.metrics()
      }
      result
          .onSuccess { m -> applyPollSuccess(host = null, metrics = m) }
          .onFailure { e ->
            val message = e.message ?: e::class.simpleName ?: "error"
            applyPollFailure(message = message, allowWake = true)
          }
    }
    if (metricsSource == MetricsSource.Live) {
      val extras =
          (due - Derive.PollSource.Metrics - Derive.PollSource.Host) +
              (if (agentTools == null && Derive.PollSource.Tools !in lastFetched) {
                setOf(Derive.PollSource.Tools)
              } else {
                emptySet()
              }) +
              (if (agentHubStatus == null && Derive.PollSource.Hub !in lastFetched) {
                setOf(Derive.PollSource.Hub)
              } else {
                emptySet()
              })
      pollExtras(client, extras, nowMs)
      // Only once they have actually been asked for: a module opened while
      // the Mac is not answering is still "just opened" when it comes back.
      lastVisible = Derive.pollCadences(view, refreshMillis)
    }
  }

  /** Applies a successful metrics/host poll response to state. */
  public fun applyPollSuccess(host: AgentHost? = null, metrics: AgentMetrics) {
    if (host != null) {
      agentHost = host
      if (host.macAddress.isNotBlank() && host.macAddress != agentMac) {
        updateSelected { entry -> entry.copy(mac = host.macAddress) }
      }
    }
    val prevSource = metricsSource
    val transition = Derive.afterPoll(hosts.isNotEmpty(), demoMode, pollSucceeded = true)
    applyAgentMetrics(metrics)
    hostResponded = true
    connection =
        if (transition == Derive.PollOutcome.Unpaired) Connection.Unpaired else Connection.Connected
    if (prevSource != MetricsSource.Live) {
      log("ok", "Mac helper · live from ${agentHost?.hostname ?: "host"}")
      // Only on the transition, and only when something was there to
      // come back FROM: a first successful poll after launch is not a
      // recovery and does not deserve a notification.
      if (prevSource == MetricsSource.Unreachable && sawUnreachable) {
        post("host", "$hostShortName is back", "the Mac helper is answering again", Screen.Home)
      }
      sawUnreachable = false
    }
    metricsSource = MetricsSource.Live
    agentError = ""
  }

  /** Transitions state when a poll fails to reach the selected Mac. */
  public fun applyPollFailure(message: String, allowWake: Boolean = false) {
    val transition = Derive.afterPoll(hosts.isNotEmpty(), demoMode, pollSucceeded = false)
    if (metricsSource == MetricsSource.Live) {
      log("warn", "Mac helper · unreachable: $message")
      // The switch used to change only a dialog's wording. Now it does
      // what it says: one magic packet the moment a live Mac stops
      // answering, not one per tick -- a Mac that is off for the night
      // does not need a packet every second.
      if (allowWake && wakeOnLan && agentMac.isNotBlank()) {
        log("info", "power · Wake-on-LAN sent, the Mac stopped answering")
        scope.launch { wakeHost() }
      }
      sawUnreachable = true
      post("host", "$hostShortName is unreachable", message, Screen.Hosts)
    }
    connection =
        when (transition) {
          Derive.PollOutcome.Offline -> Connection.Offline
          Derive.PollOutcome.Unpaired -> Connection.Unpaired
          else -> Connection.Connected
        }
    metricsSource = MetricsSource.Unreachable
    agentError = message
  }

  /**
   * Records cached per-endpoint readings from a live poll pass (shared with offline-state tests).
   */
  public fun applyEndpointReadings(
      processes: List<AgentProcess>? = agentProcesses,
      vms: AgentList<AgentVm>? = agentVms,
      containers: AgentList<AgentContainer>? = agentContainers,
      k8s: AgentList<AgentNode>? = agentK8s,
      claudeSessions: List<AgentClaudeSession>? = agentClaudeSessions,
      sessions: AgentSessions? = agentSessions,
      prs: AgentList<AgentPr>? = agentPrs,
      argo: AgentList<AgentArgoApp>? = agentArgo,
      ollama: AgentOllama? = agentOllama,
      omlx: AgentOmlx? = agentOmlx,
      antigravity: AgentAntigravity? = agentAntigravity,
      vitruvianSpeaker: AgentVitruvianSpeaker? = agentVitruvianSpeaker,
      audio: AgentAudio? = agentAudio,
      tools: AgentTools? = agentTools,
      gpuPowerWatts: Double? = gpuWatts,
      anePowerWatts: Double? = aneWatts,
  ) {
    agentProcesses = processes
    agentVms = vms
    agentContainers = containers
    agentK8s = k8s
    agentClaudeSessions = claudeSessions
    agentSessions = sessions
    agentPrs = prs
    agentArgo = argo
    agentOllama = ollama
    agentOmlx = omlx
    agentAntigravity = antigravity
    if (vitruvianSpeaker != null) applyAgentVitruvianSpeaker(vitruvianSpeaker)
    agentAudio = audio
    agentTools = tools
    gpuWatts = gpuPowerWatts
    aneWatts = anePowerWatts
  }

  private fun applyAgentMetrics(m: AgentMetrics) {
    agentMetrics = m
    lastSampleAt =
        m.sampledAt.takeIf { Format.relativeTime(it, System.currentTimeMillis()).isNotBlank() }
            ?: java.time.Instant.now().toString()
    if (m.cpuReady) {
      cpu.removeAt(0)
      cpu.add(m.cpuBusyPercent.roundToInt().coerceIn(0, 100))
    }
    // The chart is scaled 0..100 and labelled Mb/s; both directions summed.
    val mbps = ((m.rxBytesPerSec + m.txBytesPerSec) * 8 / 1_000_000).roundToInt()
    net.removeAt(0)
    net.add(mbps.coerceIn(0, NET_MAX))
    powerDraw = m.drawWatts.roundToInt()
  }

  /**
   * The rest of the read surface: only the [due] sources, which [Derive.pollDue] limits to what is
   * on screen.
   *
   * Each is caught on its own: one endpoint failing must not blank the others, and it certainly
   * must not knock the whole app back to "unreachable" when `/v1/metrics` answered perfectly well.
   * A source counts as asked for when it is asked, not when it answers, so a failing endpoint is
   * retried at its cadence rather than on every wake.
   */
  private suspend fun pollExtras(
      client: AgentClient,
      due: Set<Derive.PollSource>,
      nowMs: Long,
  ) {
    for (source in Derive.PollSource.values()) {
      if (source !in due) continue
      // Not while a change is in flight: the read would race it and flash the old level.
      if (source == Derive.PollSource.SpeakerVolume && speakerVolumeBusy) continue
      lastFetched[source] = nowMs
      when (source) {
        Derive.PollSource.Metrics,
        Derive.PollSource.Host -> Unit
        Derive.PollSource.Processes ->
            runCatching { client.processes() }.onSuccess { agentProcesses = it }
        Derive.PollSource.Audio -> {
          runCatching { client.audio() }.onSuccess { agentAudio = it }
          runCatching { client.media() }
              .onSuccess { media ->
                agentMedia = media
                if (selectedMediaPlayerId.isNotBlank() &&
                    media.players.none { it.id == selectedMediaPlayerId }) {
                  selectedMediaPlayerId = media.activePlayer
                }
              }
          runCatching { client.inhibit() }.onSuccess { agentInhibit = it }
          runCatching { client.pauseMusic() }.onSuccess { agentPauseMusic = it }
        }
        Derive.PollSource.ClaudeSessions ->
            runCatching { client.claudeSessions() }.onSuccess { agentClaudeSessions = it }
        Derive.PollSource.Sessions ->
            runCatching { client.sessions() }.onSuccess { agentSessions = it }
        Derive.PollSource.AntigravitySessions -> pollAntigravitySessions(client)
        Derive.PollSource.Antigravity ->
            runCatching { client.antigravity() }.onSuccess { agentAntigravity = it }
        // GitHub is somebody else's rate limit; Derive keeps this to a minute.
        Derive.PollSource.Prs -> runCatching { client.prs() }.onSuccess { agentPrs = it }
        Derive.PollSource.Argo -> runCatching { client.argocd() }.onSuccess { agentArgo = it }
        Derive.PollSource.K8s -> runCatching { client.k8s() }.onSuccess { agentK8s = it }
        Derive.PollSource.Vms -> runCatching { client.vms() }.onSuccess { agentVms = it }
        Derive.PollSource.Containers ->
            runCatching { client.containers() }.onSuccess { agentContainers = it }
        Derive.PollSource.Ollama -> runCatching { client.ollama() }.onSuccess { agentOllama = it }
        Derive.PollSource.Omlx -> runCatching { client.omlx() }.onSuccess { agentOmlx = it }
        Derive.PollSource.VitruvianSpeaker ->
            runCatching { client.vitruvianSpeaker() }.onSuccess { applyAgentVitruvianSpeaker(it) }
        Derive.PollSource.SpeakerVolume ->
            runCatching { client.vitruvianSpeakerVolume() }.onSuccess { agentSpeakerVolume = it }
        Derive.PollSource.Tv -> runCatching { client.tv() }.onSuccess { agentTv = it }
        Derive.PollSource.Hub ->
            runCatching { client.hubStatus() }.onSuccess { agentHubStatus = it }
        Derive.PollSource.Tools -> runCatching { client.tools() }.onSuccess { agentTools = it }
        // Flags on the Mac, so this changes only when the agent is restarted.
        Derive.PollSource.Notify ->
            runCatching { client.notifyStatus() }.onSuccess { agentNotify = it }
        Derive.PollSource.Power -> pollPower(client)
      }
    }
  }

  /**
   * GPU and Neural Engine power, in watts, if anything is exporting them.
   *
   * These two metrics come from `tools/ops/macos-power-agent`, which runs `powermetrics` as root
   * and exports to Prometheus. Without that there is no way to read them at all -- which is why the
   * failure path here sets a reason the plates print, rather than leaving a stale number in place.
   */
  private suspend fun pollPower(client: AgentClient) {
    val gpuResult = runCatching { client.promql("mac_gpu_power_watts") }.getOrNull()
    if (gpuResult == null) {
      powerQueryReason = POWER_UNAVAILABLE
      gpuWatts = null
      aneWatts = null
      return
    }
    prometheusConfigured =
        gpuResult.available || !gpuResult.reason.contains("not configured", ignoreCase = true)
    if (!gpuResult.available) {
      powerQueryReason = gpuResult.reason.ifBlank { POWER_UNAVAILABLE }
      gpuWatts = null
      aneWatts = null
      return
    }
    // Every Mac's power agent writes to the same Prometheus, so pick this Mac's series by name.
    // Taking the first one showed whichever Mac sorted first.
    val host = agentHost?.hostname.orEmpty()
    val gpu = gpuResult.valueForHost(host)
    powerQueryReason =
        when {
          gpu != null -> ""
          gpuResult.seriesCount == 0 -> "no series for mac_gpu_power_watts"
          else -> "no power series for ${host.ifBlank { "this Mac" }}"
        }
    gpuWatts = gpu
    aneWatts = runCatching { client.promql("mac_ane_power_watts") }.getOrNull()?.valueForHost(host)
  }

  public fun updateTyped(value: String) {
    typed = value
  }

  /**
   * Types the buffer on the Mac, one keystroke at a time.
   *
   * There is no "send a string" in HID -- a keyboard sends one key at a time and the host assembles
   * text -- so this walks the characters, and [HidCodes.keyFor] turns each into a press.
   *
   * Characters this layout cannot type are reported rather than dropped in silence. The alternative
   * is the Mac receiving a shorter string than the user typed with nothing to explain why, which
   * looks like data loss.
   */
  public fun sendTyped() {
    val text = typed
    typed = ""
    if (text.isEmpty()) return

    if (resolvedInputTransport == ResolvedInputTransport.Agent) {
      val validated = Slice4Policy.validateInputText(text)
      if (validated == null) {
        log("warn", "keys · empty input")
        return
      }
      if (isDemoMode) {
        log("ok", "keys · typed ${validated.length} Unicode characters (demo)")
        return
      }
      val client = actClient("input") ?: return
      scope.launch {
        runCatching { client.inputText(validated) }
            .onSuccess {
              inputFallbackError = ""
              log("ok", "keys · typed ${validated.length} characters via Mac Agent")
            }
            .onFailure { e ->
              inputFallbackError = failureText(e)
              log("warn", "keys · $inputFallbackError")
            }
      }
      return
    }

    val sender = hid
    if (sender == null) {
      log("warn", "bluetooth · no host connected")
      return
    }

    val keys = mutableListOf<HidAction.Key>()
    val skipped = StringBuilder()
    for (char in text) {
      val key = HidCodes.keyFor(char)
      if (key == null) skipped.append(char) else keys.add(key)
    }

    // One sequence, not a loop of sends: the transport has to hold each key
    // down and lift it again before the next, or repeated letters vanish.
    if (!sender.sendSequence(keys)) {
      log("warn", "bluetooth · no host connected")
      return
    }

    log("ok", "keys · typed ${keys.size} character${if (keys.size == 1) "" else "s"}")
    if (skipped.isNotEmpty()) {
      // Named explicitly: "3 characters could not be typed" is useless when
      // you are trying to work out which ones.
      log("warn", "keys · not on this layout: $skipped")
    }
  }

  public fun updatePrompt(value: String) {
    prompt = value
  }

  /**
   * Relays the prompt to `claude -p` on the Mac and lands the user on that transcript.
   *
   * The "thinking…" line is a placeholder that gets REPLACED by the answer rather than followed by
   * it: leaving it above the reply would make a finished exchange look like one still in flight.
   * 180 seconds because that is the contract's ceiling for this kind, and a one-minute cut-off
   * turns most real answers into a timeout.
   */
  public fun sendPrompt() {
    val text = prompt.trim()
    if (text.isEmpty()) return
    // Held by identity, not by index. The answer's lines are appended as they
    // arrive, so by the time the placeholder is removed everything after it has
    // shifted -- and an index would then delete a line of the reply.
    val placeholder = TerminalLine(" ", "thinking…", TerminalTone.Dim)
    var first = true
    stream(
        what = "claude code · prompt",
        kind = ExecKind.Claude,
        command = text,
        timeoutSeconds = CLAUDE_TIMEOUT_S,
        onLine = { _, line ->
          // The placeholder is swapped for the FIRST line rather than left
          // above the answer: "thinking…" sitting over a finished reply reads
          // as a turn still in flight.
          if (first) {
            first = false
            agentTranscript.remove(placeholder)
          }
          agentTranscript.add(TerminalLine(" ", line, TerminalTone.Dim))
        },
        onEnd = { result ->
          agentTranscript.remove(placeholder)
          if (result.cancelled) {
            agentTranscript.add(TerminalLine(" ", "stopped", TerminalTone.Warn))
          } else if (result.exitCode != 0) {
            agentTranscript.add(
                TerminalLine(" ", "claude exited ${result.exitCode}", TerminalTone.Err))
          }
        },
        onError = {
          agentTranscript.remove(placeholder)
          agentTranscript.add(TerminalLine(" ", failureText(it), TerminalTone.Err))
          actFailed("claude code · prompt", it)
        },
    ) {
      // Only once the prompt is genuinely on its way. Adding the question and
      // a "thinking…" line for a prompt that was refused -- not paired, or
      // something else already running -- would leave the transcript waiting
      // for an answer that nothing is coming back with.
      agentTranscript.add(TerminalLine("›", text, TerminalTone.Text))
      agentTranscript.add(placeholder)
      prompt = ""
      openModule("claude")
      log("info", "claude code · prompt relayed")
    }
  }

  /** Picks the session a supplemental instruction goes to; tapping the selected one clears it. */
  public fun selectSession(id: String) {
    selectedSessionId = if (selectedSessionId == id) null else id
  }

  /**
   * Send, on the Claude module.
   *
   * With a session selected this RESUMES that conversation -- `claude --resume <id>` on the Mac --
   * rather than starting a fresh one, which is the whole point of the sessions list. With none
   * selected it falls back to [sendPrompt], and the transcript says which of the two happened.
   *
   * `/v1/claude/resume` is not a streaming endpoint, so there is nothing to show while it runs: the
   * "running…" line is a placeholder that the reply replaces, exactly as `thinking…` is above.
   */
  public fun sendModulePrompt() {
    val session = selectedSession
    if (session == null) {
      sendPrompt()
      return
    }
    val text = prompt.trim()
    if (text.isEmpty()) return
    val client = actClient("claude code · resume") ?: return
    if (commandRunning) {
      log("warn", "claude code · resume · \"$runningLabel\" is still running · stop it first")
      return
    }
    val placeholder = TerminalLine(" ", "running…", TerminalTone.Dim)
    agentTranscript.add(TerminalLine("›", text, TerminalTone.Text))
    agentTranscript.add(placeholder)
    prompt = ""
    openModule("claude")
    log("info", "claude code · resumed ${sessionName(session)}")
    commandRunning = true
    runningLabel = "resume ${sessionName(session)}"
    scope.launch {
      runCatching { client.claudeResume(session.sessionId, text) }
          .onSuccess { result ->
            agentTranscript.remove(placeholder)
            val body = (result.stdout + result.stderr).trim()
            if (body.isEmpty()) {
              agentTranscript.add(TerminalLine(" ", "claude printed nothing", TerminalTone.Dim))
            } else {
              body.lineSequence().forEach {
                agentTranscript.add(TerminalLine(" ", it, TerminalTone.Dim))
              }
            }
            if (result.exitCode != 0) {
              agentTranscript.add(
                  TerminalLine(" ", "claude exited ${result.exitCode}", TerminalTone.Err))
            }
          }
          .onFailure {
            agentTranscript.remove(placeholder)
            agentTranscript.add(TerminalLine(" ", failureText(it), TerminalTone.Err))
            actFailed("claude code · resume", it)
          }
      commandRunning = false
      runningLabel = ""
    }
  }

  // --- pull requests ----------------------------------------------------

  /**
   * One `gh` action on one pull request.
   *
   * gh's own stdout is logged rather than a "done": `gh pr merge` on a blocked PR exits non-zero
   * with a sentence explaining why, and that sentence is the only useful thing on the screen.
   */
  public fun prAction(pr: AgentPr, action: String) {
    val what = "pr · ${pr.repo}#${pr.number} · ${action.replace('_', ' ')}"
    val client = actClient(what) ?: return
    log("info", "$what · sent")
    scope.launch {
      runCatching { client.prAction(pr.repo, pr.number, action) }
          .onSuccess { result ->
            val output =
                Format.clip(
                    result.output.lineSequence().firstOrNull { it.isNotBlank() }
                        ?: (if (result.ok) "gh printed nothing" else "gh failed and said nothing"))
            log(if (result.ok) "ok" else "warn", "$what · $output")
            // The list is a minute stale by contract; after acting on it that
            // is a minute of showing the state the action just changed.
            refreshPrs()
          }
          .onFailure { actFailed(what, it) }
    }
  }

  /** Asks for the PR list again now, rather than at the next 60 s tick. */
  private fun refreshPrs() {
    val client = hostClient()
    scope.launch {
      runCatching { client.prs() }
          .onSuccess {
            agentPrs = it
            lastFetched[Derive.PollSource.Prs] = monotonicMs()
          }
    }
  }

  // --- screen peek ------------------------------------------------------

  /** Opens the peek plate, and takes the first capture. Closing throws the image away. */
  public fun togglePeek(width: Int) {
    peekOpen = !peekOpen
    peekRegion = Derive.PeekRegion.Full
    if (!peekOpen) {
      // Not kept for the next open: a stale screenshot of a Mac is exactly
      // the kind of thing that gets read as live.
      peekImage = null
      peekReason = ""
      return
    }
    capturePeek(width)
  }

  public fun closePeek() {
    peekOpen = false
    peekImage = null
    peekReason = ""
    peekRegion = Derive.PeekRegion.Full
  }

  /**
   * One screenshot of the Mac's main display.
   *
   * [AgentUnavailableException] is caught separately and its reason shown VERBATIM: macOS refusing
   * for want of a Screen Recording grant is the expected answer on a fresh Mac, and the remedy is a
   * sentence the agent already wrote.
   */
  public fun capturePeek(width: Int) {
    val client = actClient("screen · peek") ?: return
    if (peekLoading) return
    peekLoading = true
    peekReason = ""
    val region = peekRegion
    scope.launch {
      runCatching { client.screen(width, region) }
          .onSuccess {
            peekImage = it
            peekReason = ""
          }
          .onFailure { error ->
            peekImage = null
            peekReason =
                if (error is AgentUnavailableException) error.reason else failureText(error)
            actFailed("screen · peek", error)
          }
      peekLoading = false
    }
  }

  /**
   * A pinch settled: show that part of the display, at native detail.
   *
   * Nothing happens for a pinch that lands where the plate already is, so a finger that wobbles
   * without zooming does not cost a screencapture on the Mac.
   */
  public fun zoomPeek(region: Derive.PeekRegion, width: Int): Boolean {
    if (region == peekRegion) return false
    peekRegion = region
    capturePeek(width)
    return true
  }

  /** Double-tap: back to the whole display. True when a capture was started. */
  public fun resetPeekZoom(width: Int): Boolean {
    if (peekRegion.isFull) return false
    peekRegion = Derive.PeekRegion.Full
    capturePeek(width)
    return true
  }

  // --- notifications ----------------------------------------------------

  /** What the Mac would do with a notification, for the Hosts plate. */
  public val pushNotifySpec: Derive.PushNotifySpec
    get() =
        Derive.pushNotifySpec(
            paired = paired,
            reported = agentNotify != null,
            configured = agentNotify?.configured == true,
            enabled = agentNotify?.enabled == true,
            topic = agentNotify?.topic.orEmpty(),
        )

  public val notifyLine: String
    get() = pushNotifySpec.subtitle

  /** Whether the Mac is currently allowed to push. Drives the switch on the Hosts plate. */
  public val notificationsEnabled: Boolean
    get() = pushNotifySpec.checked

  /**
   * Mutes or unmutes the Mac's push notifications.
   *
   * The reply carries the state the agent ended in, and that is what is stored: an optimistic flip
   * would show "on" for a request the Mac refused.
   */
  public fun setNotifications(on: Boolean) {
    val client = actClient("notify · switch") ?: return
    scope.launch {
      runCatching { client.setNotifications(on) }
          .onSuccess {
            agentNotify = it
            log(if (it.enabled) "ok" else "info", "notify · ${if (it.enabled) "on" else "muted"}")
          }
          .onFailure { actFailed("notify · switch", it) }
    }
  }

  /**
   * The Mac's per-kind push switches, in its settings order. Empty from an older helper, and while
   * `/healthz` has not answered.
   */
  public val notifyKinds: Map<String, Boolean>
    get() = agentNotify?.kinds.orEmpty()

  /**
   * Turns one kind of push on or off. Same rule as [setNotifications]: what is stored is the state
   * the Mac replies with, never an optimistic flip.
   */
  public fun setNotifyKind(kind: String, on: Boolean) {
    val client = actClient("notify · $kind") ?: return
    scope.launch {
      runCatching { client.setNotifyKind(kind, on) }
          .onSuccess {
            agentNotify = it
            val now = it.kinds[kind]
            log(
                if (now == true) "ok" else "info",
                "notify · $kind ${if (now == true) "on" else "off"}")
          }
          .onFailure { actFailed("notify · $kind", it) }
    }
  }

  /** Asks the Mac to publish one test notification. Proves the whole path, not just the flags. */
  public fun testPush() {
    val client = actClient("notify · test") ?: return
    scope.launch {
      runCatching { client.notifyTest() }
          .onSuccess { log("ok", "notify · test published") }
          .onFailure { actFailed("notify · test", it) }
    }
  }

  public fun updateCommand(value: String) {
    command = value
  }

  /** Runs the console line on the Mac through `/bin/zsh -lc`, and remembers it. */
  public fun runCommand() {
    val text = command.trim()
    if (text.isEmpty()) return
    stream(
        what = "console · $text",
        kind = ExecKind.Shell,
        command = text,
        onLine = { stream, line -> emit(terminalLine(stream, line)) },
        onEnd = { result -> emit(exitLine(result)) },
        onError = { emitFailure("console", it) },
    ) {
      emit(TerminalLine("$", text, TerminalTone.Text))
      command = ""
      remember(text)
    }
  }

  /**
   * Runs a command and shows its output as it arrives.
   *
   * The whole reason `/v1/exec/stream` exists on the agent: `/v1/exec` answers once, at the end, so
   * a four-minute build was four minutes of a screen that could not distinguish "working" from
   * "hung". [started] runs only if the command is actually going to be sent -- it is what prints
   * the `$ command` line and clears the input, and doing that for a command that was refused
   * because the phone is not paired would leave a prompt on screen for something that never ran.
   */
  private fun stream(
      what: String,
      kind: ExecKind,
      command: String,
      timeoutSeconds: Int = 0,
      onLine: (String, String) -> Unit,
      onEnd: (ExecResult) -> Unit,
      onError: (Throwable) -> Unit,
      /**
       * What to stream, when it is not `/v1/exec/stream` running [command] as [kind]: Antigravity's
       * prompts use the same line-by-line machinery on their own endpoint.
       */
      run: (suspend (AgentClient, ExecStreamHandle, (String, String) -> Unit) -> ExecResult)? =
          null,
      started: () -> Unit,
  ) {
    val client = actClient(what) ?: return
    // One at a time, and said out loud. Two streams into one terminal would
    // interleave line by line with nothing to say which was which.
    if (commandRunning) {
      log("warn", "$what · \"$runningLabel\" is still running · stop it first")
      return
    }
    started()
    val handle = ExecStreamHandle()
    runningHandle = handle
    commandRunning = true
    runningLabel = command.take(RUNNING_LABEL_MAX)
    scope.launch {
      // The callback lands on an IO thread and these lists are read by
      // Compose; the hop back is not optional.
      val relay = { stream: String, text: String -> scope.launch { onLine(stream, text) } }
      runCatching {
            if (run != null) run(client, handle) { s, t -> relay(s, t) }
            else client.execStream(kind, command, timeoutSeconds, handle) { s, t -> relay(s, t) }
          }
          .onSuccess { result ->
            onEnd(result)
            notifyFinished(command, result)
          }
          .onFailure { onError(it) }
      commandRunning = false
      runningLabel = ""
      runningHandle = null
    }
  }

  /**
   * Hangs up on the running command.
   *
   * Closing the connection IS the cancellation: the agent kills the process group when the phone
   * disconnects, so there is no "please stop" for the Mac to ignore.
   */
  public fun stopCommand() {
    val handle = runningHandle
    if (handle == null) {
      log("warn", "console · nothing is running")
      return
    }
    handle.cancel()
    log("warn", "console · stopped \"$runningLabel\"")
  }

  /** One streamed line, coloured by the pipe it came from. */
  private fun terminalLine(stream: String, text: String): TerminalLine =
      TerminalLine(" ", text, if (stream == "stderr") TerminalTone.Warn else TerminalTone.Text)

  /**
   * How a streamed command ended.
   *
   * `exit 0` is printed even on success: a command that produced no output and one that failed look
   * identical without it. A cancelled command says so instead of inventing a code.
   */
  private fun exitLine(result: ExecResult): TerminalLine =
      if (result.cancelled) TerminalLine(" ", "stopped", TerminalTone.Warn)
      else
          TerminalLine(
              " ",
              "exit ${result.exitCode}",
              if (result.exitCode == 0) TerminalTone.Ok else TerminalTone.Err,
          )

  /** Newest first, no duplicates, capped by [Persistence]. */
  private fun remember(command: String) {
    ranCommands.remove(command)
    ranCommands.add(0, command)
    while (ranCommands.size > RECENT_COMMANDS) ranCommands.removeAt(ranCommands.lastIndex)
    persistence.recentCommands = ranCommands.toList()
  }

  public fun toggleAgentPaused() {
    agentPaused = !agentPaused
  }

  /** Phone clipboard (image URI or text) to Mac clipboard. */
  public fun pushClipboard() {
    val client = actClient("clipboard · push") ?: return
    val image = phoneClipboard?.readImage()
    if (image != null) {
      scope.launch {
        runCatching { client.setClipboardImage(image.mime, image.bytes) }
            .onSuccess {
              val sha = ContinuityPolicy.sha256Hex(image.bytes)
              SharedClipboardEchoSuppressor.instance.recordPushedToMacHash(sha)
              clipboard = "[image ${image.mime}, ${Format.formatBytes(image.bytes.size.toLong())}]"
              log(
                  "ok",
                  "clipboard · pushed ${image.mime} (${Format.formatBytes(image.bytes.size.toLong())})")
            }
            .onFailure { actFailed("clipboard · push", it) }
      }
      return
    }
    val text = phoneClipboard?.read()
    if (text.isNullOrEmpty()) {
      log("warn", "clipboard · nothing on the phone to push")
      return
    }
    scope.launch {
      runCatching { client.setClipboard(text) }
          .onSuccess {
            SharedClipboardEchoSuppressor.instance.recordPushedToMac(text)
            clipboard = text
            log("ok", "clipboard · pushed ${text.length} characters")
          }
          .onFailure { actFailed("clipboard · push", it) }
    }
  }

  /**
   * Opt-in foreground clipboard push when Vitruvian Remote gains window focus, suppressed by
   * SHA-256 hash when the text or image just arrived from the Mac or was already pushed.
   */
  public fun syncClipboardOnForeground() {
    if (!clipboardSyncEnabled || agentUrl.isBlank() || !paired) return
    val client = AgentClient(agentUrl, agentToken, selectedHost?.lanBaseUrl)
    val image = phoneClipboard?.readImage()
    if (image != null &&
        SharedClipboardEchoSuppressor.instance.shouldPushForegroundBytes(image.bytes)) {
      scope.launch {
        runCatching { client.setClipboardImage(image.mime, image.bytes) }
            .onSuccess {
              clipboard = "[image ${image.mime}, ${Format.formatBytes(image.bytes.size.toLong())}]"
            }
      }
      return
    }
    val text = phoneClipboard?.read().orEmpty()
    if (!SharedClipboardEchoSuppressor.instance.shouldPushForeground(text)) return
    scope.launch { runCatching { client.setClipboard(text) }.onSuccess { clipboard = text } }
  }

  /** Mac clipboard to phone clipboard, and onto the plate that shows it. */
  public fun pullClipboard() {
    val client = actClient("clipboard · pull") ?: return
    scope.launch {
      runCatching {
            val img = runCatching { client.clipboardImage() }.getOrNull()
            if (img != null) {
              val sha = ContinuityPolicy.sha256Hex(img.bytes)
              SharedClipboardEchoSuppressor.instance.recordReceivedFromMacHash(sha)
              val wrote = phoneClipboard?.writeImage(img.mime, img.bytes) == true
              clipboard = "[image ${img.mime}, ${Format.formatBytes(img.bytes.size.toLong())}]"
              log(
                  if (wrote) "ok" else "warn",
                  if (wrote)
                      "clipboard · pulled ${img.mime} (${Format.formatBytes(img.bytes.size.toLong())})"
                  else "clipboard · pulled image, but could not write to phone clipboard",
              )
              return@runCatching
            }
            val text = client.clipboard()
            SharedClipboardEchoSuppressor.instance.recordReceivedFromMac(text)
            clipboard = text
            phoneClipboard?.write(text)
            log(
                if (phoneClipboard == null) "warn" else "ok",
                if (phoneClipboard == null)
                    "clipboard · pulled, but this build has no phone clipboard"
                else "clipboard · pulled ${text.length} characters",
            )
          }
          .onFailure { actFailed("clipboard · pull", it) }
    }
  }

  /** Send a lightweight ping notification/chime to the paired Mac. */
  public fun pingMac() {
    val client = actClient("continuity · ping") ?: return
    scope.launch {
      runCatching { client.pingMac() }
          .onSuccess { log("ok", "continuity · pinged Mac") }
          .onFailure { actFailed("continuity · ping", it) }
    }
  }

  /** Ring the paired Mac (Find My Mac) so it plays a loud chime and raises an Atrium banner. */
  public fun findMac() {
    val client = actClient("continuity · ring Mac") ?: return
    scope.launch {
      runCatching { client.findMac("start") }
          .onSuccess { log("ok", "continuity · ringing Mac") }
          .onFailure { actFailed("continuity · ring Mac", it) }
    }
  }

  /** Silence an active Find My Mac ring on the paired Mac. */
  public fun stopFindMac() {
    val client = actClient("continuity · stop ring") ?: return
    scope.launch {
      runCatching { client.findMac("stop") }
          .onSuccess { log("ok", "continuity · stopped Mac chime") }
          .onFailure { actFailed("continuity · stop ring", it) }
    }
  }

  /** Ctrl+Cmd+Q or Mac helper `/v1/power` `"lock"`. */
  public fun lock() {
    if (!isDemoMode && hid == null && paired) {
      val client = actClient("power")
      if (client != null) {
        scope.launch {
          runCatching { client.power("lock") }
              .onSuccess { log("ok", "power · screen locked") }
              .onFailure { e -> log("warn", "power · lock failed: ${e.message ?: "error"}") }
        }
        return
      }
    }
    log("ok", "power · screen locked")
    sendHid(HidAction.LockScreen)
  }

  public fun openDialog(kind: DialogKind) {
    dialog = kind
    confirmText = ""
  }

  public fun updateConfirmText(value: String) {
    confirmText = value
  }

  public fun closeDialog() {
    dialog = null
  }

  public fun confirmDialog() {
    if (dialogBlocked) return
    // Read once into a local: `dialog` is a Compose state property, which
    // cannot be smart-cast, and the branches below need the target the dialog
    // was opened for.
    when (val open = dialog) {
      // The one power action a keyboard can actually perform. Restart below
      // goes through the agent, because HID cannot express it.
      DialogKind.Sleep -> {
        log("info", "power · $hostShortName sleeping")
        // Ctrl+Shift+Power on the KEYBOARD page. Consumer 0x30 -- what the
        // ESP32 sends over BLE -- is enumerated by macOS and then ignored over
        // Bluetooth Classic. Ctrl+Cmd+Q was the first workaround and does work,
        // but it LOCKS the Mac; this sleeps the display and leaves the session
        // alone, which is what was actually asked for.
        sendHid(HidAction.DisplaySleepChord)
      }
      // Real now, and the one action here that HID cannot express: a keyboard
      // has no "restart", so this is the agent or nothing.
      DialogKind.Restart -> {
        val client = actClient("power · restart")
        if (client != null) {
          log("warn", "power · restart issued")
          scope.launch {
            runCatching { client.power("restart") }.onFailure { actFailed("power · restart", it) }
          }
        }
      }
      // Merging is the one PR action that cannot be undone from a phone, so
      // it is the one that comes through here.
      is DialogKind.MergePr -> {
        val target = open
        val what = "pr · ${target.repo}#${target.number} · merge"
        val client = actClient(what)
        if (client != null) {
          log("warn", "$what · sent")
          scope.launch {
            runCatching { client.prAction(target.repo, target.number, "merge") }
                .onSuccess { result ->
                  val output =
                      Format.clip(
                          result.output.lineSequence().firstOrNull { it.isNotBlank() }
                              ?: (if (result.ok) "merged" else "gh failed and said nothing"))
                  log(if (result.ok) "ok" else "warn", "$what · $output")
                  refreshPrs()
                }
                .onFailure { actFailed(what, it) }
          }
        }
      }
      is DialogKind.EnableClaudePrompts -> sendClaudePermissionsEnabled(true)
      is DialogKind.PairFromQr -> pairFromQr(open.link)
      is DialogKind.ForgetHost -> forgetHost(open.id)
      is DialogKind.SyncApp -> {
        val target = open
        val what = "argocd · ${target.namespace}/${target.name} · sync"
        val client = actClient(what)
        if (client != null) {
          log("warn", "$what · sent")
          scope.launch {
            runCatching { client.argoSync(target.name, target.namespace) }
                .onSuccess { result ->
                  val output =
                      Format.clip(
                          result.output.lineSequence().firstOrNull { it.isNotBlank() }
                              ?: (if (result.ok) "patched" else "kubectl said nothing"))
                  log(if (result.ok) "ok" else "warn", "$what · $output")
                }
                .onFailure { actFailed(what, it) }
          }
        }
      }
      null -> Unit
    }
    dialog = null
  }

  public fun updatePromql(value: String) {
    promql = value
  }

  /**
   * Runs the query through the agent's Prometheus proxy.
   *
   * The panel reports what came back -- result type, how many series, the first value -- and not a
   * chart, because there is no chart here to draw one in. When no Prometheus is configured the
   * agent says so and that reason goes on screen verbatim.
   */
  public fun runPromql() {
    if (agentUrl.isBlank()) {
      promqlStatus = "no Mac helper configured"
      return
    }
    val query = promql.trim()
    if (query.isEmpty()) return
    val client = hostClient()
    promqlStatus = "querying…"
    scope.launch {
      runCatching { client.promql(query) }
          .onSuccess { result ->
            prometheusConfigured =
                result.available || !result.reason.contains("not configured", ignoreCase = true)
            promqlResult = result
            promqlStatus =
                if (!result.available) {
                  result.reason.ifBlank { "no result, and no reason given" }
                } else {
                  val value = result.firstValue?.let { " · first ${"%.4g".format(it)}" }.orEmpty()
                  "${result.resultType.ifBlank { "result" }} · " +
                      "${result.seriesCount} series$value"
                }
            log("ok", "promql · query ran")
          }
          .onFailure {
            promqlStatus = failureText(it)
            log("warn", "promql · ${failureText(it)}")
          }
    }
  }

  /**
   * Sends a real Wake-on-LAN packet, then waits for the agent to answer.
   *
   * Broadcast twice: to the subnet-wide 255.255.255.255, and directly at the agent's own address.
   * Neither is reliable on its own -- the broadcast is what wakes a machine that has no IP yet, and
   * some networks drop it, in which case the ARP cache entry for the unicast one is what carries
   * the packet to the right switch port.
   *
   * The old version waited 1.8 seconds and declared victory. This one asks `/healthz` until it
   * answers, so "Connected" means the Mac replied and not that enough time has passed.
   */
  public suspend fun wakeHost() {
    val mac = agentMac
    if (mac.isBlank()) {
      log("warn", "power · no MAC address known, so there is nothing to wake")
      return
    }
    val packet = WakeOnLan.packetFor(mac)
    if (packet == null) {
      log("warn", "power · \"$mac\" is not a MAC address")
      return
    }
    val sent = withContext(Dispatchers.IO) { broadcast(packet) }
    if (!sent) {
      log(
          "warn",
          "power · the magic packet could not be sent · ${wakeFailure.ifBlank { "no reason given" }}")
      return
    }
    log("info", "power · magic packet sent to $mac")
    if (agentUrl.isBlank()) return
    val client = hostClient("")
    val deadline = WAKE_TIMEOUT_MS / WAKE_PROBE_MS
    repeat(deadline.toInt()) {
      delay(WAKE_PROBE_MS)
      if (client.healthy()) {
        connection = Connection.Connected
        hostResponded = true
        metricsSource = MetricsSource.Live
        agentError = ""
        pollWake.trySend(Unit)
        log("ok", "${agentHost?.hostname ?: hostShortName} · back online")
        return
      }
    }
    log("warn", "power · no answer within ${WAKE_TIMEOUT_MS / 1000} s")
  }

  /** Why the last magic packet did not leave the phone, for the log line that says it did not. */
  private var wakeFailure: String = ""

  /** True when at least one of the two datagrams left the phone. */
  private fun broadcast(packet: ByteArray): Boolean {
    val targets = buildList {
      add("255.255.255.255")
      if (agentUrl.isNotBlank()) add(agentHostLabel().substringBefore(':'))
    }
    var sent = false
    wakeFailure = ""
    runCatching {
          DatagramSocket().use { socket ->
            socket.broadcast = true
            targets.forEach { target ->
              runCatching {
                    val address = InetAddress.getByName(target)
                    socket.send(DatagramPacket(packet, packet.size, address, WakeOnLan.PORT))
                  }
                  .onSuccess { sent = true }
                  // Kept, not swallowed: "could not be sent" with no reason
                  // is indistinguishable from a bug. On the Fold it was the
                  // phone's own network dropping mid-fold, and the message
                  // said so once it was allowed to.
                  .onFailure { wakeFailure = failureText(it) }
            }
          }
        }
        .onFailure { wakeFailure = failureText(it) }
    return sent
  }

  /**
   * Retry is a real poll, now, not a log line pretending to be one. The result -- live or still
   * unreachable -- lands through the same path a scheduled tick uses, so the tag and the numbers
   * say whatever is actually true.
   */
  public fun retryHost() {
    if (agentUrl.isBlank()) {
      log("warn", "host · no Mac helper configured to retry")
      return
    }
    log("info", "host · retrying ${AgentClient.normalize(agentUrl)}")
    // Through the loop rather than beside it: two polls racing would ask for
    // everything twice. Clearing the clock makes all of it due now.
    lastFetched.clear()
    pollWake.trySend(Unit)
  }

  // --- Claude Code permission prompts (API v1.6) -----------------------------

  /**
   * Asks the Mac for pending Claude prompts every [CLAUDE_POLL_MS] until cancelled.
   *
   * A loop of its own rather than a step of [runMetrics]: that one runs at the Hosts screen's
   * refresh setting, which can be 30 s, and a prompt the Mac holds for two minutes cannot wait a
   * quarter of that to appear. Two seconds is quick enough to feel like a notification and slow
   * enough to cost the Mac nothing (the endpoint reads memory, it does not shell out).
   *
   * Only while someone is looking, the Mac is live and the phone is paired. The endpoint is act
   * tier, so unpaired it would only ever answer 401 -- the dashboard says "pair" instead. In the
   * background the agent's ntfy notification is what reaches the person, so polling there would be
   * battery spent on a screen nobody sees.
   */
  public suspend fun runClaudePermissions() {
    while (true) {
      delay(CLAUDE_POLL_MS)
      if (!foreground || !isLive || !paired || agentUrl.isBlank()) continue
      if (claudeApprovalsSupported == false) {
        // An older agent: ask again now and then, not every two seconds.
        if (++claudeUnsupportedSkips < CLAUDE_RECHECK_POLLS) continue
        claudeUnsupportedSkips = 0
      }
      pollClaudePermissions(hostClient())
    }
  }

  /**
   * Reads the questions the Mac holds (`GET /v1/claude/questions`, API v1.13). A 404 is a helper
   * older than v1.13: the section then says to update it, and is asked again now and then so an
   * update is noticed. (The v1.6 Approve / Deny card that answered such helpers was removed once a
   * release had carried both.)
   */
  private suspend fun pollClaudePermissions(client: AgentClient) {
    runCatching { client.claudeQuestions() }
        .onSuccess { reply ->
          claudeApprovalsSupported = true
          claudeApprovalsError = ""
          // Not while a change is in flight: this read may have left before
          // it, and would flick the toggle back for a poll.
          if (claudeEnabledPending == null) claudeEnabled = reply.enabled
          claudeWaitSeconds = reply.waitSeconds
          val listed = reply.pending.map { it.id }.toSet()
          claudeDecided.retainAll(listed)
          claudeQuestions = reply.pending.filterNot { it.id in claudeDecided }
          claudeQuestionErrors = claudeQuestionErrors.filterKeys { it in listed }
        }
        .onFailure { e ->
          when (e) {
            is AgentNotFoundException -> {
              if (claudeApprovalsSupported != false) {
                log("info", "claude · this Mac helper predates questions on the phone; update it")
              }
              claudeApprovalsSupported = false
              claudeQuestions = emptyList()
              claudeApprovalsError = ""
            }
            // A rejected token: the same remedy as any act, which drops it and
            // puts the pairing code back on screen.
            is AgentAuthException -> {
              claudeQuestions = emptyList()
              actFailed("claude · questions", e)
            }
            // Kept rather than blanked: a Mac that missed one poll still holds
            // those questions, and the countdown says how long they have left.
            else -> claudeApprovalsError = failureText(e)
          }
        }
  }

  /**
   * Sends the button tapped on a question's screen, with what was filled in.
   *
   * Not optimistic, unlike the v1.6 cards: the Mac checks the answer, and a refusal keeps the
   * screen with the reason under it so it can be fixed. Gone (answered on the Mac, or out of time)
   * takes it away and says so in the log.
   */
  public fun answerClaudeQuestion(id: String, action: String, context: Map<String, Any?>) {
    val item = claudeQuestions.firstOrNull { it.id == id } ?: return
    if (id in claudeAnswering) return
    val what = "claude · $action ${ClaudeQuestionsWire.kindLabel(item.kind).lowercase()}"
    val client = actClient(what) ?: return
    claudeAnswering = claudeAnswering + id
    claudeQuestionErrors = claudeQuestionErrors - id
    scope.launch {
      runCatching { client.answerClaudeQuestion(id, action, context) }
          .onSuccess { result ->
            when (result) {
              is ClaudeAnswerResult.Sent -> {
                claudeDecided += id
                claudeQuestions = claudeQuestions.filterNot { it.id == id }
                log("ok", listOf(what, item.project).filter { it.isNotBlank() }.joinToString(" · "))
                // "Open link": the Mac has accepted the request, and the page opens here --
                // the only place it opens (Claude Code opens nothing on the Mac for it).
                result.openUrl?.let { url ->
                  if (openUrl?.invoke(url) != true) {
                    log("warn", "claude · could not open the link on this phone: $url")
                  }
                }
              }
              ClaudeAnswerResult.Gone -> {
                claudeDecided += id
                claudeQuestions = claudeQuestions.filterNot { it.id == id }
                log("warn", "$what · already answered on the Mac or expired")
              }
              is ClaudeAnswerResult.Refused ->
                  claudeQuestionErrors = claudeQuestionErrors + (id to result.reason)
            }
          }
          .onFailure { e ->
            claudeQuestionErrors = claudeQuestionErrors + (id to failureText(e))
            actFailed(what, e)
          }
      claudeAnswering = claudeAnswering - id
    }
  }

  /** The renderer could not draw part of a question's screen; kept in the log for a bug report. */
  public fun claudeQuestionProblem(id: String, problem: String) {
    log("warn", "claude · question $id · $problem")
  }

  /**
   * The "Answer Claude prompts on this phone" toggle.
   *
   * On goes through a confirmation first: it rewrites Claude Code's own settings on the Mac, for
   * every session there, not just this phone's view of it. Off needs none -- it removes what On
   * added and puts the Mac back the way it was.
   */
  public fun setClaudePermissionsEnabled(on: Boolean) {
    if (claudeEnabledPending != null) return
    if (on) openDialog(DialogKind.EnableClaudePrompts(claudeWaitSeconds))
    else sendClaudePermissionsEnabled(false)
  }

  /**
   * Asks the Mac to install or remove the hook. The toggle shows the Mac's answer, not the tap: a
   * request that fails leaves it where the Mac has it, with the Mac's reason under it.
   */
  private fun sendClaudePermissionsEnabled(on: Boolean) {
    val what = if (on) "claude · hook install" else "claude · hook removal"
    val client = actClient(what) ?: return
    claudeEnabledPending = on
    claudeEnabledError = ""
    scope.launch {
      runCatching { client.setClaudePermissionsEnabled(on) }
          .onSuccess { hook ->
            claudeEnabled = hook.enabled
            val file = hook.settingsPath.ifBlank { "Claude Code settings" }
            log(
                "ok",
                if (hook.enabled) "claude · prompts now come to this phone first · hook in $file"
                else "claude · prompts back on the Mac · hook removed from $file")
            if (!hook.enabled) claudeQuestions = emptyList()
          }
          .onFailure { e ->
            when (e) {
              is AgentNotFoundException -> {
                claudeApprovalsSupported = false
                log("warn", "$what · update the Mac helper to answer prompts here")
              }
              // The Mac's own words, e.g. settings.json is not valid JSON: the
              // one thing that tells the person what to fix.
              is AgentRequestException -> {
                claudeEnabledError = e.detail.ifBlank { failureText(e) }
                log("warn", "$what · ${failureText(e)}")
              }
              else -> {
                claudeEnabledError = failureText(e)
                actFailed(what, e)
              }
            }
          }
      claudeEnabledPending = null
    }
  }

  /**
   * The prompts' source when it can be had, else null.
   *
   * Null sends [Derive.claudeWaitingCount] back to the transcript guess: an agent without the
   * endpoint, a phone without a token, a Mac not answering -- and the hook not installed. With the
   * hook off, prompts go straight to the Mac's dialog and the agent never sees them, so its empty
   * list would be a confident 0 over sessions that may well be blocked. With the hook on, 0 is a
   * real 0.
   */
  private val claudeRealPending: Int?
    get() =
        if (isLive && paired && claudeApprovalsSupported == true && claudeEnabled) {
          claudeQuestions.size
        } else {
          null
        }

  /**
   * The one line the approvals section shows instead of its controls, or null when they work.
   *
   * Each is a reason the person can act on or at least understand; a switch that silently does
   * nothing would be the worst answer.
   */
  public val claudeApprovalsNotice: String?
    get() =
        when {
          agentUrl.isBlank() -> "Connect a Mac helper to answer Claude prompts here."
          !paired -> "Pair this phone to answer Claude prompts here."
          !isLive -> "The Mac is not answering. Prompts show on the Mac as usual."
          claudeApprovalsSupported == false ->
              "Update the Mac helper to answer Claude prompts here."
          claudeApprovalsSupported == null -> "Asking the Mac helper…"
          else -> null
        }

  /** Called by the activity: whether anyone is actually looking at this. */
  public fun onForeground(value: Boolean) {
    foreground = value
    if (value) {
      refreshNotificationPermission()
      refreshBluetoothStatus()
    }
  }

  /**
   * Re-reads the phone's notification permission state after returning from Settings or dialogs.
   */
  public fun refreshNotificationPermission() {
    val n = notifier
    val granted = n?.hasNotificationPermission() != false
    notificationsGranted = granted
    notificationsAsked = n?.hasAskedNotificationPermission() == true
    notificationsShouldShowRationale = !granted && (n?.shouldShowNotificationRationale() == true)
    if (granted) {
      vitruvianSpeakerMirrorPermissionBlocked = false
    }
  }

  /**
   * Asks for `POST_NOTIFICATIONS` in context via [Notifier.ensureNotificationPermission], updating
   * the observable permission state once answered.
   */
  public fun requestNotificationsPermission(
      onResult: ((granted: Boolean, shouldShowRationale: Boolean) -> Unit)? = null,
  ) {
    val n = notifier
    if (n == null) {
      notificationsGranted = true
      notificationsAsked = true
      notificationsShouldShowRationale = false
      onResult?.invoke(true, false)
      return
    }
    n.ensureNotificationPermission { granted, shouldShowRationale ->
      notificationsGranted = granted
      notificationsAsked = n.hasAskedNotificationPermission() || !granted
      notificationsShouldShowRationale = !granted && shouldShowRationale
      if (granted) {
        vitruvianSpeakerMirrorPermissionBlocked = false
      }
      onResult?.invoke(granted, shouldShowRationale)
    }
  }

  /** Opens the system notification settings screen for this app. */
  public fun openNotificationSettings() {
    notifier?.openNotificationSettings()
  }

  // --- the phone bridge -------------------------------------------------

  /** Whether the bridge can be operated at all: false in previews and tests. */
  public val bridgeAvailable: Boolean
    get() = bridge != null

  /** The trust window in words: "closed", or how long is left. */
  public val trustRemaining: String
    get() = BridgePolicy.trustRemaining(trustUntil, bridgeNowMs)

  public val trustOpen: Boolean
    get() = BridgePolicy.trustOpen(trustUntil, bridgeNowMs)

  public val trustAlways: Boolean
    get() = BridgePolicy.isAlwaysTrusted(trustUntil)

  /**
   * The bridge told us something. Called on the main thread by the activity's adapter.
   *
   * One call carrying everything rather than five setters: the link state, the window and the audit
   * trail change together when a tool runs, and a UI that learned about them one at a time would
   * paint an approval that had already been answered.
   */
  public fun onBridgeStatus(status: BridgeStatus) {
    val refusedNow =
        !status.linked &&
            status.link != bridgeLinkStatus &&
            status.link.startsWith(LINK_REFUSED_PREFIX)
    bridgeEnabled = status.enabled
    bridgeLinked = status.linked
    bridgeLinkStatus = status.link
    // The link is act tier. A 401/403 on it is the Mac refusing this phone's
    // token like any other act, so it gets the same remedy -- dropped token,
    // fresh code, the banner -- instead of only a dim line on one plate. On the
    // transition only: after a re-pair the service keeps saying this until its
    // next attempt, and that must not throw the NEW token away.
    if (refusedNow) actFailed("bridge · link", AgentAuthException(status.link))
    trustUntil = status.trustUntil
    pendingApproval = status.pending
    bridgeAudit = status.audit
    bridgeNowMs = System.currentTimeMillis()
  }

  /** Re-reads the permission rows. Cheap, and the answer changes while the app is in the back. */
  public fun refreshBridgePermissions() {
    bridgePermissions = bridge?.permissions() ?: emptyList()
    refreshImeStatus()
    bridgeNowMs = System.currentTimeMillis()
  }

  public fun refreshImeStatus() {
    imeStatus = ime?.status() ?: ImeStatus()
  }

  public fun openImeSettings() {
    ime?.openSettings()
  }

  public fun showImePicker() {
    ime?.showPicker()
  }

  /** The switch on the Hosts plate. */
  public fun updateBridgeEnabled(value: Boolean) {
    val control = bridge
    if (control == null) {
      log("warn", "bridge · not available in this build")
      return
    }
    bridgeEnabled = value
    persistence.bridgeEnabled = value
    control.setEnabled(value)
    log(if (value) "ok" else "info", "bridge · ${if (value) "started" else "stopped"}")
    if (value) {
      requestNotificationsPermission()
    }
  }

  /**
   * "Reconnect" / "Retry": dial now rather than wait out the backoff, starting the service if it
   * stopped. The answer arrives through [onBridgeStatus] like any other.
   */
  public fun reconnectBridge() {
    val control = bridge
    if (control == null) {
      log("warn", "bridge · not available in this build")
      return
    }
    val turningOn = !bridgeEnabled
    if (turningOn) {
      bridgeEnabled = true
      persistence.bridgeEnabled = true
    }
    control.reconnect()
    log("info", "bridge · reconnecting to $hostShortName")
    if (turningOn) {
      requestNotificationsPermission()
    }
  }

  /**
   * "Pair now": Hosts, scrolled to the pairing plate, with a code that has not expired -- a banner
   * that lands on "expires in 0:00" would be one more dead end.
   */
  public fun openPairing() {
    go(Screen.Hosts)
    if (pairMillisLeft <= 0) regeneratePairCode()
    pairFocusRequest++
  }

  /** Open the trust window for the chosen duration. */
  public fun trustAgents(duration: TrustDuration = TrustDuration.OneHour) {
    bridge?.trust(duration)
    log("warn", "bridge · agents trusted ${duration.logPhrase}")
  }

  /** "End trust", for when an hour turns out to have been optimistic. */
  public fun endTrust() {
    bridge?.endTrust()
    log("ok", "bridge · trust ended")
  }

  public fun approvePending() {
    val question = pendingApproval?.question.orEmpty()
    bridge?.answer(true)
    log("warn", "bridge · approved · $question")
  }

  public fun denyPending() {
    val question = pendingApproval?.question.orEmpty()
    bridge?.answer(false)
    log("ok", "bridge · denied · $question")
  }

  /** The Grant button on a permission row. */
  public fun grantBridgePermission(id: String) {
    bridge?.grant(id)
  }

  /**
   * A phone-local notification, or nothing.
   *
   * Nothing when there is no notifier (previews and tests). The deep link is what makes a
   * notification worth tapping: it opens the screen the message is about rather than wherever the
   * app happened to be.
   */
  private fun post(id: String, title: String, body: String, screen: Screen) {
    val n = notifier ?: return
    if (!n.hasNotificationPermission()) return
    n.notify(id, title, body, DeepLink.uriFor(screen.name.lowercase(Locale.ROOT)))
  }

  /**
   * Tells the user a command finished, but only if they were not watching.
   *
   * A notification for output that is already on screen in front of them is noise, and noise is how
   * a notification channel gets turned off for the one message that mattered.
   */
  private fun notifyFinished(command: String, result: ExecResult) {
    if (foreground || result.cancelled) return
    post(
        id = "exec",
        title = "Command finished · exit ${result.exitCode}",
        body = command.take(NOTIFY_BODY_MAX),
        screen = Screen.Console,
    )
  }

  /**
   * A Quick Settings tile firing while the app was not running.
   *
   * The tile can be tapped from the lock screen, seconds before Bluetooth has finished connecting,
   * so this waits rather than failing instantly -- and when the wait runs out it says which of the
   * three link states it gave up in, because "nothing happened" is the one answer that teaches
   * nobody anything.
   */
  public fun runTileAction(action: HidAction) {
    val label = desktopLabel(action)
    scope.launch {
      repeat((TILE_HID_WAIT_MS / TILE_HID_POLL_MS).toInt()) {
        if (hidLink == HidLinkState.Connected) {
          sendHid(action)
          log("ok", "tile · $label sent")
          return@launch
        }
        delay(TILE_HID_POLL_MS)
      }
      log(
          "warn",
          "tile · $label not sent · bluetooth is $hidLinkWord after " +
              "${TILE_HID_WAIT_MS / 1000} s",
      )
    }
  }

  private val hidLinkWord: String
    get() =
        when (hidLink) {
          HidLinkState.Connected -> "connected"
          HidLinkState.WaitingForHost -> "waiting for the Mac to connect"
          HidLinkState.Unavailable -> "unavailable (not paired, or permission not granted)"
        }

  /**
   * The phone has no speech recognizer.
   *
   * Logged rather than swallowed: a mic button that does nothing when pressed is indistinguishable
   * from one that is broken, and the remedy (install a recognizer, or use the keyboard's own mic)
   * is not one the app can guess at.
   */
  public fun noteNoSpeechRecognizer() {
    log("warn", "dictation · no speech recognizer on this phone")
  }

  // --- helpers ----------------------------------------------------------

  /**
   * A client for an act endpoint, or null with the reason logged.
   *
   * The single gate every acting button goes through. Without a token the contract's act half is
   * closed to us, and the honest response is to say "not paired" once in the event stream rather
   * than to fire a request that will come back 401 and be swallowed.
   */
  private fun hostClient(token: String = agentToken): AgentClient =
      AgentClient(agentUrl, token, selectedHost?.lanBaseUrl)

  private fun actClient(what: String): AgentClient? {
    if (agentUrl.isBlank()) {
      log("warn", "$what · no Mac helper configured")
      return null
    }
    if (!paired) {
      log("warn", "$what · ${Derive.notPairedText(hostShortName)}")
      return null
    }
    return hostClient()
  }

  private fun emitFailure(what: String, error: Throwable) {
    emit(TerminalLine(" ", failureText(error), TerminalTone.Err))
    actFailed(what, error)
  }

  /**
   * One act failed. Logs it, and throws the token away if that is what went wrong.
   *
   * Keeping a rejected token would wedge the app permanently: [paired] would stay true, so the
   * pairing loop would never run again, and every button would keep failing with a 403 that nothing
   * could clear short of Forget. Dropping it puts the code back on screen and the loop back to
   * work.
   */
  private fun actFailed(what: String, error: Throwable) {
    if (error is AgentAuthException && paired) {
      updateSelected { it.copy(token = "") }
      // The banner now says the Mac refused this phone, on every screen that
      // has controls, instead of the toggle quietly snapping back.
      pairRejected = true
      regeneratePairCode()
      log("warn", "$what · token rejected, pair again with the new code")
      return
    }
    log("warn", "$what · ${failureText(error)}")
  }

  /** An auth failure has a remedy and says so; everything else is the Mac not answering. */
  /**
   * One line a status row can hold. A JSON parse error quotes the whole document it choked on; 64
   * KiB of that as a status label pushed the entire dashboard off the bottom of the screen.
   */
  private fun failureText(error: Throwable): String {
    if (error is AgentAuthException) return Derive.notPairedText(hostShortName)
    val text = (error.message ?: error::class.simpleName ?: "error").lineSequence().first()
    return if (text.length > FAILURE_TEXT_MAX) text.take(FAILURE_TEXT_MAX) + "…" else text
  }

  private fun emit(vararg lines: TerminalLine) {
    terminal.addAll(lines)
    while (terminal.size > TERMINAL_LIMIT) {
      terminal.removeAt(0)
    }
  }

  private fun log(level: String, message: String) {
    logs.add(0, LogEntry(Clock.now(), level, message))
    while (logs.size > LOG_LIMIT) {
      logs.removeAt(logs.lastIndex)
    }
  }

  private fun plural(count: Int): String = if (count == 1) "" else "s"

  private companion object {
    /** The one Vitruvian Speaker list that stays visible with Settings collapsed. */
    const val RECENT_BROADCASTS_LABEL = "Recent broadcasts"

    /** How `AgentAuthException` words a refusal, and so how the bridge's link status reads one. */
    const val LINK_REFUSED_PREFIX = "not paired (HTTP"

    const val INSTALL_GUIDE_URL = AppInfo.setupGuideURL

    const val POINTER_HINT = "drag · tap · 2-finger scroll · hold to drag · 3-finger swipe"

    const val PAIR_TTL_MS = 5 * 60 * 1000L

    /** [formatPairCode]'s shape: what a saved code must look like to be shown again. */
    val SPACED_PAIR_CODE = Regex("^[0-9]{3} [0-9]{3}$")

    /** How long a successful update check stands before opening About checks again. */
    const val UPDATE_CHECK_INTERVAL_MS = 60 * 60 * 1000L
    const val PAIR_CODE_BOUND = 1_000_000
    const val CLAUDE_TIMEOUT_S = 180
    const val RECENT_COMMANDS = 20
    const val NANOS_PER_MS = 1_000_000L
    const val RUNNING_LABEL_MAX = 40
    const val NOTIFY_BODY_MAX = 80

    /** How long a tile waits for the Bluetooth link before saying why it gave up. */
    const val TILE_HID_WAIT_MS = 5_000L
    const val TILE_HID_POLL_MS = 250L
    const val MIB = 1024.0 * 1024.0

    /** The floor on the Hosts screen's refresh setting - a second is a second. */
    const val MIN_POLL_MS = 1000L

    /** How often pending Claude prompts are read while the app is on screen. */
    const val CLAUDE_POLL_MS = 2000L

    /** After a 404, ask again every this many polls (a minute) in case the agent was upgraded. */
    const val CLAUDE_RECHECK_POLLS = 30

    /** The agent's cap on a deny message. */
    const val WAKE_TIMEOUT_MS = 60_000L
    const val WAKE_PROBE_MS = 2000L
    const val POWER_UNAVAILABLE = "n/a · needs powermetrics (root) or Prometheus"

    /** Six digits, split for reading aloud. The wire form strips the space back out. */
    fun formatPairCode(value: Int): String {
      val digits = value.toString().padStart(6, '0')
      return "${digits.take(3)} ${digits.drop(3)}"
    }

    const val SERIES_ROWS = 12

    /** How many series the Mac screen's panel shows before it stops. */
    const val PANEL_ROWS = 8
    const val FAILURE_TEXT_MAX = 120
    const val SECONDS_PER_DAY = 86_400L
    const val BATTERY_WARN_PERCENT = 20
    const val MEMORY_SEGMENTS = 16

    /** Where the bar turns amber. Above this the machine is swapping soon. */
    const val MEMORY_WARN_PERCENT = 75
    const val DOWN_FACTOR = 1.2
    const val UP_FACTOR = 0.3
    const val CPU_STEP = 16
    const val CPU_MIN = 6
    const val CPU_MAX = 96
    const val NET_STEP = 30
    const val NET_MIN = 4
    const val NET_MAX = 100
    const val GPU_STEP = 8
    const val GPU_MIN = 4
    const val GPU_MAX = 98
    const val ANE_STEP = 6
    const val ANE_MAX = 90
    const val TEMP_STEP = 2
    const val TEMP_MIN = 38
    const val TEMP_MAX = 92
    const val FAN_BASE = 900
    const val FAN_PER_DEGREE = 14
    const val DRAW_BASE = 12
    const val DRAW_DIVISOR = 3
  }
}

/** The copy and behaviour of one confirmation dialog. */
public data class DialogSpec(
    val kicker: String,
    val destructive: Boolean,
    val title: String,
    val body: String,
    val action: String,
    val word: String?,
) {
  public companion object {
    /**
     * Builds the dialog's copy.
     *
     * The typed confirmation is skipped entirely when the Hosts switch is off, which is why
     * [confirmDestructive] reaches in here rather than being checked at the call site.
     */
    public fun of(
        kind: DialogKind,
        wakeOnLan: Boolean,
        confirmDestructive: Boolean,
        host: String,
    ): DialogSpec =
        when (kind) {
          DialogKind.Sleep ->
              DialogSpec(
                  kicker = "Power",
                  destructive = false,
                  title = "Sleep $host?",
                  body =
                      "Turns off your Mac's display without closing open apps. " +
                          if (wakeOnLan) {
                            "Move the trackpad, press a key, or use Wake on LAN to wake it."
                          } else {
                            "Move the trackpad or press a key to wake it (Wake on LAN is off)."
                          },
                  action = "Sleep",
                  word = null,
              )
          DialogKind.Restart ->
              DialogSpec(
                  kicker = "Destructive · power",
                  destructive = true,
                  title = "Restart $host?",
                  body = "Your Mac will restart. Unsaved work in open apps may be lost.",
                  action = "Restart",
                  word = "restart".takeIf { confirmDestructive },
              )
          // Typed like Restart, for the same reason: a merge lands on a
          // branch other people are working from and no button on this phone
          // can take it back.
          is DialogKind.MergePr ->
              DialogSpec(
                  kicker = "Destructive · pull request",
                  destructive = true,
                  title = "Merge ${kind.repo}#${kind.number}?",
                  body =
                      "${Format.clip(kind.title)}\n\n" +
                          "Runs gh pr merge --merge on the Mac. Branch protection still applies; " +
                          "if GitHub refuses, its reason lands in the event log.",
                  action = "Merge",
                  word = "merge".takeIf { confirmDestructive },
              )
          is DialogKind.SyncApp ->
              DialogSpec(
                  kicker = "Destructive · argocd",
                  destructive = true,
                  title = "Sync ${kind.name}?",
                  body =
                      "Reconciles ${kind.namespace}/${kind.name} to what is in git. " +
                          "Anything changed in the cluster by hand is replaced.",
                  action = "Sync",
                  word = "sync".takeIf { confirmDestructive },
              )
          // Not destructive -- Off undoes it exactly -- but it does change the
          // Mac's configuration for every Claude Code session, which is why it
          // asks at all. No typed word: nothing here is lost if it is wrong.
          is DialogKind.EnableClaudePrompts ->
              DialogSpec(
                  kicker = "Claude Code · settings on the Mac",
                  destructive = false,
                  title = "Route Claude prompts to this phone?",
                  body = Derive.claudeHookDialogBody(host, kind.waitSeconds),
                  action = "Turn on",
                  word = null,
              )
          // Not destructive, but it is trust: say exactly which address is
          // asking, so a QR from anywhere but your own Mac's screen stands out.
          is DialogKind.PairFromQr ->
              DialogSpec(
                  kicker = "Pairing · from a QR code",
                  destructive = false,
                  title = "Pair with ${kind.link.name.ifBlank { "this Mac" }}?",
                  body =
                      "This phone will be able to control the Mac at " +
                          "${kind.link.url.substringAfter("://")}. Only pair if you just " +
                          "scanned the QR code on your own Mac's screen.",
                  action = "Pair",
                  word = null,
              )
          is DialogKind.ForgetHost ->
              DialogSpec(
                  kicker = "Destructive · Mac",
                  destructive = true,
                  title = "Forget ${kind.name}?",
                  body = "You'll need to pair again from the Mac.",
                  action = "Forget",
                  word = null,
              )
        }
  }
}
