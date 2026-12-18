// SPDX-License-Identifier: GPL-3.0-or-later
// Pure state logic for the toast auto-dismiss timer: 4 s countdown, paused while hovered, restarted on leave or new
// text, dismissed immediately by Close/Esc/expiry.

public struct ToastTimer: Equatable, Sendable {
    public static let duration: Double = 4.0

    public private(set) var text: String?
    public private(set) var hovered = false
    /// Incremented whenever a fresh countdown should start (new text or pointer leaves the toast).
    public private(set) var generation = 0

    public init() {}

    /// Whether a countdown task should be running right now.
    public var shouldSchedule: Bool { text != nil && !hovered }

    /// Shows `next` (or clears when nil). Non-nil text always restarts the timer.
    public mutating func show(_ next: String?) {
        text = next
        if next != nil { generation += 1 }
    }

    /// Updates pointer hover state. Leaving while a toast is visible restarts the full countdown.
    public mutating func setHovered(_ inside: Bool) {
        guard hovered != inside else { return }
        hovered = inside
        if !inside, text != nil { generation += 1 }
    }

    /// Dismisses the toast immediately.
    public mutating func dismiss() {
        text = nil
        hovered = false
    }

    /// Handles expiry of a timer started for `gen`. Returns true if the toast should now dismiss.
    public mutating func timerFired(generation gen: Int) -> Bool {
        guard shouldSchedule, gen == generation else { return false }
        dismiss()
        return true
    }
}
