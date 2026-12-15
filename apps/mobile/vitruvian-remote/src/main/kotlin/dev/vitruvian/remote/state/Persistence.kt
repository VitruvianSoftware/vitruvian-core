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

import android.content.Context
import android.content.SharedPreferences
import dev.vitruvian.remote.trackpad.TrackpadTuning

private const val PREFS = "vitruvian-remote"
private const val KEY_INSTALLED = "installed"
private const val KEY_SEEDED_PRS = "seeded.prs"
private const val KEY_HIDDEN = "hiddenWidgets"
private const val KEY_MACROS = "userMacros"
private const val KEY_THEME = "darkTheme"
private const val KEY_THEME_MODE = "themeMode"
private const val KEY_DOCK = "dockOpen"
private const val KEY_REMOTE_OPEN = "remoteOpenSections"
private const val KEY_HOST = "selectedHost"
private const val KEY_POINTER_SPEED = "pointerSpeed"
private const val KEY_SCROLL_SPEED = "scrollSpeed"
private const val KEY_DRAG_HOLD = "dragHoldMillis"
private const val KEY_AGENT_URL = "agentUrl"
private const val KEY_AGENT_TOKEN = "agentToken"
private const val KEY_AGENT_MAC = "agentMac"
private const val KEY_HOST_ALIAS = "hostAlias"
private const val KEY_RECENT_COMMANDS = "recentCommands"
private const val KEY_HOSTS = "hosts"
private const val KEY_SELECTED_HOST_ID = "selectedHostId"
private const val KEY_BRIDGE_ENABLED = "bridgeEnabled"
private const val KEY_BRIDGE_TRUST_UNTIL = "bridgeTrustUntil"
private const val KEY_BRIDGE_AUDIT = "bridgeAudit"
private const val KEY_PHONE_VOICE = "phoneVoice"
private const val KEY_SPEAKER_SETTINGS_EXPANDED = "vitruvianSpeakerSettingsExpanded"
private const val KEY_SPEAKER_MIRROR = "vitruvianSpeakerMirror"
private const val KEY_ASKED_NOTIFICATIONS = "askedForNotifications"
private const val KEY_WAKE_ON_LAN = "wakeOnLan"
private const val KEY_CONFIRM_DESTRUCTIVE = "confirmDestructive"
private const val KEY_REFRESH_INTERVAL = "refreshInterval"
private const val KEY_SEND_CRASH_REPORTS = "sendCrashReports"
private const val KEY_ASKED_BLUETOOTH = "askedForBluetooth"
private const val KEY_PAIR_CODE = "pairCode"
private const val KEY_PAIR_CODE_EXPIRES_AT = "pairCodeExpiresAt"
private const val KEY_SETUP_CHECKLIST_DISMISSED = "setupChecklistDismissed"
private const val KEY_CLIPBOARD_SYNC = "clipboardSyncEnabled"
private const val KEY_DEVICE_ID = "deviceId"
private const val KEY_DEVICE_NAME = "deviceName"
private const val KEY_HUB_KEEP_SCREEN_ON = "hubKeepScreenOn"
private const val KEY_HUB_DIM_ON_SLEEP = "hubDimOnSleep"
private const val KEY_HUB_SELECTED_SHOW = "hubSelectedShow"
private const val KEY_INPUT_TRANSPORT_MODE = "inputTransportMode"
private const val KEY_NOTIFICATION_MIRROR = "notificationMirrorEnabled"
private const val KEY_NOTIFICATION_FILTER_MODE = "notificationFilterMode"
private const val KEY_NOTIFICATION_FILTER_PACKAGES = "notificationFilterPackages"
private const val KEY_TELEPHONY_MIRROR = "telephonyMirrorEnabled"
private const val KEY_SMS_MIRROR = "smsMirrorEnabled"

/** How many console commands are remembered. Beyond this the oldest fall off. */
private const val RECENT_COMMAND_LIMIT = 20

/** ASCII unit separator - the field delimiter inside one stored macro. */
private const val FIELD = "\u001F"

/** ASCII record separator - the delimiter between stored macros. */
private const val RECORD = "\u001E"

/**
 * Pure key-value storage port so [Persistence] tests run on the JVM without Android framework
 * classes.
 */
