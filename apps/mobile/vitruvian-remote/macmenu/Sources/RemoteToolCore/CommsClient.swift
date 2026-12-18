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

import AppKit
import Foundation
import ImageIO
import RemoteMenuCore

public struct PhoneNotificationItem: Decodable, Equatable, Sendable {
    public var key: String
    public var app: String
    public var package: String
    public var title: String
    public var text: String
    public var when: String
    public var canReply: Bool
    public var ongoing: Bool
    public var deviceId: String?

    public init(
        key: String,
        app: String,
        package: String,
        title: String,
        text: String,
        when: String = "",
        canReply: Bool = false,
        ongoing: Bool = false,
        deviceId: String? = nil
    ) {
        self.key = key
        self.app = app
        self.package = package
        self.title = title
        self.text = text
        self.when = when
        self.canReply = canReply
        self.ongoing = ongoing
        self.deviceId = deviceId
    }

    enum CodingKeys: String, CodingKey {
        case key, app, package, title, text, when, ongoing
        case canReply = "can_reply"
        case deviceId = "device_id"
    }
}

public struct SmsThreadItem: Decodable, Equatable, Sendable {
    public var threadId: String
    public var address: String
    public var addresses: [String]?
    public var contactName: String
    public var snippet: String
    public var date: String
    public var unreadCount: Int

    public init(
        threadId: String,
        address: String,
        addresses: [String]? = nil,
        contactName: String = "",
        snippet: String = "",
        date: String = "",
        unreadCount: Int = 0
    ) {
        self.threadId = threadId
        self.address = address
        self.addresses = addresses
        self.contactName = contactName
        self.snippet = snippet
        self.date = date
        self.unreadCount = unreadCount
    }

    public var resolvedAddresses: [String] {
        let list = (addresses ?? []).map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
        if !list.isEmpty { return list }
        let single = address.trimmingCharacters(in: .whitespacesAndNewlines)
        return single.isEmpty ? [] : [single]
    }

    public var displayTitle: String {
        if !contactName.isEmpty { return contactName }
        let addrs = resolvedAddresses
        return addrs.isEmpty ? address : addrs.joined(separator: ", ")
    }

    enum CodingKeys: String, CodingKey {
        case address, addresses, snippet, date
        case threadId = "thread_id"
        case contactName = "contact_name"
        case unreadCount = "unread_count"
    }
}

public struct MmsPartItem: Decodable, Equatable, Sendable {
    public var partId: String?
    public var mime: String
    public var size: Int64

    public init(partId: String? = nil, mime: String, size: Int64 = 0) {
        self.partId = partId
        self.mime = mime
        self.size = size
    }

    public var isImage: Bool {
        mime.trimmingCharacters(in: .whitespacesAndNewlines).lowercased().hasPrefix("image/")
    }

    enum CodingKeys: String, CodingKey {
        case mime, size
        case partId = "part_id"
    }
}

public enum SmsImagePreview {
    public static let maxPreviewPixelSize = 320
    public static let maxPreviewBase64Bytes = 32 * 1024
    public static let maxPageInlineImageBytes = 140 * 1024

    /// Builds an Atrium-compatible (`image/png` or `image/jpeg`) thumbnail data URL bounded by `maxBase64Bytes`.
    public static func makePreviewDataURL(
        mime: String,
        base64: String,
        maxBase64Bytes: Int = maxPreviewBase64Bytes
    ) -> String? {
        let normalized = mime.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard let rawData = Data(base64Encoded: base64), !rawData.isEmpty else {
            return nil
        }
        if (normalized == "image/png" || normalized == "image/jpeg"),
           base64.utf8.count <= maxBase64Bytes
        {
            return "data:\(normalized);base64,\(base64)"
        }

        let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
        let cgSource = CGImageSourceCreateWithData(rawData as CFData, sourceOptions)

        for pixelSize in [maxPreviewPixelSize, 200, 128, 64] {
            guard let cgImage = thumbnailCGImage(
                rawData: rawData,
                cgSource: cgSource,
                maxPixelSize: pixelSize
            ) else {
                continue
            }
            let rep = NSBitmapImageRep(cgImage: cgImage)
            for quality in [0.72, 0.5, 0.3] {
                if let jpegData = rep.representation(
                    using: .jpeg,
                    properties: [.compressionFactor: quality]
                ), !jpegData.isEmpty {
                    let b64 = jpegData.base64EncodedString()
                    if b64.utf8.count <= maxBase64Bytes {
                        return "data:image/jpeg;base64,\(b64)"
                    }
                }
            }
            if let pngData = rep.representation(using: .png, properties: [:]), !pngData.isEmpty {
                let b64 = pngData.base64EncodedString()
                if b64.utf8.count <= maxBase64Bytes {
                    return "data:image/png;base64,\(b64)"
                }
            }
        }
        return nil
    }

