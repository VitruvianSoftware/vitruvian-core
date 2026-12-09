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

import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.TerminalLine
import dev.vitruvian.remote.hid.HidAction

/**
 * Whether this remote has a Mac, whether it can reach it, and whether it may act on it.
 *
 * [Unpaired] is the no-Mac-at-all onboarding state that locks navigation to Hosts. [NotPaired] is
 * different and does not lock anything: the Mac answers the read tier, so every dashboard fills,
 * but it holds no token for this phone and refuses every change. Reads alone must never look fully
 * healthy, so this is what the shell shows instead of [Connected].
 */
public enum class Connection {
  Connected,
  Offline,
  Unpaired,
  NotPaired,
}

/**
 * Where the numbers on screen come from. Shown as a tag on the Home screen, because a dashboard
 * that cannot say whether it is measuring or pretending is worse than either.
 */
public enum class MetricsSource(public val label: String) {
  /** No agent configured: MockHost's random walk, as the app shipped. */
  Simulated("simulated"),
  /** The agent answered within the last poll. */
  Live("live"),
  /** An agent is configured and is not answering. Values are frozen at the last reading. */
  Unreachable("unreachable"),
}

/** The two panes the Apps screen switches between. */
public enum class AppsView {
  Dashboards,
  Gallery
}

/** How a macro reaches the Mac. Kept named `Ssh` in enum for saved preferences compatibility. */
public enum class MacroKind(public val label: String) {
  Ssh("Shell"),
  AppleScript("AppleScript"),
  Shortcut("Shortcut"),
}

/** A button bound to a script on the host. */
public data class Macro(
    val id: String,
    val label: String,
    val command: String,
    val kind: MacroKind,
    val confirm: Boolean = false,
)

/** A paired Mac, as one row of the Hosts list. */
public data class Host(
    val id: String,
    val name: String,
    val subtitle: String,
    val tone: StatusTone,
    val tag: String,
    val tagTone: TagTone,
)

/** A widget on the Home grid. */
public data class Widget(
    val id: String,
    val label: String,
    val value: String,
    val sub: String,
    val percent: Int,
    val warn: Boolean = false,
    val stale: Boolean = false,
)

/** A row of the Home screen's "Running now" list. */
public data class RunningItem(
    val moduleId: String,
    val title: String,
    val subtitle: String,
    val tone: StatusTone,
    val tag: String,
    val tagTone: TagTone,
)

/**
 * A figure with somewhere to admit it has no source.
 *
 * [percent] is nullable and that is the whole point of the type: a meter drawn at zero is a claim
 * that the thing is idle, and "we cannot read this" is not the same claim. Null means the screen
 * draws no bar at all.
 */
public data class HonestMetric(
    val label: String,
    val value: String,
    val sub: String,
    val percent: Int?,
    val warn: Boolean = false,
    /** Worse than [warn]: drawn in the error colour. A disk at 95% is the first user. */
    val crit: Boolean = false,
    val stale: Boolean = false,
)

/**
 * Why a list is not on screen, in place of the list.
 *
 * Two fields rather than one string because the tool's own words are rarely the headline: Docker's
 * reason is a sentence about a socket path, and what the reader needs first is that the daemon is
 * not running. [title] is that headline; [detail] keeps the original underneath, where someone
 * debugging it can still read it.
 */
public data class Notice(val title: String, val detail: String)

/** One row of the PromQL panel: a series, and its newest value. */
public data class PanelRow(val name: String, val value: String)

/** One metric plate on a module dashboard. */
public data class ModuleMetric(
    val label: String,
    val value: String,
    val sub: String,
    val onClick: (() -> Unit)? = null,
)

/**
 * One row of a module's list pane.
 *
 * [tag] and [actions] arrived with the pull-request and ArgoCD modules: a row that reports a state
 * ("red", "OutOfSync") and a row you can act on from the phone are both list rows, and giving them
 * their own list type would have duplicated the pane. Both default to absent, so every row that was
 * only ever text still is.
 */
