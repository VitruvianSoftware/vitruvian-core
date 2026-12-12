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
import MacPermissions
import MacTestSupport
import Testing
@testable import VitruvianSpeakerCore

@Suite struct SpeakerPermissionsTests {
    @Test func testRequirements() throws {
        let all = SpeakerPermissions.requirements()
        #expect(all.count == 2)

        let automation = try #require(all.first { $0.permission == .automation })
        #expect(automation.isOptional)
        #expect(automation.automationTargets.map(\.bundleID) == MediaPlayer.allCases.map(\.bundleID))
        #expect(automation.automationTargets.map(\.name) == MediaPlayer.allCases.map(\.rawValue))
        #expect(automation.reason.contains("Pause media while announcing"))

        let network = try #require(all.first { $0.permission == .localNetwork })
        #expect(network.isOptional)
        #expect(network.bonjourServiceType == "_googlecast._tcp")
        #expect(network.bonjourServiceType == BonjourCastDiscovery.serviceType)
        #expect(network.reason.contains("Use selected voice on Home speakers (Cast)"))
    }

    @Test func infoPlistHasEveryUsageDescription() throws {
        let plist = try Data(contentsOf: packageRoot().appendingPathComponent("Resources/Info.plist"))
        let dict = try #require(PropertyListSerialization.propertyList(from: plist, format: nil) as? [String: Any])
        #expect(missingUsageDescriptionKeys(for: SpeakerPermissions.requirements(), infoDictionary: dict).isEmpty)
    }

    @Test func entitlementsCoverEveryUsageDescription() throws {
        func load(_ path: String) throws -> [String: Any] {
            let data = try Data(contentsOf: packageRoot().appendingPathComponent(path))
            return try #require(PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any])
        }
        let info = try load("Resources/Info.plist")
        let entitlements = try load("Resources/VitruvianSpeaker.entitlements")
        #expect(missingHardenedRuntimeEntitlements(infoDictionary: info, entitlements: entitlements) == [])
    }

    private func scratchDefaults() -> UserDefaults {
        let suite = "SpeakerPermissionsTests.\(UUID().uuidString)"
        let defaults = ScratchDefaults.suite(named: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    /// Where `LocalStatusSource.recordAutomationAnswer` keeps an answer.
    private func recordKey(_ player: MediaPlayer) -> String {
        "MacPermissions.automation." + player.bundleID
    }

    @Test func aCommandLineRunDoesNotMarkLocalNetworkAsked() {
        let defaults = scratchDefaults()
        SpeakerPermissionRecorder.castDiscoveryStarted(in: defaults, isMenuBarApp: false)
        #expect(defaults.object(forKey: LocalStatusSource.localNetworkAskedKey) == nil)
    }

    @Test func theMenuBarAppMarksLocalNetworkAsked() {
        let defaults = scratchDefaults()
        SpeakerPermissionRecorder.castDiscoveryStarted(in: defaults, isMenuBarApp: true)
        #expect(defaults.bool(forKey: LocalStatusSource.localNetworkAskedKey))
    }

    @Test func aProcessIsNotTheMenuBarAppUntilItSaysSo() {
        // The test process never launches the app, so the default must be "no".
        let defaults = scratchDefaults()
        SpeakerPermissionRecorder.castDiscoveryStarted(in: defaults)
        #expect(defaults.object(forKey: LocalStatusSource.localNetworkAskedKey) == nil)
    }

    @Test func aRefusedMediaPauseRecordsADeniedAutomationAnswer() {
        let defaults = scratchDefaults()
        SpeakerPermissionRecorder.mediaPauseFailed(
            "execution error: Not authorized to send Apple events to Music. (-1743)", player: .music, in: defaults, isMenuBarApp: true)
        let record = defaults.dictionary(forKey: recordKey(MediaPlayer.music))
        #expect(record?["status"] as? String == PermissionStatus.denied.rawValue)
    }

    @Test func otherMediaPauseFailuresRecordNothing() {
        let defaults = scratchDefaults()
        SpeakerPermissionRecorder.mediaPauseFailed("Chrome got an error: tab closed", player: .chrome, in: defaults, isMenuBarApp: true)
        #expect(defaults.dictionary(forKey: recordKey(MediaPlayer.chrome)) == nil)
    }

    @Test func aCommandLineRefusalRecordsNothing() {
        let defaults = scratchDefaults()
        SpeakerPermissionRecorder.mediaPauseFailed(
            "execution error: Not authorized to send Apple events to Music. (-1743)", player: .music, in: defaults,
            isMenuBarApp: false)
        #expect(defaults.dictionary(forKey: recordKey(MediaPlayer.music)) == nil)
    }
}
