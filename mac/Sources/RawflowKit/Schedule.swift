// SPDX-License-Identifier: GPL-3.0-or-later
// The client's render timing (S14 §2.6), as plain state machines driven by the caller's clock, so tests run them
// with a fake one. The app feeds `RenderSchedule` its input events and one `tick` per display refresh, and runs the
// actions that come out; `LaneFilter` decides which frames may be drawn.

/// When to send `preview_render`, `preview_histogram` and `library_commit` (S14 §2.6 items 1, 2, 4, 5).
/// Times are seconds on one monotonic clock.
public struct RenderSchedule: Sendable {
    public enum Action: Equatable, Sendable {
        case render(dragging: Bool)
        case histogram
        case commit
    }

    /// `dragging: false` follows this long after the last drag change (S03 §2 row 16).
    public static let dragQuiet = 0.150
    /// On the CPU backend the histogram waits this long with no change (S03 §2 row 19).
    public static let histogramQuiet = 0.150
    /// A keyboard nudge commits after this long without another (`Slider.tsx:3`).
    public static let nudgeQuiet = 0.600

    public let gpu: Bool
    /// What the next render will carry as `dragging`.
    public private(set) var dragging = false
    private var gesture = false
    private var gestureChanged = false
    private var dirty = false
    private var finalDue = false
    /// A `.render` handed out whose reply (a frame, a failure or a supersede) has not come yet (`renderDone`).
    private var renderInFlight = false
    private var lastChange: Double?
    private var commitDue: Double?
    /// `.commit`s handed out whose `library_commit` has not answered yet (`commitDone`); two can overlap.
    private var committing = 0
    private var histogramWanted = false
    private var histogramInFlight = false
    private var histogramPending = false

    public init(gpu: Bool) {
        self.gpu = gpu
    }

    /// True while a tick can still produce an action; the app stops its display link otherwise.
    public var needsTicks: Bool {
        dirty || finalDue || dragging || commitDue != nil || (histogramWanted && !gpu)
    }

    /// True while a value the user set is not committed yet, or its commit is still on its way; a re-read must not
    /// replace the document then (S14 §2.12 item 3), since the library may still hold the older one.
    public var editing: Bool { gesture || dragging || commitDue != nil || committing > 0 }

    /// A commit is due or on its way.
    public var saving: Bool { commitDue != nil || committing > 0 }

    /// A slider gesture is on (begun, not released): per-change side work waits for its end.
    public var inGesture: Bool { gesture }

    /// A slider gesture starts.
    public mutating func begin() {
        gesture = true
        gestureChanged = false
    }

    /// A slider value changed during a gesture: renders carry `dragging: true` until release or 150 ms of quiet.
    public mutating func change(at t: Double) {
        guard gesture else { return nudge(at: t) }
        gestureChanged = true
        dirty = true
        dragging = true
        lastChange = t
    }

    /// The gesture ended: one `dragging: false` render (unless the quiet timer already sent it) and one commit.
    public mutating func release(at t: Double) {
        guard gesture else { return }
        gesture = false
        guard gestureChanged else { return }
        if dragging {
            dragging = false
            finalDue = true
        }
        commitDue = t
    }

    /// A keyboard nudge (or any change outside a gesture): a full render now, a commit after 600 ms of quiet.
    public mutating func nudge(at t: Double) {
        dirty = true
        lastChange = t
        commitDue = t + Self.nudgeQuiet
    }

    /// A reset, a typed value, a switch or a choice: a render and a commit at the next tick.
    public mutating func set(at t: Double) {
        dirty = true
        lastChange = t
        commitDue = t
    }

    /// A nudge that shows without a render (the crop frame's): only the quiet starts, with a commit at its end.
    public mutating func quiet(at t: Double) {
        commitDue = t + Self.nudgeQuiet
    }

    /// Something else the frame depends on changed (viewport, before/after, a reopened session).
    public mutating func invalidate() {
        dirty = true
    }

    /// Takes a pending commit at once, for quit: true when there was one.
    public mutating func flushCommit() -> Bool {
        defer { commitDue = nil }
        if commitDue != nil { committing += 1 }
        return commitDue != nil
    }

    /// The `library_commit` of a handed-out `.commit` answered, or failed.
    public mutating func commitDone() {
        committing = max(0, committing - 1)
    }

    /// One display refresh: at most one render, then a due histogram and a due commit.
    public mutating func tick(at t: Double) -> [Action] {
        var out: [Action] = []
        if dragging, let last = lastChange, t - last >= Self.dragQuiet {
            dragging = false
            finalDue = true
        }
        // One main-lane render in flight: a newer document waits (`dirty` stays) and goes when `renderDone` is called.
        if (dirty || finalDue) && !renderInFlight {
            out.append(.render(dragging: dragging))
            renderInFlight = true
            dirty = false
            finalDue = false
        }
        if !gpu, histogramWanted, !dragging, !dirty, lastChange.map({ t - $0 >= Self.histogramQuiet }) ?? true {
            histogramWanted = false
            out += askHistogram()
        }
        if let due = commitDue, t >= due {
            commitDue = nil
            committing += 1
            out.append(.commit)
        }
        return out
    }

    /// The render in flight answered, with any outcome (drawn, dropped as old, superseded, failed): the next one may go.
    public mutating func renderDone() {
        renderInFlight = false
    }

    /// A main frame was drawn; `dragging` is what its request carried. GPU: a histogram ask now, for a full
    /// (non-dragging) frame only, so none competes with a drag and the final frame asks once. CPU: one after
    /// 150 ms with no change, for a full frame only.
    public mutating func frameDrawn(dragging: Bool) -> [Action] {
        if gpu { return dragging ? [] : askHistogram() }
        if !dragging { histogramWanted = true }
        return []
    }

    /// The histogram in flight answered (or failed): the newest pending ask goes now.
    public mutating func histogramDone() -> [Action] {
        histogramInFlight = false
        guard histogramPending else { return [] }
        histogramPending = false
        return askHistogram()
    }

    /// No lane and no latest-wins: at most one in flight, and only the newest pending ask is remembered.
    private mutating func askHistogram() -> [Action] {
        if histogramInFlight {
            histogramPending = true
            return []
        }
        histogramInFlight = true
        return [.histogram]
    }
}

/// The drop rule (S14 §2.6 item 3): per `(session, kind)` a frame is drawn only when its `request_id` is above the
/// newest drawn for that pair, and only frames of the active photo's session are drawn.
public struct LaneFilter: Sendable {
    private struct Lane: Hashable {
        let session: UInt64
        let kind: UInt8
    }

    public private(set) var active: UInt64?
    private var newest: [Lane: UInt64] = [:]

    public init() {}

    /// Makes `session` the active photo's; every other session's frames are dropped from now on.
    public mutating func activate(_ session: UInt64?) {
        active = session
        newest = newest.filter { $0.key.session == session }
    }

    /// True when the frame may be drawn; it then becomes the newest of its lane.
    public mutating func admit(session: UInt64, kind: UInt8, requestId: UInt64) -> Bool {
        guard session == active else { return false }
        let lane = Lane(session: session, kind: kind)
        if let seen = newest[lane], requestId <= seen { return false }
        newest[lane] = requestId
        return true
    }
}
