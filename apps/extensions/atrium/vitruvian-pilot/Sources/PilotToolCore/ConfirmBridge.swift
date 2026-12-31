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

import Combine
import Foundation
import FreefallClient

/// A confirmation the brain is waiting on: a line its safety gate wants the
/// user to allow first.
public struct AgentConfirm: Equatable, Sendable {
    public var id: String
    public var summary: String
    public init(id: String, summary: String) {
        self.id = id
        self.summary = summary
    }
}

/// Brings the brain's confirmations to Pilot's panel too. Freefall's client
/// asks the user through its companion overlay's pill (without an overlay it
/// answers every confirmation from a fixed policy: no). Pilot shows that
/// pill and also offers the panel's Allow and Deny, answering the same
/// confirmation. The overlay's own rules hold: a no always counts, a yes not in
/// the first second, and the countdown answers no when it runs out. Only the
/// pill's rule that the pointer rests on it cannot apply to a button elsewhere.
public final class ConfirmBridge {
    public let model: BuddyModel
    private var watch: AnyCancellable?

    /// `changed` runs on the main thread with the confirmation now waiting,
    /// or nil once it is answered or gone.
    public init(model: BuddyModel, changed: @escaping (AgentConfirm?) -> Void) {
        self.model = model
        watch = model.$confirm
            .dropFirst()  // the value it starts with is no change
            .map { $0.map { AgentConfirm(id: $0.id, summary: $0.summary) } }
            .removeDuplicates()
            .receive(on: DispatchQueue.main)
            .sink(receiveValue: changed)
    }

    /// The user's answer from the panel. Returns false when the waiting
    /// confirmation is not `id` (already answered or timed out).
    @discardableResult
    public func answer(_ id: String, approved: Bool) -> Bool {
        guard model.confirm?.id == id else { return false }
        model.answerConfirm(approved, source: .panel)
        return model.confirm == nil
    }
}