public interface PrefsStore {
  public fun contains(key: String): Boolean

  public fun getString(key: String, defValue: String?): String?

  public fun getStringSet(key: String, defValues: Set<String>?): Set<String>?

  public fun getInt(key: String, defValue: Int): Int

  public fun getLong(key: String, defValue: Long): Long

  public fun getBoolean(key: String, defValue: Boolean): Boolean

  public fun edit(): Editor

  /** Batch mutation handle matching `SharedPreferences.Editor`. */
  public interface Editor {
    public fun putString(key: String, value: String?): Editor

    public fun putStringSet(key: String, values: Set<String>?): Editor

    public fun putInt(key: String, value: Int): Editor

    public fun putLong(key: String, value: Long): Editor

    public fun putBoolean(key: String, value: Boolean): Editor

    public fun remove(key: String): Editor

    public fun apply()
  }
}

/**
 * The handful of things that survive a restart: installed modules, user macros, hidden widgets, the
 * selected host, the theme, the dock and how the trackpad feels.
 *
 * Deliberately backed by `SharedPreferences` and not DataStore - this is five scalars and two small
 * lists, read once at startup and written on user action, so the flow machinery would be all cost
 * and no benefit.
 */
public class Persistence public constructor(private val prefs: PrefsStore) {

  init {
    migrateSingleHost()
    migrateRenamedModules()
    migrateThemeMode()
    seedPullRequestsModule()
  }

  /** Migrates the legacy boolean `darkTheme` preference once into `ThemeMode` (`Dark`/`Light`). */
  private fun migrateThemeMode() {
    if (!prefs.contains(KEY_THEME_MODE) && prefs.contains(KEY_THEME)) {
      val migrated =
          Derive.migrateThemeMode(
              storedMode = null,
              legacyDarkTheme = prefs.getBoolean(KEY_THEME, true),
          )
      prefs.edit().putString(KEY_THEME_MODE, migrated.name).remove(KEY_THEME).apply()
    }
  }

  /**
   * Moves what a phone saved under a renamed module to its new name, so updating keeps it.
   *
   * Runs every start and does nothing once moved: the old ids and keys are gone by then. A value
   * already saved under the new key wins, since it can only have been set after the update.
   */
  private fun migrateRenamedModules() {
    val edit = prefs.edit()
    var changed = false
    for (key in listOf(KEY_INSTALLED, KEY_HIDDEN)) {
      val moved = prefs.getStringSet(key, null)?.let(RenamedModules::migrate) ?: continue
      edit.putStringSet(key, moved)
      changed = true
    }
    for ((old, new) in RENAMED_BOOLEAN_KEYS) {
      if (!prefs.contains(old)) continue
      if (!prefs.contains(new)) edit.putBoolean(new, prefs.getBoolean(old, false))
      edit.remove(old)
      changed = true
    }
    if (changed) edit.apply()
  }

  /**
   * Installs the Pull requests module once for phones that already had a saved module list.
   *
   * `defaultInstalled` only applies when nothing is saved, so a phone set up before v1.2 would
   * never see the new chip unless someone found it in the gallery. Done once, remembered, and never
   * again -- removing it afterwards must stick.
   */
  private fun seedPullRequestsModule() {
    if (prefs.getBoolean(KEY_SEEDED_PRS, false)) return
    val saved = prefs.getStringSet(KEY_INSTALLED, null)
    if (saved != null && "prs" !in saved) {
      prefs.edit().putStringSet(KEY_INSTALLED, saved + "prs").apply()
    }
    prefs.edit().putBoolean(KEY_SEEDED_PRS, true).apply()
  }

  /**
   * The saved Macs, newest last. Empty means this phone has never been pointed at one.
   *
   * Holds the token as well as the address, so switching hosts does not mean pairing again --
   * losing the token on every switch would make a two-Mac setup worse than a one-Mac setup.
   */
  public var hosts: List<AgentHostEntry>
    get() = HostCodec.decode(prefs.getString(KEY_HOSTS, "").orEmpty())
    set(value) = prefs.edit().putString(KEY_HOSTS, HostCodec.encode(value)).apply()

