// SPDX-License-Identifier: GPL-3.0-or-later
// The coalescing of the crop frame's nudges and of Rotate presses, as plain state machines (like `RenderSchedule`),
// so tests drive them with fake replies. One request is in flight at a time; a `reset` (photo switch, Cancel) makes
// the reply of whatever is in flight stale, and `done` says so.

/// The crop frame's asks (S14 `edit_crop_nudge`): keys on one handle add up, a drag's latest cumulative delta replaces
/// the one before, one request is in flight, and Confirm waits until nothing is in flight or queued, nor any other
/// request the frame depends on (`hold`: a turn, a flip, a ratio).
public struct NudgeQueue<Handle: Equatable & Sendable>: Sendable {
    public struct Ask: Equatable, Sendable {
        public var handle: Handle
        /// The rect a drag started from; nil for a key, which moves the draft as it is now.
        public var from: [Double]?
        public var dx: Double
        public var dy: Double
    }

    public private(set) var pending: Ask?
    public private(set) var busy = false
    /// Confirm was pressed while an ask was pending or in flight; `takeConfirm` says when it may go.
    public private(set) var confirming = false
    private var generation = 0
    /// The other requests on their way, and the visit they belong to.
    private var held = 0
    private var visit = 0

    public init() {}

    /// Nothing in flight and nothing queued: the draft is what the core last answered.
    public var settled: Bool { !busy && pending == nil && held == 0 }

    /// Another request that will change the frame goes out; its reply hands the token to `release`.
    public mutating func hold() -> Int {
        held += 1
        return visit
    }

    /// The reply (or failure) of a held request. False when a `reset` came meanwhile: drop the reply.
    public mutating func release(_ token: Int) -> Bool {
        guard token == visit else { return false }
        held -= 1
        return true
    }

    public mutating func add(_ handle: Handle, dx: Double, dy: Double, from: [Double]? = nil) {
        var ask = Ask(handle: handle, from: from, dx: dx, dy: dy)
        if from == nil, let p = pending, p.from == nil, p.handle == handle {
            ask.dx += p.dx
            ask.dy += p.dy
        }
        pending = ask
    }

    /// The ask to send now, with the token its reply hands back to `done`; nil while one is in flight or none waits.
    public mutating func next() -> (ask: Ask, token: Int)? {
        guard !busy, let ask = pending else { return nil }
        pending = nil
        busy = true
        return (ask, generation)
    }

    /// The reply (or failure) of the request sent with `token`. False when a `reset` came meanwhile: drop the reply.
    public mutating func done(_ token: Int) -> Bool {
        guard token == generation else { return false }
        busy = false
        return true
    }

    /// Confirm: true when it may commit now; otherwise it is remembered until `takeConfirm`.
    public mutating func confirm() -> Bool {
        if settled { return true }
        confirming = true
        return false
    }

    /// After a reply: true once, when Confirm was waiting and the queue has settled.
    public mutating func takeConfirm() -> Bool {
        guard confirming, settled else { return false }
        confirming = false
        return true
    }

    /// The frame was replaced: nudges asked of the old one are dropped. A waiting Confirm still waits.
    public mutating func forget() {
        pending = nil
        busy = false
        generation += 1
    }

    /// The frame ends (Cancel, Confirm, another photo, an undo): asks and a waiting Confirm are dropped, and a reply
    /// still on its way is stale.
    public mutating func reset() {
        forget()
        confirming = false
        held = 0
        visit += 1
    }
}

/// Rotate presses: one request in flight, presses meanwhile add up quarter turns and go as one follow-up request.
public struct RotateQueue: Sendable {
    public private(set) var pending = 0
    public private(set) var busy = false
    private var generation = 0

    public init() {}

    public mutating func add(_ quarterTurns: Int) {
        pending += quarterTurns
    }

    /// The sum of the waiting turns to send now, with its token; nil while one is in flight or they cancel out.
    public mutating func next() -> (turns: Int, token: Int)? {
        guard !busy, pending != 0 else { return nil }
        defer { pending = 0 }
        busy = true
        return (pending, generation)
    }

    /// The reply (or failure) of the request sent with `token`. False when a `reset` came meanwhile.
    public mutating func done(_ token: Int) -> Bool {
        guard token == generation else { return false }
        busy = false
        return true
    }

    public mutating func reset() {
        pending = 0
        busy = false
        generation += 1
    }
}