public data class ModuleRow(
    val title: String,
    val subtitle: String,
    val trailing: String,
    val tone: StatusTone = StatusTone.Neutral,
    val tag: String? = null,
    val tagTone: TagTone = TagTone.Outline,
    val actions: List<RowAction> = emptyList(),
    /** Marked with the accent rule, the way the selected host is on the Hosts list. */
    val selected: Boolean = false,
    val onSelect: (() -> Unit)? = null,
    /**
     * How many lines the title may take. One everywhere except pull requests, whose title IS the
     * content: cut to one line on a folded phone it was the repository and nothing else.
     */
    val titleLines: Int = 1,
    /**
     * Mutually exclusive options, drawn as one dropdown (a button that opens a sheet) instead of a
     * row of buttons that wraps on a folded phone. A disabled choice is the current one.
     */
    val choices: List<RowAction> = emptyList(),
    /**
     * Optional text-entry prompt for rows that accept text or secret input (e.g. tokens, custom
     * prompts).
     */
    val textPrompt: RowTextPrompt? = null,
    /**
     * An on/off setting, drawn as a switch in the row's trailing slot. A "Turn on" / "Turn off"
     * button under the row cost a second line for one bit of state; the switch shows the state and
     * changes it in the same place.
     */
    val toggle: RowToggle? = null,
    /** One-line inline error shown under the row when its last toggle or action failed. */
    val error: String? = null,
    /** Manifest control ID (`VitruvianSpeakerControls`) for this row's primary control, if any. */
    val controlId: String? = null,
)

/**
 * The switch on a [ModuleRow]. [onToggle] receives the new value. [enabled] is false when the phone
 * is not paired, for the same reason [RowAction.enabled] is: the setting is here, you cannot change
 * it yet.
 */
public data class RowToggle(
    val checked: Boolean,
    val enabled: Boolean = true,
    val onToggle: (Boolean) -> Unit,
)

/** A modal text-entry prompt for a module row. */
public data class RowTextPrompt(
    val title: String,
    val initialValue: String = "",
    val placeholder: String = "",
    val secret: Boolean = false,
    val submitLabel: String = "Save",
    val clearLabel: String? = null,
    val onClear: (() -> Unit)? = null,
    val clearAction: RowAction? = null,
    val onSubmit: (String) -> Unit,
    /**
     * Whether something is saved. A secret never comes back to the phone, so its [initialValue] is
     * empty even when one is stored: the row says so here, and the button reads Replace… not Set….
     */
    val hasValue: Boolean = initialValue.isNotBlank(),
    /** False when a prerequisite (such as OAuth Client ID before Client Secret) is not set yet. */
    val enabled: Boolean = true,
)

/**
 * A button on a module row.
 *
 * [enabled] is false when the phone is not paired rather than the button being hidden: "Merge is
 * here and you cannot use it yet" is a different sentence from "this list has no actions", and only
 * one of them tells the user to go and pair.
 */
public data class RowAction(
    val label: String,
    val enabled: Boolean = true,
    val danger: Boolean = false,
    /** The current value, when this action is one of a row's [ModuleRow.choices]. */
    val selected: Boolean = false,
    val error: String? = null,
    val controlId: String? = null,
    val onClick: () -> Unit,
)

/** One control in a module dashboard's top "Now" strip. */
public data class QuickAction(
    val label: String,
    val secondary: String? = null,
    val enabled: Boolean = true,
    val active: Boolean = false,
    val onClick: () -> Unit = {},
    val contentDescription: String = label,
    val error: String? = null,
    val choices: List<RowAction> = emptyList(),
    val choiceTitle: String = label,
    val controlId: String? = null,
)

/**
 * A one-line input with a button, under a module's stream.
 *
 * The Claude module's prompt box is wired to `sendModulePrompt` and carries the Pause updates
 * toggle with it, which is right for a coding agent and wrong for anything else. A module that
 * wants to SAY something -- Vitruvian Speaker's announce box -- supplies this instead. Null means
 * no box.
 */
public data class ModuleComposer(
    val placeholder: String,
    val buttonLabel: String,
    val value: String,
    val enabled: Boolean,
    val onValueChange: (String) -> Unit,
    val onSubmit: () -> Unit,
    val controlId: String? = null,
)

