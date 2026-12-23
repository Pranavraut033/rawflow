// SPDX-License-Identifier: GPL-3.0-or-later
// The app-wide selection (native parity, Library; the cases of Tauri `state/selection.test.ts` and `app.tsx`).
import RawflowProtocol
import Testing

@testable import RawflowKit

private func item(_ n: Int, hashed: Bool = true) -> Item {
    let path = "/p/\(n).ARW"
    return Item(
        capturedAt: nil, edited: false, exportState: .exportStateLeft, flag: .none,
        key: hashed ? .hash("h\(n)") : .pending(path), kind: .raw, name: "\(n).ARW", offline: false, path: path,
        rating: 0, versions: nil)
}

@Test
func select_toggle_range_and_extend() {
    let items = (0..<5).map { item($0) }
    var s = Selection()
    s.selectOne("/p/1.ARW", in: items)
    #expect(s.keys == [.hash("h1")])

    s.select(to: "/p/3.ARW", in: items)
    #expect(s.keys == [.hash("h1"), .hash("h2"), .hash("h3")])
    #expect(s.cursor == "/p/3.ARW")

    s.toggle("/p/2.ARW", in: items)
    #expect(s.keys == [.hash("h1"), .hash("h3")])
    s.toggle("/p/0.ARW", in: items, follow: true)
    #expect(s.keys.last == .hash("h0") && s.anchor == "/p/0.ARW" && s.edge == nil)

    // ⇧→ twice from the anchor; clamped at the end.
    s.extend(by: 2, in: items)
    #expect(s.keys == [.hash("h0"), .hash("h1"), .hash("h2")])
    s.extend(by: 10, in: items)
    #expect(s.keys.count == 5)

    // Nothing focused: the range starts at the first photo.
    var fresh = Selection()
    fresh.extend(by: 1, in: items)
    #expect(fresh.keys == [.hash("h0"), .hash("h1")])

    s.none()
    #expect(s.keys.isEmpty)
    s.all(items)
    #expect(s.keys.count == 5)
}

@Test
func range_keeps_the_focus() {
    let items = (0..<5).map { item($0) }
    var s = Selection()
    s.selectOne("/p/1.ARW", in: items)
    s.selectRange(to: "/p/3.ARW", in: items)
    #expect(s.keys == [.hash("h1"), .hash("h2"), .hash("h3")])
    #expect(s.cursor == "/p/1.ARW")
}

@Test
func pending_keys_become_hashes() {
    let pending = [item(0, hashed: false), item(1, hashed: false)]
    var s = Selection()
    s.all(pending)
    s.swap(path: "/p/0.ARW", hash: "h0")
    #expect(s.keys == [.hash("h0"), .pending("/p/1.ARW")])
    s.settle([item(0), item(1)])
    #expect(s.keys == [.hash("h0"), .hash("h1")])
    // Two paths with one hash are one photo.
    s.swap(path: "/p/9.ARW", hash: "h0")
    #expect(s.keys.count == 2)
}

@Test
func grid_options_show_all_keeps_the_sort() {
    let o = GridOptions.all.with(kept: true, minRating: 3, smart: .some(.unedited), sort: .name)
    #expect(o.narrowed)
    #expect(!o.cleared.narrowed)
    #expect(o.cleared.sort == .name)
}

@Test
func tile_states_as_icon_and_text() {
    let i = Item(
        capturedAt: nil, edited: true, exportState: .changed, flag: .reject, key: .hash("h"), kind: .raw, name: "a",
        offline: true, path: "/a", rating: 4, versions: nil)
    #expect(i.states.cull == ["★ 4", "✗ Rejected", "⚠ Offline"])
    #expect(i.states.pipeline == ["✎ Edited", "↻ Changed since export"])
}
