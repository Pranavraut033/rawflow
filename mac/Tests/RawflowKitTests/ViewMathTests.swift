// SPDX-License-Identifier: GPL-3.0-or-later
// Port of `app/src/views/edit/viewMath.test.ts`.
import Foundation
import Testing

import struct RawflowProtocol.Geometry
import struct RawflowProtocol.Meta

@testable import RawflowKit

private let O = Out(w: 6000, h: 4000)
private let VW = 1600.0
private let VH = 1000.0

private func geometry(rotate: Int? = nil, crop: [Double]? = nil) -> Geometry {
    Geometry(crop: crop, flipH: nil, flipV: nil, horizontal: nil, rotate: rotate, straighten: nil, vertical: nil)
}

private func meta(width: Int, height: Int, orientation: Int) -> Meta {
    Meta(
        aperture: nil, artist: nil, camera: nil, capturedAt: nil, copyright: nil, exposureTime: nil, fnumber: nil,
        focalLength: nil, focalMm: nil, gps: nil, height: height, iso: nil, lens: nil, make: nil, model: nil,
        offsetTimeOriginal: nil, orientation: orientation, shutterS: nil, width: width)
}

@Test
func view_math_zoom_about_a_point_keeps_it_under_the_pointer() {
    let v = zoomAt(ViewPos(zoom: 1), O, VW, VH, factor: 2, px: 400, py: 200)
    #expect(v.zoom == 2)
    let before = 0.5 + 400 / (O.w * 1)
    let after = v.center[0] + 400 / (O.w * 2)
    #expect(abs(after - before) < 1e-6)
}

@Test
func view_math_zooming_out_below_fit_centres_and_clamps_at_quarter_fit() {
    let f = fitScale(O, VW, VH)
    let below = zoomAt(ViewPos(zoom: f * 1.2), O, VW, VH, factor: 0.5, px: 0, py: 0)
    #expect(below.zoom.map { abs($0 - f * 0.6) < 1e-6 } == true)
    #expect(below.center == [0.5, 0.5])
    let minZ = zoomAt(.fit, O, VW, VH, factor: 0.01, px: 200, py: 100)
    #expect(minZ.zoom.map { abs($0 - ViewMath.minZoomRatio(fit: f)) < 1e-6 } == true)
    #expect(minZ.center == [0.5, 0.5])
    #expect(panBy(minZ, O, VW, VH, dx: 500, dy: 500).center == [0.5, 0.5])
}

@Test
func view_math_zoom_at_fit_snaps_to_fit() {
    let f = fitScale(O, VW, VH)
    #expect(zoomAt(ViewPos(zoom: f * 2), O, VW, VH, factor: 0.5, px: 0, py: 0) == .fit)
}

@Test
func view_math_pan_moves_and_clamps_and_fit_does_nothing() {
    let v = panBy(ViewPos(zoom: 1), O, VW, VH, dx: 600, dy: 0)
    #expect(abs(v.center[0] - 0.6) < 1e-6)
    #expect(panBy(ViewPos(zoom: 1), O, VW, VH, dx: 1e6, dy: 1e6).center == clampCenter([1, 1], O, 1, VW, VH))
    #expect(panBy(.fit, O, VW, VH, dx: 600, dy: 0).zoom == nil)
}

@Test
func view_math_stand_in_is_nothing_when_unchanged_and_scales_by_the_ratio() {
    #expect(viewTransform(ViewPos(zoom: 1), ViewPos(zoom: 1), O, VW, VH, dpr: 2) == nil)
    let t = viewTransform(ViewPos(zoom: 1), ViewPos(zoom: 2), O, VW, VH, dpr: 2)
    #expect(t?.scale == 2 && t?.dx == 0 && t?.dy == 0)
}

@Test
func view_math_out_size_follows_orientation_turn_and_crop() {
    let m = meta(width: 6000, height: 4000, orientation: 6)
    #expect(outSize(m, geometry()) == Out(w: 4000, h: 6000))
    #expect(outSize(m, geometry(rotate: 90, crop: [0, 0, 0.5, 0.5])) == Out(w: 3000, h: 2000))
}
