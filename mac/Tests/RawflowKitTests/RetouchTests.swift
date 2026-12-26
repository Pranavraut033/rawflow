// SPDX-License-Identifier: GPL-3.0-or-later
// The retouch tool: its maths, its keys, and what Cancel, Done and the list do to the document.
import CoreGraphics
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private func near(_ a: CGPoint, _ b: CGPoint) -> Bool { hypot(a.x - b.x, a.y - b.y) < 1e-6 }

@Test
func retouch_map_goes_both_ways_at_fit_and_zoomed() {
    let out = Out(w: 6000, h: 4000)
    // A canvas of 800 × 600 points at 2 device pixels a point.
    let fit = RetouchMap(out: out, pos: .fit, vw: 1600, vh: 1200, dpr: 2)
    #expect(near(fit.point(u: 0.5, v: 0.5), CGPoint(x: 400, y: 300)))
    #expect(near(fit.point(u: 0, v: 0), CGPoint(x: 0, y: 300 - 800.0 / 6 * 2)))
    #expect(abs(fit.radius(0.01) - 8) < 1e-9)
    // At 100 % one output pixel is half a point, and the centre asked for is the middle of the canvas.
    let zoomed = RetouchMap(out: out, pos: ViewPos(zoom: 1, center: [0.25, 0.4]), vw: 1600, vh: 1200, dpr: 2)
    #expect(near(zoomed.point(u: 0.25, v: 0.4), CGPoint(x: 400, y: 300)))
    #expect(near(zoomed.point(u: 0.26, v: 0.4), CGPoint(x: 430, y: 300)))
    #expect(abs(zoomed.radius(0.01) - 30) < 1e-9)
    // A centre near the edge is held inside the photo, as the core does.
    let edge = RetouchMap(out: out, pos: ViewPos(zoom: 1, center: [0, 0]), vw: 1600, vh: 1200, dpr: 2)
    #expect(near(edge.point(u: 0, v: 0), .zero))
    for map in [fit, zoomed, edge] {
        let p = CGPoint(x: 123, y: 456)
        let f = map.fraction(p)
        #expect(near(map.point(u: f.x, v: f.y), p))
    }
    // The canvas fits a frame smaller than itself, so below Fit the photo is drawn as at Fit.
    #expect(RetouchMap(out: out, pos: ViewPos(zoom: 0.1), vw: 1600, vh: 1200, dpr: 2) == fit)
}

