// SPDX-License-Identifier: GPL-3.0-or-later
import CoreGraphics
import Testing

@testable import RawflowKit

@Test
func unit_point_maps_into_the_fitted_rect_and_clamps() {
    let rect = CGRect(x: 100, y: 50, width: 200, height: 100)
    #expect(unitPoint(CGPoint(x: 200, y: 100), in: rect) == CGPoint(x: 0.5, y: 0.5))
    #expect(unitPoint(CGPoint(x: 100, y: 50), in: rect) == CGPoint(x: 0, y: 0))
    #expect(unitPoint(CGPoint(x: 0, y: 500), in: rect) == CGPoint(x: 0, y: 1))
    #expect(unitPoint(CGPoint(x: 900, y: -10), in: rect) == CGPoint(x: 1, y: 0))
    #expect(unitPoint(CGPoint(x: 5, y: 5), in: .zero) == CGPoint(x: 0.5, y: 0.5))
}

@Test
func unit_point_flipped_has_y_up_and_clamps() {
    let rect = CGRect(x: 100, y: 50, width: 200, height: 100)
    #expect(unitPointFlipped(CGPoint(x: 200, y: 100), in: rect) == CGPoint(x: 0.5, y: 0.5))
    #expect(unitPointFlipped(CGPoint(x: 100, y: 150), in: rect) == CGPoint(x: 0, y: 0))
    #expect(unitPointFlipped(CGPoint(x: 300, y: 50), in: rect) == CGPoint(x: 1, y: 1))
    #expect(unitPointFlipped(CGPoint(x: 900, y: -10), in: rect) == CGPoint(x: 1, y: 1))
    #expect(unitPointFlipped(CGPoint(x: 5, y: 5), in: .zero) == CGPoint(x: 0.5, y: 0.5))
}