  /** Which of [hosts] the app is talking to. Blank, or unknown, means the first one. */
  public var selectedHostId: String
    get() = prefs.getString(KEY_SELECTED_HOST_ID, "").orEmpty()
    set(value) = prefs.edit().putString(KEY_SELECTED_HOST_ID, value).apply()

  /**
   * Folds the four single-host keys into the first entry of the list, once.
   *
   * Run before anything reads [hosts], and it CLEARS the old keys afterwards: leaving them behind
   * would mean a later version reading a URL the user had since forgotten, and a token that was
   * revoked with it. Nothing to migrate on a fresh install, and nothing to migrate twice.
   */
  private fun migrateSingleHost() {
    if (prefs.contains(KEY_HOSTS)) return
    val url = prefs.getString(KEY_AGENT_URL, "").orEmpty()
    val entries =
        HostCodec.migrate(
            url = url,
            token = prefs.getString(KEY_AGENT_TOKEN, "").orEmpty(),
            mac = prefs.getString(KEY_AGENT_MAC, "").orEmpty(),
            alias = prefs.getString(KEY_HOST_ALIAS, "").orEmpty(),
        )
    prefs
        .edit()
        .putString(KEY_HOSTS, HostCodec.encode(entries))
        .putString(KEY_SELECTED_HOST_ID, entries.firstOrNull()?.id.orEmpty())
        .remove(KEY_AGENT_URL)
        .remove(KEY_AGENT_TOKEN)
        .remove(KEY_AGENT_MAC)
        .remove(KEY_HOST_ALIAS)
        // The old selection was an index into a two-entry mock list and means
        // nothing now that hosts have ids.
        .remove(KEY_HOST)
        .apply()
  }

  /**
   * Whether the phone bridge should be running.
   *
   * Persisted because the service is killed and restarted by the system routinely, and a bridge
   * that quietly stays down after a low-memory kill is a phone that stops answering the Mac with
   * nothing on screen to say so. Off by default: this one switch is what lets an agent read texts.
   */
  public var bridgeEnabled: Boolean
    get() = prefs.getBoolean(KEY_BRIDGE_ENABLED, false)
    set(value) = prefs.edit().putBoolean(KEY_BRIDGE_ENABLED, value).apply()

  /**
   * The on-device voice announcements use, by the engine's voice name. Empty means automatic: the
   * first voice already on the phone.
   */
  public var phoneVoice: String
    get() = prefs.getString(KEY_PHONE_VOICE, "").orEmpty()
    set(value) = prefs.edit().putString(KEY_PHONE_VOICE, value.trim()).apply()

  /**
   * When the trust window shuts, in epoch millis. 0 means it was never opened.
   *
   * Persisted so that the service being restarted mid-window does not silently re-arm the per-call
   * prompt in the middle of a session -- and, more importantly, so it does not silently EXTEND it
   * either: the deadline is absolute, not a countdown that restarts.
   */
  public var bridgeTrustUntil: Long
    get() = prefs.getLong(KEY_BRIDGE_TRUST_UNTIL, 0L)
    set(value) = prefs.edit().putLong(KEY_BRIDGE_TRUST_UNTIL, value).apply()

  /**
   * The last [BridgePolicy.AUDIT_LIMIT] tool calls, newest first.
   *
   * The whole point of the audit trail is that it outlives the process that wrote it: a record of
   * what agents did that vanishes when the service is killed is a record of nothing.
   */
  public var bridgeAudit: List<BridgeAuditEntry>
    get() = BridgePolicy.decodeAudit(prefs.getString(KEY_BRIDGE_AUDIT, "").orEmpty())
    set(value) = prefs.edit().putString(KEY_BRIDGE_AUDIT, BridgePolicy.encodeAudit(value)).apply()

  /**
   * Whether the user has explicitly saved an installed-modules set rather than relying on defaults.
   */
  public val hasSavedInstalled: Boolean
    get() = prefs.contains(KEY_INSTALLED)

  public var installed: List<String>
    get() =
        Derive.filterInstalledModules(
            prefs.getStringSet(KEY_INSTALLED, null)?.toList() ?: MockHost.defaultInstalled.toList(),
            MockHost.gallery.map { it.id }.toSet(),
        )
    set(value) = prefs.edit().putStringSet(KEY_INSTALLED, value.toSet()).apply()

