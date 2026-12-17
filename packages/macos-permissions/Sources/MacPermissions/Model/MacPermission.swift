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

/// A macOS privacy permission an app can need.
///
/// The raw value is the stable wire name (snake_case) used in logs and in
/// anything that crosses a process boundary.
public enum MacPermission: String, Codable, CaseIterable, Sendable {
    case accessibility = "accessibility"
    case screenRecording = "screen_recording"
    case fullDiskAccess = "full_disk_access"
    case desktopFolder = "desktop_folder"
    case documentsFolder = "documents_folder"
    case downloadsFolder = "downloads_folder"
    case automation = "automation"
    case notifications = "notifications"
    case contacts = "contacts"
    case calendars = "calendars"
    case reminders = "reminders"
    case photos = "photos"
    case microphone = "microphone"
    case camera = "camera"
    case speechRecognition = "speech_recognition"
    case bluetooth = "bluetooth"
    case localNetwork = "local_network"
    case inputMonitoring = "input_monitoring"

    /// The name people see in System Settings.
    public var title: String {
        switch self {
        case .accessibility: "Accessibility"
        case .screenRecording: "Screen Recording"
        case .fullDiskAccess: "Full Disk Access"
        case .desktopFolder: "Desktop Folder"
        case .documentsFolder: "Documents Folder"
        case .downloadsFolder: "Downloads Folder"
        case .automation: "Automation"
        case .notifications: "Notifications"
        case .contacts: "Contacts"
        case .calendars: "Calendars"
        case .reminders: "Reminders"
        case .photos: "Photos"
        case .microphone: "Microphone"
        case .camera: "Camera"
        case .speechRecognition: "Speech Recognition"
        case .bluetooth: "Bluetooth"
        case .localNetwork: "Local Network"
        case .inputMonitoring: "Input Monitoring"
        }
    }

    /// An SF Symbol that suits the permission.
    public var symbolName: String {
        switch self {
        case .accessibility: "accessibility"
        case .screenRecording: "record.circle"
        case .fullDiskAccess: "internaldrive"
        case .desktopFolder: "menubar.dock.rectangle"
        case .documentsFolder: "doc"
        case .downloadsFolder: "arrow.down.circle"
        case .automation: "gearshape.2"
        case .notifications: "bell.badge"
        case .contacts: "person.crop.circle"
        case .calendars: "calendar"
        case .reminders: "checklist"
        case .photos: "photo"
        case .microphone: "mic"
        case .camera: "camera"
        case .speechRecognition: "waveform"
        case .bluetooth: "dot.radiowaves.left.and.right"
        case .localNetwork: "network"
        case .inputMonitoring: "keyboard"
        }
    }

    /// The System Settings pane where the person can switch this permission on.
    public var settingsURL: URL {
        let security = "x-apple.systempreferences:com.apple.preference.security"
        let raw: String
        switch self {
        case .accessibility: raw = "\(security)?Privacy_Accessibility"
        case .screenRecording: raw = "\(security)?Privacy_ScreenCapture"
        case .fullDiskAccess: raw = "\(security)?Privacy_AllFiles"
        case .desktopFolder, .documentsFolder, .downloadsFolder: raw = "\(security)?Privacy_FilesAndFolders"
        case .automation: raw = "\(security)?Privacy_Automation"
        case .notifications: raw = "x-apple.systempreferences:com.apple.Notifications-Settings.extension"
        case .contacts: raw = "\(security)?Privacy_Contacts"
        case .calendars: raw = "\(security)?Privacy_Calendars"
        case .reminders: raw = "\(security)?Privacy_Reminders"
        case .photos: raw = "\(security)?Privacy_Photos"
        case .microphone: raw = "\(security)?Privacy_Microphone"
        case .camera: raw = "\(security)?Privacy_Camera"
        case .speechRecognition: raw = "\(security)?Privacy_SpeechRecognition"
        case .bluetooth: raw = "\(security)?Privacy_Bluetooth"
        case .localNetwork: raw = "\(security)?Privacy_LocalNetwork"
        case .inputMonitoring: raw = "\(security)?Privacy_ListenEvent"
        }
        // The strings above are constants, so this cannot fail.
        return URL(string: raw)!
    }

    /// The Info.plist keys the app must carry for macOS to ask for this
    /// permission. Empty when macOS needs no key.
    public var usageDescriptionKeys: [String] {
        switch self {
        case .accessibility, .screenRecording, .fullDiskAccess, .notifications, .inputMonitoring: []
        case .desktopFolder: ["NSDesktopFolderUsageDescription"]
        case .documentsFolder: ["NSDocumentsFolderUsageDescription"]
        case .downloadsFolder: ["NSDownloadsFolderUsageDescription"]
        case .automation: ["NSAppleEventsUsageDescription"]
        case .contacts: ["NSContactsUsageDescription"]
        case .calendars: ["NSCalendarsFullAccessUsageDescription"]
        case .reminders: ["NSRemindersFullAccessUsageDescription"]
        case .photos: ["NSPhotoLibraryUsageDescription"]
        case .microphone: ["NSMicrophoneUsageDescription"]
        case .camera: ["NSCameraUsageDescription"]
        case .speechRecognition: ["NSSpeechRecognitionUsageDescription"]
        case .bluetooth: ["NSBluetoothAlwaysUsageDescription"]
        case .localNetwork: ["NSLocalNetworkUsageDescription"]
        }
    }

    /// Whether the status is a synchronous read with no side effects. Inside an
    /// app bundle macOS caches these answers for the life of the process, so a
    /// change made in System Settings never shows; a short-lived child process
    /// can read them fresh (see `PermissionProbe`). False for Automation (an
    /// Apple Event check per target app), Local Network (a Bonjour browse) and
    /// notifications (an async request): those reach the system on every read.
    public var hasPlainCheck: Bool {
        switch self {
        case .fullDiskAccess, .desktopFolder, .documentsFolder, .downloadsFolder, .accessibility, .screenRecording,
            .contacts, .calendars, .reminders, .photos, .microphone, .camera, .speechRecognition, .bluetooth,
            .inputMonitoring:
            true
        case .automation, .localNetwork, .notifications:
            false
        }
    }

    /// The TCC service name, only where a status read through it is reliable
    /// (the file-access permissions). Nil for everything else.
    public var tccService: String? {
        switch self {
        case .fullDiskAccess: "kTCCServiceSystemPolicyAllFiles"
        case .desktopFolder: "kTCCServiceSystemPolicyDesktopFolder"
        case .documentsFolder: "kTCCServiceSystemPolicyDocumentsFolder"
        case .downloadsFolder: "kTCCServiceSystemPolicyDownloadsFolder"
        default: nil
        }
    }

    /// Whether macOS Full Disk Access already grants access to this permission,
    /// so macOS never prompts separately and its own TCC entry stays unset.
    var isCoveredByFullDiskAccess: Bool {
        switch self {
        case .desktopFolder, .documentsFolder, .downloadsFolder: true
        default: false
        }
    }
}
