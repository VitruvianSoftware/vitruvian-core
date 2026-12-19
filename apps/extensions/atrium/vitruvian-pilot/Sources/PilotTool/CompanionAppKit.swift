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
import CoreGraphics
import Foundation
import FreefallClient
import PilotToolCore
import UniformTypeIdentifiers
#if canImport(ImagePlayground)
import ImagePlayground
#endif

enum CompanionAppKitError: Error, LocalizedError, Equatable, Sendable {
    case cancelled
    case dryRunDisabled
    case imagePlaygroundUnavailable
    case noScreen

    var errorDescription: String? {
        switch self {
        case .cancelled:
            return "Cancelled."
        case .dryRunDisabled:
            return "Interactive macOS panels are disabled in dry-run mode."
        case .imagePlaygroundUnavailable:
            return "Apple Image Playground is unavailable on this Mac."
        case .noScreen:
            return "No screen is available to show the companion overlay."
        }
    }
}

/// AppKit integrations for Companion Studio: file upload (`NSOpenPanel`),
/// weak-linked Apple Image Playground (`ImagePlaygroundViewController`),
/// and the 4-second on-screen flight-arc & state-cycle test.
/// Every method is a safe no-op when `dryRun == true`.
@MainActor
enum CompanionAppKit {
    private static var activeOverlayDemo: OverlayController?
    private static var overlayDemoToken: UInt64 = 0
    private static var activePlaygroundSession: AnyObject?

    /// Returns `true` only on macOS 15.1+ Macs where Apple Image Playground is available
    /// and Pilot is not running in dry-run conformance mode.
    static func isImagePlaygroundAvailable(dryRun: Bool) -> Bool {
        guard !dryRun else { return false }
        #if canImport(ImagePlayground)
        if #available(macOS 15.1, *) {
            return ImagePlaygroundViewController.isAvailable
        }
        #endif
        return false
    }

    /// Presents `NSOpenPanel` for `.png`, `.jpeg`, `.webp`, and `.heic` companion artwork.
    static func pickImageFile(dryRun: Bool, completion: @escaping @Sendable (URL?) -> Void) {
        guard !dryRun else {
            completion(nil)
            return
        }
        NSApp.activate(ignoringOtherApps: true)
        let panel = NSOpenPanel()
        panel.title = "Choose Companion Image"
        panel.prompt = "Choose"
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        panel.allowedContentTypes = [.png, .jpeg, .webP, .heic]
        panel.begin { response in
            completion(response == .OK ? panel.url : nil)
        }
    }

    /// Presents weak-linked `ImagePlaygroundViewController` inside a standalone `NSWindow`
    /// on macOS 15.1+, pre-seeding `.text(prompt)` when provided.
    static func presentImagePlayground(
        dryRun: Bool,
        prompt: String,
        completion: @escaping @Sendable (Result<URL, Error>) -> Void
    ) {
        guard !dryRun else {
            completion(.failure(CompanionAppKitError.dryRunDisabled))
            return
        }
        #if canImport(ImagePlayground)
        if #available(macOS 15.1, *) {
            guard ImagePlaygroundViewController.isAvailable else {
                completion(.failure(CompanionAppKitError.imagePlaygroundUnavailable))
                return
            }
            if let existing = activePlaygroundSession as? ImagePlaygroundSession {
                activePlaygroundSession = nil
                existing.closeAndCancel()
            }
            let session = ImagePlaygroundSession(prompt: prompt) { result in
                activePlaygroundSession = nil
                completion(result)
            }
            activePlaygroundSession = session
            session.present()
            return
        }
        #endif
        completion(.failure(CompanionAppKitError.imagePlaygroundUnavailable))
    }

    /// Closes any open Apple Image Playground window cleanly without leaving an orphaned window on screen.
    static func cancelImagePlayground(dryRun: Bool) {
        guard !dryRun else { return }
        #if canImport(ImagePlayground)
        if #available(macOS 15.1, *) {
            if let existing = activePlaygroundSession as? ImagePlaygroundSession {
                activePlaygroundSession = nil
                existing.closeSilently()
            }
        }
        #endif
    }

    /// Plays a lively 4-second on-screen flight arc and state cycle
    /// (`listening -> thinking -> working -> done`) using the active companion overlay.
    static func runOnScreenTest(
        dryRun: Bool,
        profile: CompanionProfile,
        done: @escaping @Sendable () -> Void
    ) {
        guard !dryRun else {
            done()
            return
        }
        guard NSScreen.main != nil else {
            done()
            return
        }

        activeOverlayDemo?.hide()
        activeOverlayDemo = nil
        overlayDemoToken &+= 1
        let token = overlayDemoToken

        let overlay = OverlayController()
        activeOverlayDemo = overlay
        overlay.show()

        let model = overlay.model
        model.followPointer = false

        let bounds = CGDisplayBounds(CGMainDisplayID())
        let dx = min(220, bounds.width * 0.14)
        let dy = min(110, bounds.height * 0.10)
        let pListening = CGPoint(x: bounds.midX - dx * 0.75, y: bounds.midY - dy * 0.55)
        let pThinking = CGPoint(x: bounds.midX + dx * 0.25, y: bounds.midY - dy * 0.90)
        let pWorking = CGPoint(x: bounds.midX + dx * 0.95, y: bounds.midY + dy * 0.15)
        let pDone = CGPoint(x: bounds.midX, y: bounds.midY)

        // 0.0 s: listening with mic aura rings
        model.set(state: .listening, text: "Listening")
        model.setMicLevel(0.65)
        model.fly(to: pListening)

        // 1.0 s: thinking with shimmer & orbiting stars
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
            guard overlayDemoToken == token else { return }
            model.setMicLevel(0)
            model.set(state: .thinking, text: "Thinking")
            model.fly(to: pThinking)
        }

        // 2.0 s: working with eager lean & custom particle trail
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) {
            guard overlayDemoToken == token else { return }
            model.set(state: .working, text: "Working")
            model.fly(to: pWorking)
        }

        // 3.0 s: done celebration burst & greeting bubble
        let displayName = profile.name
        DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) {
            guard overlayDemoToken == token else { return }
            model.set(state: .done, text: "Done")
            model.fly(to: pDone)
            model.say("Hi! I'm \(displayName).")
        }

        // 4.0 s: finish cleanly
        DispatchQueue.main.asyncAfter(deadline: .now() + 4.0) {
            guard overlayDemoToken == token else { return }
            overlay.hide()
            if activeOverlayDemo === overlay {
                activeOverlayDemo = nil
            }
            done()
        }
    }
}

