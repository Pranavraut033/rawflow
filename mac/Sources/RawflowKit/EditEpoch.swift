// SPDX-License-Identifier: GPL-3.0-or-later
// Which document an async reply was asked of. The epoch is bumped by anything that replaces the document other than
// the curve's own edits (opening a photo, undo, redo, restore, Auto, a slider); a request carries a `Stamp`, and its
// reply is applied only if the stamp still holds.

public struct EditEpoch: Sendable {
    public struct Stamp: Equatable, Sendable {
        let epoch: Int
        let hash: String?
    }

    private var value = 0

    public init() {}

    public mutating func bump() {
        value += 1
    }

    public func stamp(hash: String?) -> Stamp {
        Stamp(epoch: value, hash: hash)
    }

    /// True when no bump came and the photo is the same since `stamp` was taken.
    public func accepts(_ stamp: Stamp, hash: String?) -> Bool {
        stamp.epoch == value && stamp.hash == hash
    }
}
