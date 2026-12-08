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
import Foundation
import RemoteMenuCore

public enum PresenterOverlayAction: Equatable, Sendable {
    case show(x: Double, y: Double)
    case hide
    case none
}

/// Pure, AppKit-free state machine for the presenter laser dot overlay:
/// normalizes `[0.0, 1.0]` coordinates, flips Y for macOS AppKit screens,
/// and determines 2-second inactivity fade-out expiry.
public struct PresenterOverlayModel: Equatable, Sendable {
    public static let defaultInactivityTimeout: TimeInterval = 2.0

    public var visible: Bool
    public var normalizedX: Double
    public var normalizedY: Double
    public var lastActivityAt: Date?
    public var inactivityTimeout: TimeInterval

    public init(
        visible: Bool = false,
        normalizedX: Double = 0.5,
        normalizedY: Double = 0.5,
        lastActivityAt: Date? = nil,
        inactivityTimeout: TimeInterval = PresenterOverlayModel.defaultInactivityTimeout
    ) {
        self.visible = visible
        self.normalizedX = Self.clampUnit(normalizedX)
        self.normalizedY = Self.clampUnit(normalizedY)
        self.lastActivityAt = lastActivityAt
        self.inactivityTimeout = inactivityTimeout
    }

    public static func clampUnit(_ value: Double) -> Double {
        guard value.isFinite else { return 0.5 }
        return min(1.0, max(0.0, value))
    }

    public mutating func apply(eventJSON data: Data, now: Date = Date()) -> PresenterOverlayAction {
        guard let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let action = (obj["action"] as? String)?.lowercased()
        else {
            return .none
        }
        switch action {
        case "pointer_move":
            let x = Self.clampUnit((obj["x"] as? Double) ?? normalizedX)
            let y = Self.clampUnit((obj["y"] as? Double) ?? normalizedY)
            normalizedX = x
            normalizedY = y
            visible = true
            lastActivityAt = now
            return .show(x: x, y: y)
        case "pointer_hide", "stop":
            visible = false
            lastActivityAt = nil
            return .hide
        default:
            return .none
        }
    }

    public mutating func expireIfInactive(now: Date = Date()) -> Bool {
        guard visible, let lastActivityAt else { return false }
        if now.timeIntervalSince(lastActivityAt) >= inactivityTimeout {
            visible = false
            self.lastActivityAt = nil
            return true
        }
        return false
    }

    /// Maps normalized `(0..1, 0..1)` (top-left origin) into AppKit screen coordinates (bottom-left origin).
    public func screenPoint(in frame: CGRect) -> CGPoint {
        let sx = frame.minX + normalizedX * frame.width
        let sy = frame.minY + (1.0 - normalizedY) * frame.height
        return CGPoint(x: sx, y: sy)
    }
}

/// Click-through, borderless, non-activating translucent laser dot window rendered at `.screenSaver` level.
@MainActor
public final class PresenterOverlayWindow {
    private var window: NSWindow?
    private var dotView: LaserDotView?
    private var fadeWorkItem: DispatchWorkItem?
    private var model = PresenterOverlayModel()

    public init() {}

    public func handleEventJSON(_ data: Data) {
        let action = model.apply(eventJSON: data, now: Date())
        switch action {
        case .show:
            showCurrentPoint()
        case .hide:
            hideImmediately()
        case .none:
            break
        }
    }

    public func hideImmediately() {
        fadeWorkItem?.cancel()
        fadeWorkItem = nil
        window?.orderOut(nil)
    }

    private func showCurrentPoint() {
        guard let screen = NSScreen.main ?? NSScreen.screens.first else { return }
        let frame = screen.frame
        let win = ensureWindow(frame: frame)
        if win.frame != frame {
            win.setFrame(frame, display: false)
        }
        let pt = model.screenPoint(in: CGRect(origin: .zero, size: frame.size))
        dotView?.dotCenter = pt
        dotView?.needsDisplay = true
        win.alphaValue = 1.0
        win.orderFrontRegardless()

        fadeWorkItem?.cancel()
        let work = DispatchWorkItem { [weak self] in
            self?.fadeOut()
        }
        fadeWorkItem = work
        DispatchQueue.main.asyncAfter(deadline: .now() + model.inactivityTimeout, execute: work)
    }

