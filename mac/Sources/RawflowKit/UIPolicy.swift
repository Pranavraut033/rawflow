// SPDX-License-Identifier: GPL-3.0-or-later
// The accessibility rules of S14 §2.13 items 2-4 as plain values, so tests check them without a window. The app
// reads `accessibilityReduceMotion` and `accessibilityReduceTransparency` into `AccessibilitySettings`, asks this
// policy for every animation and region fill, and posts live messages through an `Announcer`
// (`AccessibilityNotification.Announcement` in the app).

import Foundation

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

    // The step bar's own two (`stepped-progress-bar`, `path-draw`): a line that is drawn needs longer than a fade.
    /// The line to the next step fills.
    public static let segment = Motion(seconds: 0.45)
    /// A step's tick draws itself.
    public static let tick = Motion(seconds: 0.32)
}

/// The Edit view's regions that have a fill (S14 §2.13 items 2-3).
public enum ChromeRegion: CaseIterable, Sendable {
    /// The tools with their names, on the right edge.
    case tools
    case rightPanel
    case filmstrip
    case footer
    /// The photo canvas and the before/after divider.
    case photoCanvas
    /// The messages that float over a view.
    case toast
}

/// How a region is filled: a solid token, or glass (Chrome.swift picks the macOS 26 effect or its older fallback).
public enum Backdrop: Equatable, Sendable {
    case solid(Token)
    case glass
}

/// The Edit view's focus stops, in their order on screen.
public enum FocusStop: CaseIterable, Sendable {
    case topBar
    case presets
    case photo
    case rightPanel
    /// The column of tools beside the panel.
    case toolStrip
    case filmstrip
    case helpLine
}

/// What the panel shows while no tool has the photo's clicks (S10 §2.2a).
public enum PanelTab: String, Sendable {
    case look
    case fineTune
    case details
    case history
}

/// Everything that can be open at the right of the photo, in the order of its column (S15 §3.1).
public enum EditTool: String, CaseIterable, Sendable {
    case fineTune, look, crop, masks, retouch, history, details

    public init(_ tab: PanelTab) {
        self =
            switch tab {
            case .look: .look
            case .fineTune: .fineTune
            case .details: .details
            case .history: .history
            }
    }

    /// The panel it is; nil for a tool that works on the photo.
    public var panel: PanelTab? {
        switch self {
        case .fineTune: .fineTune
        case .look: .look
        case .history: .history
        case .details: .details
        case .crop, .masks, .retouch: nil
        }
    }

    public var title: String {
        switch self {
        case .fineTune: "Fine-tune"
        case .look: "Look"
        case .crop: "Crop"
        case .masks: "Masks"
        case .retouch: "Retouch"
        case .history: "History"
        case .details: "Details"
        }
    }

    public var symbol: String {
        switch self {
        case .fineTune: "slider.horizontal.3"
        case .look: "camera.filters"
        case .crop: "crop.rotate"
        case .masks: "circle.lefthalf.filled"
        case .retouch: "bandage"
        case .history: "clock.arrow.circlepath"
        case .details: "info.circle"
        }
    }

    public var help: String {
        switch self {
        case .fineTune: "Light, colour and detail, by hand"
        case .look: "Presets and how strong they are"
        case .crop: "Crop, turn and straighten"
        case .masks: "Change only a part of the photo"
        case .retouch: "Remove spots and red eyes"
        case .history: "Every step of this photo's edit"
        case .details: "Camera, file and description"
        }
    }
}

/// A place the keyboard can stand in the right panel; no control is the section's header.
public struct PanelStop: Hashable, Sendable {
    public let section: String
    public let control: String?

    public init(section: String, control: String? = nil) {
        self.section = section
        self.control = control
    }
}

/// A panel section's controls in the order shown, also while the section is closed.
public struct PanelStops: Equatable, Sendable {
    let id: String
    let controls: [String]

    public init(id: String, controls: [String]) {
        self.id = id
        self.controls = controls
    }

