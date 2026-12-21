// SPDX-License-Identifier: GPL-3.0-or-later
// The accessibility rules of S14 §2.13 items 2-4 as plain values, so tests check them without a window. The app
// reads `accessibilityReduceMotion` and `accessibilityReduceTransparency` into `AccessibilitySettings`, asks this
// policy for every animation and region fill, and posts live messages through an `Announcer`
// (`AccessibilityNotification.Announcement` in the app).

/// The system accessibility switches the policy depends on.
public struct AccessibilitySettings: Equatable, Sendable {
    public var reduceMotion: Bool
    public var reduceTransparency: Bool

    public init(reduceMotion: Bool = false, reduceTransparency: Bool = false) {
        self.reduceMotion = reduceMotion
        self.reduceTransparency = reduceTransparency
    }
}

/// A timed animation, as the app would hand it to SwiftUI.
public struct Motion: Equatable, Sendable {
    public enum Curve: Equatable, Sendable {
        /// Entering, leaving and answering the pointer.
        case easeOut
        /// Moving from one place on screen to another.
        case easeInOut
    }

    public let seconds: Double
    public let curve: Curve

    public init(seconds: Double, curve: Curve = .easeOut) {
        self.seconds = seconds
        self.curve = curve
    }

    // The tiers of `design/BRAND.md` principle 3. Views use these, not their own numbers.
    /// Hover and press.
    public static let fast = Motion(seconds: 0.15)
    /// Something enters: a menu, a toast, a row, a section.
    public static let standard = Motion(seconds: 0.22)
    /// Something leaves; also the fade that replaces every move under Reduce Motion.
    public static let exit = Motion(seconds: 0.15)
    /// Something on screen glides to a new place: the tab indicator, a resized grid.
    public static let move = Motion(seconds: 0.22, curve: .easeInOut)
    /// A sheet or panel opened by the pointer, a finished job's tick.
    public static let large = Motion(seconds: 0.35)
}

/// The Edit view's regions that have a fill (S14 §2.13 items 2-3).
public enum ChromeRegion: CaseIterable, Sendable {
    /// The icon-only tool rail: the one place glass may appear.
    case toolRail
    case header
    case toolbar
    case rightPanel
    case filmstrip
    case footer
    case history
    /// The photo canvas and the before/after divider.
    case photoCanvas
    /// The floating action bar over the canvas.
    case actionBar
}

/// How a region is filled: a solid token, or glass (Chrome.swift picks the macOS 26 effect or its older fallback).
public enum Backdrop: Equatable, Sendable {
    case solid(Token)
    case glass
}

/// The Edit view's focus stops, in S10 §2.7.3 order.
public enum FocusStop: CaseIterable, Sendable {
    case topBar
    case presets
    case toolStrip
    case photo
    case actionBar
    case rightPanel
    case filmstrip
    case helpLine
}

/// The Edit right column's tabs (S10 §2.2a).
public enum PanelTab: String, CaseIterable, Sendable {
    case look
    case fineTune
    case details

    public var title: String {
        switch self {
        case .look: "Look"
        case .fineTune: "Fine-tune"
        case .details: "Details"
        }
    }
}

/// Posts a live message to assistive technology.
public protocol Announcer {
    func announce(_ text: String)
}

public struct UIPolicy {
    /// The focus ring: 2 points in the `text` token, at least 3:1 (`HANDOVER.md:123`).
    public static let focusRingWidth: Double = 2
    public static let focusRingToken: Token = .text
    /// The smallest click target, in points, on each side.
    public static let minimumTarget: Double = 24
    /// Tab order of the Edit view (S10 §2.7.3).
    public static let focusOrder: [FocusStop] = [
        .topBar, .presets, .toolStrip, .photo, .actionBar, .rightPanel, .filmstrip, .helpLine,
    ]

    /// Stops made of native AppKit controls (toolbar items, buttons, sliders). macOS gives them keyboard focus only
    /// with Full Keyboard Access ("Keyboard navigation") on; the photo, the filmstrip and the help line are custom
    /// focusable views and always take it.
    public static let nativeStops: Set<FocusStop> = [.topBar, .toolStrip, .actionBar, .rightPanel]

    /// The stop Tab (or ⇧Tab, `backward`) moves to from `stop`: the next of `present` in `focusOrder` that can take
    /// focus, wrapping round. Native stops are skipped without Full Keyboard Access. Nil when no other stop can.
    public static func nextStop(
        from stop: FocusStop?, backward: Bool, present: Set<FocusStop>, fullKeyboardAccess: Bool
    ) -> FocusStop? {
        let order = (backward ? focusOrder.reversed() : focusOrder).filter {
            present.contains($0) && (fullKeyboardAccess || !nativeStops.contains($0))
        }
        guard let stop, let at = order.firstIndex(of: stop) else { return order.first }
        let next = order[(at + 1) % order.count]
        return next == stop ? nil : next
    }

    public var settings: AccessibilitySettings
    private let announcer: any Announcer

    public init(settings: AccessibilitySettings, announcer: any Announcer) {
        self.settings = settings
        self.announcer = announcer
    }

    /// The animation to run, or nil when Reduce motion is on: then nothing animates.
    public func animation(_ motion: Motion) -> Motion? {
        settings.reduceMotion ? nil : motion
    }

    /// A region's fill. Only the tool rail gets glass, and not with Reduce transparency on; the photo surround is
    /// the solid `photo-surround` token, and every region with text is solid, so no text sits on glass.
    public func backdrop(_ region: ChromeRegion) -> Backdrop {
        switch region {
        case .toolRail, .actionBar: settings.reduceTransparency ? .solid(.surface) : .glass
        case .photoCanvas: .solid(.photoSurround)
        case .header, .toolbar, .rightPanel, .filmstrip, .footer, .history: .solid(.surface)
        }
    }

    /// Posts one announcement for a live message (a commit, undo, redo or error). The text comes from the core;
    /// an empty one (`E_PREVIEW_SUPERSEDED`, `E_PREVIEW_SESSION`, S09 §3.4) is never shown, so nothing is posted.
    public func announce(_ text: String) {
        if !text.isEmpty { announcer.announce(text) }
    }
}
