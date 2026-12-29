// SPDX-License-Identifier: GPL-3.0-or-later
// The arithmetic of Library's grid of film strips: how many frames fit in a row, and how the photo under the fingers stays
// where it is while a pinch changes their size (S15 case E6). Pure functions; the view scrolls to what they say.
import CoreGraphics

/// The width asked for a photo in Library's grid: from the slider, a pinch or a key.
public struct ThumbSize: Equatable, Sendable {
    public static let range: ClosedRange<CGFloat> = 96...320
    public static let step: CGFloat = 8

    public private(set) var points: CGFloat = 160
    /// The frames glide to their new places for the slider. Under the fingers, and for a key, they are there at once.
    public private(set) var glides = false

    public init() {}

    public mutating func set(_ next: CGFloat, glides: Bool) {
        self.glides = glides
        points = min(Self.range.upperBound, max(Self.range.lowerBound, (next / Self.step).rounded() * Self.step))
    }
}

public struct StripGrid: Equatable, Sendable {
    /// Round the whole grid.
    public let inset: CGFloat
    /// Between two rows.
    public let gap: CGFloat
    public let columns: Int
    /// One frame with its film. Whole points wide, so no seam shows where two frames touch.
    public let cell: CGSize

    /// `film` is what a frame has beyond its photo: at both sides together, and above and below together.
    public init(width: CGFloat, photo: CGFloat, film: CGSize, gap: CGFloat, inset: CGFloat) {
        let room = max(0, width - 2 * inset)
        self.inset = inset
        self.gap = gap
        columns = max(1, Int(room / (photo + film.width)))
        let across = (room / CGFloat(columns)).rounded(.down)
        cell = CGSize(width: across, height: max(0, across - film.width) * 2 / 3 + film.height)
    }

    /// A photo, how far down its frame the point is (0 to 1), and where that point is in the window of the grid.
    public struct Hold: Equatable, Sendable {
        public let index: Int
        public let part: CGFloat
        public let y: CGFloat
    }

    /// The photo at `point`, or the nearest one; `scrolled` is how far the grid is scrolled down.
    public func hold(at point: CGPoint, scrolled: CGFloat, count: Int) -> Hold? {
        guard count > 0, cell.width > 0 else { return nil }
        let down = max(0, point.y + scrolled - inset)
        let row = min((count - 1) / columns, Int(down / (cell.height + gap)))
        let column = min(columns - 1, max(0, Int((point.x - inset) / cell.width)))
        return Hold(
            index: min(count - 1, row * columns + column),
            part: min(1, (down - CGFloat(row) * (cell.height + gap)) / cell.height), y: point.y)
    }

    /// The anchor for `scrollTo` that brings the held point back to where it was: the same share of the frame and of the
    /// window (`height`) come to lie on each other. Rows wrap, so only the height can be kept, not the column.
    public func anchor(_ hold: Hold, height: CGFloat) -> CGFloat {
        let spare = height - cell.height
        return abs(spare) < 1 ? 0 : (hold.y - hold.part * cell.height) / spare
    }
}