/** An installed module's dashboard. */
public data class ModuleDashboard(
    val id: String,
    val name: String,
    val meta: String,
    val status: String,
    val statusTone: StatusTone,
    val metrics: List<ModuleMetric>,
    val streamLabel: String,
    val lines: List<TerminalLine>,
    val cursor: Boolean,
    val prompts: Boolean,
    val listLabel: String,
    val rows: List<ModuleRow>,
    val composer: ModuleComposer? = null,
    /**
     * Whether [lines] are Claude Code's own replies, written in Markdown. The stream pane then
     * draws bold, code and bullets instead of the asterisks and backticks.
     */
    val markdown: Boolean = false,
    /**
     * More lists after [rows], each on its own plate. Antigravity's models and agents: its main
     * list became the sessions, and the models it always showed are still worth a glance.
     */
    val extraLists: List<ModuleList> = emptyList(),
    /**
     * [meta] is a warning, drawn in the warn colour: Vitruvian Speaker's "No outputs — nothing will
     * be spoken" is a setting the user chose, and a dim line would read as fine.
     */
    val metaWarn: Boolean = false,
    /** Top "Now" strip controls rendered before the metric plates when non-empty. */
    val quick: List<QuickAction> = emptyList(),
    /** Optional action buttons rendered in the stream plate header. */
    val streamActions: List<RowAction> = emptyList(),
)

/** A titled list of rows on a dashboard, beside or under the main one. */
public data class ModuleList(val label: String, val rows: List<ModuleRow>)

/** A module as the gallery lists it, installed or not. */
public data class GalleryEntry(
    val id: String,
    val name: String,
    val subtitle: String,
    /**
     * What the Mac agent runs to feed this module, as the gallery tag shows it: `kubectl`,
     * `limactl`, `gh`. Every module is read THROUGH the agent -- there is no SSH, no signed bundle
     * and no second connection -- so the tag names the tool, not a transport.
     */
    val source: String,
    /**
     * The program the Mac must have for this module to mean anything; null if the agent alone
     * suffices.
     */
    val requires: String? = null,
    /**
     * Whether this module is auto-shown when its required CLI tool is present on the Mac before the
     * user has saved module choices. Only modules whose required tool is specific to that module
     * auto-show; general-purpose CLIs (`adb`, `kubectl`, `limactl`, `docker`) stay hidden until the
     * user taps Show in the gallery.
     */
    val autoShow: Boolean = false,
)

/** A row of the Mac screen's process table. */
public data class Process(val name: String, val cpu: Int, val memory: String)

/** A Lima VM or K3s node. */
public data class Vm(
    val name: String,
    val subtitle: String,
    val tone: StatusTone,
    val tag: String,
    val tagTone: TagTone,
)

/**
 * A Docker or Podman container.
 *
 * [trailing] was `cpu`, and nothing ever put a CPU figure in it: `docker ps` does not report one
 * (that is `docker stats`, a second call with a sampling window), so what the agent can supply is
 * the status string. Renamed rather than left to imply a measurement the column never held.
 */
public data class Container(val name: String, val subtitle: String, val trailing: String)

public data class ClipboardImage(val mime: String, val bytes: ByteArray) {
  override fun equals(other: Any?): Boolean =
      this === other ||
          (other is ClipboardImage && mime == other.mime && bytes.contentEquals(other.bytes))

  override fun hashCode(): Int = 31 * mime.hashCode() + bytes.contentHashCode()
}

/**
 * The phone's own clipboard.
 *
 * An interface rather than a `ClipboardManager` because [RemoteState] has no `Context` and should
 * not acquire one: it is the app's model, and giving it an Android system service to reach for
 * would make every test of it an instrumentation test. `MainActivity` supplies the real thing.
 */
public interface PhoneClipboard {
  /** The current clip as text, or blank when there is none this app can read. */
  public fun read(): String

  public fun write(text: String)

  public fun readImage(): ClipboardImage? = null

  public fun writeImage(mime: String, bytes: ByteArray): Boolean = false
}

/**
 * The phone's notification shade, behind a port for the same reason as [PhoneClipboard].
 *
 * These notifications are the phone's own, not the agent's: they say the Mac stopped answering, or
 * that a command finished while the app was in the background. The agent has its own ntfy path for
 * everything it observes on the Mac itself.
 */
