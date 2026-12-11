// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import CoreBluetooth
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices
import VitruvianAtriumUI

/// The rows for Local Network, Bluetooth and System Events automation, and
/// the prompts behind them. Atrium starts every extension and tool as a plain
/// child process, so macOS asks on Atrium's behalf for whatever a tool
/// touches and names Atrium in the dialog. The rows and the prompts have to
/// say which tools that is.
enum PermissionRowsTests {
    static let added: [AppPermission] = [.localNetwork, .bluetooth, .automationSystemEvents]
    static let networkTools = ["Vitruvian Speaker", "Vitruvian Hub", "Vitruvian TV", "Vitruvian Remote"]

    static func run(_ suite: TestSuite) {
        rows(suite)
        rowText(suite)
        prompts(suite)
        statusReads(suite)
    }

    private static func rows(_ suite: TestSuite) {
        suite.expect(added.allSatisfy { AppPermission.allCases.contains($0) },
                     "Settings › Permissions and the first-run step list Local Network, Bluetooth and System Events")
        suite.expect(AppPermission.allCases.filter { $0.isUsedByTools } == [.localNetwork, .automationSystemEvents],
                     "only the rows no feature of Atrium's own uses say the extensions and tools use them")
        suite.expect(AppFeature.dependents(on: .bluetooth) == [.monitorPower],
                     "Bluetooth is used by the Power monitor, which reads the battery of connected devices")
        suite.expect(AppFeature.dependents(on: .localNetwork).isEmpty
                        && AppFeature.dependents(on: .automationSystemEvents).isEmpty,
                     "no feature of Atrium's own uses Local Network or System Events")
        suite.expect(added.allSatisfy { !$0.symbolName.isEmpty },
                     "each new row draws a symbol")
    }

    private static func rowText(_ suite: TestSuite) {
        let english = FeatureStrings.hub(.enUS)
        for language in AppLanguage.allCases {
            let hub = FeatureStrings.hub(language)
            for permission in added {
                suite.expect(!permission.name(hub).trimmingCharacters(in: .whitespaces).isEmpty
                                && !permission.explainer(hub).trimmingCharacters(in: .whitespaces).isEmpty,
                             "\(permission) has a title and an explainer in \(language.rawValue)")
                if language != .enUS {
                    suite.expect(permission.explainer(hub) != permission.explainer(english),
                                 "\(permission)'s explainer is translated in \(language.rawValue)")
                }
            }
            suite.expect(networkTools.allSatisfy { AppPermission.localNetwork.explainer(hub).contains($0) },
                         "the Local Network row names the tools that use it in \(language.rawValue)")
            suite.expect(AppPermission.automationSystemEvents.explainer(hub).contains("Vitruvian Remote"),
                         "the System Events row names Vitruvian Remote in \(language.rawValue)")
            suite.expect(!hub.usedByTools.isEmpty && !hub.localNetworkSettingsHint.isEmpty,
                         "the tools line and the Local Network hint have text in \(language.rawValue)")
            if language != .enUS {
                suite.expect(hub.usedByTools != english.usedByTools
                                && hub.localNetworkSettingsHint != english.localNetworkSettingsHint,
                             "the tools line and the Local Network hint are translated in \(language.rawValue)")
            }
        }
        suite.expect(english.localNetworkSettingsHint == "In Privacy & Security, open Local Network.",
                     "macOS has no link to the Local Network page, so the row says where it is")
    }

    /// macOS shows these prompts in the language the person chose, from that
    /// language's InfoPlist.strings, and in English from Info.plist.
    private static func prompts(_ suite: TestSuite) {
        let info = ShippedResource.dictionary("Resources/Info.plist") ?? [:]
        let folders = ((try? FileManager.default.contentsOfDirectory(atPath: "Resources")) ?? [])
            .filter { $0.hasSuffix(".lproj") }.sorted()
        suite.expect(folders.count == AppLanguage.allCases.count - 1, "every language but English has its own prompts")
        let tables = [("en", info)] + folders.map {
            ($0, ShippedResource.dictionary("Resources/\($0)/InfoPlist.strings") ?? [:])
        }
        for (language, table) in tables {
            let network = table["NSLocalNetworkUsageDescription"] as? String ?? ""
            suite.expect(networkTools.allSatisfy(network.contains),
                         "the Local Network prompt names Speaker, Hub, TV and Remote (\(language))")
            let microphone = table["NSMicrophoneUsageDescription"] as? String ?? ""
            suite.expect(microphone.contains("Vitruvian Scribe"),
                         "the Microphone prompt names Vitruvian Scribe's dictation (\(language))")
            let events = table["NSAppleEventsUsageDescription"] as? String ?? ""
            suite.expect(events.contains("Vitruvian Speaker") && events.contains("Vitruvian Remote"),
                         "the Automation prompt names Speaker's media pausing and Remote's agent (\(language))")
            guard language != "en" else { continue }
            for key in ["NSLocalNetworkUsageDescription", "NSMicrophoneUsageDescription", "NSAppleEventsUsageDescription"] {
                suite.expect((table[key] as? String) != (info[key] as? String),
                             "\(key) is translated (\(language))")
            }
        }
        let events = info["NSAppleEventsUsageDescription"] as? String ?? ""
        suite.expect(["move files", "Trash", "playback"].allSatisfy(events.contains),
                     "the Automation prompt still names Atrium's own uses")
        let bonjour = info["NSBonjourServices"] as? [String] ?? []
        suite.expect(bonjour.contains(Permissions.localNetworkServiceType),
                     "Local Network is read by browsing for a service type the app declares")
    }

    private static func statusReads(_ suite: TestSuite) {
        suite.expect(Permissions.AutomationTarget.systemEvents.rawValue == "com.apple.systemevents",
                     "System Events is asked about by its bundle id")
        typealias State = Permissions.BluetoothPermissionState
        suite.expect(State(.allowedAlways) == .granted && State(.denied) == .denied
                        && State(.restricted) == .denied && State(.notDetermined) == .undetermined,
                     "Bluetooth reads its status from CBManager.authorization")
        // Until Atrium has asked, a browse would make macOS ask, so the row
        // reads "not asked" without browsing.
        let name = "vitru.tests.permission-rows.\(UUID().uuidString)"
        suite.expect(ScratchDefaults.suite(named: name) != nil, "a test opens a defaults suite")
        let started = Date()
        let state = waitFor { () async -> Permissions.LocalNetworkPermissionState? in
            guard let scratch = ScratchDefaults.suite(named: name) else { return nil }
            return await Permissions.readLocalNetwork(in: scratch)
        }
        suite.expect(state == .some(.undetermined),
                     "Local Network reads not asked until Atrium has asked, got \(String(describing: state))")
        suite.expect(Date().timeIntervalSince(started) < 1, "reading Local Network before asking browses nothing")
    }

    /// What an async read returned, handed back to the main thread.
    private nonisolated final class Answer<Value: Sendable>: @unchecked Sendable {
        private let lock = NSLock()
        private var stored: Value?
        var value: Value? {
            get { lock.withLock { stored } }
            set { lock.withLock { stored = newValue } }
        }
    }

    /// Runs `body` off the main thread and waits for it, turning the run loop.
    private static func waitFor<Value: Sendable>(_ body: @escaping @Sendable () async -> Value) -> Value? {
        let box = Answer<Value>()
        Task.detached { box.value = await body() }
        let deadline = Date().addingTimeInterval(10)
        while box.value == nil, Date() < deadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        }
        return box.value
    }
}