@Test
func retouch_size_is_the_radius_in_the_cores_range() {
    #expect(RetouchLayout.radius(size: 1) == 0.001)
    #expect(RetouchLayout.radius(size: 100) == 0.1)
    #expect(RetouchLayout.radius(size: 0) == 0.001)
    for size in 1...100 { #expect(RetouchLayout.size(radius: RetouchLayout.radius(size: Double(size))) == Double(size)) }
    #expect(RetouchLayout.size(radius: 0.25) == 100)
    #expect(RetouchLayout.step(radius: 0.001, by: -1) == 0.001)
    #expect(RetouchLayout.step(radius: 0.001, by: 1) == 0.002)
    #expect(RetouchLayout.step(radius: 0.04, by: 1) == 0.044)
    #expect(RetouchLayout.step(radius: 0.098, by: 1) == 0.1)
    #expect(RetouchLayout.step(radius: 0.2, by: 1) == 0.2, "a larger spot never shrinks on the way up")
    #expect(RetouchLayout.step(radius: 0.2, by: -1) == 0.18)
}

@Test
func retouch_hit_prefers_the_selected_spot_then_targets_then_the_later_spot() {
    let map = RetouchMap(out: Out(w: 1000, h: 1000), pos: .fit, vw: 1000, vh: 1000, dpr: 1)
    typealias Hit = RetouchLayout.Hit
    func hit(_ x: Double, _ y: Double, _ marks: [RetouchMark], _ selected: Int? = nil) -> Hit? {
        RetouchLayout.hit(CGPoint(x: x, y: y), marks: marks, map: map, selected: selected)
    }
    let marks = [
        RetouchMark(r: 0.05, su: 0.4, sv: 0.2, u: 0.2, v: 0.2),
        RetouchMark(r: 0.05, su: 0.8, sv: 0.8, u: 0.43, v: 0.2),
        RetouchMark(r: 0.05, su: nil, sv: nil, u: 0.23, v: 0.2),
    ]
    #expect(hit(500, 500, marks) == nil)
    #expect(hit(160, 200, marks) == Hit(index: 0, part: .target))
    #expect(hit(210, 200, marks) == Hit(index: 2, part: .target), "the later spot is above")
    #expect(hit(210, 200, marks, 0) == Hit(index: 0, part: .target), "the selected one wins")
    #expect(hit(410, 200, marks) == Hit(index: 1, part: .target), "a target over another spot's source")
    #expect(hit(410, 200, marks, 0) == Hit(index: 0, part: .source))
    #expect(hit(800, 840, marks) == Hit(index: 1, part: .source))
    // A tiny spot keeps a reach of 10 points, and the nearer of its two circles is meant.
    let tiny = [RetouchMark(r: 0.001, su: 0.506, sv: 0.5, u: 0.5, v: 0.5)]
    #expect(hit(500, 509, tiny) == Hit(index: 0, part: .target))
    #expect(hit(507, 500, tiny) == Hit(index: 0, part: .source))
    #expect(hit(500, 512, tiny) == nil)
}

@Test
func retouch_names_count_each_kind() {
    #expect(RetouchLayout.names([.heal, .redEye, .heal, .redEye]) == ["Heal 1", "Red-eye 1", "Heal 2", "Red-eye 2"])
}

@Test
func retouch_modes_and_their_tooltips() {
    #expect(RetouchLayout.modes.map(RetouchLayout.title) == ["Heal", "Clone", "Red-eye"])
    #expect(RetouchLayout.mode(.heal, by: 1) == .clone && RetouchLayout.mode(.clone, by: 1) == .redEye)
    #expect(RetouchLayout.mode(.redEye, by: 1) == .redEye && RetouchLayout.mode(.heal, by: -1) == .heal)
    #expect(RetouchLayout.help(.clone).contains("Unlike Heal"))
    #expect(RetouchLayout.names([.clone, .heal, .clone]) == ["Clone 1", "Heal 1", "Clone 2"])
}

@Test
func retouch_move_takes_the_source_along() {
    let spot = Spot(feather: 0.5, kind: .heal, r: 0.01, sx: 0.75, sy: 0.5, x: 0.5, y: 0.5)
    let target = RetouchLayout.moved(spot, .target, to: RetouchPoint(x: 0.625, y: 0.25))
    #expect((target.x, target.y) == (0.625, 0.25))
    #expect((target.sx, target.sy) == (0.875, 0.25))
    #expect(RetouchLayout.moved(spot, .target, to: RetouchPoint(x: 1, y: 0.5)).sx == 1, "kept on the photo")
    let source = RetouchLayout.moved(spot, .source, to: RetouchPoint(x: 0.1, y: 0.2))
    #expect((source.x, source.y, source.sx, source.sy) == (0.5, 0.5, 0.1, 0.2))
    let eye = Spot(feather: 0.5, kind: .redEye, r: 0.01, sx: nil, sy: nil, x: 0.5, y: 0.5)
    #expect(RetouchLayout.moved(eye, .target, to: RetouchPoint(x: 0.1, y: 0.2)).sx == nil)
    let mark = RetouchMark(r: 0.01, su: 0.5, sv: 0.5, u: 0.25, v: 0.25)
    #expect(RetouchLayout.resized(mark, by: 2) == RetouchMark(r: 0.02, su: 0.5, sv: 0.5, u: 0.25, v: 0.25))
    #expect(RetouchLayout.moved(mark, .target, du: 0.25, dv: 0) == RetouchMark(r: 0.01, su: 0.75, sv: 0.5, u: 0.5, v: 0.25))
    #expect(RetouchLayout.moved(mark, .source, du: 0.25, dv: 0) == RetouchMark(r: 0.01, su: 0.75, sv: 0.5, u: 0.25, v: 0.25))
}

@Test
func retouch_op_goes_last_and_an_empty_list_leaves_no_op() {
    var doc = DocPath.set(.object(["v": .int(2)]), "retouch.spots", .array([.object([:])]))
    doc = DocPath.set(doc, "geometry.rotate", .int(90))
    #expect(doc["ops"] == .array([
        .object(["geometry": .object(["rotate": .int(90)])]), .object(["retouch": .object(["spots": .array([.object([:])])])]),
    ]))
    #expect(DocPath.op(DocPath.set(doc, "retouch.spots", nil), "retouch") == nil)
}