public interface Notifier {
  /**
   * Posts, or replaces, one notification.
   *
   * [id] is a stable key per KIND of message, not per message: a second "unreachable" replaces the
   * first rather than stacking, because the shade should say what is true now and not keep a
   * history of every time the tailnet blinked. [deepLink] is a `vitruvian-remote://<screen>` URL.
   */
  public fun notify(id: String, title: String, body: String, deepLink: String)

  /**
   * Posts a Vitruvian Speaker announcement notification on the "Vitruvian Speaker announcements"
   * channel with "Replay" and "Mute" actions.
   */
  public fun notifyAnnouncement(id: String, text: String) {}

  /** Cancels a previously posted Vitruvian Speaker announcement notification. */
  public fun cancelAnnouncement(id: String) {}

  /** Whether `POST_NOTIFICATIONS` is granted (always true below API 33). */
  public fun hasNotificationPermission(): Boolean = true

  /**
   * Whether the app has already asked for `POST_NOTIFICATIONS` (or notifications are disabled in
   * system Settings so only Settings can re-enable them).
   */
  public fun hasAskedNotificationPermission(): Boolean = false

  /** Whether Android reports a rationale applies (`true` after a first runtime denial on 33+). */
  public fun shouldShowNotificationRationale(): Boolean = false

  /**
   * Ensures `POST_NOTIFICATIONS` is granted, prompting on Android 13+ when needed and invoking
   * [onResult] with `(granted, shouldShowRationale)`.
   */
  public fun ensureNotificationPermission(
      onResult: (granted: Boolean, shouldShowRationale: Boolean) -> Unit,
  ) {
    onResult(true, false)
  }

  /** Opens the system notification settings screen for this app. */
  public fun openNotificationSettings() {}
}

/**
 * The phone's Bluetooth adapter, permission, and Settings bridge behind the model's port.
 *
 * A port rather than a `Context`, mirroring [Notifier]: unit tests and previews drive [RemoteState]
 * with a pure stub, while [MainActivity] owns the permission launcher and intent receivers.
 */
public interface BluetoothControl {
  /** Whether this device's Android API level supports Bluetooth HID device mode (API 28+). */
  public fun isBluetoothHidSupported(): Boolean = true

  /** Whether this device has a Bluetooth adapter. */
  public fun hasBluetoothAdapter(): Boolean = true

  /** Whether `BLUETOOTH_CONNECT` is granted (always true below Android 12). */
  public fun hasBluetoothPermission(): Boolean = true

  /** Whether this install has already asked for `BLUETOOTH_CONNECT`. */
  public fun hasAskedBluetoothPermission(): Boolean = false

  /** Whether Android says a rationale applies (`true` after a first denial on Android 12+). */
  public fun shouldShowBluetoothRationale(): Boolean = false

  /** Whether Bluetooth is currently turned on. */
  public fun isBluetoothEnabled(): Boolean = true

  /** Whether at least one paired computer is bonded in system Bluetooth settings. */
  public fun hasPairedComputer(): Boolean = true

  /**
   * Ensures `BLUETOOTH_CONNECT` is granted, invoking [onResult] with `(granted,
   * shouldShowRationale)`.
   */
  public fun ensureBluetoothPermission(
      onResult: (granted: Boolean, shouldShowRationale: Boolean) -> Unit,
  ) {
    onResult(true, false)
  }

  /** Opens the app's system settings page (when permission was permanently denied). */
  public fun openAppSettings() {}

  /** Requests turning Bluetooth on. */
  public fun requestEnableBluetooth() {}

  /** Opens system Bluetooth settings so the user can pair their Mac. */
  public fun openBluetoothSettings() {}
}

/**
 * Tracks the active [Screen]. Previously tracked whether Remote was user-entered for
 * auto-prompting; kept clean now that Bluetooth permission is only requested via the banner button.
 */
public class ScreenNavigationTracker(initialScreen: Screen = Screen.Home) {
  public var screen: Screen = initialScreen
    private set

  public fun go(target: Screen) {
    screen = target
  }

