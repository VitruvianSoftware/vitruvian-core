// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import CoreGraphics
import Foundation
import VitruvianAtriumCore

/// Launch decisions for display recovery: the saved list alone decides
/// whether a launch builds the brightness service to switch displays back on.
enum StartupGatingTests {
    static func run(_ suite: TestSuite) {
        // MARK: Display repair asked from the saved list

        suite.expect(!BrightnessSupport.hasDisplaysToRestore(stored: nil),
                     "no saved list asks for nothing")
        suite.expect(!BrightnessSupport.hasDisplaysToRestore(stored: []),
                     "an empty saved list asks for nothing")
        suite.expect(BrightnessSupport.hasDisplaysToRestore(stored: [1]),
                     "one saved display asks for the repair")
        suite.expect(!BrightnessSupport.hasDisplaysToRestore(stored: [0]),
                     "the null display id does not start a repair")
        suite.expect(BrightnessSupport.hasDisplaysToRestore(stored: [0, 7]),
                     "a null entry does not hide a valid saved display")
        suite.expect(!BrightnessSupport.hasDisplaysToRestore(stored: [-1]),
                     "a negative number is not a display")
        suite.expect(!BrightnessSupport.hasDisplaysToRestore(stored: [Int.max]),
                     "a number past a display id is not a display")
        suite.expect(BrightnessSupport.restorableDisplayID(7) == 7
                     && BrightnessSupport.restorableDisplayID(0) == nil
                     && BrightnessSupport.restorableDisplayID(Int(UInt32.max)) == UInt32.max,
                     "a saved number is a display id exactly when it fits one and is not the null display")
    }
}
