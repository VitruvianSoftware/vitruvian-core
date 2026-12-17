// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation
import os.log
import UserNotifications
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianToolProtocol

package enum Notifier {
    package static let whatsAppOrganizerUndoActionIdentifier =
        "com.vitruviansoftware.vitruvian.notification.whatsapp-organizer.undo"
    private static let whatsAppOrganizerTransactionKey =
        "com.vitruviansoftware.vitruvian.notification.whatsapp-organizer.transaction"
    /// A tool notice's click target, in its notification's `userInfo`.
    private static let toolNoticeToolKey = "com.vitruviansoftware.vitruvian.notification.tool"
    private static let toolNoticePanelKey = "com.vitruviansoftware.vitruvian.notification.tool.panel"
    private static let toolNoticeBlockKey = "com.vitruviansoftware.vitruvian.notification.tool.block"
    private static let whatsAppOrganizerCategoryIdentifier =
        "com.vitruviansoftware.vitruvian.notification.whatsapp-organizer"
    private static let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "atrium",
                                    category: "notifications")

    package static func requestPermission() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { granted, error in
            // A denied prompt is the user's call; a request that ERRORS means
            // notifications silently cannot work at all — leave a trace so
            // that state is diagnosable instead of invisible.
            if let error {
                log.error("notification authorization failed: \(error.localizedDescription, privacy: .public)")
            } else if !granted {
                log.notice("notification authorization not granted")
            }
        }
    }

    /// Reports on the main queue whether Notification Center accepted the request.
    package static func post(title: String, body: String,
                             completion: (@MainActor @Sendable (Bool) -> Void)? = nil) {
        post(title: title, body: body, categoryIdentifier: nil, userInfo: [:], completion: completion)
    }

    package static func postWhatsAppOrganization(title: String,
                                         body: String,
                                         undoTitle: String,
                                         transactionID: UUID) {
        let center = UNUserNotificationCenter.current()
        let undo = UNNotificationAction(
            identifier: whatsAppOrganizerUndoActionIdentifier,
            title: undoTitle,
            options: [.foreground])
        center.setNotificationCategories([
            UNNotificationCategory(identifier: whatsAppOrganizerCategoryIdentifier,
                                   actions: [undo], intentIdentifiers: [], options: []),
        ])
        post(title: title, body: body,
             categoryIdentifier: whatsAppOrganizerCategoryIdentifier,
             userInfo: [whatsAppOrganizerTransactionKey: transactionID.uuidString])
    }

    /// A tool's notice that a click hands back to the tool (`notify.notice.tap`).
    package static func postToolNotice(title: String, body: String, tool: String, tap: NoticeTap) {
        post(title: title, body: body, categoryIdentifier: nil, userInfo: toolNoticeUserInfo(tool: tool, tap: tap))
    }

    /// The tool and tap a click on a tool notice's notification names; nil
    /// for any other notification, and for an action other than the click.
    package static func toolNoticeTap(from response: UNNotificationResponse) -> (tool: String, tap: NoticeTap)? {
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier else { return nil }
        return toolNoticeTap(userInfo: response.notification.request.content.userInfo)
    }

    package static func toolNoticeTap(userInfo: [AnyHashable: Any]) -> (tool: String, tap: NoticeTap)? {
        guard let tool = userInfo[toolNoticeToolKey] as? String,
              let panel = userInfo[toolNoticePanelKey] as? String,
              let block = userInfo[toolNoticeBlockKey] as? String else { return nil }
        return (tool, NoticeTap(panel: panel, block: block))
    }

    package static func toolNoticeUserInfo(tool: String, tap: NoticeTap) -> [AnyHashable: Any] {
        [toolNoticeToolKey: tool, toolNoticePanelKey: tap.panel, toolNoticeBlockKey: tap.block]
    }

    package static func whatsAppOrganizerTransactionID(from response: UNNotificationResponse) -> UUID? {
        guard response.actionIdentifier == whatsAppOrganizerUndoActionIdentifier,
              let raw = response.notification.request.content.userInfo[
                whatsAppOrganizerTransactionKey] as? String else { return nil }
        return UUID(uuidString: raw)
    }

    private static func post(title: String,
                             body: String,
                             categoryIdentifier: String?,
                             userInfo: [AnyHashable: Any],
                             completion: (@MainActor @Sendable (Bool) -> Void)? = nil) {
        // Notification Center answers on its own queue; the caller hears on the main one.
        @Sendable func finish(accepted: Bool) {
            guard let completion else { return }
            DispatchQueue.main.async { MainActor.assumeIsolated { completion(accepted) } }
        }

        let center = UNUserNotificationCenter.current()
        center.getNotificationSettings { settings in
            guard settings.authorizationStatus == .authorized
                || settings.authorizationStatus == .provisional else {
                log.notice("notification dropped: authorization status \(settings.authorizationStatus.rawValue)")
                finish(accepted: false)
                return
            }
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            if let categoryIdentifier { content.categoryIdentifier = categoryIdentifier }
            content.userInfo = userInfo
            let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
            center.add(request) { error in
                if let error {
                    log.error("notification delivery failed: \(error.localizedDescription, privacy: .public)")
                }
                finish(accepted: error == nil)
            }
        }
    }
}
