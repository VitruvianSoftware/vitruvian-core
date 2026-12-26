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
import FreefallClient

/// Reading browsers and Electron apps needs an accessibility setting that
/// costs them memory and CPU while it is on. Freefall's client turns it off
/// when a session closes; this covers Pilot ending with a session open, and,
/// from a saved list, Pilot being killed.
public enum AccessibilityCleanup {
    static let fileName = "manual-accessibility.json"

    /// When Pilot starts, before any session: undo what a killed run left on.
    public static func start(in dataFolder: URL) {
        SecureFieldMask.manualStateFile = dataFolder.appendingPathComponent(fileName)
        SecureFieldMask.restoreAfterCrash()
    }

    /// Right before Pilot ends.
    public static func finish() { SecureFieldMask.restoreManualAccessibility() }
}
