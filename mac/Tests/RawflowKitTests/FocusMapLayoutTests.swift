// SPDX-License-Identifier: GPL-3.0-or-later
import CoreGraphics
import struct RawflowProtocol.FocusMap
import Testing

@testable import RawflowKit

@Test
func focus_map_layout_maps_row_major_cells_at_or_above_threshold() {
    let map = FocusMap(cols: 2, rows: 2, scores: [1.0, 2.0, 2.5, 1.99], sharp: 2.0)
    let photo = CGRect(x: 10, y: 20, width: 200, height: 100)
    let rects = FocusMapLayout.sharpRects(in: map, photoRect: photo)
    #expect(
        rects == [
            CGRect(x: 110, y: 20, width: 100, height: 50),
            CGRect(x: 10, y: 70, width: 100, height: 50),
        ])
}

@Test
func focus_map_layout_handles_custom_threshold_and_edge_cases() {
    let map = FocusMap(cols: 3, rows: 1, scores: [0.5, 1.5, 3.0], sharp: 2.0)
    let photo = CGRect(x: 0, y: 0, width: 300, height: 60)
    #expect(FocusMapLayout.sharpRects(in: map, photoRect: photo, threshold: 1.5) == [
        CGRect(x: 100, y: 0, width: 100, height: 60),
        CGRect(x: 200, y: 0, width: 100, height: 60),
    ])

    // Invalid grid dimensions or zero-size photo rect yield no rects.
    #expect(FocusMapLayout.sharpRects(in: FocusMap(cols: 0, rows: 2, scores: [5.0], sharp: 2.0), photoRect: photo).isEmpty)
    #expect(FocusMapLayout.sharpRects(in: FocusMap(cols: 2, rows: 0, scores: [5.0], sharp: 2.0), photoRect: photo).isEmpty)
    #expect(FocusMapLayout.sharpRects(in: map, photoRect: .zero).isEmpty)

    // Short or oversized score arrays stay within bounds.
    let short = FocusMap(cols: 2, rows: 2, scores: [3.0], sharp: 2.0)
    #expect(FocusMapLayout.sharpRects(in: short, photoRect: CGRect(x: 0, y: 0, width: 100, height: 100)) == [
        CGRect(x: 0, y: 0, width: 50, height: 50),
    ])
    let extra = FocusMap(cols: 1, rows: 1, scores: [3.0, 9.0, 9.0], sharp: 2.0)
    #expect(FocusMapLayout.sharpRects(in: extra, photoRect: CGRect(x: 0, y: 0, width: 40, height: 40)) == [
        CGRect(x: 0, y: 0, width: 40, height: 40),
    ])
}
