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

import SwiftUI

/// The first-run step: why the app wants each permission, its live state, and
/// a way on. Blocks nothing: "Skip for now" is always there.
public struct PermissionsOnboardingView: View {
    private let appName: String
    private let center: PermissionCenter
    private let onFinish: () -> Void

    /// `onFinish` runs on both "Continue" and "Skip for now".
    public init(appName: String, center: PermissionCenter, onFinish: @escaping () -> Void) {
        self.appName = appName
        self.center = center
        self.onFinish = onFinish
    }

    public var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 6) {
                Text("Grant System Permissions")
                    .font(.title2.weight(.semibold))
                Text("So \(appName) doesn't stop to ask while you're using it.")
                    .foregroundStyle(.secondary)
            }
            .multilineTextAlignment(.center)
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 16)

            Divider()
            ScrollView {
                PermissionsList(center: center)
                    .padding(.horizontal, 24)
                    .padding(.vertical, 12)
            }
            // As tall as the rows, up to a height that fits small screens.
            .frame(maxHeight: 520)
            Divider()

            HStack {
                Spacer()
                Button("Skip for now", action: onFinish)
                    .keyboardShortcut(.cancelAction)
                Button("Continue", action: onFinish)
                    .keyboardShortcut(.defaultAction)
            }
            .padding(16)
        }
    }
}
