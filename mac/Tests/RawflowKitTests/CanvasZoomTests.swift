// SPDX-License-Identifier: GPL-3.0-or-later
// S10-A72: a double-click on the photo switches between Fit and 100 % at that point, and is no edit.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private let out = Out(w: 6000, h: 4000)

@Test
func s10_a72_double_click_goes_to_100_at_the_point_and_back_to_fit() {
    let (vw, vh) = (1600.0, 1000.0)
    let fit = fitScale(out, vw, vh)
    let v = zoomToggled(.fit, out, vw, vh, px: 200, py: -100)
    #expect(v.zoom == 1)
    // The picture point under the pointer stays there.
    #expect(abs(v.center[0] + 200 / out.w - (0.5 + 200 / (out.w * fit))) < 1e-9)
    #expect(abs(v.center[1] - 100 / out.h - (0.5 - 100 / (out.h * fit))) < 1e-9)
    // At the edge and on the surround the view stays inside the picture.
    for (px, py) in [(vw / 2, vh / 2), (-vw, -vh)] {
        let edge = zoomToggled(.fit, out, vw, vh, px: px, py: py)
        #expect(edge.center == clampCenter(edge.center, out, 1, vw, vh))
    }
    for zoom in [fit / 2, 1, 4] {
        #expect(zoomToggled(ViewPos(zoom: zoom, center: [0.2, 0.7]), out, vw, vh, px: 50, py: 50) == .fit)
    }
}

@Test @MainActor
func s10_a72_double_click_is_no_edit_and_leaves_the_tools_alone() async throws {
    let (app, model, serve) = try await editing()
    model.meta = Meta(
        aperture: nil, artist: nil, camera: nil, capturedAt: nil, copyright: nil, exposureTime: nil, fnumber: nil,
        focalLength: nil, focalMm: nil, gps: nil, height: 4000, iso: nil, lens: nil, make: nil, model: nil,
        offsetTimeOriginal: nil, orientation: 1, shutterS: nil, width: 6000)
    model.setViewport(CGSize(width: 800, height: 500), scale: 2)
    let doc = model.doc
    model.zoomToggle(px: 100, py: 0)
    #expect(model.viewPos.zoom == 1 && model.viewPos.center[0] > 0.5)
    model.zoomToggle(px: 100, py: 0)
    #expect(model.viewPos == .fit)
    for tool in [model.toggleCropping, model.toggleRetouching, model.toggleMasking, model.togglePicking] {
        tool()
        model.zoomToggle(px: 100, py: 0)
        #expect(model.viewPos == .fit)
        tool()
    }
    await model.flush()
    #expect(model.doc == doc && serve.asked([.libraryCommit]).isEmpty)
    withExtendedLifetime(app) {}
}
