// SPDX-License-Identifier: GPL-3.0-or-later
// The Masks tool: S10-A79 its handles, sliders and words, S10-A80 its keys and ways out, S10-A81 its asks to the core.
import CoreGraphics
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private let linear = #"{"linear":{"x0":0.5,"y0":0,"x1":0.5,"y1":0.5}}"#
private let person = #"{"subject":{"model":"m"}}"#
private func brush(_ x: Int) -> String { #"{"brush":{"strokes":[{"pts":[\#(x),9],"r":0.05,"soft":0.5}]}}"# }

/// A mask as the core writes it.
private func mask(_ shape: String, _ more: String = "") -> String { #"{"parts":[{"shape":\#(shape)}]\#(more)}"# }
private func op(_ masks: [String]) -> String { #"[{"local":{"masks":[\#(masks.joined(separator: ","))]}}]"# }
private func edit(_ masks: [String], at: Int?) -> String {
    #"{"doc":{"v":3,"ops":\#(masks.isEmpty ? "[]" : op(masks))},"mask":\#(at.map(String.init) ?? "null"),"part":null,"room":{"masks":1,"parts":1,"strokes":1,"points":1}}"#
}
private func json<T: Decodable>(_ text: String) throws -> T { try JSONDecoder().decode(T.self, from: Data(text.utf8)) }
private func near(_ a: Double, _ b: Double) -> Bool { abs(a - b) < 1e-9 }

@Test
func s10_a79_handles_are_hit_and_moved() throws {
    // Shown 1000 × 1000 points.
    let map = RetouchMap(out: Out(w: 1000, h: 1000), pos: .fit, vw: 1000, vh: 1000, dpr: 1)
    let line: LocalMask = try json(mask(linear))
    let mark = LocalMark(handles: [[0.5, 0.1], [0.5, 0.5]], lines: [])
    let grips = MaskLayout.grips(line, [mark])
    #expect(grips.map(\.handle) == [0, 1, 2] && near(grips[2].v, 0.3))
    #expect(MaskLayout.hit(CGPoint(x: 505, y: 104), grips, map: map)?.handle == 0)
    #expect(MaskLayout.hit(CGPoint(x: 495, y: 300), grips, map: map)?.handle == 2)
    #expect(MaskLayout.hit(CGPoint(x: 500, y: 200), grips, map: map) == nil)
    let people: LocalMask = try json(mask(person))
    #expect(MaskLayout.grips(people, [LocalMark(handles: [], lines: [])]).isEmpty)
    // Made by the CLI: listed by name, with nothing to drag.
    let lasso: LocalMask = try json(mask(#"{"lasso":{"loops":[{"pts":[0,0,9,0,9,9]}]}}"#))
    #expect(MaskLayout.names([lasso]) == ["Lasso 1"])
    #expect(MaskLayout.grips(lasso, [LocalMark(handles: [[0.1, 0.1]], lines: [])]).isEmpty)

    func to(_ x: Double, _ y: Double) -> LocalPoint { LocalPoint(hue: nil, luma: nil, x: x, y: y) }
    let shape = line.parts[0].shape
    #expect(MaskLayout.moved(shape, 0, to: to(0.1, -0.2), aspect: 0.5) == .linear(x0: 0.1, x1: 0.5, y0: -0.2, y1: 0.5))
    #expect(MaskLayout.moved(shape, 1, to: to(1.5, 1), aspect: 0.5) == .linear(x0: 0.5, x1: 1.5, y0: 0, y1: 1))
    #expect(MaskLayout.moved(shape, 2, to: to(0.75, 0.5), aspect: 0.5) == .linear(x0: 0.75, x1: 0.75, y0: 0.25, y1: 0.75))

    // Radii are in widths, also downwards on a photo half as high as wide.
    let oval = MaskShape.radial(angle: 0, feather: 0.5, rx: 0.1, ry: 0.2, x: 0.5, y: 0.5)
    #expect(MaskLayout.moved(oval, 0, to: to(0.2, 0.3), aspect: 0.5) == .radial(angle: 0, feather: 0.5, rx: 0.1, ry: 0.2, x: 0.2, y: 0.3))
    for (handle, place) in [(1, to(0.5, 0.9)), (2, to(0.3, 0.5)), (3, to(0.5, 0.1)), (4, to(0.7, 0.5))] {
        guard case .radial(let angle, _, let rx, let ry, let x, let y) = MaskLayout.moved(oval, handle, to: place, aspect: 0.5)
        else { Issue.record("a radial"); return }
        #expect(near(remainder(angle, 360), 90), "\(handle): each end is a quarter turn on")
        #expect(near(handle % 2 == 1 ? rx : ry, 0.2) && near(handle % 2 == 1 ? ry : rx, handle % 2 == 1 ? 0.2 : 0.1))
        #expect((x, y) == (0.5, 0.5))
    }
}

@Test
func s10_a79_names_notes_and_the_brightness_range() throws {
    let masks: [LocalMask] = try json("[\(mask(linear)),\(mask(person)),\(mask(linear)),\(mask(brush(1)))]")
    #expect(MaskLayout.names(masks) == ["Linear 1", "People 1", "Linear 2", "Brush 1"])
    func note(_ i: Int, skipped: Bool = true, nobody: Bool = false, model: Bool = true) -> String? {
        MaskLayout.note(masks[i], skipped: skipped, nobody: nobody, model: model)
    }
    #expect(note(1, skipped: false) == nil && note(0, skipped: false, nobody: true, model: false) == nil)
    #expect(note(1, skipped: false, model: false)?.contains("needs the people download") == true)
    #expect(note(1, nobody: true)?.contains("No person found") == true)
    #expect(note(1)?.contains("another people download") == true)

    #expect(MaskLayout.luma(nil, from: 0) == nil && MaskLayout.luma([0.2, 0.3, 1, 1], from: 0) == nil)
    let sky = try #require(MaskLayout.luma([0.25, 0.5, 1, 1], from: 0.75))
    #expect(sky == [0.5, 0.75, 1, 1], "the soft end keeps its width")
    #expect(MaskLayout.luma([0.25, 0.5, 1, 1], to: 0.25)?[2] == 0.5, "the ends never cross")
    #expect(MaskLayout.brightness(sky) == (0.75, 1) && MaskLayout.brightness(nil) == (0, 1))
    #expect(MaskLayout.size(radius: MaskLayout.radius(size: 37)) == 37 && MaskLayout.radius(size: 100) == 0.25)
}

/// The fixture is the core's own document (`mac_fixtures.rs`), so each slider is read from the field the core writes.
@Test
func s10_a79_sliders_read_the_cores_fields() throws {
    let doc = try JSONDecoder().decode(JSON.self, from: repoFile("mac/Tests/Fixtures/edit_doc_full.json"))
    let local: Local = try JSONDecoder().decode(Local.self, from: JSONEncoder().encode(#require(DocPath.op(doc, "local"))))
    let adjusted = try #require(local.masks.first { $0.adjust != nil })
    let fields = try JSON(encoding: adjusted.adjust)
    let sliders = MaskLayout.front + MaskLayout.more
    #expect(sliders.map(\.label).prefix(4) == ["Exposure", "Highlights", "Shadows", "Temperature"] && sliders.count == 9)
    for s in sliders { #expect(s.value(adjusted) == fields[s.id]?.number ?? 0, "\(s.id)") }
}

@Test
func s10_a80_keys() throws {
    var router = try KeyRouter(repoFile("app/src/keys.json"))
    var at = ContinuousClock.now
    func route(_ key: String, _ focus: KeyFocus = .canvas, on: Bool = true) -> String? {
        at += .seconds(1)
        return router.route(KeyCombo(key: key), focus: focus, modalOpen: false, masking: on, at: at)?.action
    }
    #expect(route("M", on: false) == "tool.masks" && route("M") == "tool.masks")
    #expect(route("Escape", .other) == KeyRouter.masksCancel && route("Enter") == KeyRouter.masksDone)
    #expect(route("Backspace") == KeyRouter.masksRemove && route("Backspace", .textField) == nil)
    #expect(route("Backspace", on: false) == "edit.reset_control")
}

/// Photo "h" open in session 1 with `masks`, and the tool on.
@MainActor
private func masking(_ masks: [String]) async throws -> (app: AppModel, model: EditModel, serve: Player) {
    let (app, model, serve) = try await editing()
    let marks = masks.map { _ in #"[{"handles":[[0.5,0],[0.5,0.5]],"lines":[]}]"# }.joined(separator: ",")
    serve.answers.merge([
        .previewLocalMarks: #"{"masks":[\#(marks)],"aspect":0.5,"ow":1000,"oh":500}"#,
        .previewLocalPoints: #"{"points":[{"x":0.4,"y":0.2}],"r":0.04,"aspect":0.5}"#,
        .previewLocalNew: mask(linear), .modelsStatus: "[]", .editPanelUsed: "null",
    ]) { $1 }
    if !masks.isEmpty { model.doc = try json(#"{"v":3,"ops":\#(op(masks))}"#) }
    model.session = 1
    model.toggleMasking()
    await until("handles") { model.maskMarks != nil }
    return (app, model, serve)
}

/// The ops asked for, by kind.
@MainActor private func ops(_ serve: Player) -> [JSON] { serve.reqs(.editLocal).compactMap { $0["op"] } }

@Test @MainActor
func s10_a80_cancel_brings_back_the_masks_and_every_other_way_keeps_them() async throws {
    let (_, model, serve) = try await masking([mask(linear)])
    let before = model.doc
    #expect(model.maskAt == 0 && !model.showMask)
    serve.answers[.editLocal] = edit([mask(linear), mask(linear)], at: 1)
    model.addMask(.linear)
    await until("added") { model.masks.count == 2 }
    #expect(model.maskAt == 1 && model.shownMask == 1, "a new mask changes nothing yet, so it is tinted")
    model.cancelMasks()
    #expect(!model.masking && model.doc == before && model.shownMask == nil)

    let fineTune = { model.openTool(.fineTune) }
    for leave in [model.toggleMasking, model.toggleRetouching, model.toggleCropping, model.togglePicking, fineTune] {
        model.toggleMasking()
        #expect(model.masking && !model.retouching && !model.cropping && !model.picking)
        model.toggleSplit()
        #expect(!model.split && model.versionsOff)
        serve.answers[.editLocal] = edit([], at: nil)
        model.removeMask()
        await until("deleted") { model.masks.isEmpty }
        leave()
        #expect(!model.masking && model.masks.isEmpty)
        fineTune()
        model.doc = before
    }
}

@Test @MainActor
func s10_a81_a_gesture_is_one_commit_that_waits_for_the_last_answer() async throws {
    let (_, model, serve) = try await masking([mask(linear)])
    let exposure = MaskLayout.front[0]
    serve.held = [.editLocal]
    model.maskGesture(true)
    for ev in [0.5, 0.75, 1.0] { model.setMask(exposure, ev) }
    model.maskGesture(false)
    await until("asked") { ops(serve).count == 1 }
    #expect(model.schedule.inGesture && !model.schedule.saving)
    serve.answers[.editLocal] = edit([mask(linear, #","adjust":{"exposure_ev":1}"#)], at: 0)
    await serve.letGo(.editLocal)
    await until("released") { !model.schedule.inGesture }
    // Only the newest of the values that waited went.
    #expect(ops(serve).map { $0["value"]?.number } == [0.5, 1])
    #expect(model.mask.map(exposure.value) == 1 && !model.showMask)
    await model.flush()
    #expect(serve.reqs(.libraryCommit).count == 1)

    // A handle: the place on the photo is the core's.
    let grip = try #require(model.maskGrips.first)
    model.beginMaskDrag(grip)
    model.moveMaskDrag(CGSize(width: 10, height: 10))
    model.maskGesture(false)
    await until("moved") { !model.schedule.inGesture }
    let shape = try #require(ops(serve).last?["shape"]?["linear"])
    #expect(shape["x0"]?.number == 0.4 && shape["y0"]?.number == 0.2 && shape["y1"]?.number == 0.5)
}

@Test @MainActor
func s10_a81_two_quick_strokes_make_one_mask() async throws {
    let (_, model, serve) = try await masking([])
    model.addMask(.brush)
    #expect(model.brushing && model.maskAt == nil && ops(serve).isEmpty)
    model.paintMask([CGPoint(x: 1.2, y: 0.5)])  // beside the photo
    serve.held = [.editLocal]
    let path = [CGPoint(x: 0.1, y: 0.1), CGPoint(x: 0.3, y: 0.1)]
    model.paintMask(path)
    model.paintMask(path)
    await until("asked") { ops(serve).count == 1 }
    #expect(model.laidStrokes.count == 2)
    serve.answers[.editLocal] = edit([mask(brush(1))], at: 0)
    await serve.letGo(.editLocal)
    await until("both") { ops(serve).count == 2 && !model.masksPending }
    let sent = ops(serve)
    #expect(sent.map { $0["mask"]?.number } == [nil, 0])
    #expect(sent[0]["r"]?.number == 0.04 && sent[0]["aspect"]?.number == 0.5 && sent[0]["kind"] == .string("add_stroke"))
    #expect(serve.reqs(.previewLocalPoints).first?["at"] == .array([[0.1, 0.1], [0.3, 0.1]].map { .array($0.map(JSON.number)) }))
}

@Test @MainActor
func s10_a81_an_answer_for_a_photo_that_was_left_changes_nothing() async throws {
    let (_, model, serve) = try await masking([mask(linear)])
    serve.held = [.editLocal]
    model.duplicateMask(0)
    await until("asked") { ops(serve).count == 1 }
    model.resetTools()
    let doc = model.doc
    serve.answers[.editLocal] = edit([mask(linear), mask(linear)], at: 1)
    #expect(!model.masksPending, "nothing waits for it")
    await serve.letGo(.editLocal)
    for _ in 0..<1000 { await Task.yield() }
    #expect(model.doc == doc && !model.masking)
}

/// The masks and the version of the document a commit carries.
@MainActor private func saved(_ serve: Player) throws -> [(masks: Int, v: Double?)] {
    try serve.reqs(.libraryCommit).map {
        let doc: JSON = try json(#require($0["doc_json"]?.string))
        guard case .array(let masks)? = DocPath.op(doc, "local")?["masks"] else { return (0, doc["v"]?.number) }
        return (masks.count, doc["v"]?.number)
    }
}

/// The core takes 64 KiB of a version 2 text and 160 KiB of version 3 (S01-A43).
@Test @MainActor
func s10_a81_a_document_with_masks_says_version_3() async throws {
    let (_, new, first) = try await masking([])
    #expect(new.doc["v"]?.number == 2)
    first.answers[.editLocal] = edit([mask(linear)], at: 0)
    new.addMask(.linear)
    await until("added") { new.masks.count == 1 }
    await new.flush()
    #expect(try saved(first).map(\.v) == [3])

    // Without masks the core answers version 2; Cancel then puts back what may be over 64 KiB.
    let (_, model, serve) = try await masking([mask(linear)])
    serve.answers[.editLocal] = #"{"doc":{"v":2,"ops":[]},"mask":null,"part":null,"room":{"masks":8,"parts":0,"strokes":1,"points":1}}"#
    model.clearMasks()
    await until("deleted") { model.masks.isEmpty }
    model.doc = try json(#"{"v":2,"ops":[]}"#)  // read again meanwhile: the library keeps the lowest version
    model.cancelMasks()
    #expect(model.masks.count == 1 && model.doc["v"]?.number == 3)
}

@Test @MainActor
func s10_a80_reading_the_photo_again_keeps_a_stroke_on_its_way() async throws {
    let (_, model, serve) = try await masking([mask(linear)])
    serve.held = [.editLocal]
    model.addMask(.brush)
    model.paintMask([CGPoint(x: 0.1, y: 0.1)])
    await until("asked") { ops(serve).count == 1 }
    await model.rereadPhoto()
    #expect(model.masksPending && serve.reqs(.libraryState).isEmpty)
    await serve.letGo(.editLocal)
}

@Test @MainActor
func s10_a81_only_a_stroke_moves_the_brush_to_another_mask() async throws {
    let (_, model, serve) = try await masking([mask(linear), mask(linear)])
    model.addMask(.brush)
    serve.answers[.editLocal] = edit([mask(linear, #","off":true"#), mask(linear)], at: 0)
    model.setMaskOff(0, true)
    await until("off") { model.masks[0].off == true }
    #expect(model.maskAt == nil && model.brushing, "the next stroke still starts a new mask")
    model.resetMask(0)
    await until("reset") { !model.masksPending }
    #expect(model.maskAt == nil && model.brushing)
    serve.answers[.editLocal] = edit([mask(linear), mask(linear), mask(linear)], at: 1)
    model.duplicateMask(0)
    await until("copied") { model.masks.count == 3 }
    #expect(model.maskAt == 1 && !model.brushing)
}

private func photo(_ hash: String) -> Item {
    Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: .hash(hash), kind: .raw, name: hash,
        offline: false, path: "/\(hash)", rating: 0, versions: nil)
}

@Test @MainActor
func s10_a80_a_stroke_just_painted_is_saved_before_the_photo_is_left() async throws {
    let (_, model, serve) = try await masking([mask(linear)])
    serve.held = [.editLocal]
    serve.answers[.editLocal] = edit([mask(linear), mask(brush(1))], at: 1)
    model.addMask(.brush)
    model.paintMask([CGPoint(x: 0.1, y: 0.1)])
    await until("asked") { ops(serve).count == 1 }
    let opens = ["b", "c"].map { hash in Task { await model.open(photo(hash)) } }
    await until("waiting") { model.opening }
    #expect(model.hash == "h" && !model.masking && model.disabled != nil)
    for _ in 0..<1000 { await Task.yield() }
    #expect(model.hash == "h" && serve.reqs(.libraryCommit).isEmpty)
    await serve.letGo(.editLocal)
    for open in opens { await open.value }
    #expect(model.hash == "c", "the photo asked for last")
    #expect(serve.reqs(.libraryCommit).map { $0["hash"]?.string } == ["h"])
    #expect(try saved(serve).map(\.masks) == [2])
}

@Test @MainActor
func s10_a80_a_stroke_just_painted_is_saved_before_another_version_opens() async throws {
    let (_, model, serve) = try await masking([mask(linear)])
    let list = #"{"open":4,"versions":[{"name":"Version 1","slot":1},{"name":"B&W","slot":4}]}"#
    model.versions = PhotoVersions(
        photoVersionsOpen: 1, versions: [PhotoVersion(name: "Version 1", slot: 1), PhotoVersion(name: "B&W", slot: 4)])
    serve.answers[.libraryVersionSwitch] = #"{"list":\#(list),"state":null}"#
    serve.held = [.editLocal]
    serve.answers[.editLocal] = edit([mask(linear), mask(brush(1))], at: 1)
    model.addMask(.brush)
    model.paintMask([CGPoint(x: 0.1, y: 0.1)])
    model.confirmMasks()
    model.openVersion(4)
    await until("asked") { ops(serve).count == 1 }
    #expect(serve.asked([.libraryCommit, .libraryVersionSwitch]).isEmpty)
    await serve.letGo(.editLocal)
    await model.versionTask?.value
    #expect(serve.asked([.libraryCommit, .libraryVersionSwitch]) == [Command.libraryCommit, .libraryVersionSwitch].map(\.rawValue))
    #expect(try saved(serve).map(\.masks) == [2])
}

/// The people model can hold a photo's first render for seconds; the next photo's does not wait for it.
@Test @MainActor
func s10_a81_a_render_of_the_photo_before_holds_up_nothing() async throws {
    let (_, model, _) = try await masking([mask(person)])
    model.ticker.run(false)
    model.schedule.renderDone()
    model.schedule.invalidate()
    #expect(model.schedule.tick(at: 1) == [.render(dragging: false)])
    model.schedule.invalidate()
    #expect(model.schedule.tick(at: 2).isEmpty)
    model.afterInFlight = 1
    _ = model.detach()
    #expect(model.afterInFlight == 0, "nor does the split's left half wait")
    #expect(model.schedule.tick(at: 3) == [.render(dragging: false)])
}

@Test @MainActor
func s10_a81_people_without_the_download_asks_for_it_and_adds_nothing() async throws {
    let (_, model, serve) = try await masking([])
    #expect(!model.peopleMissing)
    model.addMask(.people)
    #expect(model.peopleMissing && !model.masksPending && serve.reqs(.previewLocalNew).isEmpty)
    model.subjectModelAvailable = true
    #expect(!model.peopleMissing)
    serve.answers[.editLocal] = edit([mask(person)], at: 0)
    model.addMask(.people)
    await until("added") { model.masks.count == 1 }
    #expect(serve.reqs(.previewLocalNew).first?["shape"] == .string("people") && model.findingPeople(0))
    model.nobodyFound = true
    #expect(model.maskNote(0)?.contains("No person found") == true)
}