    private static func thumbnailCGImage(
        rawData: Data,
        cgSource: CGImageSource?,
        maxPixelSize: Int
    ) -> CGImage? {
        var decoded: CGImage?
        if let cgSource {
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
            ]
            decoded = CGImageSourceCreateThumbnailAtIndex(cgSource, 0, options as CFDictionary)
                ?? CGImageSourceCreateImageAtIndex(cgSource, 0, nil)
        }
        if decoded == nil, let nsImage = NSImage(data: rawData) {
            decoded = nsImage.cgImage(forProposedRect: nil, context: nil, hints: nil)
        }
        guard let sourceImage = decoded, sourceImage.width > 0, sourceImage.height > 0 else {
            return nil
        }

        let maxDim = max(sourceImage.width, sourceImage.height)
        let scale = maxDim > maxPixelSize ? Double(maxPixelSize) / Double(maxDim) : 1.0
        let targetW = max(1, Int((Double(sourceImage.width) * scale).rounded()))
        let targetH = max(1, Int((Double(sourceImage.height) * scale).rounded()))

        guard let context = CGContext(
            data: nil,
            width: targetW,
            height: targetH,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        ) else {
            return sourceImage
        }
        let rect = CGRect(x: 0, y: 0, width: targetW, height: targetH)
        context.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        context.fill(rect)
        context.interpolationQuality = .high
        context.draw(sourceImage, in: rect)
        return context.makeImage() ?? sourceImage
    }
}

public struct SmsAttachmentItem: Decodable, Equatable, Sendable {
    public var partId: String
    public var mime: String
    public var bytes: Int
    public var base64: String
    public var previewDataURL: String?

    public init(
        partId: String,
        mime: String,
        bytes: Int,
        base64: String,
        previewDataURL: String? = nil
    ) {
        self.partId = partId
        self.mime = mime
        self.bytes = bytes
        self.base64 = base64
        self.previewDataURL = previewDataURL ?? SmsImagePreview.makePreviewDataURL(mime: mime, base64: base64)
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let partId = try container.decode(String.self, forKey: .partId)
        let mime = try container.decode(String.self, forKey: .mime)
        let bytes = try container.decode(Int.self, forKey: .bytes)
        let base64 = try container.decode(String.self, forKey: .base64)
        self.init(partId: partId, mime: mime, bytes: bytes, base64: base64)
    }

    public var dataURL: String {
        previewDataURL ?? "data:\(mime);base64,\(base64)"
    }

    enum CodingKeys: String, CodingKey {
        case mime, bytes, base64
        case partId = "part_id"
    }
}

public struct SmsMessageItem: Decodable, Equatable, Sendable {
    public var id: String
    public var kind: String
    public var address: String
    public var addresses: [String]?
    public var body: String
    public var date: String
    public var direction: String
    public var read: Bool
    public var mmsParts: [MmsPartItem]?

    public init(
        id: String,
        kind: String = "sms",
        address: String = "",
        addresses: [String]? = nil,
        body: String,
        date: String = "",
        direction: String = "incoming",
        read: Bool = true,
        mmsParts: [MmsPartItem]? = nil
    ) {
        self.id = id
        self.kind = kind
        self.address = address
        self.addresses = addresses
        self.body = body
        self.date = date
        self.direction = direction
        self.read = read
        self.mmsParts = mmsParts
    }

    public var isOutgoing: Bool { direction == "outgoing" }

    enum CodingKeys: String, CodingKey {
        case id, kind, address, addresses, body, date, direction, read
        case mmsParts = "mms_parts"
    }
}

public struct PhoneContactItem: Decodable, Equatable, Sendable {
    public var id: String?
    public var name: String
    public var numbers: [String]
    public var emails: [String]

    public init(id: String? = nil, name: String, numbers: [String] = [], emails: [String] = []) {
        self.id = id
        self.name = name
        self.numbers = numbers
        self.emails = emails
    }
}

private struct NotificationsEnvelope: Decodable {
    var notifications: [PhoneNotificationItem]
}

private struct SmsThreadsEnvelope: Decodable {
    var threads: [SmsThreadItem]
}

private struct SmsMessagesEnvelope: Decodable {
    var messages: [SmsMessageItem]
}

private struct ContactsEnvelope: Decodable {
    var contacts: [PhoneContactItem]
}

