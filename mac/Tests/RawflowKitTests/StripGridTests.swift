// SPDX-License-Identifier: GPL-3.0-or-later
// S15 case E6: a pinch in Library keeps the photo under the fingers in place and stops at the slider's limits.
import CoreGraphics
import Testing

@testable import RawflowKit

private func grid(_ photo: CGFloat) -> StripGrid {
    StripGrid(width: 1000, photo: photo, film: CGSize(width: 4, height: 27), gap: 10, inset: 8)
}

@Test
func a_pinch_keeps_the_photo_under_the_fingers() throws {
    let (point, height): (CGPoint, CGFloat) = (CGPoint(x: 430, y: 310), 700)
    let hold = try #require(grid(160).hold(at: point, scrolled: 5000, count: 750))
    var columns: Set<Int> = []
    for photo in stride(from: ThumbSize.range.lowerBound, through: ThumbSize.range.upperBound, by: ThumbSize.step) {
        let next = grid(photo)
        columns.insert(next.columns)
        // What `scrollTo(id, anchor:)` does with the anchor.
        let anchor = next.anchor(hold, height: height)
        let top = next.inset + CGFloat(hold.index / next.columns) * (next.cell.height + next.gap)
        let scrolled = top + anchor * next.cell.height - anchor * height
        #expect(abs(top + hold.part * next.cell.height - scrolled - point.y) < 0.01, "\(photo)")
    }
    #expect(columns.count > 4)

    // The last row is short: a point beside it holds the last photo.
    #expect(grid(160).hold(at: CGPoint(x: 990, y: 600), scrolled: 90_000, count: 750)?.index == 749)
    #expect(grid(160).hold(at: point, scrolled: 0, count: 0) == nil)
}

@Test
func the_photo_size_stops_at_the_sliders_limits() {
    var size = ThumbSize()
    size.set(5000, glides: false)
    #expect(size.points == 320)
    size.set(3, glides: false)
    #expect(size.points == 96)
}