  public fun restoreScreen(savedName: String?): Screen? {
    val restored = Derive.restoredScreen(savedName) ?: return null
    screen = restored
    return restored
  }
}

/**
 * Pure JVM-testable coordinator for Bluetooth HID support, permission prompting, banner state, and
 * banner action dispatch, backed by [Persistence] and [BluetoothControl].
 */
public class BluetoothReadinessCoordinator(
    private val persistence: Persistence,
    private val bluetooth: BluetoothControl? = null,
    private val onReconnect: () -> Unit = {},
) {
  public var hidSupported: Boolean = bluetooth?.isBluetoothHidSupported() != false
    private set

  public var hasAdapter: Boolean = bluetooth?.hasBluetoothAdapter() != false
    private set

  public var granted: Boolean = bluetooth?.hasBluetoothPermission() != false
    private set

  public var asked: Boolean =
      (bluetooth?.hasAskedBluetoothPermission() == true) || persistence.askedForBluetooth
    private set

  public var shouldShowRationale: Boolean = bluetooth?.shouldShowBluetoothRationale() == true
    private set

  public var enabled: Boolean = bluetooth?.isBluetoothEnabled() != false
    private set

  public var hasPairedComputer: Boolean = bluetooth?.hasPairedComputer() != false
    private set

  public fun refresh() {
    val bt = bluetooth ?: return
    hidSupported = bt.isBluetoothHidSupported()
    hasAdapter = bt.hasBluetoothAdapter()
    val nowGranted = bt.hasBluetoothPermission()
    granted = nowGranted
    asked = bt.hasAskedBluetoothPermission() || persistence.askedForBluetooth
    shouldShowRationale = !nowGranted && bt.shouldShowBluetoothRationale()
    enabled = bt.isBluetoothEnabled()
    hasPairedComputer = if (nowGranted) bt.hasPairedComputer() else false
  }

  public fun onRemoteScreenVisited() {
    refresh()
  }

  public fun performBannerAction(action: Derive.BluetoothBannerAction) {
    Derive.dispatchBluetoothBannerAction(
        action = action,
        onAllowPermission = ::requestPermission,
        onOpenAppSettings = ::openAppSettings,
        onTurnOnBluetooth = ::requestEnableBluetooth,
        onOpenBluetoothSettings = ::openBluetoothSettings,
        onReconnect = onReconnect,
    )
  }

  public fun requestPermission() {
    val bt = bluetooth
    if (bt == null) {
      granted = true
      asked = true
      persistence.askedForBluetooth = true
      shouldShowRationale = false
      return
    }
    bt.ensureBluetoothPermission { nowGranted, rationale ->
      granted = nowGranted
      asked = bt.hasAskedBluetoothPermission() || !nowGranted
      if (!nowGranted) persistence.askedForBluetooth = true
      shouldShowRationale = !nowGranted && rationale
      refresh()
    }
  }

  public fun openAppSettings() {
    bluetooth?.openAppSettings()
  }

  public fun requestEnableBluetooth() {
    bluetooth?.requestEnableBluetooth()
  }

  public fun openBluetoothSettings() {
    bluetooth?.openBluetoothSettings()
  }

  public fun banner(
      connected: Boolean,
      waitingForHost: Boolean = false,
      hostName: String,
  ): Derive.BluetoothBannerSpec? =
      Derive.remoteBluetoothBanner(
          connected = connected,
          waitingForHost = waitingForHost,
          hostName = hostName,
          hasAdapter = hasAdapter,
          permissionGranted = granted,
          askedBefore = asked,
          shouldShowRationale = shouldShowRationale,
          bluetoothEnabled = enabled,
          hasPairedComputer = hasPairedComputer,
          hidSupported = hidSupported,
      )

  public fun pointerCaption(
      connected: Boolean,
      waitingForHost: Boolean = false,
      hostName: String,
      pointerHint: String,
  ): String =
      Derive.pointerCaption(
          connected = connected,
          waitingForHost = waitingForHost,
          hostName = hostName,
          pointerHint = pointerHint,
          hasAdapter = hasAdapter,
          permissionGranted = granted,
          bluetoothEnabled = enabled,
          hasPairedComputer = hasPairedComputer,
          hidSupported = hidSupported,
      )
}

