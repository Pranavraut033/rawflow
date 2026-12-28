// SPDX-License-Identifier: GPL-3.0-or-later
// The crop tool keeps its crop however it is left but by Cancel, and undoes its own steps; the Edit view's rating keys;
// undo of ratings and flags.
import AppKit
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

/// Kept to the end of the run, as in `RetouchTests`.
@MainActor private var kept: [Any] = []

/// Answers every request as it comes, but those of `held`, which wait for `let go`.
@MainActor
final class Player {
    var answers: [Command: String] = [
        .libraryCommit: "true", .libraryHistoryRows: "[]", .libraryGridQuery: "[]",
        .libraryFolders: "[]",
    ]
    var refused: Set<Command> = []
    var held: Set<Command> = []
    private(set) var seen: [(cmd: String, req: JSON)] = []
    private var waiting: [(cmd: String, id: Int)] = []
    private let client: ServeClient

    init(_ pipe: FakeTransport, _ client: ServeClient) {
        self.client = client
        Task { while let sent = await pipe.nextSent() { await self.take(sent) } }
    }

    private func take(_ sent: (id: Int, cmd: String, req: JSON)) async {
        seen.append((sent.cmd, sent.req))
        if held.contains(where: { $0.rawValue == sent.cmd }) { return waiting.append((sent.cmd, sent.id)) }
        await reply(sent.cmd, sent.id)
    }

    private func reply(_ cmd: String, _ id: Int) async {
        if refused.contains(where: { $0.rawValue == cmd }) { return await client.receive(Serve.err(id, "E_ARG", "no")) }
        await client.receive(Serve.ok(id, answers.first { $0.key.rawValue == cmd }?.value ?? "null"))
    }

    func letGo(_ cmd: Command) async {
        held.remove(cmd)
        let mine = waiting.filter { $0.cmd == cmd.rawValue }
        waiting.removeAll { $0.cmd == cmd.rawValue }
        for w in mine { await reply(w.cmd, w.id) }
    }

    func asked(_ cmds: [Command]) -> [String] { seen.map(\.cmd).filter { cmd in cmds.contains { $0.rawValue == cmd } } }
    func reqs(_ cmd: Command) -> [JSON] { seen.filter { $0.cmd == cmd.rawValue }.map(\.req) }
}

private func item(_ hash: String, rating: Int = 0, flag: Flag = .none) -> Item {
    Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: flag, key: .hash(hash), kind: .raw, name: hash,
        offline: false, path: "/\(hash)", rating: rating, versions: nil)
}

private func state(_ hash: String, _ ops: String = "[]") -> String {
    #"{"document":{"Current":{"v":2,"ops":\#(ops)}},"flag":"none","hash":"\#(hash)","look_source":"none","offline":false,"paths":[],"rating":0,"reason":null,"rev_edit":1,"rev_flag":0,"rev_rating":0}"#
}

/// Photo "h" open in Edit, with a serve that answers.
@MainActor
func editing() async throws -> (app: AppModel, model: EditModel, serve: Player) {
    let (app, pipe, client, ring) = try await fakeApp()
    let serve = Player(pipe, client)
    kept += [app, ring, serve]
    app.phase = .ready
    app.edit.current = item("h")
    app.edit.hash = "h"
    _ = NSApplication.shared  // `go` asks it for the event under way
    app.go(.edit)
    return (app, app.edit, serve)
}

/// A drag of the frame, answered with `rect`.
@MainActor
private func drag(_ model: EditModel, _ serve: Player, to rect: [Double]) async {
    serve.answers[.editCropNudge] = "\(rect)"
    model.cropNudge(.move, dx: 0.1, dy: 0, from: model.cropDraft)
    await until("the frame follows") { model.cropDraft == rect }
    model.endCropDrag()
}

@MainActor private func crop(_ model: EditModel) -> [Double]? { DocPath.get(model.doc, "geometry.crop").flatMap(EditModel.rect) }