  public var hiddenWidgets: List<String>
    get() = prefs.getStringSet(KEY_HIDDEN, emptySet())?.toList() ?: emptyList()
    set(value) = prefs.edit().putStringSet(KEY_HIDDEN, value.toSet()).apply()

  public var themeMode: ThemeMode
    get() =
        Derive.migrateThemeMode(
            storedMode = prefs.getString(KEY_THEME_MODE, null),
            legacyDarkTheme =
                if (prefs.contains(KEY_THEME)) prefs.getBoolean(KEY_THEME, true) else null,
        )
    set(value) = prefs.edit().putString(KEY_THEME_MODE, value.name).apply()

  public var wakeOnLan: Boolean
    get() = prefs.getBoolean(KEY_WAKE_ON_LAN, false)
    set(value) = prefs.edit().putBoolean(KEY_WAKE_ON_LAN, value).apply()

  public var confirmDestructive: Boolean
    get() = prefs.getBoolean(KEY_CONFIRM_DESTRUCTIVE, true)
    set(value) = prefs.edit().putBoolean(KEY_CONFIRM_DESTRUCTIVE, value).apply()

  public var refreshInterval: String
    get() =
        Derive.normalizeRefreshInterval(
            prefs.getString(KEY_REFRESH_INTERVAL, Derive.DEFAULT_REFRESH_INTERVAL))
    set(value) =
        prefs.edit().putString(KEY_REFRESH_INTERVAL, Derive.normalizeRefreshInterval(value)).apply()

  public var dockOpen: Boolean
    get() = prefs.getBoolean(KEY_DOCK, true)
    set(value) = prefs.edit().putBoolean(KEY_DOCK, value).apply()

  public var vitruvianSpeakerSettingsExpanded: Boolean
    get() = prefs.getBoolean(KEY_SPEAKER_SETTINGS_EXPANDED, false)
    set(value) = prefs.edit().putBoolean(KEY_SPEAKER_SETTINGS_EXPANDED, value).apply()

  /**
   * Which of the Remote screen's collapsible sections are open.
   *
   * Stored as the OPEN set, and absent means "never touched" rather than "all closed": the default
   * ([REMOTE_SECTIONS_OPEN_BY_DEFAULT]) has to reach a phone that has never opened the screen, and
   * a user who closes everything must get everything closed back, not the default again.
   */
  public var remoteOpenSections: Set<String>
    get() = prefs.getStringSet(KEY_REMOTE_OPEN, null)?.toSet() ?: REMOTE_SECTIONS_OPEN_BY_DEFAULT
    set(value) = prefs.edit().putStringSet(KEY_REMOTE_OPEN, value).apply()

  /** The last [RECENT_COMMAND_LIMIT] console commands, newest first. */
  public var recentCommands: List<String>
    get() =
        prefs.getString(KEY_RECENT_COMMANDS, "").orEmpty().split(RECORD).filter { it.isNotBlank() }
    set(value) =
        prefs
            .edit()
            .putString(KEY_RECENT_COMMANDS, value.take(RECENT_COMMAND_LIMIT).joinToString(RECORD))
            .apply()

  /**
   * Trackpad feel.
   *
   * Clamped on the way OUT, not just on the way in. A value that is only validated when written
   * trusts every past version of this app and anyone with a rooted phone and a text editor; a
   * stored 0 here would give a pointer that never moves, which on screen is indistinguishable from
   * a Bluetooth link that never connected.
   */
  public var trackpadTuning: TrackpadTuning
    get() =
        TrackpadTuning(
            pointerPercent =
                TrackpadTuning.clampPercent(
                    prefs.getInt(KEY_POINTER_SPEED, TrackpadTuning.DEFAULT_PERCENT)),
            scrollPercent =
                TrackpadTuning.clampPercent(
                    prefs.getInt(KEY_SCROLL_SPEED, TrackpadTuning.DEFAULT_PERCENT)),
            dragHoldMillis =
                TrackpadTuning.clampDragHold(
                    prefs.getInt(KEY_DRAG_HOLD, TrackpadTuning.DEFAULT_DRAG_HOLD_MILLIS)),
        )
    set(value) =
        prefs
            .edit()
            .putInt(KEY_POINTER_SPEED, TrackpadTuning.clampPercent(value.pointerPercent))
            .putInt(KEY_SCROLL_SPEED, TrackpadTuning.clampPercent(value.scrollPercent))
            .putInt(KEY_DRAG_HOLD, TrackpadTuning.clampDragHold(value.dragHoldMillis))
            .apply()

