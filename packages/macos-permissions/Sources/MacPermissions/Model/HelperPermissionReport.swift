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

/// What a helper process serves to say which permissions it holds.
///
/// Decoding is forgiving so an old or newer helper never breaks the app: a
/// missing `services` list reads as empty, and service or status names this
/// version doesn't know read as `.unknown`.
public struct HelperPermissionReport: Codable, Equatable, Sendable {
    public struct Entry: Codable, Equatable, Sendable {
        public let service: String
        public let status: String

        public init(service: String, status: String) {
            self.service = service
            self.status = status
        }
    }

    public let services: [Entry]
    public let responsiblePath: String?

    public init(services: [Entry], responsiblePath: String? = nil) {
        self.services = services
        self.responsiblePath = responsiblePath
    }

    private enum CodingKeys: String, CodingKey {
        case services
        case responsiblePath = "responsible_path"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        services = try container.decodeIfPresent([Entry].self, forKey: .services) ?? []
        responsiblePath = try container.decodeIfPresent(String.self, forKey: .responsiblePath)
    }

    /// The reported status for a permission; `.unknown` if absent or unrecognised.
    /// Folder permissions report `.granted` when `full_disk_access` is granted,
    /// because macOS grants them through Full Disk Access without a per-folder prompt.
    public func status(for permission: MacPermission) -> PermissionStatus {
        let direct = rawStatus(for: permission)
        if direct != .granted, permission.isCoveredByFullDiskAccess, rawStatus(for: .fullDiskAccess) == .granted {
            return .granted
        }
        return direct
    }

    private func rawStatus(for permission: MacPermission) -> PermissionStatus {
        guard let entry = services.first(where: { $0.service == permission.rawValue }) else { return .unknown }
        return PermissionStatus(rawValue: entry.status) ?? .unknown
    }
}