public struct BatteryAlertSettings: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var thresholdPercent: Int
    public var triggered: Bool?
    public var lastAlertedPercent: Int?
    public var lastAlertedAt: String?

    public init(
        enabled: Bool = true,
        thresholdPercent: Int = 15,
        triggered: Bool? = nil,
        lastAlertedPercent: Int? = nil,
        lastAlertedAt: String? = nil
    ) {
        self.enabled = enabled
        self.thresholdPercent = min(50, max(5, thresholdPercent))
        self.triggered = triggered
        self.lastAlertedPercent = lastAlertedPercent
        self.lastAlertedAt = lastAlertedAt
    }

    enum CodingKeys: String, CodingKey {
        case enabled, triggered
        case thresholdPercent = "threshold_percent"
        case lastAlertedPercent = "last_alerted_percent"
        case lastAlertedAt = "last_alerted_at"
    }
}

public struct AppRuleItem: Codable, Equatable, Sendable {
    public var package: String
    public var mirror: Bool
    public var pauseMacMedia: Bool
    public var muteMac: Bool

    public init(
        package: String,
        mirror: Bool = true,
        pauseMacMedia: Bool = false,
        muteMac: Bool = false
    ) {
        self.package = package
        self.mirror = mirror
        self.pauseMacMedia = pauseMacMedia
        self.muteMac = muteMac
    }

    enum CodingKeys: String, CodingKey {
        case package, mirror
        case pauseMacMedia = "pause_mac_media"
        case muteMac = "mute_mac"
    }
}

public struct AppRulesState: Codable, Equatable, Sendable {
    public var callMuteMac: Bool
    public var mutedByCall: Bool?
    public var mutedByRule: Bool?
    public var rules: [AppRuleItem]

    public init(
        callMuteMac: Bool = false,
        mutedByCall: Bool? = nil,
        mutedByRule: Bool? = nil,
        rules: [AppRuleItem] = []
    ) {
        self.callMuteMac = callMuteMac
        self.mutedByCall = mutedByCall
        self.mutedByRule = mutedByRule
        self.rules = rules
    }

    enum CodingKeys: String, CodingKey {
        case rules
        case callMuteMac = "call_mute_mac"
        case mutedByCall = "muted_by_call"
        case mutedByRule = "muted_by_rule"
    }
}

/// Authenticated HTTP client for `macagent` Slice 2 Comms endpoints (`notifications`,
/// `telephony`, `sms`, `contacts`, `pausemusic`), low-battery alerts (`/v1/alerts/battery`),
/// and per-app auto-rules (`/v1/rules`).
public struct CommsClient: Sendable {
    private let http: ContinuityClient

    public init(
        baseURL: URL = AgentPaths.baseURL,
        tokenURL: URL,
        transport: ContinuityClient.Transport? = nil
    ) {
        self.http = ContinuityClient(baseURL: baseURL, tokenURL: tokenURL, transport: transport)
    }

    public init(continuityClient: ContinuityClient) {
        self.http = continuityClient
    }

    public func fetchNotifications(refresh: Bool = false) -> Result<[PhoneNotificationItem], ContinuityClient.ContinuityError> {
        let query = refresh ? [URLQueryItem(name: "refresh", value: "1")] : []
        return decode(NotificationsEnvelope.self, method: "GET", path: "/v1/phone/notifications", queryItems: query)
            .map(\.notifications)
    }

    public func dismissNotification(key: String) -> Result<Void, ContinuityClient.ContinuityError> {
        http.requestJSON(
            method: "POST",
            path: "/v1/phone/notifications/action",
            object: ["key": key, "action": "dismiss"]
        ).map { _ in () }
    }

    /// Opens a notification on the phone the way tapping it does, on display
    /// `displayID` (the phone mirror's hidden screen) when given.
    public func openNotification(key: String, displayID: Int?) -> Result<Void, ContinuityClient.ContinuityError> {
        var object: [String: Any] = ["key": key, "action": "open"]
        if let displayID { object["display_id"] = displayID }
        return http.requestJSON(method: "POST", path: "/v1/phone/notifications/action", object: object).map { _ in () }
    }

    public func replyNotification(key: String, text: String) -> Result<Void, ContinuityClient.ContinuityError> {
        http.requestJSON(
            method: "POST",
            path: "/v1/phone/notifications/action",
            object: ["key": key, "action": "reply", "text": text]
        ).map { _ in () }
    }

