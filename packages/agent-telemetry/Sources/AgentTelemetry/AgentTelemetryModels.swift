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

public struct AgentTelemetrySnapshot: Codable, Equatable, Sendable {
    public static let currentVersion = 1

    public var version: Int
    public var updatedAt: Date
    public var source: String
    public var providers: [ProviderTelemetry]
    public var spending: TotalSpending?

    public init(
        version: Int = AgentTelemetrySnapshot.currentVersion,
        updatedAt: Date = Date(),
        source: String,
        providers: [ProviderTelemetry],
        spending: TotalSpending? = nil
    ) {
        self.version = version
        self.updatedAt = updatedAt
        self.source = source
        self.providers = providers
        self.spending = spending
    }

    public func equalsIgnoringTimestamp(_ other: AgentTelemetrySnapshot) -> Bool {
        version == other.version
            && source == other.source
            && providers == other.providers
            && spending == other.spending
    }
}

public struct ProviderTelemetry: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var displayName: String
    public var account: String?
    public var plan: String?
    public var lastActiveAt: Date?
    public var windows: [QuotaWindow]
    public var spend: ProviderSpend?
    public var statusNote: String?

    public init(
        id: String,
        displayName: String,
        account: String? = nil,
        plan: String? = nil,
        lastActiveAt: Date? = nil,
        windows: [QuotaWindow] = [],
        spend: ProviderSpend? = nil,
        statusNote: String? = nil
    ) {
        self.id = id
        self.displayName = displayName
        self.account = account
        self.plan = plan
        self.lastActiveAt = lastActiveAt
        self.windows = windows
        self.spend = spend
        self.statusNote = statusNote
    }
}

public struct QuotaWindow: Codable, Equatable, Sendable, Identifiable {
    public enum Kind: String, Codable, Equatable, Sendable {
        case session
        case weekly
        case other
    }

    public var id: String
    public var label: String
    public var shortLabel: String
    public var kind: Kind
    public var minutes: Int?
    public var scope: String?
    public var usedPercent: Double
    public var resetsAt: Date?

    public var remainingPercent: Double {
        min(100, max(0, 100 - usedPercent))
    }

    public init(
        id: String,
        label: String,
        shortLabel: String,
        kind: Kind,
        minutes: Int? = nil,
        scope: String? = nil,
        usedPercent: Double,
        resetsAt: Date? = nil
    ) {
        self.id = id
        self.label = label
        self.shortLabel = shortLabel
        self.kind = kind
        self.minutes = minutes
        self.scope = scope
        self.usedPercent = min(100, max(0, usedPercent))
        self.resetsAt = resetsAt
    }
}

public struct ProviderSpend: Codable, Equatable, Sendable {
    public var periodDays: Int
    public var totalUsd: Double
    public var requests: Int
    public var sessions: Int?
    public var tokens: Int
    public var cacheHitPercent: Double?
    public var routes: [RouteSpend]

    public init(
        periodDays: Int,
        totalUsd: Double,
        requests: Int,
        sessions: Int? = nil,
        tokens: Int,
        cacheHitPercent: Double? = nil,
        routes: [RouteSpend] = []
    ) {
        self.periodDays = periodDays
        self.totalUsd = totalUsd
        self.requests = requests
        self.sessions = sessions
        self.tokens = tokens
        self.cacheHitPercent = cacheHitPercent
        self.routes = routes
    }
}

public struct RouteSpend: Codable, Equatable, Sendable {
    public var name: String
    public var requests: Int
    public var costUsd: Double

    public init(name: String, requests: Int, costUsd: Double) {
        self.name = name
        self.requests = requests
        self.costUsd = costUsd
    }
}

public struct TotalSpending: Codable, Equatable, Sendable {
    public var todayUsd: Double
    public var thirtyDayUsd: Double
    public var todayTokens: Int
    public var thirtyDayTokens: Int
    public var cacheHitPercent: Double?

    public init(
        todayUsd: Double,
        thirtyDayUsd: Double,
        todayTokens: Int,
        thirtyDayTokens: Int,
        cacheHitPercent: Double? = nil
    ) {
        self.todayUsd = todayUsd
        self.thirtyDayUsd = thirtyDayUsd
        self.todayTokens = todayTokens
        self.thirtyDayTokens = thirtyDayTokens
        self.cacheHitPercent = cacheHitPercent
    }
}

public enum AgentTelemetryCoding {
    public static func encoder(prettyPrinted: Bool = false) -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = prettyPrinted ? [.sortedKeys, .prettyPrinted] : [.sortedKeys]
        return encoder
    }

    public static func decoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { decoder in
            let container = try decoder.singleValueContainer()
            let string = try container.decode(String.self)
            if let date = parseISO8601(string) {
                return date
            }
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Invalid ISO8601 date: \(string)"
            )
        }
        return decoder
    }

    private final class ISO8601ParserCache: @unchecked Sendable {
        private let lock = NSLock()
        private let fractional: ISO8601DateFormatter
        private let plain: ISO8601DateFormatter

        init() {
            let frac = ISO8601DateFormatter()
            frac.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            self.fractional = frac

            let std = ISO8601DateFormatter()
            std.formatOptions = [.withInternetDateTime]
            self.plain = std
        }

        func parse(_ trimmed: String) -> Date? {
            lock.withLock {
                if let date = fractional.date(from: trimmed) {
                    return date.timeIntervalSince1970 > 0 ? date : nil
                }
                if let date = plain.date(from: trimmed) {
                    return date.timeIntervalSince1970 > 0 ? date : nil
                }
                return nil
            }
        }
    }

    private static let iso8601Cache = ISO8601ParserCache()

    public static func parseISO8601(_ string: String) -> Date? {
        let trimmed = string.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        return iso8601Cache.parse(trimmed)
    }
}
