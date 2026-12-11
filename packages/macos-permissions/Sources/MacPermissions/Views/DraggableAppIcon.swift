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

import AppKit
import SwiftUI

/// An app's icon that can be dragged into a System Settings list as the app's
/// file URL, for a helper app that is hard to find with the + button's file picker.
public struct DraggableAppIcon: View {
    private let appURL: URL

    public init(appURL: URL) {
        self.appURL = appURL
    }

    public var body: some View {
        Image(nsImage: NSWorkspace.shared.icon(forFile: appURL.path(percentEncoded: false)))
            .resizable()
            .frame(width: 48, height: 48)
            .onDrag { NSItemProvider(object: appURL as NSURL) }
            .help("Drag into the list in System Settings")
            .accessibilityLabel(appURL.deletingPathExtension().lastPathComponent)
    }
}