    public func callAction(
        action: String,
        number: String? = nil,
        text: String? = nil
    ) -> Result<Void, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = ["action": action]
        if let number, !number.isEmpty { obj["number"] = number }
        if let text, !text.isEmpty { obj["text"] = text }
        return http.requestJSON(method: "POST", path: "/v1/phone/call-action", object: obj).map { _ in () }
    }

    public func fetchSmsThreads(limit: Int = 30) -> Result<[SmsThreadItem], ContinuityClient.ContinuityError> {
        decode(
            SmsThreadsEnvelope.self,
            method: "GET",
            path: "/v1/phone/sms/threads",
            queryItems: [URLQueryItem(name: "limit", value: "\(limit)")]
        ).map(\.threads)
    }

    public func fetchSmsMessages(
        threadId: String,
        limit: Int = 50
    ) -> Result<[SmsMessageItem], ContinuityClient.ContinuityError> {
        decode(
            SmsMessagesEnvelope.self,
            method: "GET",
            path: "/v1/phone/sms/messages",
            queryItems: [
                URLQueryItem(name: "thread_id", value: threadId),
                URLQueryItem(name: "limit", value: "\(limit)"),
            ]
        ).map(\.messages)
    }

    public func fetchSmsAttachment(partId: String) -> Result<SmsAttachmentItem, ContinuityClient.ContinuityError> {
        decode(
            SmsAttachmentItem.self,
            method: "GET",
            path: "/v1/phone/sms/attachment",
            queryItems: [URLQueryItem(name: "part_id", value: partId)]
        )
    }

    public func sendSms(
        to: String,
        addresses: [String] = [],
        text: String,
        mediaBase64: String? = nil,
        mediaMime: String? = nil
    ) -> Result<Void, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = ["to": to, "text": text]
        if !addresses.isEmpty {
            obj["addresses"] = addresses
        }
        if let mediaBase64, !mediaBase64.isEmpty {
            obj["media_base64"] = mediaBase64
            if let mediaMime, !mediaMime.isEmpty {
                obj["media_mime"] = mediaMime
            }
        }
        return http.requestJSON(
            method: "POST",
            path: "/v1/phone/sms/send",
            object: obj
        ).map { _ in () }
    }

    public func searchContacts(query: String, limit: Int = 30) -> Result<[PhoneContactItem], ContinuityClient.ContinuityError> {
        var items = [URLQueryItem(name: "limit", value: "\(limit)")]
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            items.append(URLQueryItem(name: "q", value: trimmed))
        }
        return decode(ContactsEnvelope.self, method: "GET", path: "/v1/phone/contacts", queryItems: items)
            .map(\.contacts)
    }

    public func exportContactsVCard() -> Result<Data, ContinuityClient.ContinuityError> {
        http.requestData(method: "GET", path: "/v1/phone/contacts/vcard")
    }

    @discardableResult
    public func setPauseOnCall(enabled: Bool) -> Result<Void, ContinuityClient.ContinuityError> {
        http.requestJSON(
            method: "POST",
            path: "/v1/pausemusic",
            object: ["enabled": enabled]
        ).map { _ in () }
    }

    public func fetchBatteryAlert() -> Result<BatteryAlertSettings, ContinuityClient.ContinuityError> {
        decode(BatteryAlertSettings.self, method: "GET", path: "/v1/alerts/battery")
    }

    public func setBatteryAlert(
        enabled: Bool? = nil,
        thresholdPercent: Int? = nil
    ) -> Result<BatteryAlertSettings, ContinuityClient.ContinuityError> {
        var obj: [String: Any] = [:]
        if let enabled { obj["enabled"] = enabled }
        if let thresholdPercent { obj["threshold_percent"] = min(50, max(5, thresholdPercent)) }
        return decode(BatteryAlertSettings.self, method: "POST", path: "/v1/alerts/battery", object: obj)
    }

    public func fetchRules() -> Result<AppRulesState, ContinuityClient.ContinuityError> {
        decode(AppRulesState.self, method: "GET", path: "/v1/rules")
    }

    public func setCallMuteMac(enabled: Bool) -> Result<AppRulesState, ContinuityClient.ContinuityError> {
        decode(AppRulesState.self, method: "POST", path: "/v1/rules", object: ["call_mute_mac": enabled])
    }

    public func upsertRule(_ rule: AppRuleItem) -> Result<AppRulesState, ContinuityClient.ContinuityError> {
        let obj: [String: Any] = [
            "rule": [
                "package": rule.package,
                "mirror": rule.mirror,
                "pause_mac_media": rule.pauseMacMedia,
                "mute_mac": rule.muteMac,
            ]
        ]
        return decode(AppRulesState.self, method: "POST", path: "/v1/rules", object: obj)
    }

    public func deleteRule(package: String) -> Result<AppRulesState, ContinuityClient.ContinuityError> {
        decode(AppRulesState.self, method: "POST", path: "/v1/rules", object: ["delete_package": package])
    }

    private func decode<T: Decodable>(
        _ type: T.Type,
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        object: [String: Any]? = nil
    ) -> Result<T, ContinuityClient.ContinuityError> {
        http.requestData(method: method, path: path, queryItems: queryItems, object: object).flatMap { data in
            do {
                return .success(try JSONDecoder().decode(T.self, from: data))
            } catch {
                return .failure(.requestFailed("Could not decode response from Mac helper."))
            }
        }
    }
}
