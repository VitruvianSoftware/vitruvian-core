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

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

public class CommsPolicyTest {

  @Test
  public fun notificationMirrorRespectsOptInOngoingSecretAndFilters() {
    val selfPkg = "dev.vitruvian.remote"

    // Disabled by default -> never mirrors.
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            mirrorEnabled = false,
            filterMode = NotificationFilterMode.All,
            filteredPackages = emptySet(),
            packageName = "com.slack",
            selfPackageName = selfPkg,
            isOngoing = false,
            isSecretVisibility = false,
            category = "msg",
        ))

    // Self, ongoing, secret visibility, progress category -> blocked.
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            true, NotificationFilterMode.All, emptySet(), selfPkg, selfPkg, false, false, "msg"))
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            true, NotificationFilterMode.All, emptySet(), "com.slack", selfPkg, true, false, "msg"))
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            true, NotificationFilterMode.All, emptySet(), "com.slack", selfPkg, false, true, "msg"))
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            true,
            NotificationFilterMode.All,
            emptySet(),
            "com.slack",
            selfPkg,
            false,
            false,
            "progress"))

    // Allowlist mode: only listed packages pass.
    assertTrue(
        CommsPolicy.shouldMirrorNotification(
            true,
            NotificationFilterMode.Allowlist,
            setOf("com.slack"),
            "com.slack",
            selfPkg,
            false,
            false,
            "msg"))
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            true,
            NotificationFilterMode.Allowlist,
            setOf("com.slack"),
            "com.whatsapp",
            selfPkg,
            false,
            false,
            "msg"))

    // Blocklist mode: listed packages are excluded.
    assertFalse(
        CommsPolicy.shouldMirrorNotification(
            true,
            NotificationFilterMode.Blocklist,
            setOf("com.spam.app"),
            "com.spam.app",
            selfPkg,
            false,
            false,
            null))
    assertTrue(
        CommsPolicy.shouldMirrorNotification(
            true,
            NotificationFilterMode.Blocklist,
            setOf("com.spam.app"),
            "com.slack",
            selfPkg,
            false,
            false,
            null))
  }

  @Test
  public fun packageFilterCodecAndPhoneNormalization() {
    assertEquals("com.slack", CommsPolicy.parsePackageToken(" Com.Slack "))
    assertNull(CommsPolicy.parsePackageToken("invalid"))
    assertNull(CommsPolicy.parsePackageToken(""))

    val encoded = CommsPolicy.encodePackageSet(setOf("Com.WhatsApp", "com.slack", "bad"))
    assertEquals("com.slack\ncom.whatsapp", encoded)
    assertEquals(setOf("com.slack", "com.whatsapp"), CommsPolicy.decodePackageSet(encoded))

    assertEquals("+15551234567", CommsPolicy.normalizePhoneNumber("+1 (555) 123-4567"))
    assertEquals("5551234", CommsPolicy.normalizePhoneNumber("555-1234"))
  }

  @Test
  public fun telephonyEffectiveTierSeparatesMuteFromDeclineAndReply() {
    assertEquals(
        ToolTier.Act,
        BridgePolicy.effectiveTier(
            "phone.telephony.action",
            ToolTier.Outbound,
            listOf("action" to "mute_ringer"),
        ))
    assertEquals(
        ToolTier.Outbound,
        BridgePolicy.effectiveTier(
            "phone.telephony.action",
            ToolTier.Outbound,
            listOf("action" to "decline"),
        ))
    assertEquals(
        ToolTier.Outbound,
        BridgePolicy.effectiveTier(
            "phone.telephony.action",
            ToolTier.Outbound,
            listOf("action" to "reply_sms"),
        ))
    assertEquals(
        ToolTier.Read, BridgePolicy.effectiveTier("sms.threads", ToolTier.Read, emptyList()))
  }

  @Test
  public fun logSummaryRedactsNotificationContent() {
    val line = CommsPolicy.redactNotificationLogSummary("com.slack", "posted")
    assertEquals("notif posted pkg=com.slack", line)
  }

  @Test
  public fun mmsPartIdValidationMimeNormalizationAndGroupRecipients() {
    assertEquals("1234", CommsPolicy.parseNumericPartId(" 1234 "))
    assertNull(CommsPolicy.parseNumericPartId("0"))
    assertNull(CommsPolicy.parseNumericPartId("../1"))
    assertNull(CommsPolicy.parseNumericPartId("12a"))
    assertNull(CommsPolicy.parseNumericPartId(""))

    assertEquals("image/png", CommsPolicy.normalizeMmsImageMime("IMAGE/PNG"))
    assertEquals("image/jpeg", CommsPolicy.normalizeMmsImageMime("image/jpg"))
    assertEquals("image/gif", CommsPolicy.normalizeMmsImageMime("image/gif"))
    assertEquals("image/webp", CommsPolicy.normalizeMmsImageMime("image/webp"))
    assertNull(CommsPolicy.normalizeMmsImageMime("application/pdf"))
    assertNull(CommsPolicy.normalizeMmsImageMime("video/mp4"))

    assertEquals(
        listOf("+15551112222", "+15553334444", "+15556667777"),
        CommsPolicy.resolveSmsRecipients(
            "+15551112222, +15553334444",
            listOf("+15553334444", "+15556667777"),
        ))
  }
}
