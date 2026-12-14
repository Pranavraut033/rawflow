// SPDX-License-Identifier: GPL-3.0-or-later
// When the "?" popover asks the core for its two renders (Tauri `ExplainPopover.tsx`): at once on open, 250 ms after the
// document last changed, and again 250 ms after a superseded reply. One request is in flight; a reply for a popover
// that is closed or was opened again since is dropped. Time is given by the caller, so tests run without a clock.
public struct ExplainAsk: Sendable {
    /// How long the document must hold still before the renders are asked for again.
    public static let quiet = 0.25

    /// The control whose popover is open.
    public private(set) var control: String?
    private var generation = 0
    private var asap = false
    private var due: Double?
    private var inFlight = false

    public init() {}

    /// The popover shows the renders, or is waiting to ask for them.
    public var busy: Bool { control != nil && (asap || due != nil || inFlight) }

    /// The popover opens: the first ask goes at once. Returns the generation a reply must carry.
    @discardableResult
    public mutating func open(_ control: String) -> Int {
        generation += 1
        self.control = control
        asap = true
        due = nil
        return generation
    }

    /// `token` is the open popover's generation (a plan reply for an older one is dropped).
    public func isCurrent(_ token: Int) -> Bool { control != nil && token == generation }

    public mutating func close() {
        control = nil
        asap = false
        due = nil
    }

    /// The document changed: the next ask goes after `quiet` (a first ask not sent yet stays at once).
    public mutating func changed(at now: Double) {
        guard control != nil, !asap else { return }
        due = now + Self.quiet
    }

    /// The generation to send, once one is due and none is in flight.
    public mutating func next(at now: Double) -> Int? {
        guard control != nil, !inFlight, asap || due.map({ now >= $0 }) == true else { return nil }
        asap = false
        due = nil
        inFlight = true
        return generation
    }

    /// Seconds until the next ask is due; nil when none waits (or one is in flight).
    public func remaining(at now: Double) -> Double? {
        guard control != nil, !inFlight else { return nil }
        return asap ? 0 : due.map { max(0, $0 - now) }
    }

    /// A reply came. True when it is for the open popover and shows; false when it is to be dropped.
    public mutating func done(_ token: Int) -> Bool {
        inFlight = false
        return control != nil && token == generation
    }

    /// `E_PREVIEW_SUPERSEDED`: the same ask goes again after `quiet`. False when the reply is to be dropped.
    public mutating func superseded(_ token: Int, at now: Double) -> Bool {
        guard done(token) else { return false }
        due = now + Self.quiet
        return true
    }
}