/// The crop a commit carries.
@MainActor private func crop(of req: JSON) throws -> [Double]? {
    let doc = try JSONDecoder().decode(JSON.self, from: Data(try #require(req["doc_json"]?.string).utf8))
    return DocPath.get(doc, "geometry.crop").flatMap(EditModel.rect)
}

private let half = [0.1, 0.1, 0.5, 0.5]

@Test @MainActor
func crop_is_kept_by_every_way_out_but_cancel() async throws {
    let (_, model, _) = try await editing()
    let fineTune = { model.openTool(.fineTune) }
    for leave in [model.toggleCropping, model.toggleRetouching, model.togglePicking, fineTune, model.confirmCrop] {
        model.doc = .object(["v": .int(2)])
        model.toggleCropping()
        #expect(model.cropping)
        model.cropDraft = half
        leave()
        #expect(!model.cropping && crop(model) == half)
        fineTune()
        #expect(!model.retouching && !model.picking && crop(model) == half)
        await model.flush()
    }
    model.toggleCropping()
    model.cropDraft = [0, 0, 0.2, 0.2]
    model.cancelCrop()
    #expect(!model.cropping && crop(model) == half)
    // The whole picture is no crop.
    model.toggleCropping()
    model.cropDraft = [0, 0, 1, 1]
    model.toggleCropping()
    #expect(DocPath.op(model.doc, "geometry") == nil)
}

@Test @MainActor
func open_tool_turns_cropping_on_and_off() async throws {
    let (_, model, _) = try await editing()
    #expect(model.panelTab == .fineTune && model.tool == .fineTune, "the panel opens on Fine-tune")
    model.panelTab = .look
    model.openTool(.crop)
    #expect(model.cropping && model.tool == .crop)
    model.openTool(.fineTune)
    await until("closed") { !model.cropping }
    #expect(model.tool == .fineTune)
}

@Test @MainActor
func an_unchanged_crop_is_no_step_and_a_session_is_one() async throws {
    let (_, model, serve) = try await editing()
    model.doc = DocPath.set(model.doc, "geometry.crop", .array(half.map(JSON.number)))
    model.toggleCropping()
    model.toggleCropping()
    #expect(!model.schedule.saving)
    model.toggleCropping()
    await drag(model, serve, to: [0.2, 0.2, 0.5, 0.5])
    await drag(model, serve, to: [0.3, 0.3, 0.5, 0.5])
    model.setGeometry("geometry.straighten", to: 2, lo: -45, hi: 45, step: 0.1)
    model.toggleCropping()
    await model.flush()
    let commits = serve.reqs(.libraryCommit)
    #expect(commits.count == 1)
    #expect(try crop(of: commits[0]) == [0.3, 0.3, 0.5, 0.5])
}

/// What waits when the tool opens is saved as it was, also when the crop is then dropped.
@Test @MainActor
func an_edit_before_the_crop_tool_is_a_step_of_its_own() async throws {
    let (_, model, serve) = try await editing()
    model.enter(subjectLight, 0.5)
    model.toggleCropping()
    model.cropDraft = half
    model.cancelCrop()
    await model.flush()
    let commits = serve.reqs(.libraryCommit)
    #expect(commits.count == 1)
    #expect(try crop(of: commits[0]) == nil)
    #expect(commits[0]["doc_json"]?.string?.contains("subject_lift") == true)
}

@Test @MainActor
func the_next_tool_waits_for_a_nudge_on_its_way() async throws {
    let (_, model, serve) = try await editing()
    model.toggleCropping()
    serve.held = [.editCropNudge]
    serve.answers[.editCropNudge] = "\(half)"
    model.cropNudge(.move, dx: 0.01, dy: 0)
    model.toggleRetouching()
    #expect(model.cropping && !model.retouching)
    await until("asked") { !serve.reqs(.editCropNudge).isEmpty }
    await serve.letGo(.editCropNudge)
    await until("Retouch opens") { model.retouching }
    #expect(!model.cropping && crop(model) == half)

    // Cancel drops the tool that waited as well.
    model.toggleCropping()
    serve.held = [.editFlip]
    model.flip(horizontal: true)
    model.toggleRetouching()
    model.cancelCrop()
    await until("asked to flip") { !serve.reqs(.editFlip).isEmpty }
    serve.answers[.editFlip] = #"{"v":2,"ops":[{"geometry":{"flip_h":true}}]}"#
    await serve.letGo(.editFlip)
    await model.flush()
    #expect(!model.retouching && !model.flipped("geometry.flip_h") && crop(model) == half)
}

@Test @MainActor
func another_photo_keeps_the_crop_in_the_photo_left() async throws {
    let (_, model, serve) = try await editing()
    serve.answers[.libraryState] = state("other")
    model.toggleCropping()
    model.cropDraft = half
    model.nudgeGeometry("geometry.straighten", steps: 1, lo: -45, hi: 45, step: 0.1)
    await model.open(item("other"))
    #expect(!model.cropping && model.hash == "other" && crop(model) == nil)
    await until("saved") { !serve.reqs(.libraryCommit).isEmpty }
    #expect(serve.reqs(.libraryCommit).count == 1)
    #expect(serve.reqs(.libraryCommit)[0]["hash"] == .string("h"))
    #expect(try crop(of: serve.reqs(.libraryCommit)[0]) == half)

    model.toggleCropping()
    await model.open(item("third"))
    await model.flush()
    #expect(serve.reqs(.libraryCommit).count == 1, "an unchanged crop is not saved")
}

/// A key nudge waits 600 ms: opening another photo inside that time must not save it there.
@Test @MainActor
func a_waiting_nudge_is_saved_to_its_own_photo() async throws {
    let (_, model, serve) = try await editing()
    serve.answers[.libraryState] = state("other")
    model.nudge(subjectLight, steps: 1)
    await model.open(item("other"))
    await model.flush()
    #expect(serve.reqs(.libraryCommit).map { $0["hash"] } == [.string("h")])
}

@Test @MainActor
func library_and_quit_keep_the_crop() async throws {
    let (app, model, serve) = try await editing()
    model.toggleCropping()
    model.cropDraft = half
    app.go(.library)
    #expect(!model.cropping && crop(model) == half)
    app.go(.edit)
    model.toggleCropping()
    model.cropDraft = [0, 0, 0.4, 0.4]
    await model.shutdownFlush()
    #expect(try crop(of: try #require(serve.reqs(.libraryCommit).last)) == [0, 0, 0.4, 0.4])
}

@Test @MainActor
func another_version_keeps_the_crop_in_the_version_left() async throws {
    let (_, model, serve) = try await editing()
    let list = #"{"open":4,"versions":[{"name":"Version 1","slot":1},{"name":"B&W","slot":4}]}"#
    model.versions = PhotoVersions(
        photoVersionsOpen: 1, versions: [PhotoVersion(name: "Version 1", slot: 1), PhotoVersion(name: "B&W", slot: 4)])
    serve.answers[.libraryVersionSwitch] = #"{"list":\#(list),"state":\#(state("h"))}"#
    model.toggleCropping()
    model.cropDraft = half
    model.perform("version.open_2")
    await until("switched") { model.openVersion?.slot == 4 && model.disabled == nil }
    #expect(!model.cropping && crop(model) == nil)
    let order: [Command] = [.libraryCommit, .libraryVersionSwitch]
    #expect(serve.asked(order) == order.map(\.rawValue))
    #expect(try crop(of: serve.reqs(.libraryCommit)[0]) == half)
}

@Test @MainActor
func undo_in_the_crop_tool_steps_through_its_own_changes() async throws {
    let (app, model, serve) = try await editing()
    model.toggleCropping()
    #expect(!app.enabled("edit.undo") && !app.enabled("edit.redo"))
    model.perform("edit.undo")  // nothing to undo
    await drag(model, serve, to: half)
    model.toggleLock()
    model.gesture(true)
    model.setGeometry("geometry.straighten", to: 2, lo: -45, hi: 45, step: 0.1)
    model.setGeometry("geometry.straighten", to: 3, lo: -45, hi: 45, step: 0.1)
    model.perform("edit.undo")  // not in the middle of a drag
    #expect(model.geometryValue("geometry.straighten") == 3)
    model.gesture(false)
    serve.answers[.editRotate] = #"{"v":2,"ops":[{"geometry":{"rotate":90,"crop":[0.4,0.1,0.5,0.5]}}]}"#
    model.rotate(1)
    await until("turned") { model.cropDraft == [0.4, 0.1, 0.5, 0.5] }
    #expect(app.enabled("edit.undo"))

    model.perform("edit.undo")
    #expect(model.cropDraft == half && model.geometryValue("geometry.straighten") == 3)
    #expect(DocPath.get(model.doc, "geometry.rotate") == nil && model.locked)
    model.perform("edit.undo")
    #expect(model.geometryValue("geometry.straighten") == 0 && model.locked)
    model.perform("edit.undo")
    #expect(!model.locked && model.cropDraft == half)
    model.perform("edit.undo")
    #expect(model.cropDraft == [0, 0, 1, 1] && !app.enabled("edit.undo") && app.enabled("edit.redo"))
    model.perform("edit.undo")
    #expect(model.cropping)

    for _ in 0..<4 { model.perform("edit.redo") }
    #expect(model.cropDraft == [0.4, 0.1, 0.5, 0.5] && DocPath.get(model.doc, "geometry.rotate")?.number == 90)
    #expect(!app.enabled("edit.redo"))

    serve.answers[.editResetGroup] = #"{"v":2}"#
    model.perform("edit.reset_all")
    await until("reset") { model.cropDraft == [0, 0, 1, 1] && !model.locked }
    #expect(model.cropping && DocPath.op(model.doc, "geometry") == nil)
    model.perform("edit.undo")
    #expect(model.cropDraft == [0.4, 0.1, 0.5, 0.5] && model.locked)
    #expect(serve.asked([.libraryUndo, .libraryRedo, .libraryReset, .libraryCommit]).isEmpty)
}

/// Undo before the core answered takes the press back, and its answer is dropped.
@Test @MainActor
func undo_takes_back_a_turn_on_its_way() async throws {
    let (_, model, serve) = try await editing()
    model.toggleCropping()
    serve.held = [.editRotate]
    serve.answers[.editRotate] = #"{"v":2,"ops":[{"geometry":{"rotate":90}}]}"#
    model.rotate(1)
    await until("asked") { !serve.reqs(.editRotate).isEmpty }
    model.undo()
    await serve.letGo(.editRotate)
    model.toggleCropping()
    await model.flush()
    #expect(!model.cropping && DocPath.op(model.doc, "geometry") == nil)
    #expect(serve.reqs(.libraryCommit).isEmpty)
}

/// Auto, or a change made elsewhere, comes while the tool is open: neither it nor the crop is lost.
@Test @MainActor
func a_document_that_comes_under_the_crop_tool_keeps_both() async throws {
    let (_, model, _) = try await editing()
    let next = DocPath.set(model.doc, "basic.contrast", .int(30))
    model.toggleCropping()
    model.cropDraft = half
    model.adopt(next)
    model.toggleCropping()
    #expect(crop(model) == half && DocPath.get(model.doc, "basic.contrast")?.number == 30)
}

/// The photo is read again under the tool (window focus, a rating): a versions list that cannot be read drops nothing.
@Test @MainActor
func a_reread_under_the_crop_tool_keeps_it_open() async throws {
    let (_, model, serve) = try await editing()
    model.versions = PhotoVersions(photoVersionsOpen: 1, versions: [PhotoVersion(name: "Version 1", slot: 1)])
    serve.answers[.libraryState] = state("h")
    serve.refused = [.libraryVersions]
    model.toggleCropping()
    model.cropDraft = half
    await model.rereadPhoto()
    #expect(!serve.reqs(.libraryVersions).isEmpty)
    #expect(model.cropping && model.cropDraft == half && model.versions?.photoVersionsOpen == 1)
}

@MainActor private func whitePick(_ doc: JSON) -> Bool { DocPath.get(doc, "basic.wb_pick") != nil }

@MainActor private func doc(of req: JSON) throws -> JSON {
    try JSONDecoder().decode(JSON.self, from: Data(try #require(req["doc_json"]?.string).utf8))
}

/// A white balance pick answered while the crop tool is open is an edit of its own: Done and Cancel both keep it.
@Test @MainActor
func an_edit_that_lands_in_the_crop_tool_is_saved() async throws {
    for leave in ["Done", "Cancel"] {
        let (_, model, serve) = try await editing()
        model.session = 1
        serve.held = [.previewPickWhite]
        serve.answers[.previewPickWhite] = "[0.3,0.3]"
        model.pickWhite(0.5, 0.5)
        await until("asked") { !serve.reqs(.previewPickWhite).isEmpty }
        model.toggleCropping()
        await serve.letGo(.previewPickWhite)
        await until("picked") { whitePick(model.doc) }
        #expect(model.cropping)
        if leave == "Done" { model.confirmCrop() } else { model.cancelCrop() }
        await model.flush()
        #expect(whitePick(try doc(of: try #require(serve.reqs(.libraryCommit).last))), "\(leave)")
        #expect(whitePick(model.doc) && DocPath.op(model.doc, "geometry") == nil)
    }
}

/// The same with no display refresh in between, and with one: then it is saved while the tool stays open.
@Test @MainActor
func an_edit_under_the_crop_tool_is_not_part_of_it() async throws {
    let (_, model, serve) = try await editing()
    let pick = JSON.array([.double(0.3), .double(0.3)])
    model.toggleCropping()
    model.replaced(DocPath.set(model.doc, "basic.wb_pick", pick))
    model.cancelCrop()
    await model.flush()
    #expect(serve.reqs(.libraryCommit).count == 1 && whitePick(model.doc))

    model.toggleCropping()
    model.cropDraft = half
    model.replaced(DocPath.set(model.doc, "basic.wb_pick", nil))
    await model.settle()
    #expect(model.cropping && serve.reqs(.libraryCommit).count == 2)
    model.confirmCrop()
    await model.flush()
    let commits = serve.reqs(.libraryCommit)
    #expect(try commits.map { try crop(of: $0) } == [nil, nil, half])
    #expect(try commits.map { whitePick(try doc(of: $0)) } == [true, false, false])
}

/// An answer about the photo being left, while the next one opens, changes neither.
@Test @MainActor
func a_late_answer_does_not_reach_the_next_photo() async throws {
    let (_, model, serve) = try await editing()
    model.session = 1
    serve.answers[.previewPickWhite] = "[0.3,0.3]"
    serve.answers[.libraryState] = state("other")
    serve.held = [.previewPickWhite, .previewClose]
    model.pickWhite(0.5, 0.5)
    await until("asked") { !serve.reqs(.previewPickWhite).isEmpty }
    let opened = Task { await model.open(item("other")) }
    await until("closing") { !serve.reqs(.previewClose).isEmpty }
    await serve.letGo(.previewPickWhite)
    for _ in 0..<200 { await Task.yield() }
    #expect(!whitePick(model.doc) && !model.schedule.saving)
    await serve.letGo(.previewClose)
    await opened.value
    await model.flush()
    #expect(model.hash == "other" && serve.reqs(.libraryCommit).isEmpty)
}

/// A photo whose edits could not be read takes no edit: the document here would be another photo's.
@Test @MainActor
func a_photo_that_did_not_open_is_never_written() async throws {
    let (_, model, serve) = try await editing()
    model.doc = DocPath.set(model.doc, "geometry.crop", .array(half.map(JSON.number)))
    serve.refused = [.libraryState]
    await model.open(item("other"))
    #expect(model.hash == "other" && !model.opening && model.disabled != nil && !model.canReset)
    #expect(crop(model) == nil)
    model.enter(subjectLight, 0.5)
    await model.flush()
    #expect(serve.reqs(.libraryCommit).isEmpty)
    serve.refused = []
    serve.answers[.libraryState] = state("other")
    await model.open(item("other"))
    #expect(model.stored == .ok)
}

/// The library keeps the last commit it gets, so one goes only after the one before; the photo opened next waits for them.
@Test @MainActor
func commits_go_one_after_the_other() async throws {
    let (_, model, serve) = try await editing()
    serve.answers[.libraryState] = state("other")
    serve.held = [.libraryCommit]
    model.enter(subjectLight, 0.5)
    model.commitNow()
    await until("the first is sent") { serve.reqs(.libraryCommit).count == 1 }
    model.toggleCropping()
    model.cropDraft = half
    let opened = Task { await model.open(item("other")) }
    await until("left") { model.hash == "other" }
    for _ in 0..<200 { await Task.yield() }
    #expect(serve.reqs(.libraryCommit).count == 1 && serve.reqs(.libraryState).isEmpty)
    await serve.letGo(.libraryCommit)
    await opened.value
    let commits = serve.reqs(.libraryCommit)
    #expect(commits.map { $0["hash"] } == [.string("h"), .string("h")])
    #expect(try crop(of: commits[0]) == nil && crop(of: commits[1]) == half)
}

/// A turn asked before the tool opened is no part of it: Cancel keeps it.
@Test @MainActor
func a_turn_before_the_crop_tool_is_not_its_step() async throws {
    let (_, model, serve) = try await editing()
    serve.held = [.editRotate]
    serve.answers[.editRotate] = #"{"v":2,"ops":[{"geometry":{"rotate":90}}]}"#
    model.rotate(1)
    model.toggleCropping()
    #expect(!model.cropping)
    await until("asked") { !serve.reqs(.editRotate).isEmpty }
    await serve.letGo(.editRotate)
    await until("the tool opens") { model.cropping }
    #expect(!model.canUndoCrop)
    model.cancelCrop()
    await model.flush()
    #expect(DocPath.get(model.doc, "geometry.rotate")?.number == 90)
    #expect(try DocPath.get(doc(of: try #require(serve.reqs(.libraryCommit).last)), "geometry.rotate")?.number == 90)
}

/// Auto was asked of the edit without the crop: it is asked again, and neither overwrites the other.
@Test @MainActor
func auto_keeps_a_crop_finished_meanwhile() async throws {
    let (_, model, serve) = try await editing()
    func auto(_ ops: String) -> String { #"{"doc":{"v":2,"ops":[\#(ops)]},"expect_cursor":null,"reason":"Sunny"}"# }
    serve.held = [.workflowAuto, .libraryCommit]
    model.auto()
    await until("asked") { serve.reqs(.workflowAuto).count == 1 }
    model.toggleCropping()
    model.cropDraft = half
    model.confirmCrop()
    // The first answer is of the edit without the crop, the next one of what the library has by then.
    serve.answers[.workflowAuto] = auto(#"{"basic":{"contrast":10}}"#)
    await serve.letGo(.workflowAuto)
    await until("the crop is sent") { !serve.reqs(.libraryCommit).isEmpty }
    #expect(serve.reqs(.workflowAuto).count == 1, "not asked again before the crop is saved")
    serve.answers[.workflowAuto] = auto(#"{"basic":{"contrast":10}},{"geometry":{"crop":[0.1,0.1,0.5,0.5]}}"#)
    await serve.letGo(.libraryCommit)
    await until("done") { model.autoHash == nil && model.autoReason == "Sunny" }
    #expect(serve.reqs(.workflowAuto).count == 2)
    let commits = serve.reqs(.libraryCommit)
    #expect(commits.map { $0["origin"] } == [.string("edit"), .string("auto")])
    #expect(try commits.map { try crop(of: $0) } == [half, half])
    #expect(crop(model) == half && DocPath.get(model.doc, "basic.contrast")?.number == 10)
}

/// The crop is finished while Auto's own commit is on its way.
@Test @MainActor
func auto_keeps_a_crop_finished_while_it_is_saved() async throws {
    let (_, model, serve) = try await editing()
    func auto(_ ops: String) -> String { #"{"doc":{"v":2,"ops":[\#(ops)]},"expect_cursor":null,"reason":"Sunny"}"# }
    serve.answers[.workflowAuto] = auto(#"{"basic":{"contrast":10}}"#)
    serve.held = [.libraryCommit]
    model.auto()
    await until("Auto is being saved") { serve.reqs(.libraryCommit).count == 1 }
    model.toggleCropping()
    model.cropDraft = half
    model.confirmCrop()
    serve.answers[.workflowAuto] = auto(#"{"basic":{"contrast":10}},{"geometry":{"crop":[0.1,0.1,0.5,0.5]}}"#)
    await serve.letGo(.libraryCommit)
    await until("done") { model.autoHash == nil }
    #expect(serve.reqs(.libraryCommit).map { $0["origin"] } == [.string("auto"), .string("edit"), .string("auto")])
    #expect(try crop(of: try #require(serve.reqs(.libraryCommit).last)) == half)
    #expect(crop(model) == half && DocPath.get(model.doc, "basic.contrast")?.number == 10)
}

/// Auto light and Auto noise save in the core: a crop finished while they compute goes over that, and they are asked again.
@Test @MainActor
func auto_light_and_noise_keep_a_crop_finished_meanwhile() async throws {
    let cropOp = #"{"geometry":{"crop":[0.1,0.1,0.5,0.5]}}"#
    let (light, noise) = (#"{"basic":{"shadows":10}}"#, #"{"detail":{"nr":{"luma":10}}}"#)
    let command = Command.editAuto
    for (scope, ops, path) in [
        (AutoScope.light, light, "basic.shadows"), (.detail, noise, "detail.nr.luma"),
    ] {
        let (_, model, serve) = try await editing()
        serve.held = [command]
        func fix(_ ops: String) -> String { #"{"doc":{"v":2,"ops":[\#(ops)]},"parts":[],"wrote":true}"# }
        serve.answers[command] = fix(ops)
        if scope == .light { model.autoLight() } else { model.autoNoise() }
        await until("asked") { serve.reqs(command).count == 1 }
        model.toggleCropping()
        model.cropDraft = half
        model.confirmCrop()
        for _ in 0..<200 { await Task.yield() }
        #expect(serve.reqs(.libraryCommit).isEmpty, "the crop waits its turn: the core is still saving")
        // The first answer is of the edit without the crop; the crop's own save makes the next one hold both.
        serve.held = [.libraryCommit, command]
        await serve.letGo(command)
        await until("the crop is sent") { serve.reqs(.libraryCommit).count == 1 }
        #expect(serve.reqs(command).count == 1, "not asked again before the crop is saved")
        serve.answers[command] = fix("\(ops),\(cropOp)")
        await serve.letGo(.libraryCommit)
        await until("done") { model.autoEditing == nil }
        #expect(serve.reqs(command).count == 2)
        #expect(try crop(of: try #require(serve.reqs(.libraryCommit).first)) == half)
        #expect(crop(model) == half && DocPath.get(model.doc, path)?.number == 10, "\(scope): \(model.doc.text())")
    }
}

/// Auto builds on the stored edit, so it stops when what was changed meanwhile could not be saved, and waits for a slider.
@Test @MainActor
func auto_never_overwrites_an_edit_that_is_not_saved() async throws {
    let (_, model, serve) = try await editing()
    serve.answers[.workflowAuto] = #"{"doc":{"v":2,"ops":[]},"expect_cursor":null,"reason":"Sunny"}"#
    serve.held = [.workflowAuto]
    serve.refused = [.libraryCommit]
    model.auto()
    await until("asked") { !serve.reqs(.workflowAuto).isEmpty }
    model.toggleCropping()
    model.cropDraft = half
    model.confirmCrop()
    await serve.letGo(.workflowAuto)
    await until("given up") { model.autoHash == nil }
    #expect(crop(model) == half && model.uncommitted)
    #expect(serve.reqs(.libraryCommit).allSatisfy { $0["origin"] == .string("edit") })

    serve.refused = []
    serve.held = [.workflowAuto]
    model.auto()
    await until("asked again") { serve.reqs(.workflowAuto).count == 2 }
    model.gesture(true)
    model.change(subjectLight, to: 0.5)
    await serve.letGo(.workflowAuto)
    for _ in 0..<200 { await Task.yield() }
    #expect(serve.reqs(.workflowAuto).count == 2 && model.autoBusy)
    model.gesture(false)
    await until("done") { model.autoHash == nil }
    #expect(serve.reqs(.workflowAuto).count == 3)
    let commits = serve.reqs(.libraryCommit).suffix(2)
    #expect(commits.map { $0["origin"] } == [.string("edit"), .string("auto")])
    #expect(commits.first?["doc_json"]?.string?.contains("subject_lift") == true)
}

@Test @MainActor
func split_stays_off_while_retouching() async throws {
    let (app, model, _) = try await editing()
    model.toggleSplit()
    #expect(model.split && app.enabled("view.split"))
    model.toggleRetouching()
    #expect(!model.split && !app.enabled("view.split"))
    model.perform("view.split")
    #expect(!model.split)
    // The strip that takes the divider's drag, which the pan layer leaves free.
    #expect(SplitGeometry().grip(photo: CGRect(x: 10, y: 5, width: 100, height: 50)) == CGRect(x: 46, y: 5, width: 28, height: 50))
}

@Test @MainActor
func geometry_is_the_crop_tools_and_not_the_panels() async throws {
    let (_, model, _) = try await editing()
    func control(_ id: String) -> PanelControl {
        PanelControl(fields: [id], front: true, group: nil, id: id, kind: .switch(default: false), label: id, short: nil, track: nil)
    }
    let geometry = PanelSection(
        controls: ["geometry.flip_h", "geometry.straighten", "geometry.vertical"].map(control), id: "geometry", label: "Geometry")
    #expect(!SectionView.hasVisibleControls(geometry))
    #expect(model.controls(geometry, \.front).isEmpty)
    #expect(!SectionView.isHiddenInPanel(control("basic.contrast")))
    model.goTo("geometry.vertical")
    #expect(model.cropping && model.reveal == nil)
    model.goTo("geometry.crop")
    #expect(model.cropping)
}

// MARK: Draw a line and Guided

private func line(_ x0: Double, _ y0: Double, _ x1: Double, _ y1: Double) -> GuideLine {
    GuideLine(x0: x0, x1: x1, y0: y0, y1: y1)
}

/// An answer of `preview_level_lines`.
private func levelled(_ geometry: String, _ lines: [GuideLine], refused: String? = nil) throws -> String {
    let lines = String(decoding: try JSONEncoder().encode(lines), as: UTF8.self)
    let why = refused.map { "\"\($0)\"" } ?? "null"
    return #"{"doc":{"v":2,"ops":[{"geometry":\#(geometry)}]},"lines":\#(lines),"residual_deg":0,"refused":\#(why)}"#
}

@Test @MainActor
func draw_a_line_turns_the_photo_and_ends() async throws {
    let (_, model, serve) = try await editing()
    model.session = 1
    model.toggleCropping()
    model.cropDraft = half
    model.toggleLevel(.line)
    serve.answers[.previewLevelLines] = try levelled("{}", [line(0, 0, 1, 1)], refused: "Rotate it first.")
    model.drawLine(line(0, 0, 1, 1))
    await until("refused") { model.levelNote == "Rotate it first." }
    #expect(model.level.mode == .line && model.level.sent == nil && DocPath.op(model.doc, "geometry") == nil)

    serve.answers[.previewLevelLines] = try levelled(#"{"straighten":2.5}"#, [line(0.1, 0.5, 0.9, 0.5)])
    model.drawLine(line(0.1, 0.5, 0.9, 0.53))
    await until("turned") { model.level.mode == nil }
    let req = try #require(serve.reqs(.previewLevelLines).last)
    #expect(req["uncropped"] == .bool(true))
    #expect(model.geometryValue("geometry.straighten") == 2.5 && model.cropDraft == half, "the frame never moves")
    #expect(model.levelNote == nil && model.guides.isEmpty)
    model.perform("edit.undo")
    #expect(model.geometryValue("geometry.straighten") == 0 && model.cropDraft == half)

    // A Done that comes before the answer waits for it.
    model.toggleLevel(.line)
    model.drawLine(line(0.1, 0.5, 0.9, 0.53))
    model.confirmCrop()
    await until("closed") { !model.cropping }
    await model.flush()
    let saved = try doc(of: try #require(serve.reqs(.libraryCommit).last))
    #expect(DocPath.get(saved, "geometry.straighten")?.number == 2.5 && DocPath.get(saved, "geometry.crop") != nil)
}

@Test @MainActor
func guided_corrects_from_the_second_line_on() async throws {
    let (_, model, serve) = try await editing()
    model.session = 1
    let (a, b) = (line(0.2, 0.1, 0.25, 0.9), line(0.8, 0.1, 0.75, 0.9))
    let (upA, upB) = (line(0.2, 0.1, 0.2, 0.9), line(0.8, 0.1, 0.8, 0.9))
    model.toggleCropping()
    model.toggleLevel(.guided)
    model.drawLine(a)
    #expect(model.guides == [a] && model.crop.settled)
    serve.answers[.previewLevelLines] = try levelled(#"{"vertical":30}"#, [upA, upB])
    model.drawLine(b)
    await until("corrected") { model.geometryValue("geometry.vertical") == 30 }
    #expect(serve.reqs(.previewLevelLines).count == 1)
    #expect(model.guides == [upA, upB] && model.level.mode == .guided)

    // Undo takes back the correction with its line, then the first line; Redo brings both back.
    model.perform("edit.undo")
    #expect(model.guides == [a] && model.geometryValue("geometry.vertical") == 0)
    model.endLevel()
    model.perform("edit.undo")
    #expect(model.guides.isEmpty && model.level.mode == .guided && !model.canUndoCrop)
    model.perform("edit.redo")
    model.perform("edit.redo")
    #expect(model.guides == [upA, upB] && model.geometryValue("geometry.vertical") == 30)

    // One line left asks nothing, and the photo stays.
    model.removeGuide()
    #expect(model.guides == [upA] && model.geometryValue("geometry.vertical") == 30)
    // A refusal keeps the line and the photo; anything else that bends the photo ends the lines.
    serve.answers[.previewLevelLines] = try levelled("{}", [upA, b], refused: "Remove a line.")
    model.drawLine(b)
    await until("refused") { model.levelNote == "Remove a line." }
    #expect(model.guides == [upA, b] && model.geometryValue("geometry.vertical") == 30)
    model.setGeometry("geometry.vertical", to: 10, lo: -100, hi: 100, step: 1)
    #expect(model.guides.isEmpty && model.levelNote == nil)
}

@Test @MainActor
func esc_ends_the_lines_before_the_tool() async throws {
    let (_, model, serve) = try await editing()
    model.session = 1
    model.toggleCropping()
    model.toggleLevel(.line)
    serve.held = [.previewLevelLines]
    serve.answers[.previewLevelLines] = try levelled(#"{"straighten":2.5}"#, [line(0, 0.5, 1, 0.5)])
    model.drawLine(line(0, 0.5, 1, 0.55))
    model.perform(KeyRouter.cropCancel)
    #expect(model.cropping && model.level.mode == nil)
    await until("asked") { !serve.reqs(.previewLevelLines).isEmpty }
    await serve.letGo(.previewLevelLines)
    await until("answered") { model.crop.settled }
    #expect(DocPath.op(model.doc, "geometry") == nil, "the line was given up")

    // Cancel takes a correction back, and drops one on its way.
    model.toggleLevel(.line)
    model.drawLine(line(0, 0.5, 1, 0.55))
    await until("turned") { model.geometryValue("geometry.straighten") == 2.5 }
    serve.held = [.previewLevelLines]
    model.toggleLevel(.line)
    model.drawLine(line(0, 0.5, 1, 0.6))
    model.cancelCrop()
    await serve.letGo(.previewLevelLines)
    await model.flush()
    #expect(!model.cropping && DocPath.op(model.doc, "geometry") == nil && model.level.mode == nil)
}

@Test @MainActor
func the_parts_of_the_light_cover_it_all_once() {
    let ranges = CurveRow.parts.indices.map(CurveRow.range)
    #expect(ranges.first?[0] == 0 && ranges.last?[1] == 1)
    #expect(zip(ranges, ranges.dropFirst()).allSatisfy { $0[1] == $1[0] })
    for (i, part) in CurveRow.parts.enumerated() { #expect(CurveRow.part(at: part.x) == i) }
    #expect(CurveRow.part(at: 0) == 0 && CurveRow.part(at: 1) == 4)
}

// MARK: Ratings and flags

@Test @MainActor
func digits_rate_the_open_photo_in_edit() async throws {
    let (app, model, serve) = try await editing()
    app.items = [item("h"), item("b")]
    app.selection.all(app.items)
    #expect(app.enabled("photo.rate"))
    app.perform("photo.rate", key: "4")
    #expect(model.currentRating == 4)
    await app.saving?.value
    #expect(serve.reqs(.librarySetRating).map { $0["hash"] } == [.string("h")])
    #expect(app.toasts.isEmpty)
    // It is undone in Library; in Edit ⌘Z is the edit's.
    app.go(.library)
    app.perform("edit.undo")
    await app.saving?.value
    #expect(serve.reqs(.librarySetRating).last?["rating"] == .int(0))
    #expect(serve.asked([.libraryUndo]).isEmpty)
}

@Test @MainActor
func undo_puts_back_what_each_photo_had() async throws {
    let (app, _, serve) = try await editing()
    app.go(.library)
    app.items = [item("a", rating: 1), item("b", rating: 5), item("c", rating: 3)]
    app.rate(3, targets: app.items)
    await app.saving?.value
    // "c" had 3 already.
    #expect(app.marks.done.map { $0.map(\.item.itemId) } == [["/a", "/b"]])
    let toast = try #require(app.toasts.last)
    #expect(toast.text == "2 photos rated 3 stars." && toast.action != nil)

    func sent() -> [String] {
        serve.reqs(.librarySetRating).map { "\($0["hash"]?.string ?? "")\($0["rating"]?.number ?? -1)" }
    }
    app.perform("edit.undo")
    await app.saving?.value
    #expect(sent().suffix(2) == ["a1.0", "b5.0"])
    #expect(app.toasts.map(\.text) == ["Rating undone on 2 photos."] && !app.marks.canUndo && app.marks.canRedo)
    app.perform("edit.undo")
    await app.saving?.value
    #expect(sent().count == 5, "nothing is left to undo")
    app.perform("edit.redo")
    await app.saving?.value
    #expect(sent().suffix(2) == ["a3.0", "b3.0"] && app.marks.canUndo && !app.marks.canRedo)

    // Pressed right after a mark that is still being saved, it is that mark's undo.
    app.flag(.pick, targets: [item("a")])
    app.perform("edit.undo")
    await app.saving?.value
    #expect(serve.reqs(.librarySetFlag).map { $0["flag"] } == [.string("pick"), .string("none")])

    app.folder = 7
    #expect(!app.marks.canUndo && !app.marks.canRedo)
}

/// The toast's Undo is for its own change, so it goes when another one follows.
@Test @MainActor
func a_later_mark_takes_the_undo_toast_away() async throws {
    let (app, _, _) = try await editing()
    app.go(.library)
    app.rate(3, targets: [item("a"), item("b")])
    app.flag(.pick, targets: [item("c")])
    await app.saving?.value
    #expect(app.toasts.isEmpty && app.marks.done.count == 2)
}

@Test @MainActor
func a_mark_that_was_not_saved_cannot_be_undone() async throws {
    let (app, _, serve) = try await editing()
    app.go(.library)
    serve.refused = [.librarySetRating]
    app.rate(2, targets: [item("a"), item("b")])
    await app.saving?.value
    #expect(!app.marks.canUndo && app.toasts.map(\.kind) == [.error])
}

/// Undo puts back what the library had, not a mark that was shown and never saved.
@Test @MainActor
func undo_skips_a_mark_that_was_never_saved() async throws {
    let (app, _, serve) = try await editing()
    app.go(.library)
    app.items = [item("a")]
    serve.held = [.librarySetRating]
    app.rate(3, targets: [item("a")])
    app.rate(4, targets: [item("a", rating: 3)])
    await until("asked") { !serve.reqs(.librarySetRating).isEmpty }
    serve.refused = [.librarySetRating, .libraryGridQuery]
    await serve.letGo(.librarySetRating)
    serve.refused = [.libraryGridQuery]
    await app.saving?.value
    #expect(app.toasts.map(\.kind) == [.error] && app.toasts.allSatisfy { $0.action == nil }, "Retry would write over the 4")
    #expect(app.items.first?.rating == 4)
    app.undoMarks()
    await app.saving?.value
    #expect(serve.reqs(.librarySetRating).last?["rating"] == .int(0))
}

/// An undo that was not saved is still the next one, and a newer mark takes its Retry away.
@Test @MainActor
func a_failed_undo_can_be_done_again() async throws {
    let (app, _, serve) = try await editing()
    app.go(.library)
    app.items = [item("a")]
    serve.refused = [.libraryGridQuery]
    app.rate(2, targets: [item("a")])
    app.rate(4, targets: [item("a")])
    await app.saving?.value
    serve.refused = [.libraryGridQuery, .librarySetRating]
    app.undoMarks()
    await app.saving?.value
    #expect(app.marks.done.count == 2 && !app.marks.canRedo && app.items.first?.rating == 4)
    #expect(app.toasts.last?.action != nil)
    serve.refused = [.libraryGridQuery]
    app.undoMarks()
    await app.saving?.value
    #expect(serve.reqs(.librarySetRating).last?["rating"] == .int(2))
    #expect(app.marks.done.count == 1 && app.marks.canRedo)
    #expect(app.toasts.map(\.text) == ["Rating undone on 1 photo."])

    serve.refused = [.libraryGridQuery, .librarySetRating]
    app.rate(1, targets: [item("a"), item("b")])
    await app.saving?.value
    #expect(app.toasts.last?.action != nil)
    app.flag(.pick, targets: [item("a")])
    #expect(app.toasts.last?.action != nil, "a flag leaves the rating's Retry")
    app.rate(5, targets: [item("b")])
    #expect(app.toasts.allSatisfy { $0.action == nil })
    await app.saving?.value
}