    private func fadeOut() {
        guard let win = window else { return }
        _ = model.expireIfInactive(now: Date())
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = 0.25
            win.animator().alphaValue = 0.0
        } completionHandler: { [weak win] in
            Task { @MainActor in
                if let win, win.alphaValue <= 0.01 {
                    win.orderOut(nil)
                }
            }
        }
    }

    private func ensureWindow(frame: CGRect) -> NSWindow {
        if let existing = window { return existing }
        let win = NSWindow(
            contentRect: frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = false
        win.ignoresMouseEvents = true
        win.level = .screenSaver
        win.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle, .stationary]
        win.isReleasedWhenClosed = false
        let view = LaserDotView(frame: CGRect(origin: .zero, size: frame.size))
        view.autoresizingMask = [.width, .height]
        win.contentView = view
        self.dotView = view
        self.window = win
        return win
    }
}

private final class LaserDotView: NSView {
    var dotCenter: CGPoint = .zero

    override var isOpaque: Bool { false }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.clear(bounds)

        let outerRadius: CGFloat = 18
        let outerRect = CGRect(
            x: dotCenter.x - outerRadius,
            y: dotCenter.y - outerRadius,
            width: outerRadius * 2,
            height: outerRadius * 2
        )
        ctx.setFillColor(NSColor(calibratedRed: 1.0, green: 0.22, blue: 0.20, alpha: 0.28).cgColor)
        ctx.fillEllipse(in: outerRect)

        let innerRadius: CGFloat = 7
        let innerRect = CGRect(
            x: dotCenter.x - innerRadius,
            y: dotCenter.y - innerRadius,
            width: innerRadius * 2,
            height: innerRadius * 2
        )
        ctx.setFillColor(NSColor(calibratedRed: 1.0, green: 0.24, blue: 0.20, alpha: 0.96).cgColor)
        ctx.fillEllipse(in: innerRect)
        ctx.setStrokeColor(NSColor.white.withAlphaComponent(0.85).cgColor)
        ctx.setLineWidth(1.5)
        ctx.strokeEllipse(in: innerRect)
    }
}

/// Streams `GET /v1/events/mac` SSE events from `macagent` on loopback so `presenter`
/// laser pointer updates render with sub-frame latency without polling.
public final class MacEventsSubscriber: @unchecked Sendable {
    private let lock = NSLock()
    private var task: Task<Void, Never>?
    private let baseURL: URL
    private let tokenURL: URL

    public init(baseURL: URL = AgentPaths.baseURL, tokenURL: URL) {
        self.baseURL = baseURL
        self.tokenURL = tokenURL
    }

    public func start(onEvent: @escaping @Sendable (_ event: String, _ data: Data) -> Void) {
        stop()
        let baseURL = self.baseURL
        let tokenURL = self.tokenURL
        let created = Task.detached(priority: .userInitiated) {
            while !Task.isCancelled {
                do {
                    try await Self.streamOnce(baseURL: baseURL, tokenURL: tokenURL, onEvent: onEvent)
                } catch {
                    if Task.isCancelled { break }
                }
                try? await Task.sleep(nanoseconds: 2_000_000_000)
            }
        }
        lock.lock()
        task = created
        lock.unlock()
    }

    public func stop() {
        lock.lock()
        let existing = task
        task = nil
        lock.unlock()
        existing?.cancel()
    }

    private static func streamOnce(
        baseURL: URL,
        tokenURL: URL,
        onEvent: @escaping @Sendable (String, Data) -> Void
    ) async throws {
        var req = URLRequest(url: baseURL.appendingPathComponent("v1/events/mac"))
        req.timeoutInterval = 300
        req.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        if let tokData = try? Data(contentsOf: tokenURL) {
            let tok = String(decoding: tokData, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            if !tok.isEmpty {
                req.setValue("Bearer \(tok)", forHTTPHeaderField: "Authorization")
            }
        }
        let (bytes, response) = try await URLSession.shared.bytes(for: req)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            return
        }
        var currentEvent = "message"
        var dataLines: [String] = []
        for try await line in bytes.lines {
            if Task.isCancelled { break }
            if line.isEmpty {
                if !dataLines.isEmpty {
                    let joined = dataLines.joined(separator: "\n")
                    onEvent(currentEvent, Data(joined.utf8))
                    currentEvent = "message"
                    dataLines.removeAll(keepingCapacity: true)
                }
                continue
            }
            if line.hasPrefix(":") { continue }
            if line.hasPrefix("event:") {
                currentEvent = line.dropFirst(6).trimmingCharacters(in: .whitespaces)
            } else if line.hasPrefix("data:") {
                let raw = line.dropFirst(5)
                let val = raw.hasPrefix(" ") ? String(raw.dropFirst()) : String(raw)
                dataLines.append(val)
            }
        }
    }
}
