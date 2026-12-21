// SPDX-License-Identifier: GPL-3.0-or-later
// The app's one set of sizes (`design/BRAND.md` principle 7). Views take font sizes, gaps and radii from here and
// never type a number.
import CoreGraphics

public enum Scale {
    /// Font sizes in points. `heading` and `title` are semibold; nothing is smaller than `caption`.
    public enum Text: CGFloat, CaseIterable, Sendable {
        case caption = 11
        case label = 12
        case body = 13
        case heading = 15
        case title = 17

        public var semibold: Bool { self == .heading || self == .title }
    }

    /// Gaps and paddings.
    public enum Space {
        public static let xs: CGFloat = 4
        public static let s: CGFloat = 8
        public static let m: CGFloat = 12
        public static let l: CGFloat = 16
        public static let xl: CGFloat = 24
    }

    public enum Radius {
        /// Chips and fields.
        public static let small: CGFloat = 4
        /// Cards, buttons and tiles.
        public static let medium: CGFloat = 8
        /// Sheets and bars.
        public static let large: CGFloat = 12
    }
}