/**
 * One phone permission, as the Hosts plate draws it.
 *
 * [grantable] is what separates a runtime permission -- a dialog this app can raise -- from one
 * that lives in Settings, which is where Part 2's notification access and accessibility service
 * will land. A row that cannot be granted from here still has to SAY where it is granted, which is
 * what [howTo] carries.
 */
public data class BridgePermissionState(
    val id: String,
    val label: String,
    val tools: String,
    val granted: Boolean,
    val grantable: Boolean,
    val howTo: String,
)

/** An outbound call waiting for the person to answer, as the plate shows it. */
public data class BridgePending(val id: String, val tool: String, val question: String)

/** Everything the bridge tells the UI, in one call, from whichever thread it happened on. */
public data class BridgeStatus(
    val enabled: Boolean,
    val linked: Boolean,
    val link: String,
    val trustUntil: Long,
    val pending: BridgePending?,
    val audit: List<BridgeAuditEntry>,
)

/**
 * The phone bridge, as a port -- the same shape as [Notifier] and for the same reason.
 *
 * The bridge is a foreground service, a broadcast receiver and a permission launcher, none of which
 * this class may hold: it has no `Context` and must not acquire one. Null in previews and tests,
 * and the plate then says the bridge is unavailable rather than drawing controls that do nothing.
 */
public interface BridgeControl {
  /** Starts or stops the service, and remembers which. */
  public fun setEnabled(enabled: Boolean)

  /** Opens the trust window for [duration]. */
  public fun trust(duration: TrustDuration)

  /** Shuts it now. */
  public fun endTrust()

  /** Answers the pending approval from inside the app rather than from the notification. */
  public fun answer(approved: Boolean)

  /** Every permission row, with its current state. */
  public fun permissions(): List<BridgePermissionState>

  /** Raises the runtime-permission dialog for one row. */
  public fun grant(id: String)

  /**
   * Dials the Mac now instead of waiting out the backoff, starting the service if it is not
   * running. What the Reconnect button and a fresh pairing call.
   */
  public fun reconnect()
}

/**
 * Port for persisted Storage Access Framework (`ACTION_OPEN_DOCUMENT_TREE`) folder grants used by
 * [SafFileTools]. Kept separate from [BridgeControl] so existing bridge test doubles do not need
 * SAF plumbing.
 */
public interface SafControl {
  public fun roots(): List<SafRootSummary>

  public fun requestAddFolder()

  public fun revokeFolder(rootId: String): Boolean
}

/** Status of the opt-in Vitruvian Remote Keyboard (`InputMethodService`). */
public data class ImeStatus(
    val enabled: Boolean = false,
    val selected: Boolean = false,
)

/**
 * Port for checking, enabling, and selecting the opt-in Remote Keyboard IME without holding
 * `Context` inside `RemoteState`.
 */
public interface ImeControl {
  public fun status(): ImeStatus

  public fun openSettings()

  public fun showPicker()
}

/**
 * The phone's on-device announcement voices (Google's ML Kit voices), as a port for the same reason
 * as [BridgeControl]: listing, downloading and playing them needs a `Context`. Null in previews and
 * tests, and the picker is then not drawn.
 */
public interface PhoneVoices {
  /** Every voice the phone offers for its language, with whether it is downloaded. */
  public suspend fun list(): List<PhoneVoiceOption>

  /**
   * Starts downloading [name]; the user picked it, so this runs on any network. False when that
   * voice is already downloading. Returns at once; the work runs off the caller's thread.
   */
  public suspend fun download(name: String): Boolean

  /** Plays a short sample in [name]. Null when it played, otherwise why it did not. */
  public suspend fun preview(name: String): String?

  /**
   * Tells the announcement path the choice is now [name] (empty = automatic). Call after saving it:
   * the announcement path reloads the saved value, so overlapping calls settle on the newest.
   */
  public suspend fun choiceChanged(name: String)
}

/**
 * Which confirmation dialog is open, if any.
 *
 * A sealed hierarchy rather than an enum since v1.2, because two of these confirm something about a
 * NAMED thing: merging pull request 2196 of vitruvian-core, syncing the `argocd/grafana`
 * application. Keeping the target in a separate field beside the enum was the alternative, and it
 * makes "which PR is this dialog about" a question with two answers that can disagree.
 */
