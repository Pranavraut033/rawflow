// SPDX-License-Identifier: GPL-3.0-or-later
// The one app-wide selection (PLAN entry 99, Tauri `state/selection.ts` and `state/app.tsx`): an ordered list of
// `ItemKey`s shared by Library and the Edit filmstrip, the anchor a range starts from and the moving edge. Photos
// are told apart by their id (the path), which hashing does not change.
import RawflowProtocol

extension Item {
    /// The photo's id: its path, or its hash when it has no path (Tauri `itemId`).
    public var itemId: String { path ?? key.hash ?? "" }
}

public struct Selection: Equatable, Sendable {
    public private(set) var keys: [ItemKey] = []
    /// The focused photo, where a range starts.
    public private(set) var anchor: String?
    /// The other end of a range made with ⇧.
    public private(set) var edge: String?

    public init() {}

    /// The photo the keyboard is on.
    public var cursor: String? { edge ?? anchor }

    public func contains(_ key: ItemKey) -> Bool { keys.contains(key) }

    /// Focus only.
    public mutating func focus(_ id: String) {
        anchor = id
        edge = nil
    }

    public mutating func selectOne(_ id: String, in items: [Item]) {
        keys = items.first { $0.itemId == id }.map { [$0.key] } ?? []
        focus(id)
    }

    /// ⌘-click and Space: in or out of the selection. `follow` moves the focus there too.
    public mutating func toggle(_ id: String, in items: [Item], follow: Bool = false) {
        guard let key = items.first(where: { $0.itemId == id })?.key else { return }
        if let i = keys.firstIndex(of: key) { keys.remove(at: i) } else { keys.append(key) }
        if follow || anchor == nil { focus(id) }
    }

    /// ⇧-click: the range from the anchor.
    public mutating func select(to id: String, in items: [Item]) {
        guard let a = items.firstIndex(where: { $0.itemId == anchor }),
            let b = items.firstIndex(where: { $0.itemId == id })
        else { return }
        keys = Self.range(items, a, b)
        edge = id
    }

    /// ⇧-click in the Edit filmstrip: the range from the anchor, with the focus (the open photo) left where it is.
    public mutating func selectRange(to id: String, in items: [Item]) {
        let (a, e) = (anchor, edge)
        select(to: id, in: items)
        (anchor, edge) = (a, e)
    }

    /// ⇧-arrows: the range from the anchor to the edge moved by `delta`, from the first photo when none is focused.
    public mutating func extend(by delta: Int, in items: [Item]) {
        guard !items.isEmpty else { return }
        let index = { (id: String?) in items.firstIndex { $0.itemId == id } }
        let a = index(anchor) ?? 0
        let from = cursor == nil ? 0 : index(cursor) ?? -1
        let to = min(items.count - 1, max(0, from + delta))
        keys = Self.range(items, a, to)
        anchor = anchor ?? items[a].itemId
        edge = items[to].itemId
    }

    public mutating func all(_ items: [Item]) { keys = items.map(\.key) }
    public mutating func none() { keys = [] }

    /// S04 item 15: `Pending(path)` becomes `Hash(hash)` in place; keys equal afterwards collapse into the first.
    public mutating func swap(path: String, hash: String) {
        var out: [ItemKey] = []
        for k in keys {
            let next: ItemKey = k == .pending(path) ? .hash(hash) : k
            if !out.contains(next) { out.append(next) }
        }
        keys = out
    }

    /// `swap` for every pending key whose photo now shows a hash (a re-query can learn what `photo_hashed` did not).
    public mutating func settle(_ items: [Item]) {
        for i in items {
            if let path = i.path, let hash = i.key.hash, keys.contains(.pending(path)) { swap(path: path, hash: hash) }
        }
    }

    private static func range(_ items: [Item], _ a: Int, _ b: Int) -> [ItemKey] {
        items[min(a, b)...max(a, b)].map(\.key)
    }
}

extension GridOptions {
    /// Every chip and list off, by capture time (Tauri `DEFAULT_VIEW`).
    public static let all = GridOptions(
        descending: false, edited: false, exported: false, kept: false, minRating: 0, rejected: false, smart: nil,
        sort: .captureTime)

    /// True while a chip or a smart list narrows the grid ("Show all" puts them back).
    public var narrowed: Bool { kept || rejected || edited || exported || minRating > 0 || smart != nil }

    /// "Show all": chips, rating and smart list off; the sort stays.
    public var cleared: GridOptions {
        GridOptions(
            descending: descending, edited: false, exported: false, kept: false, minRating: 0, rejected: false,
            smart: nil, sort: sort)
    }

    /// A copy with some fields changed (the generated fields are `let`).
    public func with(
        descending: Bool? = nil, edited: Bool? = nil, exported: Bool? = nil, kept: Bool? = nil, minRating: Int? = nil,
        rejected: Bool? = nil, smart: Smart?? = nil, sort: Sort? = nil
    ) -> GridOptions {
        GridOptions(
            descending: descending ?? self.descending, edited: edited ?? self.edited,
            exported: exported ?? self.exported, kept: kept ?? self.kept, minRating: minRating ?? self.minRating,
            rejected: rejected ?? self.rejected, smart: smart ?? self.smart, sort: sort ?? self.sort)
    }
}

extension Item {
    /// The rating and states as icon and text, never colour alone (Tauri `itemStateList`): the cull states, then
    /// the pipeline states.
    public var states: (cull: [String], pipeline: [String]) {
        var cull: [String] = []
        var pipeline: [String] = []
        if rating > 0 { cull.append("★ \(rating)") }
        if flag == .pick { cull.append("✓ Kept") }
        if flag == .reject { cull.append("✗ Rejected") }
        if edited { pipeline.append("✎ Edited") }
        if exportState == .exported { pipeline.append("⇪ Exported") }
        if exportState == .changed { pipeline.append("↻ Changed since export") }
        if offline { cull.append("⚠ Offline") }
        return (cull, pipeline)
    }
}
