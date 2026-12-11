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

/// The "first run" rule: show the permissions step only when the app lists a
/// permission it hasn't shown the person before.
public enum PermissionsOnboarding {
    public static let defaultsKey = "MacPermissions.onboardedPermissions"

    /// True when any requirement's ID isn't among the ones already shown. An app
    /// that lists the same or fewer permissions than before gets false.
    public static func shouldShow(_ requirements: [PermissionRequirement], defaults: UserDefaults) -> Bool {
        let shown = Set(defaults.stringArray(forKey: defaultsKey) ?? [])
        return requirements.contains { !shown.contains($0.id) }
    }

    /// Records these requirements as shown. Keeps the IDs shown earlier, so a
    /// later version that drops a permission and brings it back doesn't re-show it.
    public static func markShown(_ requirements: [PermissionRequirement], defaults: UserDefaults) {
        let shown = Set(defaults.stringArray(forKey: defaultsKey) ?? [])
        let all = shown.union(requirements.map(\.id))
        defaults.set(all.sorted(), forKey: defaultsKey)
    }
}