  /**
   * Macros are stored as separator-delimited records.
   *
   * The separators are ASCII control characters precisely so that a macro's own label or shell
   * command - which can contain any printable character, including every plausible punctuation
   * delimiter - can never collide with them.
   */
  public var userMacros: List<Macro>
    get() =
        prefs
            .getString(KEY_MACROS, "")
            .orEmpty()
            .split(RECORD)
            .filter { it.isNotBlank() }
            .mapNotNull { record ->
              val parts = record.split(FIELD)
              if (parts.size < FIELD_COUNT) return@mapNotNull null
              Macro(
                  id = parts[0],
                  label = parts[1],
                  command = parts[2],
                  kind = runCatching { MacroKind.valueOf(parts[3]) }.getOrNull() ?: MacroKind.Ssh,
                  confirm = parts[4].toBooleanStrictOrNull() ?: false,
              )
            }
    set(value) {
      val encoded =
          value.joinToString(RECORD) { macro ->
            listOf(
                    macro.id,
                    macro.label,
                    macro.command,
                    macro.kind.name,
                    macro.confirm.toString(),
                )
                .joinToString(FIELD)
          }
      prefs.edit().putString(KEY_MACROS, encoded).apply()
    }

  public var vitruvianSpeakerMirror: Boolean
    get() = prefs.getBoolean(KEY_SPEAKER_MIRROR, false)
    set(value) = prefs.edit().putBoolean(KEY_SPEAKER_MIRROR, value).apply()

  /**
   * Whether this install has ever prompted for `POST_NOTIFICATIONS`, separating "not asked yet"
   * from "permanently denied" when Android reports `shouldShowRequestPermissionRationale == false`.
   */
  public var askedForNotifications: Boolean
    get() = prefs.getBoolean(KEY_ASKED_NOTIFICATIONS, false)
    set(value) = prefs.edit().putBoolean(KEY_ASKED_NOTIFICATIONS, value).apply()

  /** Whether crash reports are sent to Sentry. Default on; toggled on the Privacy screen. */
  public var sendCrashReports: Boolean
    get() = prefs.getBoolean(KEY_SEND_CRASH_REPORTS, true)
    set(value) = prefs.edit().putBoolean(KEY_SEND_CRASH_REPORTS, value).apply()

  /**
   * Whether this install has ever prompted for `BLUETOOTH_CONNECT`, separating "not asked yet" from
   * "permanently denied" when Android reports `shouldShowRequestPermissionRationale == false`.
   */
  public var askedForBluetooth: Boolean
    get() = prefs.getBoolean(KEY_ASKED_BLUETOOTH, false)
    set(value) = prefs.edit().putBoolean(KEY_ASKED_BLUETOOTH, value).apply()

  /**
   * The pairing code on screen, and when it runs out by the wall clock.
   *
   * Kept so that leaving the app and coming back shows the same code: someone may already have
   * typed it on the Mac, and a new one would never match. Not a secret worth guarding -- it is on
   * screen, works once, and only for a few minutes.
   */
  public var pairCode: String
    get() = prefs.getString(KEY_PAIR_CODE, "").orEmpty()
    set(value) = prefs.edit().putString(KEY_PAIR_CODE, value).apply()

  public var pairCodeExpiresAt: Long
    get() = prefs.getLong(KEY_PAIR_CODE_EXPIRES_AT, 0L)
    set(value) = prefs.edit().putLong(KEY_PAIR_CODE_EXPIRES_AT, value).apply()

  /** Whether the person closed the after-pairing setup checklist. */
  public var setupChecklistDismissed: Boolean
    get() = prefs.getBoolean(KEY_SETUP_CHECKLIST_DISMISSED, false)
    set(value) = prefs.edit().putBoolean(KEY_SETUP_CHECKLIST_DISMISSED, value).apply()

