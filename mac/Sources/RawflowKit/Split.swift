// SPDX-License-Identifier: GPL-3.0-or-later
// The before/after split (S03 §2 row 18: "a split view is two frames composed by the UI"; S10 §2.5 key Y): where the
// photo and the divider sit, and when the before frame must be rendered again. No photo logic: the before document
// is the core's (`edit_before_doc`), and the app only compares it.
import CoreGraphics

/// The split's geometry. `fraction` is the divider's place across the photo: 0 is its left edge, 1 its right; the
/// before frame shows left of it, the after frame right of it.
public struct SplitGeometry: Equatable, Sendable {
    /// One arrow press or VoiceOver increment moves the divider by this much of the photo's width.
    public static let step = 0.05
    public static let gripWidth: CGFloat = 28

    public private(set) var fraction: Double

    public init(fraction: Double = 0.5) {
        self.fraction = Self.clamp(fraction)
    }

    /// Sets the divider, clamped to the photo; a value that is not finite puts it back in the middle.
    public mutating func set(_ fraction: Double) {
        self.fraction = Self.clamp(fraction)
    }

    /// Moves the divider by `steps` of `step` (negative is left).
    public mutating func move(_ steps: Int) {
        set(fraction + Double(steps) * Self.step)
    }

    /// Follows a drag: `x` is the pointer in the container, `photo` the photo's rect in the same space.
    public mutating func drag(toX x: Double, photo: CGRect) {
        guard photo.width > 0 else { return }
        set((x - photo.minX) / photo.width)
    }

    /// The divider's x in the container.
    public func dividerX(photo: CGRect) -> Double {
        photo.minX + fraction * photo.width
    }

    /// The strip along the divider that takes its drag, `gripWidth` wide.
    public func grip(photo: CGRect) -> CGRect {
        CGRect(x: dividerX(photo: photo) - Self.gripWidth / 2, y: photo.minY, width: Self.gripWidth, height: photo.height)
    }

    /// The part of the photo the before frame covers: from its left edge to the divider.
    public func beforeRect(photo: CGRect) -> CGRect {
        CGRect(x: photo.minX, y: photo.minY, width: fraction * photo.width, height: photo.height)
    }

    /// The rect an image of `image` size takes when fitted, centred, into `container` (SwiftUI's `scaledToFit`).
    /// Both frames are drawn into it, so a smaller drag frame and a full before frame line up.
    public static func fit(_ image: CGSize, in container: CGSize) -> CGRect {
        guard image.width > 0, image.height > 0, container.width > 0, container.height > 0 else { return .zero }
        let scale = min(container.width / image.width, container.height / image.height)
        let size = CGSize(width: image.width * scale, height: image.height * scale)
        return CGRect(
            x: (container.width - size.width) / 2, y: (container.height - size.height) / 2, width: size.width,
            height: size.height)
    }

    private static func clamp(_ f: Double) -> Double {
        f.isFinite ? min(1, max(0, f)) : 0.5
    }
}

/// When to render the before frame. It depends only on the before document (geometry and optics ops, S05 §2.14),
/// the session and the view, so it is asked for once per settled after frame and only when that key changed, never
/// per drag tick. It goes only while no after render is on its way, so it never supersedes one on the engine's main
/// lane (one running, one waiting, S03 §2.17); a skipped, superseded or dropped before render is asked again after
/// the next settled after frame.
public struct BeforeTracker<Key: Equatable & Sendable>: Sendable {
    /// The key of the before frame on screen.
    public private(set) var drawn: Key?
    /// The key of the before render on its way.
    public private(set) var pending: Key?

    public init() {}

    /// A settled after frame was drawn in split mode and the before document for it is `key`: true when a before
    /// render should go now (the frame on screen, or the one on its way, is for another key). `afterInFlight` is
    /// the number of after renders not answered yet: one of them will draw and ask again, so none goes now.
    public mutating func want(_ key: Key, afterInFlight: Int) -> Bool {
        guard afterInFlight == 0, key != drawn, key != pending else { return false }
        pending = key
        return true
    }

    /// The before frame for `key` was drawn.
    public mutating func drawn(_ key: Key) {
        drawn = key
        if pending == key { pending = nil }
    }

    /// The before render for `key` failed, was superseded, or its frame was dropped: ask again next time.
    public mutating func failed(_ key: Key) {
        if pending == key { pending = nil }
    }

    /// A new photo, session or serve: nothing on screen is current.
    public mutating func reset() {
        drawn = nil
        pending = nil
    }
}