@Test
func retouch_tool_keys() throws {
    var router = try KeyRouter(repoFile("app/src/keys.json"))
    var at = ContinuousClock.now
    func route(_ key: String, _ focus: KeyFocus = .canvas, on: Bool = true) -> String? {
        at += .seconds(1)
        return router.route(KeyCombo(key: key), focus: focus, modalOpen: false, retouching: on, at: at)?.action
    }
    #expect(route("B", on: false) == "tool.retouch")
    #expect(route("[") == "retouch.size_down")
    #expect(route("]") == "retouch.size_up")
    #expect(route("H") == "retouch.show_spots")
    for focus in [KeyFocus.canvas, .other] {
        #expect(route("Escape", focus) == KeyRouter.retouchCancel)
        #expect(route("Enter", focus) == KeyRouter.retouchDone)
        #expect(route("Backspace", focus) == KeyRouter.retouchRemove)
    }
    #expect(route("Backspace", .textField) == nil)
    // Without the tool they mean what they always did.
    #expect(route("Escape", on: false) == nil)
    #expect(route("Backspace", on: false) == "edit.reset_control")
}

/// Kept to the end of the run, as in `PanelKeyTests`: an Edit model does not own its app, and its timers ask for it.
@MainActor private var apps: [AppModel] = []

/// An Edit model with an open photo that has a heal and a red-eye spot, and no serve behind it.
@MainActor
private func retouchModel() throws -> EditModel {
    let app = AppModel()
    apps.append(app)
    app.edit.current = Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: ItemKey.hash("h"), kind: .raw,
        name: "a.arw", offline: false, path: nil, rating: 0, versions: nil)
    app.edit.hash = "h"
    let spots = [
        Spot(feather: 0.5, kind: .heal, r: 0.02, sx: 0.6, sy: 0.5, x: 0.5, y: 0.5),
        Spot(feather: 0.2, kind: .redEye, r: 0.01, sx: nil, sy: nil, x: 0.3, y: 0.3),
    ]
    app.edit.doc = DocPath.set(app.edit.doc, "retouch.spots", try JSON(encoding: spots))
    return app.edit
}

@Test @MainActor
func retouch_cancel_brings_back_the_spots_and_done_keeps_the_changes() throws {
    let model = try retouchModel()
    let before = model.doc
    model.toggleRetouching()
    #expect(model.retouching && model.spots.count == 2)
    model.selectSpot(0)
    model.removeSpot()
    #expect(model.spots.map(\.kind) == [.redEye])
    #expect(model.retouchAt == nil)
    model.cancelRetouch()
    #expect(!model.retouching && model.doc == before)

    model.toggleRetouching()
    model.clearSpots()
    #expect(DocPath.op(model.doc, "retouch") == nil)
    model.confirmRetouch()
    #expect(!model.retouching && model.spots.isEmpty)
}

@Test @MainActor
func retouch_size_and_edge_go_to_the_selected_spot_and_to_the_next_one() throws {
    let model = try retouchModel()
    model.toggleRetouching()
    model.selectSpot(0)
    #expect(model.retouchBrush.r == 0.02)
    model.setBrush(size: 30)
    model.setBrush(feather: 0.25)
    #expect(model.spots[0].r == 0.03 && model.spots[0].feather == 0.25)
    #expect(model.spots[0].sx == 0.6 && model.spots[1].r == 0.01)
    // With nothing selected the brush keeps the last values, and no spot changes.
    model.selectSpot(nil)
    #expect(model.retouchBrush.r == 0.03 && model.retouchBrush.feather == 0.25)
    let spots = model.spots
    model.perform("retouch.size_up")
    #expect(model.retouchBrush.r == 0.033 && model.spots == spots)
}

@Test @MainActor
func retouch_a_spot_larger_than_the_slider_is_not_shrunk_by_going_up() throws {
    let model = try retouchModel()
    let big = Spot(feather: 0.5, kind: .redEye, r: 0.2, sx: nil, sy: nil, x: 0.5, y: 0.5)
    model.doc = DocPath.set(model.doc, "retouch.spots", try JSON(encoding: [big]))
    model.toggleRetouching()
    model.selectSpot(0)
    model.perform("retouch.size_up")
    model.setBrush(size: 100)
    model.setBrush(size: 101)
    #expect(model.spots[0].r == 0.2)
    model.perform("retouch.size_down")
    #expect(model.spots[0].r == 0.18)
}

@Test @MainActor
func retouch_opening_ends_the_before_view() throws {
    let model = try retouchModel()
    model.toggleBefore()
    model.toggleRetouching()
    #expect(model.retouching && !model.showBefore)
}

@Test @MainActor
func retouch_crop_and_picker_exclude_each_other() throws {
    let model = try retouchModel()
    model.toggleRetouching()
    model.toggleCropping()
    #expect(model.cropping && !model.retouching)
    model.toggleRetouching()
    #expect(!model.cropping && model.retouching)
    model.togglePicking()
    #expect(model.picking && !model.retouching)
    model.toggleRetouching()
    #expect(!model.picking && model.retouching)
}