  /** Opt-in automatic clipboard sync when foregrounded or pushed from Mac. Default off. */
  public var clipboardSyncEnabled: Boolean
    get() = prefs.getBoolean(KEY_CLIPBOARD_SYNC, false)
    set(value) = prefs.edit().putBoolean(KEY_CLIPBOARD_SYNC, value).apply()

  /**
   * Stable per-install UUID used to key this handset in the Mac's multi-phone bridge table without
   * displacing other paired phones.
   */
  public val deviceId: String
    get() {
      val existing = prefs.getString(KEY_DEVICE_ID, "").orEmpty().trim()
      if (existing.isNotEmpty()) return existing
      val generated = java.util.UUID.randomUUID().toString()
      prefs.edit().putString(KEY_DEVICE_ID, generated).apply()
      return generated
    }

  /** User-editable phone display name sent in `POST /v1/phone/link`; blank falls back to model. */
  public var deviceName: String
    get() = prefs.getString(KEY_DEVICE_NAME, "").orEmpty()
    set(value) = prefs.edit().putString(KEY_DEVICE_NAME, value.trim()).apply()

  /** Whether Vitruvian Hub keeps the screen awake while displayed (`FLAG_KEEP_SCREEN_ON`). */
  public var hubKeepScreenOn: Boolean
    get() = prefs.getBoolean(KEY_HUB_KEEP_SCREEN_ON, true)
    set(value) = prefs.edit().putBoolean(KEY_HUB_KEEP_SCREEN_ON, value).apply()

  /** Whether Vitruvian Hub dims brightness to minimum when the Mac sleeps. */
  public var hubDimOnSleep: Boolean
    get() = prefs.getBoolean(KEY_HUB_DIM_ON_SLEEP, true)
    set(value) = prefs.edit().putBoolean(KEY_HUB_DIM_ON_SLEEP, value).apply()

  /** Last selected Vitruvian Hub profile/page filter (`""`, `profile:<id>`, or `pages:<ids>`). */
  public var hubSelectedShow: String
    get() = prefs.getString(KEY_HUB_SELECTED_SHOW, "").orEmpty()
    set(value) = prefs.edit().putString(KEY_HUB_SELECTED_SHOW, value.trim()).apply()

  /** Preferred trackpad/keyboard transport (`auto`, `hid`, `agent`). Default `auto`. */
  public var inputTransportMode: InputTransportMode
    get() =
        InputTransportMode.fromWire(
            prefs.getString(KEY_INPUT_TRANSPORT_MODE, InputTransportMode.Auto.wire))
    set(value) = prefs.edit().putString(KEY_INPUT_TRANSPORT_MODE, value.wire).apply()

  /** Opt-in live notification mirroring to the paired Mac. Default off. */
  public var notificationMirrorEnabled: Boolean
    get() = prefs.getBoolean(KEY_NOTIFICATION_MIRROR, false)
    set(value) = prefs.edit().putBoolean(KEY_NOTIFICATION_MIRROR, value).apply()

  /** Per-app notification filter mode (`all`, `allowlist`, `blocklist`). */
  public var notificationFilterMode: NotificationFilterMode
    get() = NotificationFilterMode.parse(prefs.getString(KEY_NOTIFICATION_FILTER_MODE, "all"))
    set(value) = prefs.edit().putString(KEY_NOTIFICATION_FILTER_MODE, value.wire).apply()

  /** Package names included in the local notification allowlist/blocklist. */
  public var notificationFilterPackages: Set<String>
    get() =
        CommsPolicy.decodePackageSet(
            prefs.getString(KEY_NOTIFICATION_FILTER_PACKAGES, "").orEmpty())
    set(value) =
        prefs
            .edit()
            .putString(KEY_NOTIFICATION_FILTER_PACKAGES, CommsPolicy.encodePackageSet(value))
            .apply()

  /** Opt-in live phone call state events (`telephony.state`) to the paired Mac. Default off. */
  public var telephonyMirrorEnabled: Boolean
    get() = prefs.getBoolean(KEY_TELEPHONY_MIRROR, false)
    set(value) = prefs.edit().putBoolean(KEY_TELEPHONY_MIRROR, value).apply()