    /// ↑ (`by` -1) and ↓ (1): the control before or after `stop`, across sections. A section with no controls is met at
    /// its header. From nowhere in `all`, ↓ gives the first control. Nil at either end.
    public static func control(from stop: PanelStop?, by: Int, in all: [PanelStops]) -> PanelStop? {
        let order = all.flatMap { s in
            [PanelStop(section: s.id)] + s.controls.map { PanelStop(section: s.id, control: $0) }
        }
        let headers = Set(all.filter { !$0.controls.isEmpty }.map { PanelStop(section: $0.id) })
        let at = stop.flatMap(order.firstIndex) ?? -1
        return by < 0 ? order.prefix(max(at, 0)).last { !headers.contains($0) }
            : order.dropFirst(at + 1).first { !headers.contains($0) }
    }

    /// ⌥↑ and ⌥↓: the header before or after `stop`; ⌥↑ on a control gives its own section's.
    public static func header(from stop: PanelStop?, by: Int, in all: [PanelStops]) -> PanelStop? {
        guard let stop, let at = all.firstIndex(where: { $0.id == stop.section }) else {
            return by > 0 ? all.first.map { PanelStop(section: $0.id) } : nil
        }
        let next = by < 0 && stop.control != nil ? at : at + by
        return all.indices.contains(next) ? PanelStop(section: all[next].id) : nil
    }
}

/// A slider's value as text, and typed text as a value.
public enum SliderText {
    /// The fewest decimals from `least` to `most` that write `v` in full.
    private static func decimals(_ v: Double, _ least: Int, _ most: Int) -> Int {
        (least..<most).first {
            let scaled = v * pow(10, Double($0))
            return abs(scaled - scaled.rounded()) < 1e-4
        } ?? most
    }

    private static func write(_ v: Double, _ decimals: Int) -> String {
        String(format: "%.\(decimals)f", v == 0 ? 0 : v)  // never "-0"
    }

    /// The decimals of `step`, and one more for a value they cannot write (12.3 on a step of 1).
    public static func format(_ v: Double, step: Double) -> String {
        let base = decimals(step, 0, 3)
        return write(v, decimals(v, base, base + 1))
    }

    /// The value with every decimal it has: what the field starts with, so Return alone changes nothing.
    public static func full(_ v: Double, step: Double) -> String { write(v, decimals(v, decimals(step, 0, 3), 6)) }

    /// A typed number, with `,` or `.` and an optional unit; nil when it is not one.
    public static func number(_ text: String) -> Double? {
        let digits = text.trimmingCharacters(in: CharacterSet(charactersIn: "%°").union(.whitespaces))
        return Double(digits.replacingOccurrences(of: ",", with: ".")).flatMap { $0.isFinite ? $0 : nil }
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
    /// Tab order of the Edit view.
    public static let focusOrder: [FocusStop] = [
        .topBar, .presets, .photo, .rightPanel, .toolStrip, .filmstrip, .helpLine,
    ]

    /// Stops made of native AppKit controls (toolbar items, buttons). macOS gives them keyboard focus only with Full
    /// Keyboard Access ("Keyboard navigation") on; the others (photo, panel, tools, filmstrip, help line) are custom
    /// focusable views and always take it.
    public static let nativeStops: Set<FocusStop> = [.topBar]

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

    /// A region's fill. Only the toasts get glass, and not with Reduce transparency on; the photo surround is the solid
    /// `photo-surround` token, and every region with text is solid. The toasts have a wash of `surface` on their glass, so
    /// their text stays readable. The window's toolbar is the system's own glass.
    public func backdrop(_ region: ChromeRegion) -> Backdrop {
        switch region {
        case .toast: settings.reduceTransparency ? .solid(.surface) : .glass
        case .photoCanvas: .solid(.photoSurround)
        case .tools, .rightPanel, .filmstrip, .footer: .solid(.surface)
        }
    }

    /// Posts one announcement for a live message (a commit, undo, redo or error). The text comes from the core;
    /// an empty one (`E_PREVIEW_SUPERSEDED`, `E_PREVIEW_SESSION`, S09 §3.4) is never shown, so nothing is posted.
    public func announce(_ text: String) {
        if !text.isEmpty { announcer.announce(text) }
    }
}
