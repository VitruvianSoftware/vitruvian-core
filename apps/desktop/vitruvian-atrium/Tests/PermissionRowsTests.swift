// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import CoreBluetooth
import Foundation
#if canImport(MacPermissions)
import MacPermissions
#endif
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
        rowRules(suite)
        prompts(suite)
        usageDescriptions(suite)
        statusReads(suite)
    }

    private static func rows(_ suite: TestSuite) {
        suite.expect(added.allSatisfy { AppPermission.allCases.contains($0) },
                     "Settings › Permissions and the first-run step list Local Network, Bluetooth and System Events")
        suite.expect(AppPermission.allCases.filter { $0.isUsedByTools }
                        == [.microphone, .localNetwork, .automationSystemEvents],
                     "Microphone (Vitruvian Scribe), Local Network and System Events are the grants tools may use")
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
            suite.expect(AppPermission.microphone.explainer(hub).contains("Vitruvian Scribe"),
                         "the Microphone row names Vitruvian Scribe's dictation in \(language.rawValue)")
            suite.expect(!hub.localNetworkPressRequest.isEmpty && !hub.localNetworkChecking.isEmpty
                            && hub.localNetworkPressRequest.contains(hub.requestButton),
                         "the Local Network row's notes have text and name the Request button in \(language.rawValue)")
            suite.expect(!hub.usedByTools.isEmpty && !hub.localNetworkSettingsHint.isEmpty,
                         "the tools line and the Local Network hint have text in \(language.rawValue)")
            if language != .enUS {
                suite.expect(hub.usedByTools != english.usedByTools
                                && hub.localNetworkSettingsHint != english.localNetworkSettingsHint
                                && hub.localNetworkPressRequest != english.localNetworkPressRequest
                                && hub.localNetworkChecking != english.localNetworkChecking
                                && hub.explainMicrophone != english.explainMicrophone,
                             "the tools line and the Local Network and Microphone text are translated in \(language.rawValue)")
            }
        }
        suite.expect(english.localNetworkSettingsHint == "In Privacy & Security, open Local Network.",
                     "macOS has no link to the Local Network page, so the row says where it is")
    }

    /// What the rows show, decided without drawing them.
    private static func rowRules(_ suite: TestSuite) {
        let hub = FeatureStrings.hub(.enUS)
        typealias Rules = PermissionRowRules
        // Atrium has not looked yet, and a tool may have made macOS ask:
        // neither granted nor refused, and one press finds out.
        suite.expect(Rules.chip(for: .notChecked) == .unknown
                        && Rules.note(for: .notChecked, hub: hub) == "Press Request to check."
                        && Rules.offersRequest(for: .notChecked),
                     "Local Network before Atrium asks reads can't check, says to press Request, and offers it")
        suite.expect(Rules.chip(for: .checking) == .unknown && Rules.note(for: .checking, hub: hub) == "Checking…"
                        && !Rules.offersRequest(for: .checking),
                     "while a request waits for its answer the row reads checking, with no second Request")
        suite.expect(Rules.chip(for: .granted) == .granted && Rules.chip(for: .denied) == .missing
                        && Rules.note(for: .granted, hub: hub) == nil && Rules.note(for: .denied, hub: hub) == nil
                        && !Rules.offersRequest(for: .denied),
                     "an answer reads as granted or not granted, with no note and no Request")
        // Scribe's use is invisible to Atrium: with the recorder's
        // microphone off, the row must not call the grant unused.
        suite.expect(Rules.usageLines(for: .microphone, featureNames: [], hub: hub) == [hub.usedByTools]
                        && !Rules.suggestsRevoking(.microphone, isGranted: true, featureNames: []),
                     "Microphone with no feature on says tools can use it and never suggests revoking it")
        suite.expect(Rules.usageLines(for: .microphone, featureNames: ["Screen recorder"], hub: hub)
                        == [String(format: hub.usedByFormat, "Screen recorder"), hub.usedByTools],
                     "Microphone with the recorder's microphone on names the recorder, then the tools")
        suite.expect(Rules.usageLines(for: .camera, featureNames: [], hub: hub) == [hub.usedByNone]
                        && Rules.suggestsRevoking(.camera, isGranted: true, featureNames: [])
                        && !Rules.suggestsRevoking(.camera, isGranted: false, featureNames: [])
                        && !Rules.suggestsRevoking(.camera, isGranted: true, featureNames: ["Camera preview"]),
                     "a grant only features use is called unused, and offered for revoking, only when nothing on uses it")
        // While the macOS dialog is up a read looks refused: only allowed, or
        // the end of the wait, settles a request.
        let wait = Permissions.localNetworkAnswerWait
        suite.expect(wait == .seconds(30), "a request waits up to 30 seconds for the person to answer")
        suite.expect(Permissions.localNetworkAnswer(after: .granted, waited: .zero) == .granted
                        && Permissions.localNetworkAnswer(after: .denied, waited: .seconds(2)) == nil
                        && Permissions.localNetworkAnswer(after: .unknown, waited: .seconds(29)) == nil
                        && Permissions.localNetworkAnswer(after: .denied, waited: wait) == .denied,
                     "allowed settles a request at once; refused or unknown only once the wait is over")
        // A refresh read that was already out when Request was pressed comes
        // back after the row reads checking; it must not put not checked back.
        suite.expect(Permissions.localNetworkAfterRefresh(.notChecked, current: .checking, asking: true) == .checking
                        && Permissions.localNetworkAfterRefresh(.granted, current: .notChecked, asking: false) == .granted,
                     "a refresh read landing during a request is dropped; otherwise it is shown")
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

    /// macOS kills an app that asks for a resource whose usage string its
    /// Info.plist lacks. Every row Atrium shows that needs one has one.
    private static func usageDescriptions(_ suite: TestSuite) {
        #if canImport(MacPermissions)
        let info = ShippedResource.dictionary("Resources/Info.plist")
        suite.expect(info != nil, "Info.plist reads back from the app directory")
        let shown: [MacPermission] = [.bluetooth, .localNetwork, .microphone, .camera, .calendars, .automation,
                                      .downloadsFolder, .desktopFolder, .documentsFolder]
        let requirements = shown.map { PermissionRequirement($0, reason: "") }
        let missing = missingUsageDescriptionKeys(for: requirements, infoDictionary: info)
        suite.expect(missing.isEmpty, "Info.plist carries a usage string for every row that needs one, missing \(missing)")
        suite.expect(missingUsageDescriptionKeys(for: requirements, infoDictionary: [:]).count == shown.count,
                     "the check finds each key when Info.plist has none")
        // Under the hardened runtime, a usage string also needs its entitlement,
        // or macOS refuses the prompt silently.
        let entitlements = ShippedResource.dictionary("Resources/VitruvianAtrium.entitlements")
        suite.expect(entitlements != nil, "VitruvianAtrium.entitlements reads back from the app directory")
        let missingEntitlements = missingHardenedRuntimeEntitlements(
            infoDictionary: info ?? [:], entitlements: entitlements ?? [:])
        suite.expect(missingEntitlements.isEmpty,
                     "the entitlements cover every usage string, missing \(missingEntitlements)")
        #else
        suite.expect(true, "the usage string check needs the permissions package (Bazel builds only)")
        #endif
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
        suite.expect(state == .some(.notChecked),
                     "Local Network reads not checked until Atrium has asked, got \(String(describing: state))")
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
