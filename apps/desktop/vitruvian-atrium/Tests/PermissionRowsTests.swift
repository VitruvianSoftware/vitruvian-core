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
        systemEventsMemory(suite)
        systemEventsRequestRules(suite)
    }

    private static func rows(_ suite: TestSuite) {
        suite.expect(added.allSatisfy { AppPermission.allCases.contains($0) },
                     "Settings › Permissions and the first-run step list Local Network, Bluetooth and System Events")
        // A tool is a child process with Atrium's grants, and its manifest
        // does not say which ones it needs, so any grant may be a tool's.
        // Taking one back for being "unused" would break a tool.
        suite.expect(AppPermission.allCases.allSatisfy { $0.isUsedByTools },
                     "every grant may be used by a tool, so no row tells a person to turn one off")
        suite.expect(AppFeature.dependents(on: .bluetooth) == [.notchAccessories, .monitorPower],
                     "Bluetooth is used by Accessory alerts and by the Power monitor's battery reads")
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
            suite.expect(AppPermission.bluetooth.explainer(hub).contains("Dynamic Island"),
                         "the Bluetooth row names Dynamic Island's accessory alerts in \(language.rawValue)")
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
        suite.expect(Rules.usageLines(for: .microphone, featureNames: [], toolsInstalled: true, hub: hub) == [hub.usedByTools]
                        && !Rules.suggestsRevoking(.microphone, isGranted: true, featureNames: [], toolsInstalled: true),
                     "Microphone with no feature on says tools can use it and never suggests revoking it")
        suite.expect(Rules.usageLines(for: .microphone, featureNames: ["Screen recorder"], toolsInstalled: true, hub: hub)
                        == [String(format: hub.usedByFormat, "Screen recorder"), hub.usedByTools],
                     "Microphone with the recorder's microphone on names the recorder, then the tools")
        // The grants that used to say "none of your active features" and
        // suggest turning them off: a tool may be using each of them.
        // With a tool installed, any of them may be its. With none, nothing
        // can be, and the unused hint is back.
        for permission in AppPermission.allCases {
            suite.expect(Rules.usageLines(for: permission, featureNames: [], toolsInstalled: true, hub: hub)
                            == [hub.usedByTools]
                            && !Rules.suggestsRevoking(permission, isGranted: true, featureNames: [], toolsInstalled: true),
                         "\(permission) with no feature on and a tool installed says tools can use it and never suggests revoking it")
            suite.expect(Rules.usageLines(for: permission, featureNames: [], toolsInstalled: false, hub: hub)
                            == [hub.usedByNone]
                            && Rules.suggestsRevoking(permission, isGranted: true, featureNames: [], toolsInstalled: false)
                            && !Rules.suggestsRevoking(permission, isGranted: false, featureNames: [], toolsInstalled: false)
                            && !Rules.suggestsRevoking(permission, isGranted: true, featureNames: ["Feature"], toolsInstalled: false),
                         "\(permission) with no feature on and no tool installed is called unused and offered for revoking")
        }
        // Accessory alerts need Bluetooth whenever the island and the Power
        // monitor are on, and the row names them; with the island off they do not.
        func bluetoothUsers(notchOn: Bool, available: Set<AppFeature> = Set(AppFeature.allCases)) -> [AppFeature] {
            AppFeature.activeFeatures(using: .bluetooth,
                                      isAvailable: { available.contains($0) },
                                      boolFor: { ($0 == DefaultsKey.notchEnabled && notchOn) || $0 == DefaultsKey.notchAccessoriesEnabled },
                                      stringFor: { _ in nil })
        }
        suite.expect(bluetoothUsers(notchOn: true).contains(.notchAccessories),
                     "with the island on, the Bluetooth row names Accessory alerts")
        suite.expect(!bluetoothUsers(notchOn: false).contains(.notchAccessories),
                     "with the island off, Accessory alerts are not listed under Bluetooth")
        suite.expect(!bluetoothUsers(notchOn: true, available: Set(AppFeature.allCases).subtracting([.monitorPower]))
                        .contains(.notchAccessories),
                     "without the Power monitor, Accessory alerts do not run and are not listed")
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
            // Scribe records meetings with the system audio and the microphone,
            // names them from the calendar event and spots web calls from the
            // browser's tab addresses: each prompt it relies on says so.
            suite.expect(events.contains("Vitruvian Scribe") && events.contains("Google Meet"),
                         "the Automation prompt names Scribe reading browser tabs to notice web calls (\(language))")
            for key in ["NSAudioCaptureUsageDescription", "NSCalendarsFullAccessUsageDescription"] {
                suite.expect((table[key] as? String ?? "").contains("Vitruvian Scribe"),
                             "\(key) names Vitruvian Scribe's meeting recording (\(language))")
            }
            let bluetooth = table["NSBluetoothAlwaysUsageDescription"] as? String ?? ""
            suite.expect(bluetooth.contains("Dynamic Island"),
                         "the Bluetooth prompt names Dynamic Island's accessory alerts as well as battery levels (\(language))")
            guard language != "en" else { continue }
            for key in ["NSBluetoothAlwaysUsageDescription", "NSLocalNetworkUsageDescription", "NSMicrophoneUsageDescription", "NSAppleEventsUsageDescription", "NSAudioCaptureUsageDescription", "NSCalendarsFullAccessUsageDescription"] {
                suite.expect((table[key] as? String) != (info[key] as? String),
                             "\(key) is translated (\(language))")
            }
        }
        let events = info["NSAppleEventsUsageDescription"] as? String ?? ""
        suite.expect(["move files", "Trash", "playback"].allSatisfy(events.contains),
                     "the Automation prompt still names Atrium's own uses")
        let microphone = info["NSMicrophoneUsageDescription"] as? String ?? ""
        let audio = info["NSAudioCaptureUsageDescription"] as? String ?? ""
        suite.expect(microphone.contains("record a meeting") && audio.contains("record a meeting"),
                     "the Microphone and System Audio prompts name Scribe's meeting recording")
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
        // Every grant the hub lists, so a new AppPermission without its
        // usage string fails here. The switch has no default: a new case has
        // to say which macOS permission it is.
        func macPermissions(_ permission: AppPermission) -> [MacPermission] {
            switch permission {
            case .accessibility: return [.accessibility]
            case .screenRecording: return [.screenRecording]
            case .fullDiskAccess: return [.fullDiskAccess]
            case .filesAndFolders: return [.downloadsFolder, .desktopFolder, .documentsFolder]
            case .notifications: return [.notifications]
            case .automationFinder, .automationPlayback, .automationSystemEvents: return [.automation]
            case .microphone: return [.microphone]
            case .camera: return [.camera]
            case .calendar: return [.calendars]
            case .localNetwork: return [.localNetwork]
            case .bluetooth: return [.bluetooth]
            case .audioCapture, .appManagement: return []
            }
        }
        let shown = AppPermission.allCases.flatMap(macPermissions)
        let requirements = shown.map { PermissionRequirement($0, reason: "") }
        let missing = missingUsageDescriptionKeys(for: requirements, infoDictionary: info)
        suite.expect(missing.isEmpty, "Info.plist carries a usage string for every row that needs one, missing \(missing)")
        suite.expect(missingUsageDescriptionKeys(for: requirements, infoDictionary: [:]).count
                        == Set(shown.flatMap(\.usageDescriptionKeys)).count,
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

    #if canImport(MacPermissions)
    /// macOS checks with one Automation answer and System Events running or not.
    private struct SystemEventsChecks: PermissionChecks {
        let running: Bool
        let answer: PermissionStatus
        func accessibility() -> PermissionStatus { .unknown }
        func screenRecording() -> PermissionStatus { .unknown }
        func tcc(_ service: String) -> PermissionStatus { .unknown }
        func notifications() async -> PermissionStatus { .unknown }
        func contacts() -> PermissionStatus { .unknown }
        func calendars() -> PermissionStatus { .unknown }
        func reminders() -> PermissionStatus { .unknown }
        func photos() -> PermissionStatus { .unknown }
        func microphone() -> PermissionStatus { .unknown }
        func camera() -> PermissionStatus { .unknown }
        func speechRecognition() -> PermissionStatus { .unknown }
        func bluetooth() -> PermissionStatus { .unknown }
        func inputMonitoring() -> PermissionStatus { .unknown }
        func isInstalled(bundleID: String) -> Bool { true }
        func isRunning(bundleID: String) -> Bool { running }
        // macOS answers only while the target runs.
        func automation(bundleID: String) -> PermissionStatus { running ? answer : .unknown }
        func localNetworkProbe(serviceType: String) async -> PermissionStatus { .unknown }
    }
    #endif

    /// System Events answers only while it runs, so the row keeps the last
    /// definite answer across launches.
    private static func systemEventsMemory(_ suite: TestSuite) {
        #if canImport(MacPermissions)
        let name = "vitru.tests.system-events-memory.\(UUID().uuidString)"
        guard ScratchDefaults.suite(named: name) != nil else {
            suite.expect(false, "a test opens a defaults suite for System Events")
            return
        }
        typealias Reading = Permissions.SystemEventsReading
        func read(running: Bool, _ answer: PermissionStatus) -> Reading? {
            waitFor { () async -> Reading in
                await Permissions.readSystemEvents(in: ScratchDefaults.suite(named: name)!,
                                                   checks: SystemEventsChecks(running: running, answer: answer))
            }
        }
        let first = read(running: false, .unknown)
        suite.expect(first?.status == .notDeterminable && first?.remembered == false,
                     "System Events reads can't check before any answer was seen, got \(String(describing: first))")

        _ = read(running: true, .granted)
        let live = read(running: true, .granted)
        suite.expect(live?.status == .granted && live?.remembered == false,
                     "a live answer is shown as live, with no age")
        let remembered = read(running: false, .unknown)
        suite.expect(remembered?.status == .granted,
                     "a remembered granted answer shows when System Events is not running, got \(String(describing: remembered))")
        let english = FeatureStrings.hub(.enUS)
        func line(_ reading: Reading?) -> String? {
            reading.flatMap { PermissionRowRules.systemEventsNote(status: $0.status, remembered: $0.remembered,
                                                                  hub: english) }
        }
        suite.expect(remembered?.remembered == true && line(remembered) == english.systemEventsRememberedOn,
                     "a remembered granted answer says so, got \(String(describing: remembered))")

        _ = read(running: false, .unknown)
        suite.expect(read(running: false, .unknown)?.status == .granted,
                     "reads that cannot tell never overwrite a remembered answer")

        _ = read(running: true, .denied)
        let denied = read(running: false, .unknown)
        suite.expect(denied?.status == .denied && line(denied) == english.systemEventsRememberedOff,
                     "a differing definite live answer replaces the remembered one, and the line says off")

        // Not asked yet is not worth remembering: the row reads can't check.
        _ = read(running: true, .notDetermined)
        let notAsked = read(running: false, .unknown)
        suite.expect(notAsked?.status == .notDeterminable && line(notAsked) == nil,
                     "a remembered not-asked answer reads can't check, with no line, got \(String(describing: notAsked))")
        for language in AppLanguage.allCases {
            let hub = FeatureStrings.hub(language)
            suite.expect(!hub.systemEventsRememberedOn.isEmpty && !hub.systemEventsRememberedOff.isEmpty
                            && (language == .enUS || (hub.systemEventsRememberedOn != english.systemEventsRememberedOn
                                                      && hub.systemEventsRememberedOff != english.systemEventsRememberedOff)),
                         "the remembered System Events lines are translated in \(language.rawValue)")
        }
        _ = read(running: true, .denied)

        // The request path itself keeps its answer, in the store the reads use.
        let asked = waitFor { () async -> Reading in
            await Permissions.askSystemEvents(
                in: ScratchDefaults.suite(named: name)!, ask: { .granted },
                reread: { Reading(status: .notDeterminable) })
        }
        suite.expect(asked?.status == .granted && asked?.remembered == false,
                     "a request shows the answer it got as live, got \(String(describing: asked))")
        let afterAsk = read(running: false, .unknown)
        suite.expect(afterAsk?.status == .granted && afterAsk?.remembered == true,
                     "the request's answer is in the store the reads use, got \(String(describing: afterAsk))")
        suite.expect(ScratchDefaults.suite(named: name)?.dictionary(
                        forKey: "MacPermissions.automation.com.apple.systemevents") != nil,
                     "the request keeps it under MacPermissions.automation.<bundle id>")
        let noAnswer = waitFor { () async -> Reading in
            await Permissions.askSystemEvents(
                in: ScratchDefaults.suite(named: name)!, ask: { .notDeterminable },
                reread: { Reading(status: .granted, remembered: true) })
        }
        suite.expect(noAnswer == Reading(status: .granted, remembered: true)
                        && read(running: false, .unknown)?.status == .granted,
                     "an ask that got no answer shows and leaves what was kept")
        #endif
    }

    /// Rules that need no package: Request stays while the answer is a kept
    /// one, and a read that began before a request does not replace its answer.
    private static func systemEventsRequestRules(_ suite: TestSuite) {
        typealias Status = Permissions.AutomationStatus
        suite.expect(PermissionRowRules.offersSystemEventsRequest(status: .granted, remembered: true)
                        && PermissionRowRules.offersSystemEventsRequest(status: .denied, remembered: true),
                     "a kept answer keeps the Request button, so it can be checked live again")
        suite.expect(PermissionRowRules.offersSystemEventsRequest(status: .notDeterminable, remembered: false)
                        && PermissionRowRules.offersSystemEventsRequest(status: .undetermined, remembered: false),
                     "can't check and not asked still offer Request")
        suite.expect(!PermissionRowRules.offersSystemEventsRequest(status: .granted, remembered: false)
                        && !PermissionRowRules.offersSystemEventsRequest(status: .denied, remembered: false),
                     "a live answer needs no Request")
        suite.expect(Permissions.systemEventsReadIsCurrent(startedAt: 4, now: 4, asking: false),
                     "a read with no request since it began is current")
        suite.expect(!Permissions.systemEventsReadIsCurrent(startedAt: 4, now: 5, asking: true)
                        && !Permissions.systemEventsReadIsCurrent(startedAt: 4, now: 6, asking: false),
                     "a read that began before a request started or finished is dropped")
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
