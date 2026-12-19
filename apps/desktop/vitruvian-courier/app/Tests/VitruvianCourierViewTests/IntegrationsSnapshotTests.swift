// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI
import XCTest

@testable import VitruvianCourier

/// Settings ▸ Integrations drawn light and dark for a person to look at: off; on with two connections; the port in
/// use; Remote Access on; and the new-connection sheet showing a (made-up) secret. All data here is made up.
@MainActor
final class IntegrationsSnapshotTests: XCTestCase {
    private static let enginePath = "/Applications/Vitruvian Courier.app/Contents/Helpers/vitruvian-courier-engine"
    private static let madeUpSecret = "courier_Zm9yLXNuYXBzaG90cy1vbmx5LW5vdC1hLXJlYWwtdG9rZW4" // gitleaks:allow (made up)

    private func model(_ status: IntegrationsStatus?, tokens: [APIToken] = [],
                       created: CreateTokenResult? = nil) -> IntegrationsModel {
        let model = IntegrationsModel(appModel: nil, enginePath: Self.enginePath, networkAddress: { "192.168.1.20" })
        model.setForTesting(status: status, tokens: tokens, created: created)
        return model
    }

    private static let twoTokens = [
        APIToken(id: "tok_1", name: "Claude Code", canSend: false, createdMs: 1_793_500_000_000,
                 lastUsedMs: 1_793_560_000_000),
        APIToken(id: "tok_2", name: "Example desktop client with a long name", canSend: true,
                 createdMs: 1_793_400_000_000, lastUsedMs: nil),
    ]

    /// One render test for Settings ▸ Integrations (integrations-*): the pane off, on with two connections, with its
    /// port in use, and with Remote Access on; and the new-connection sheet before and after a connection is made. The
    /// pane is drawn at a fixed size, so only the sheet's own height says something: once made, it shows the secret
    /// and how to set each app up, so it must come out taller than the sheet that only asks for a name.
    func testIntegrationsPaneAndNewConnectionSheetDraw() throws {
        let off = model(IntegrationsStatus())
        try Snapshot.render("integrations-off", width: 620, height: 900) {
            IntegrationsSettingsPane(model: off)
        }

        let on = model(IntegrationsStatus(enabled: true, listening: true), tokens: Self.twoTokens)
        try Snapshot.render("integrations-on-two-tokens", width: 620, height: 900) {
            IntegrationsSettingsPane(model: on)
        }

        let busy = model(IntegrationsStatus(enabled: true, listening: false,
                                            error: "Port 23390 is in use by another app"),
                         tokens: [Self.twoTokens[0]])
        try Snapshot.render("integrations-port-in-use", width: 620, height: 900) {
            IntegrationsSettingsPane(model: busy)
        }

        let remote = model(IntegrationsStatus(enabled: true, remote: true, listening: true), tokens: Self.twoTokens)
        try Snapshot.render("integrations-remote-access", width: 620, height: 900) {
            IntegrationsSettingsPane(model: remote)
        }

        let empty = model(IntegrationsStatus(enabled: true, listening: true))
        empty.newConnectionName = "Claude Code"
        let asking = try Snapshot.render("integrations-new-connection", width: 560) {
            NewConnectionSheet(model: empty)
        }

        let created = CreateTokenResult(
            token: APIToken(id: "tok_3", name: "Claude Code", createdMs: 1_793_500_000_000),
            secret: Self.madeUpSecret
        )
        let made = model(IntegrationsStatus(enabled: true, listening: true), created: created)
        let showingSecret = try Snapshot.render("integrations-new-connection-secret", width: 560) {
            NewConnectionSheet(model: made)
        }
        XCTAssertEqual(asking.count, 2)
        XCTAssertEqual(showingSecret.count, 2)
        for (before, after) in zip(asking, showingSecret) {
            XCTAssertGreaterThan(after.height, before.height + 40,
                                 "the made connection's secret and setup steps must be drawn below the name")
        }
    }
}
