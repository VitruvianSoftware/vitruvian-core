// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

/// A cheap counter the timeline tests read (TimelineTableViewTests, ScrollAndPhotoSizingQATests): how many timeline
/// rows had their body evaluated. Off (a single Bool test per use) unless a test turns `enabled` on, so the app pays
/// nothing.
@MainActor
enum ScrollPerfCounters {
    static var enabled = false
    static var rowBodies = 0

    @inline(__always)
    static func rowBody() {
        if enabled { rowBodies += 1 }
    }

    static func reset() {
        rowBodies = 0
    }
}