#if canImport(ImagePlayground)
@available(macOS 15.1, *)
@MainActor
private final class ImagePlaygroundSession: NSObject, ImagePlaygroundViewController.Delegate, NSWindowDelegate {
    private let viewController: ImagePlaygroundViewController
    private let window: NSWindow
    private var completion: (@MainActor (Result<URL, Error>) -> Void)?

    init(prompt: String, completion: @escaping @MainActor (Result<URL, Error>) -> Void) {
        self.viewController = ImagePlaygroundViewController()
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            self.viewController.concepts = [.text(trimmed)]
        }
        let win = NSWindow(contentViewController: viewController)
        win.title = "Apple Image Playground"
        win.styleMask = [.titled, .closable, .miniaturizable]
        win.setContentSize(NSSize(width: 800, height: 600))
        win.center()
        win.isReleasedWhenClosed = false
        self.window = win
        self.completion = completion
        super.init()
        self.viewController.delegate = self
        self.window.delegate = self
    }

    func present() {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }

    func closeAndCancel() {
        finish(.failure(CompanionAppKitError.cancelled))
    }

    func closeSilently() {
        completion = nil
        window.delegate = nil
        viewController.delegate = nil
        window.orderOut(nil)
    }

    func imagePlaygroundViewController(
        _ imagePlaygroundViewController: ImagePlaygroundViewController,
        didCreateImageAt imageURL: URL
    ) {
        finish(.success(imageURL))
    }

    func imagePlaygroundViewControllerDidCancel(_ imagePlaygroundViewController: ImagePlaygroundViewController) {
        finish(.failure(CompanionAppKitError.cancelled))
    }

    func windowWillClose(_ notification: Notification) {
        finish(.failure(CompanionAppKitError.cancelled))
    }

    private func finish(_ result: Result<URL, Error>) {
        guard let done = completion else { return }
        completion = nil
        window.delegate = nil
        viewController.delegate = nil
        window.orderOut(nil)
        done(result)
    }
}
#endif
