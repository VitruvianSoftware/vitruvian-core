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

import Foundation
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
    public var contactName: String
    public var snippet: String
    public var date: String
    public var unreadCount: Int

    public init(
        threadId: String,
        address: String,
        contactName: String = "",
        snippet: String = "",
        date: String = "",
        unreadCount: Int = 0
    ) {
        self.threadId = threadId
        self.address = address
        self.contactName = contactName
        self.snippet = snippet
        self.date = date
        self.unreadCount = unreadCount
    }

    public var displayTitle: String {
        contactName.isEmpty ? address : contactName
    }

    enum CodingKeys: String, CodingKey {
        case address, snippet, date
        case threadId = "thread_id"
        case contactName = "contact_name"
        case unreadCount = "unread_count"
    }
}

public struct SmsMessageItem: Decodable, Equatable, Sendable {
    public var id: String
    public var kind: String
    public var address: String
    public var body: String
    public var date: String
    public var direction: String
    public var read: Bool

    public init(
        id: String,
        kind: String = "sms",
        address: String = "",
        body: String,
        date: String = "",
        direction: String = "incoming",
        read: Bool = true
    ) {
        self.id = id
        self.kind = kind
        self.address = address
        self.body = body
        self.date = date
        self.direction = direction
        self.read = read
    }

    public var isOutgoing: Bool { direction == "outgoing" }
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

/// Authenticated HTTP client for `macagent` Slice 2 Comms endpoints (`notifications`,
/// `telephony`, `sms`, `contacts`, `pausemusic`).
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

    public func sendSms(to: String, text: String) -> Result<Void, ContinuityClient.ContinuityError> {
        http.requestJSON(
            method: "POST",
            path: "/v1/phone/sms/send",
            object: ["to": to, "text": text]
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

    @discardableResult
    public func setPauseOnCall(enabled: Bool) -> Result<Void, ContinuityClient.ContinuityError> {
        http.requestJSON(
            method: "POST",
            path: "/v1/pausemusic",
            object: ["enabled": enabled]
        ).map { _ in () }
    }

    private func decode<T: Decodable>(
        _ type: T.Type,
        method: String,
        path: String,
        queryItems: [URLQueryItem] = []
    ) -> Result<T, ContinuityClient.ContinuityError> {
        http.requestData(method: method, path: path, queryItems: queryItems).flatMap { data in
            do {
                return .success(try JSONDecoder().decode(T.self, from: data))
            } catch {
                return .failure(.requestFailed("Could not decode response from Mac helper."))
            }
        }
    }
}
