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

/// One numbered step of adding the app through "+" and the Open panel.
struct Step: Equatable, Identifiable {
    enum State: Equatable {
        case done
        /// The step to do now.
        case current
        case upcoming
    }

    let number: Int
    let text: String
    let state: State

    var id: Int { number }
}

/// The numbered steps: a number badge, the accent colour on the step at hand,
/// and a green check once a step is done.
struct PickerSteps: View {
    let steps: [Step]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(steps) { step in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    badge(step)
                    Text(step.text)
                        .font(.callout)
                        .foregroundStyle(step.state == .upcoming ? .secondary : .primary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                // VoiceOver reads each step as one line.
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Self.accessibilityLabel(step))
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .animation(.easeInOut(duration: 0.2), value: steps)
    }

    @ViewBuilder private func badge(_ step: Step) -> some View {
        if step.state == .done {
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 18))
                .foregroundStyle(.green)
                .frame(width: 20, height: 20)
                .transition(.opacity.combined(with: .scale))
        } else {
            Text("\(step.number)")
                .font(.caption.bold().monospacedDigit())
                .foregroundStyle(step.state == .current ? Color.white : Color.primary)
                .frame(width: 20, height: 20)
                .background(
                    Circle().fill(step.state == .current ? Color.accentColor : Color.primary.opacity(0.12)))
        }
    }

    static func accessibilityLabel(_ step: Step) -> String {
        let state =
            switch step.state {
            case .done: ", done"
            case .current: ", now"
            case .upcoming: ""
            }
        return "Step \(step.number)\(state): \(step.text)"
    }
}
