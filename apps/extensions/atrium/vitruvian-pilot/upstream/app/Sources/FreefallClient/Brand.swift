import Foundation

/// The name the client gives itself in text a person sees or hears: overlay
/// labels and cards, VoiceOver announcements and notices. `FREEFALL_BRAND_NAME`
/// sets it for an app that ships this client under its own name; without it
/// the client is Freefall.
public enum Brand {
    public static let name: String = {
        let set = ProcessInfo.processInfo.environment["FREEFALL_BRAND_NAME"]?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return set.isEmpty ? "Freefall" : set
    }()
}
