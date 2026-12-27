// SPDX-License-Identifier: GPL-3.0-or-later
// A small undo list kept in memory, for what the library's own history does not hold: the steps inside the crop tool,
// and the ratings and flags. A step says what it changed; putting it back is the caller's.

public struct UndoStack<Step> {
    /// What can be undone, oldest first.
    public private(set) var done: [Step] = []
    /// What was undone, the next to redo last.
    public private(set) var undone: [Step] = []
    private let limit: Int

    public init(limit: Int = 100) { self.limit = limit }

    public var canUndo: Bool { !done.isEmpty }
    public var canRedo: Bool { !undone.isEmpty }

    /// A new step: what was undone before it cannot come back, and the oldest step goes once there are `limit`.
    public mutating func add(_ step: Step) {
        undone = []
        done.append(step)
        if done.count > limit { done.removeFirst() }
    }

    /// Puts `step` in the place of the newest one, which it goes on from.
    public mutating func amend(_ step: Step) {
        if !done.isEmpty { done.removeLast() }
        add(step)
    }

    /// Takes back the newest step; nil when there is none.
    public mutating func undo() -> Step? {
        guard let step = done.popLast() else { return nil }
        undone.append(step)
        return step
    }

    public mutating func redo() -> Step? {
        guard let step = undone.popLast() else { return nil }
        done.append(step)
        return step
    }

    public mutating func clear() { (done, undone) = ([], []) }
}

extension UndoStack: Sendable where Step: Sendable {}
