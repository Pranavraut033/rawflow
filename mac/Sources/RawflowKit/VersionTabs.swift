// SPDX-License-Identifier: GPL-3.0-or-later
// The words and numbers of the versions strip (S10 §2.7.3). A version's slot is its key in the core and has gaps after a
// delete; what is shown and what ⌃1 to ⌃5 mean is its place in the list. The rules (names, limit) are the core's.

public enum VersionTabs {
    /// The core's limit (S05 item 18): at this many the "+" goes. The core refuses one more in any case.
    public static let most = 5
    /// The `keys.json` actions of ⌃1 to ⌃5, by place.
    public static let actions = (1...most).map { "version.open_\($0)" }

    /// The slot an action opens; nil when the photo has no version at that place.
    public static func slot(_ action: String, in slots: [Int]) -> Int? {
        actions.firstIndex(of: action).flatMap { slots.indices.contains($0) ? slots[$0] : nil }
    }

    /// "B&W, version 2 of 3"; the selected trait says the rest.
    public static func spoken(_ name: String, at index: Int, of count: Int) -> String {
        "\(name), version \(index + 1) of \(count)"
    }

    public static func counter(_ count: Int) -> String { "\(count) of \(most)" }

    /// The filmstrip's count: only from two up. A photo keeps a row for its last version, so 1 is not worth a mark.
    public static func badge(_ count: Int?) -> Int? { count.flatMap { $0 > 1 ? $0 : nil } }
}
