import Foundation

/// The name the client gives itself in text a person sees or hears: overlay
/// labels and cards, VoiceOver announcements and notices. `FREEFALL_BRAND_NAME`
/// sets it for an app that ships this client under its own name; without it
/// the client is Freefall. Patch 007 adds a thread-safe runtime override so a
/// custom companion can update the visible name without restarting.
public enum Brand {
    private final class Storage: @unchecked Sendable {
        let lock = NSLock()
        var overrideName: String?
    }

    private static let storage = Storage()

    private static let defaultName: String = {
        let set = ProcessInfo.processInfo.environment["FREEFALL_BRAND_NAME"]?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return set.isEmpty ? "Freefall" : set
    }()

    public static var name: String {
        storage.lock.lock()
        let overrideName = storage.overrideName
        storage.lock.unlock()
        return overrideName ?? defaultName
    }

    /// Sets or clears a runtime display-name override. Passing `nil` or a
    /// whitespace-only string clears the override and restores the
    /// `FREEFALL_BRAND_NAME` / `"Freefall"` default.
    public static func setOverride(_ name: String?) {
        let trimmed = name?.trimmingCharacters(in: .whitespacesAndNewlines)
        let value = (trimmed?.isEmpty == false) ? trimmed : nil
        storage.lock.lock()
        storage.overrideName = value
        storage.lock.unlock()
    }
}