public sealed interface DialogKind {
  public data object Sleep : DialogKind

  public data object Restart : DialogKind

  /** Merge this pull request. [title] is carried so the dialog can name what it is merging. */
  public data class MergePr(val repo: String, val number: Int, val title: String) : DialogKind

  /** Sync this ArgoCD application. */
  public data class SyncApp(val name: String, val namespace: String) : DialogKind

  /**
   * Install the phone-approval hook in Claude Code on the Mac. [waitSeconds] is the agent's hold
   * time, so the dialog promises the fallback the Mac will actually give; 0 means not known yet.
   */
  public data class EnableClaudePrompts(val waitSeconds: Int) : DialogKind

  /**
   * Pair with the Mac a scanned QR code named. Always asked, never automatic: the link can come
   * from any web page, and pairing gives that Mac this phone's bridge.
   */
  public data class PairFromQr(val link: PairLink) : DialogKind

  /** Forget a paired Mac and drop its token after explicit confirmation. */
  public data class ForgetHost(val id: String, val name: String) : DialogKind
}

/**
 * The Remote screen's collapsible sections, by the id [Persistence] stores.
 *
 * The screen ran to three phone-heights with everything open. The trackpad and its buttons are not
 * in here: they are what the screen is for, and they never fold away.
 */
public object RemoteSection {
  public const val MEDIA: String = "media"
  public const val DESKTOP: String = "desktop"
  public const val WINDOW: String = "window"
  public const val OUTPUT: String = "output"
  public const val AGENT: String = "agent"
  public const val COMMANDS: String = "commands"
  public const val MACROS: String = "macros"
  public const val KDE_LAN: String = "kde_lan"
  public const val CLIPBOARD: String = "clipboard"
  public const val POWER: String = "power"
}

/**
 * Open on a fresh install: the two grids with no other home. Media keys and volume are one tap
 * away, and the dock and the quick-settings tiles already carry the commonest of the rest.
 */
public val REMOTE_SECTIONS_OPEN_BY_DEFAULT: Set<String> =
    setOf(RemoteSection.DESKTOP, RemoteSection.WINDOW)

/** Palette keys drawn in the trackpad keyboard bar, with spoken descriptions for accessibility. */
public val REMOTE_PALETTE_KEYS: List<Triple<String, String?, HidAction>> =
    listOf(
        Triple("esc", "Escape", HidAction.Escape),
        Triple("tab", "Tab", HidAction.Tab),
        Triple("↩", "Return", HidAction.Return),
        Triple("⌫", "Backspace", HidAction.Backspace),
        Triple("↑", "Up arrow", HidAction.ArrowUp),
        Triple("↓", "Down arrow", HidAction.ArrowDown),
        Triple("←", "Left arrow", HidAction.ArrowLeft),
        Triple("→", "Right arrow", HidAction.ArrowRight),
        Triple("⌘ space", "Command Space (Spotlight)", HidAction.Spotlight),
    )

/** Desktop & Spaces shortcut buttons drawn on the Remote screen. */
public val REMOTE_DESKTOP_ACTIONS: List<Pair<String, HidAction>> =
    listOf(
        "Mission Control" to HidAction.MissionControl,
        "App Exposé" to HidAction.AppExpose,
        "Show Desktop" to HidAction.ShowDesktop,
        "Launchpad" to HidAction.Launchpad,
        "Screenshot" to HidAction.ScreenshotFull,
        "Capture…" to HidAction.ScreenshotUi,
    )

/** Window control shortcut buttons drawn on the Remote screen using American English copy. */
public val REMOTE_WINDOW_ACTIONS: List<Pair<String, HidAction>> =
    listOf(
        "Switch App" to HidAction.CmdTab,
        "Cycle" to HidAction.CycleWindows,
        "Fullscreen" to HidAction.Fullscreen,
        "Minimize" to HidAction.MinimiseWindow,
        "Hide" to HidAction.HideApp,
        "Close" to HidAction.CloseWindow,
    )
