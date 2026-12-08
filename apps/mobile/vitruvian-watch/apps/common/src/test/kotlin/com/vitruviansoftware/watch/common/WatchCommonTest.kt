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

package com.vitruviansoftware.watch.common

import dev.vitruvian.crashprivacy.DeviceField
import dev.vitruvian.design.a2ui.VitruvianA2uiNode
import dev.vitruvian.design.a2ui.VitruvianA2uiSurfaceModel
import dev.vitruvian.design.a2ui.VitruvianCatalogSpec
import io.sentry.Attachment
import io.sentry.Breadcrumb
import io.sentry.Hint
import io.sentry.MainEventProcessor
import io.sentry.OptionsContainer
import io.sentry.Sentry
import io.sentry.SentryEvent
import io.sentry.android.core.SentryAndroidOptions
import io.sentry.protocol.App
import io.sentry.protocol.DebugMeta
import io.sentry.protocol.Device
import io.sentry.protocol.FeatureFlag
import io.sentry.protocol.FeatureFlags
import io.sentry.protocol.OperatingSystem
import io.sentry.protocol.Request
import io.sentry.protocol.SentryRuntime
import io.sentry.protocol.SentryThread
import io.sentry.protocol.User
import io.sentry.util.Platform
import java.io.File
import java.util.EnumSet
import java.util.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WatchCommonTest {

  @Test
  fun homelabGaugeReflectsHealthyAndAlertStates() {
    val healthy =
        HomelabSummary(
                readyNodes = 3,
                totalNodes = 3,
                healthyPods = 94,
                totalPods = 94,
                firingAlerts = 0,
            )
            .deriveGauge()
    assertEquals("100%", healthy.shortText)
    assertEquals(100f, healthy.value, 0.01f)
    assertEquals(PulseTone.Healthy, healthy.tone)

    val degraded =
        HomelabSummary(
                readyNodes = 3,
                totalNodes = 3,
                healthyPods = 90,
                totalPods = 94,
                firingAlerts = 2,
            )
            .deriveGauge()
    assertEquals("2!", degraded.shortText)
    assertEquals(PulseTone.Critical, degraded.tone)
    assertTrue(degraded.value < 80f)
  }

  @Test
  fun mergeQueueGaugeTracksQueuedAndFailingPrs() {
    val queued = MergeQueueSummary(openPrs = 4, queuedPrs = 1, failingPrs = 0).deriveGauge()
    assertEquals("1Q", queued.shortText)
    assertEquals(PulseTone.Warning, queued.tone)
    assertEquals(100f, queued.value, 0.01f)

    val failing = MergeQueueSummary(openPrs = 4, queuedPrs = 1, failingPrs = 1).deriveGauge()
    assertEquals("1✗", failing.shortText)
    assertEquals(PulseTone.Critical, failing.tone)
    assertEquals(75f, failing.value, 0.01f)
  }

  @Test
  fun roborockGaugeFormatsCleaningAndDockedStates() {
    val cleaning =
        RoborockSummary(
                state = "cleaning",
                batteryPercent = 86,
                roomName = "Lake Office",
                cleanAreaSqm = 18,
            )
            .deriveGauge()
    assertEquals("CLN", cleaning.shortText)
    assertEquals(PulseTone.Warning, cleaning.tone)
    assertTrue(cleaning.longText.contains("Lake Office"))

    val docked = RoborockSummary(state = "docked", batteryPercent = 100).deriveGauge()
    assertEquals("100%", docked.shortText)
    assertEquals(PulseTone.Healthy, docked.tone)
  }

  @Test
  fun rotaryVolumeAccumulatorIntegratesFractionalCrownScrollAndUnmutes() {
    val acc = RotaryVolumeAccumulator(pixelsPerStep = 20f)

    // Sub-detent scroll should not step volume yet.
    val step0 = acc.onScroll(currentVolume = 40, muted = true, scrollPixels = 12f)
    assertEquals(40, step0.newVolume)
    assertEquals(0, step0.deltaSteps)
    assertFalse(step0.unmuted)

    // Crossing the 20px detent steps volume +1 and unmutes.
    val step1 = acc.onScroll(currentVolume = 40, muted = true, scrollPixels = 10f)
    assertEquals(41, step1.newVolume)
    assertEquals(1, step1.deltaSteps)
    assertTrue(step1.unmuted)

    // Reversing direction clears residual and clamps at bounds.
    val stepDown = acc.onScroll(currentVolume = 1, muted = false, scrollPixels = -60f)
    assertEquals(0, stepDown.newVolume)
    assertEquals(-1, stepDown.deltaSteps)
  }

  @Test
  fun speakerRoomAndRoborockPayloadsMatchCliAndMcpContracts() {
    assertEquals(
        "speaker-broadcast --enable --set-target lake_office",
        SpeakerRoom.LAKE_OFFICE.toSpeakerBroadcastCliCommand(),
    )
    assertEquals(
        "speaker-broadcast --disable",
        SpeakerRoom.MUTE.toSpeakerBroadcastCliCommand(),
    )
    assertEquals(
        """{"tool":"roborock","action":"clean_room_office","segmentId":16}""",
        RoborockAction.CLEAN_OFFICE.toJsonPayload(),
    )
  }

  @Test
  fun voiceRouterSelectsSpecialistAgentAndEncodesApprovals() {
    val ridgeReq = VoiceAgentRouter.route("Check why pod grafana is flapping in k3s")
    assertEquals(SpecialistAgent.RIDGE, ridgeReq.routedAgent)

    val scoutReq = VoiceAgentRouter.route("Enqueue pull request 3839 in merge queue")
    assertEquals(SpecialistAgent.SCOUT, scoutReq.routedAgent)

    val atlasReq = VoiceAgentRouter.route("Preview pulumi gateway route changes")
    assertEquals(SpecialistAgent.ATLAS, atlasReq.routedAgent)

    val item =
        PendingApprovalItem(
            id = "pr-3839",
            title = "PR #3839",
            subtitle = "Daytona Platinum 126506",
            agent = SpecialistAgent.SCOUT,
            prNumber = 3839,
        )
    assertEquals(
        """{"itemId":"pr-3839","decision":"approve_enqueue","agent":"scout","prNumber":3839}""",
        VoiceAgentRouter.encodeApproval(item, ApprovalDecision.APPROVE_AND_ENQUEUE),
    )
  }

  private fun resolvePath(rel: String): File {
    val direct = File(rel)
    if (direct.exists()) return direct
    val base = System.getenv("TEST_SRCDIR") ?: error("TEST_SRCDIR unset and missing $rel")
    return listOf("_main", "vitruvian_core", "")
        .map { sub -> if (sub.isEmpty()) File(base, rel) else File(File(base, sub), rel) }
        .firstOrNull { it.exists() } ?: error("Runfile not found: $rel")
  }

  @Test
  fun watchManifestsDisableSentryAutoInit() {
    val manifests =
        listOf(
            "apps/mobile/vitruvian-watch/apps/common/src/main/AndroidManifest.xml",
            "apps/mobile/vitruvian-watch/apps/code/src/main/AndroidManifest.xml",
            "apps/mobile/vitruvian-watch/apps/home-control/src/main/AndroidManifest.xml",
            "apps/mobile/vitruvian-watch/apps/remote/src/main/AndroidManifest.xml",
            "apps/mobile/vitruvian-watch/apps/vitruvian-pulse/src/main/AndroidManifest.xml",
        )
    val pattern =
        Regex("""<meta-data[^>]*android:name="io\.sentry\.auto-init"[^>]*android:value="false"""")
    for (manifestPath in manifests) {
      val manifest = resolvePath(manifestPath).readText()
      assertTrue(
          "Missing io.sentry.auto-init=false in $manifestPath", pattern.containsMatchIn(manifest))
    }
  }

  @Test
  fun watchSentryStripsDeviceAndOsContextsAndMatchesOriginMainReleaseEnvDsn() {
    assertEquals(EnumSet.of(DeviceField.APP_VERSION), WatchSentry.KEPT_DEVICE_FIELDS)

    val defaultOptions = SentryAndroidOptions()
    WatchSentry.configureOptions(options = defaultOptions)
    assertEquals(WatchSentry.DEFAULT_DSN, defaultOptions.dsn)
    assertEquals("vitruvian-watch@1.0", defaultOptions.release)
    assertEquals("production", defaultOptions.environment)

    for (appName in
        listOf(
            "vitruvian-watch-code",
            "vitruvian-watch-home",
            "vitruvian-watch-remote",
            "vitruvian-pulse",
        )) {
      val options =
          SentryAndroidOptions().apply {
            distinctId = "pre-existing-id"
            setTag("device.model", "Pixel Watch 3")
            setTag("os.version", "14")
          }
      WatchSentry.configureOptions(
          options = options,
          appName = appName,
          dsn = "https://public@127.0.0.1:1/0",
      )

      assertEquals("https://public@127.0.0.1:1/0", options.dsn)
      assertEquals("$appName@1.0", options.release)
      assertEquals("production", options.environment)
      assertTrue(options.dataCollection.isExplicitlyConfigured)
      assertFalse(options.dataCollectionResolver.isUserInfo)
      assertNull(options.distinctId)
      assertEquals(0, options.maxBreadcrumbs)
      assertTrue(options.tags.isEmpty())

      val event =
          SentryEvent(RuntimeException("boom")).apply {
            addBreadcrumb(Breadcrumb.info("tap"))
            user =
                User().apply {
                  id = "install-id"
                  email = "user@example.com"
                }
            dist = "1"
            setTag("device.model", "Pixel Watch 3")
            setTag("os.version", "14")
            setTag("isSideLoaded", "true")
            setExtra("secret", "x")
            debugMeta = DebugMeta()
            serverName = "james-macbook-pro"
            threads = listOf(SentryThread().apply { name = "main" })
            setModule("io.sentry:sentry", "8.64.0")
            request = Request().apply { url = "http://10.0.2.2:7499/v1/state" }
            contexts.setApp(
                App().apply {
                  appVersion = "1.0"
                  permissions = mapOf("VIBRATE" to "granted")
                })
            contexts.setDevice(
                Device().apply {
                  model = "Pixel Watch 3"
                  screenWidthPixels = 454
                  screenHeightPixels = 454
                  memorySize = 2_147_483_648L
                  manufacturer = "Google"
                  timezone = TimeZone.getTimeZone("UTC")
                })
            contexts.setOperatingSystem(
                OperatingSystem().apply {
                  name = "Android"
                  version = "14"
                  kernelVersion = "6.1"
                })
            contexts.setRuntime(SentryRuntime().apply { name = "ART" })
            contexts.setFeatureFlags(FeatureFlags(listOf(FeatureFlag("flag", true))))
          }
      val hint = Hint().apply { addAttachment(Attachment(byteArrayOf(1), "a.txt")) }
      val processed = MainEventProcessor(options).process(event, hint)
      val sanitized = options.beforeSend!!.execute(processed, hint)!!

      assertEquals("$appName@1.0", sanitized.release)
      assertEquals("production", sanitized.environment)
      assertNull(sanitized.user)
      assertNull(sanitized.breadcrumbs)
      assertNull(sanitized.dist)
      assertTrue(sanitized.extras.isNullOrEmpty())
      assertNull(sanitized.debugMeta)
      // What 7.14 sent on origin/main and these apps must no longer send.
      assertNull(sanitized.serverName)
      assertTrue(sanitized.threads.isNullOrEmpty())
      assertNull(sanitized.getModule("io.sentry:sentry"))
      assertNull(sanitized.request)
      assertNull(sanitized.tags)
      assertTrue(sanitized.contexts.isEmpty())
      assertNull(sanitized.contexts.device)
      assertNull(sanitized.contexts.operatingSystem)
      assertNull(sanitized.contexts.app)
      assertNull(sanitized.contexts.runtime)
      assertNull(sanitized.contexts.featureFlags)
      assertTrue(hint.attachments.isEmpty())
    }
  }

  @Test
  fun watchSentryInitializesWhenPlatformIsAndroid() {
    val isAndroidField =
        Platform::class.java.getDeclaredField("isAndroid").apply { isAccessible = true }
    val originalIsAndroid = isAndroidField.getBoolean(null)
    try {
      isAndroidField.setBoolean(null, true)
      val thrown =
          try {
            Sentry.init { opts -> opts.dsn = "https://public@127.0.0.1:1/0" }
            null
          } catch (e: IllegalArgumentException) {
            e
          }
      assertNotNull(thrown)
      assertTrue(thrown!!.message!!.contains("SentryAndroid.init"))

      Sentry.init(
          OptionsContainer.create(SentryAndroidOptions::class.java),
          { opts ->
            WatchSentry.configureOptions(
                options = opts,
                appName = "vitruvian-watch-test",
                dsn = "https://public@127.0.0.1:1/0",
            )
          },
          true,
      )
      assertTrue(Sentry.isEnabled())
      assertEquals("vitruvian-watch-test@1.0", Sentry.getCurrentScopes().options.release)
      assertEquals(0, Sentry.getCurrentScopes().options.maxBreadcrumbs)
    } finally {
      Sentry.close()
      isAndroidField.setBoolean(null, originalIsAndroid)
    }
  }

  @Test
  fun a2uiTrustCatalogAllowlistValidatesKnownAndRejectsUnknownComponents() {
    for (component in VitruvianCatalogSpec.SUPPORTED_COMPONENTS) {
      assertTrue(
          "Expected $component to be allowlisted",
          WatchA2uiTrustCatalog.validateComponent(component),
      )
    }

    assertFalse(WatchA2uiTrustCatalog.validateComponent("RawHtml"))
    assertFalse(WatchA2uiTrustCatalog.validateComponent("WebView"))
    assertFalse(WatchA2uiTrustCatalog.validateComponent(""))

    val unknownRes =
        WatchA2uiTrustCatalog.validateComponent(
            "ScriptTag",
            mapOf("src" to "https://evil.example/x.js"),
        )
    assertFalse(unknownRes.valid)
    assertTrue(unknownRes.errors.first().contains("Unsupported A2UI component type"))

    val missingProps =
        WatchA2uiTrustCatalog.validateComponent(
            "VStatus",
            mapOf("signal" to "ok"),
        )
    assertFalse(missingProps.valid)
    assertTrue(missingProps.errors.first().contains("missing required prop \"text\""))

    val validCard =
        WatchA2uiTrustCatalog.validateComponent(
            "VCard",
            mapOf("title" to "PR #3839", "child" to "status"),
        )
    assertTrue(validCard.valid)
  }

  @Test
  fun a2uiPathResolutionResolvesJsonPointersAndBlocksPrototypeKeys() {
    val dataModel =
        mapOf(
            "pr" to
                mapOf(
                    "number" to 3839,
                    "title" to "Wire trust catalog",
                    "checks" to listOf(mapOf("status" to "ok"), mapOf("status" to "warn")),
                ),
            "a/b" to mapOf("c~d" to "escaped"),
        )

    assertEquals(dataModel, WatchA2uiTrustCatalog.resolvePath("/", dataModel))
    assertEquals("Wire trust catalog", WatchA2uiTrustCatalog.resolvePath("/pr/title", dataModel))
    assertEquals("warn", WatchA2uiTrustCatalog.resolvePath("/pr/checks/1/status", dataModel))
    assertEquals("escaped", WatchA2uiTrustCatalog.resolvePath("/a~1b/c~0d", dataModel))

    assertNull(WatchA2uiTrustCatalog.resolvePath("pr/title", dataModel))
    assertNull(WatchA2uiTrustCatalog.resolvePath("/pr/missing", dataModel))
    assertNull(WatchA2uiTrustCatalog.resolvePath("/pr/checks/99", dataModel))
    assertNull(WatchA2uiTrustCatalog.resolvePath("/__proto__/polluted", dataModel))
    assertNull(WatchA2uiTrustCatalog.resolvePath("/constructor/prototype", dataModel))
    assertNull(WatchA2uiTrustCatalog.resolvePath("/prototype", dataModel))

    assertEquals(
        "Wire trust catalog",
        WatchA2uiTrustCatalog.resolveValue(mapOf("path" to "/pr/title"), dataModel),
    )
    assertEquals(
        "literal-fallback",
        WatchA2uiTrustCatalog.resolveValue(mapOf("literal" to "literal-fallback"), dataModel),
    )
    assertEquals("inline", WatchA2uiTrustCatalog.resolveValue("inline", dataModel))

    val resolvedCtx =
        WatchA2uiTrustCatalog.resolveActionContext(
            mapOf(
                "prNumber" to mapOf("path" to "/pr/number"),
                "mode" to mapOf("literal" to "merge-queue"),
                "__proto__" to "blocked",
            ),
            dataModel,
        ) as Map<*, *>
    assertEquals(3839, resolvedCtx["prNumber"])
    assertEquals("merge-queue", resolvedCtx["mode"])
    assertFalse(resolvedCtx.containsKey("__proto__"))
  }

  @Test
  fun a2uiSurfaceParserAndValidatorFailClosedOnUnknownCatalogUnknownComponentAndCycles() {
    val json =
        """
        {
          "surfaceId": "watch-pr-3839",
          "catalogId": "https://vitruviansoftware.dev/a2ui/catalog/v1",
          "rootId": "root",
          "dataModel": {
            "pr": { "title": "PR #3839", "status": "ok" }
          },
          "components": [
            { "id": "root", "component": "VCard", "title": { "path": "/pr/title" }, "children": ["st", "act"] },
            { "id": "st", "component": "VStatus", "signal": { "path": "/pr/status" }, "text": "passing" },
            { "id": "act", "component": "VActionRow", "actions": [{ "id": "approve", "label": "Enqueue", "action": "approve_enqueue", "confirmTap": true }] }
          ]
        }
        """
            .trimIndent()

    val parsed = WatchA2uiSurfaceParser.parse(json)
    assertTrue(parsed is WatchA2uiParseResult.Success)
    val surface = (parsed as WatchA2uiParseResult.Success).surface
    val validation = WatchA2uiTrustCatalog.validateSurface(surface)
    assertTrue(validation.valid)
    assertTrue(validation.errors.isEmpty())
    assertEquals("root", validation.rootId)

    val unknownCatalog =
        WatchA2uiTrustCatalog.validateSurface(
            surface.copy(catalogId = "https://untrusted.example/a2ui/v1"),
        )
    assertFalse(unknownCatalog.valid)
    assertTrue(unknownCatalog.errors.first().contains("Unsupported A2UI catalog"))

    val unknownComponentSurface =
        VitruvianA2uiSurfaceModel(
            surfaceId = "unsafe-surface",
            catalogId = VitruvianCatalogSpec.CATALOG_ID,
            rootId = "root",
            components =
                listOf(
                    VitruvianA2uiNode(
                        id = "root",
                        component = "VColumn",
                        props = mapOf("children" to listOf("evil")),
                    ),
                    VitruvianA2uiNode(
                        id = "evil",
                        component = "RawHtml",
                        props = mapOf("html" to "<script>alert(1)</script>"),
                    ),
                ),
        )
    val unknownCompValidation = WatchA2uiTrustCatalog.validateSurface(unknownComponentSurface)
    assertFalse(unknownCompValidation.valid)
    assertTrue("evil" in unknownCompValidation.invalidNodeIds)
    assertTrue(
        unknownCompValidation.errors.any { it.contains("Unsupported A2UI component type") },
    )

    val cyclicSurface =
        VitruvianA2uiSurfaceModel(
            surfaceId = "cyclic-surface",
            catalogId = VitruvianCatalogSpec.CATALOG_ID,
            rootId = "a",
            components =
                listOf(
                    VitruvianA2uiNode("a", "VColumn", mapOf("children" to listOf("b"))),
                    VitruvianA2uiNode("b", "VColumn", mapOf("children" to listOf("a"))),
                ),
        )
    val cycleValidation = WatchA2uiTrustCatalog.validateSurface(cyclicSurface)
    assertFalse(cycleValidation.valid)
    assertTrue(cycleValidation.errors.any { it.contains("Cyclic A2UI reference") })

    val prCard =
        WatchA2uiApprovalCards.forPendingApproval(
            PendingApprovalItem(
                id = "pr-3839",
                title = "PR #3839",
                subtitle = "Daytona Platinum 126506",
                agent = SpecialistAgent.SCOUT,
                prNumber = 3839,
            ),
        )
    assertTrue(WatchA2uiTrustCatalog.validateSurface(prCard).valid)

    val voiceCard =
        WatchA2uiApprovalCards.forVoiceDispatch(
            VoiceAgentRouter.route("Enqueue pull request 3839"),
        )
    assertTrue(WatchA2uiTrustCatalog.validateSurface(voiceCard).valid)
  }

  @Test
  fun twoTapConfirmControllerEnforcesFourSecondArmedWindowAndSensitiveDefaults() {
    assertEquals(4_000L, VitruvianCatalogSpec.CONFIRM_TAP_WINDOW_MS)
    assertTrue(WatchA2uiTrustCatalog.requiresConfirmTap("approve_enqueue", null))
    assertTrue(WatchA2uiTrustCatalog.requiresConfirmTap("dispatch_agent", null))
    assertTrue(WatchA2uiTrustCatalog.requiresConfirmTap("custom_action", true))
    assertFalse(WatchA2uiTrustCatalog.requiresConfirmTap("hold_pr", false))

    val controller = TwoTapConfirmController()
    assertNull(controller.armedActionId)

    // First tap arms the action for 4,000 ms without dispatching.
    val first = controller.onActionTap("approve-pr-3839", confirmTap = true, nowMs = 10_000L)
    assertTrue(first is TwoTapConfirmController.TapOutcome.Armed)
    assertEquals(14_000L, (first as TwoTapConfirmController.TapOutcome.Armed).expiresAtMs)
    assertTrue(controller.isArmed("approve-pr-3839", nowMs = 12_500L))
    assertEquals(1_500L, controller.remainingMs("approve-pr-3839", nowMs = 12_500L))

    // Second tap within 4,000 ms dispatches and clears the armed state.
    val second = controller.onActionTap("approve-pr-3839", confirmTap = true, nowMs = 13_999L)
    assertTrue(second is TwoTapConfirmController.TapOutcome.Dispatched)
    assertNull(controller.armedActionId)
    assertFalse(controller.isArmed("approve-pr-3839", nowMs = 14_000L))

    // Re-arming and letting > 4,000 ms elapse expires instead of dispatching on the next tap.
    controller.onActionTap("dispatch-scout", confirmTap = true, nowMs = 20_000L)
    assertFalse(controller.isArmed("dispatch-scout", nowMs = 24_001L))
    assertTrue(controller.expireIfElapsed(nowMs = 24_001L))
    val expiredNextTap =
        controller.onActionTap("dispatch-scout", confirmTap = true, nowMs = 24_001L)
    assertTrue(expiredNextTap is TwoTapConfirmController.TapOutcome.Armed)

    // Non-confirmTap actions dispatch immediately and clear any armed action.
    val immediate = controller.onActionTap("hold-pr-3839", confirmTap = false, nowMs = 25_000L)
    assertTrue(immediate is TwoTapConfirmController.TapOutcome.Dispatched)
    assertNull(controller.armedActionId)
  }
}