  /** Opt-in live incoming SMS notifications (`sms.received`) to the paired Mac. Default off. */
  public var smsMirrorEnabled: Boolean
    get() = prefs.getBoolean(KEY_SMS_MIRROR, false)
    set(value) = prefs.edit().putBoolean(KEY_SMS_MIRROR, value).apply()

  private companion object {
    const val FIELD_COUNT = 5

    /** Keys the HomeSpeaker to Vitruvian Speaker rename retired, and the key each one became. */
    val RENAMED_BOOLEAN_KEYS: Map<String, String> =
        mapOf(
            "homeSpeakerSettingsExpanded" to KEY_SPEAKER_SETTINGS_EXPANDED,
            "homeSpeakerMirror" to KEY_SPEAKER_MIRROR,
        )
  }
}

/**
 * The saved announcement voice, read straight from prefs without building a [Persistence]: the
 * phone bridge service calls this off the main thread, and [Persistence]'s constructor runs
 * migrations that must not race the activity's.
 */
public fun readPhoneVoice(context: Context): String =
    context.applicationContext
        .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getString(KEY_PHONE_VOICE, "")
        .orEmpty()
        .trim()

/**
 * Thread-safe read of the opt-in clipboard sync switch without triggering Persistence migrations.
 */
public fun readClipboardSyncEnabled(context: Context): Boolean =
    context.applicationContext
        .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getBoolean(KEY_CLIPBOARD_SYNC, false)

public fun readNotificationMirrorEnabled(context: Context): Boolean =
    context.applicationContext
        .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getBoolean(KEY_NOTIFICATION_MIRROR, false)

public fun readNotificationFilterMode(context: Context): NotificationFilterMode =
    NotificationFilterMode.parse(
        context.applicationContext
            .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_NOTIFICATION_FILTER_MODE, "all"))

public fun readNotificationFilterPackages(context: Context): Set<String> =
    CommsPolicy.decodePackageSet(
        context.applicationContext
            .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_NOTIFICATION_FILTER_PACKAGES, "")
            .orEmpty())

public fun readTelephonyMirrorEnabled(context: Context): Boolean =
    context.applicationContext
        .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getBoolean(KEY_TELEPHONY_MIRROR, false)

public fun readSmsMirrorEnabled(context: Context): Boolean =
    context.applicationContext
        .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getBoolean(KEY_SMS_MIRROR, false)

/** Creates a [Persistence] backed by the app's Android [SharedPreferences]. */
public fun Persistence(context: Context): Persistence =
    Persistence(
        AndroidPrefsStore(
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)),
    )

private class AndroidPrefsStore(private val prefs: SharedPreferences) : PrefsStore {
  override fun contains(key: String): Boolean = prefs.contains(key)

  override fun getString(key: String, defValue: String?): String? = prefs.getString(key, defValue)

  override fun getStringSet(key: String, defValues: Set<String>?): Set<String>? =
      prefs.getStringSet(key, defValues)

  override fun getInt(key: String, defValue: Int): Int = prefs.getInt(key, defValue)

  override fun getLong(key: String, defValue: Long): Long = prefs.getLong(key, defValue)

  override fun getBoolean(key: String, defValue: Boolean): Boolean = prefs.getBoolean(key, defValue)

  override fun edit(): PrefsStore.Editor = AndroidEditor(prefs.edit())

  private class AndroidEditor(private val editor: SharedPreferences.Editor) : PrefsStore.Editor {
    override fun putString(key: String, value: String?): PrefsStore.Editor = apply {
      editor.putString(key, value)
    }

    override fun putStringSet(key: String, values: Set<String>?): PrefsStore.Editor = apply {
      editor.putStringSet(key, values)
    }

    override fun putInt(key: String, value: Int): PrefsStore.Editor = apply {
      editor.putInt(key, value)
    }

    override fun putLong(key: String, value: Long): PrefsStore.Editor = apply {
      editor.putLong(key, value)
    }

    override fun putBoolean(key: String, value: Boolean): PrefsStore.Editor = apply {
      editor.putBoolean(key, value)
    }

    override fun remove(key: String): PrefsStore.Editor = apply { editor.remove(key) }

    override fun apply() {
      editor.apply()
    }
  }
}
