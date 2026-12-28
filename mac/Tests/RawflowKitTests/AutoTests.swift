// SPDX-License-Identifier: GPL-3.0-or-later
// Auto's list and badge, quick edit's calls, and "Which do you prefer?" (S15 §3.4, §4, L3).
import AppKit
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private func state(_ ops: String) -> String {
    #"{"document":{"Current":{"v":2,"ops":\#(ops)}},"flag":"none","hash":"h","look_source":"none","offline":false,"paths":[],"rating":0,"reason":null,"rev_edit":1,"rev_flag":0,"rev_rating":0}"#
}
private func fix(_ ops: String, wrote: Bool = true) -> String {
    #"{"doc":{"v":2,"ops":\#(ops)},"wrote":\#(wrote),"parts":["#
        + #"{"id":"light","section":"light","state":"\#(wrote ? "changed" : "nothing")","words":"Light +0.4"},"#
        + #"{"id":"noise","section":"detail","state":"nothing","words":"Noise: nothing to do"}]}"#
}
private let auto = #"[{"basic":{"exposure_ev":0.4,"contrast":5}}]"#
private let back = #"[{"basic":{"contrast":5}}]"#

@Test @MainActor
func auto_list_follows_undo_and_ends_with_a_hand_edit() async throws {
    let (_, model, serve) = try await editing()
    serve.answers.merge([.editAuto: fix(auto), .editAutoTakeBack: #"{"v":2,"ops":\#(back)}"#, .libraryUndo: "true", .libraryRedo: "true"]) { $1 }
    model.perform("edit.auto")
    await until("done") { model.autoShown != nil && model.autoEditing == nil }
    #expect(serve.reqs(.editAuto).map { $0["scope"] } == [.string("all")])
    #expect(DocPath.get(model.doc, "basic.exposure_ev")?.number == 0.4)

    // Again: nothing more to do, and the first press can still be taken back.
    serve.answers[.editAuto] = fix(auto, wrote: false)
    model.autoFix(.all)
    await until("again") { model.autoShown?.again == true && model.autoEditing == nil }
    let light = try #require(model.autoShown?.parts.first)
    #expect(light.state == .changed)
    model.autoTakeBack(light)
    await until("taken back") { model.autoShown?.back == [.light] && model.autoEditing == nil }
    #expect(DocPath.get(model.doc, "basic.exposure_ev") == nil)

    func step(_ ops: String, _ go: () -> Void) async {
        serve.answers[.libraryState] = state(ops)
        let before = model.docVersion
        go()
        await until("stepped") { model.docVersion > before && model.wholeEdits == 0 }
    }
    await step(auto, model.undo)
    #expect(model.autoShown?.back == [])
    await step("[]", model.undo)
    #expect(model.autoShown == nil)
    await step(auto, model.redo)
    #expect(model.autoShown?.back == [] && model.autoShown?.clicked == false)

    model.putPath("basic.contrast", .number(9))
    #expect(model.autoList == nil)
}

@Test @MainActor
func suggest_a_look_has_its_own_command() async throws {
    let (app, model, serve) = try await editing()
    serve.answers[.workflowAuto] = #"{"doc":{"v":2,"ops":[]},"expect_cursor":null,"reason":"Sunny"}"#
    #expect(app.enabled(EditModel.suggestLook))
    model.perform(EditModel.suggestLook)
    await until("suggested") { model.autoReason == "Sunny" && model.autoHash == nil }
    #expect(serve.reqs(.editAuto).isEmpty && model.autoShown == nil)
}

@Test @MainActor
func auto_badge_says_which_values_and_goes_with_an_error() async throws {
    let (_, model, serve) = try await editing()
    serve.answers[.editAutoReplaces] = #"{"photos":1,"values":[{"section":"light","path":"basic.exposure_ev","label":"Exposure"}]}"#
    model.handSoon()
    await untilSlowly("badge") { model.autoHand.count == 5 }
    #expect(AutoWords.warning(model.autoHand[.light]) == "You set Exposure by hand. Auto will replace it. Undo brings it back.")
    serve.refused = [.editAutoReplaces]
    model.handSoon()
    await untilSlowly("no badge") { model.autoHand.isEmpty }

    func hand(_ labels: [String], photos: Int) -> AutoReplaces {
        AutoReplaces(photos: photos, values: labels.map { HandValue(label: $0, path: $0, section: "light") })
    }
    #expect(AutoWords.warning(hand(["Exposure", "Whites", "Blacks"], photos: 1))
        == "You set Exposure, Whites and Blacks by hand. Auto will replace them. Undo brings them back.")
    #expect(AutoWords.warning(hand(["Exposure"], photos: 3), photos: 12)
        == "3 of 12 photos have values set by hand. Auto will replace them. Undo brings them back.")
    #expect(AutoWords.warning(hand([], photos: 0)) == nil && AutoWords.warning(nil) == nil)
}

/// `until`, for what waits on a timer.
@MainActor private func untilSlowly(_ what: String, _ done: () -> Bool) async {
    for _ in 0..<300 where !done() { try? await Task.sleep(for: .milliseconds(10)) }
    #expect(done(), "\(what)")
}

@Test @MainActor
func quick_edit_sends_one_call_at_a_time_and_one_step() async throws {
    let (app, model, serve) = try await editing()
    model.panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    app.go(.library)
    let quick = app.quick
    quick.use([.hash("a"), .hash("b"), .hash("c")])
    let one = #"{"cancelled":false,"changed":[["a",4],["b",7]],"skipped":[[{"Hash":"c"},"E_DOC_NEWER"]],"unchanged":[]}"#
    let two = #"{"cancelled":false,"changed":[["a",5],["b",8]],"skipped":[],"unchanged":[]}"#
    serve.answers[.editQuickBatch] = one
    serve.held = [.editQuickBatch]
    quick.hold(.exposure, true)
    quick.set(.exposure, 0.1)
    await until("sent") { serve.reqs(.editQuickBatch).count == 1 }
    quick.set(.exposure, 0.3)
    quick.set(.exposure, 0.52)
    quick.hold(.exposure, false)
    for _ in 0..<200 { await Task.yield() }
    #expect(serve.reqs(.editQuickBatch).count == 1 && quick.value(.exposure) == 0)
    await serve.letGo(.editQuickBatch)
    serve.answers[.editQuickBatch] = two
    await until("ended") { app.batch != nil }
    let reqs = serve.reqs(.editQuickBatch)
    #expect(reqs.count == 2)
    #expect(reqs[0]["replaces"] == .array([]) && reqs[0]["edit"]?["add"] == .bool(true))
    #expect(reqs[1]["replaces"] == .array([.array([.string("a"), .int(4)]), .array([.string("b"), .int(7)])]))
    #expect(reqs[1]["edit"]?["exposure_ev"]?.number == 0.5)
    #expect(try reqs[1]["targets"] == JSON(encoding: [ItemKey.hash("a"), .hash("b")]), "the skipped photo stays out")
    #expect(quick.value(.exposure) == 0 && app.batch?.report?.changed.count == 2 && app.batch?.report?.skipped.count == 1)
    #expect(app.batch?.text == "Exposure +0.50 on 2 photos. 1 skipped")
    // An angle belongs to one photo.
    quick.set(.straighten, 2)
    #expect(quick.value(.straighten) == 0)

    serve.answers[.libraryUndoBatch] = two
    app.undoBatch()
    await until("undone") { app.batch?.undone == true && app.batch?.report == nil }
    #expect(try serve.reqs(.libraryUndoBatch).first?["done"] == JSON(encoding: [[Changed.string("a"), .integer(5)], [.string("b"), .integer(8)]]))
}

/// Several photos in Library's quick edit, whose calls change photo "a".
@MainActor private func quickOnTwo() async throws -> (quick: QuickEditModel, serve: Player) {
    let (app, model, serve) = try await editing()
    model.panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    app.go(.library)
    app.quick.use([.hash("a"), .hash("b")])
    serve.answers[.editQuickBatch] = #"{"cancelled":false,"changed":[["a",4]],"skipped":[],"unchanged":[]}"#
    return (app.quick, serve)
}

@Test @MainActor
func a_pause_in_a_pointer_drag_does_not_end_it() async throws {
    let (quick, serve) = try await quickOnTwo()
    quick.hold(.exposure, true)
    quick.set(.exposure, 0.5)
    try await Task.sleep(for: .milliseconds(750))
    quick.set(.exposure, 0.6)
    quick.hold(.exposure, false)
    await quick.settle()
    let reqs = serve.reqs(.editQuickBatch)
    #expect(reqs.count == 2 && reqs.last?["replaces"] == .array([.array([.string("a"), .int(4)])]))
    #expect(quick.returns == 1)
}

@Test @MainActor
func a_second_change_by_starts_at_0_while_the_first_is_saved() async throws {
    let (quick, serve) = try await quickOnTwo()
    serve.held = [.editQuickBatch]
    quick.hold(.exposure, true)
    quick.set(.exposure, 0.5)
    quick.hold(.exposure, false)
    await until("sent") { serve.reqs(.editQuickBatch).count == 1 }
    quick.set(.exposure, quick.value(.exposure) + 0.1)  // as a key press does
    await serve.letGo(.editQuickBatch)
    await quick.settle()
    #expect(serve.reqs(.editQuickBatch).map { $0["edit"]?["exposure_ev"]?.number } == [0.5, 0.1])
}

@Test @MainActor
func quick_edit_shows_and_sets_the_values_of_one_photo() async throws {
    let (app, model, serve) = try await editing()
    model.panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    serve.answers[.libraryState] = state(auto)
    serve.answers[.editFineTune] = String(decoding: try repoFile("mac/Tests/Fixtures/fine_tune.json"), as: UTF8.self)
    serve.answers[.editQuickBatch] = #"{"cancelled":false,"changed":[["h",4]],"skipped":[],"unchanged":[]}"#
    let quick = app.quick
    quick.use([.hash("h")])
    quick.set(.contrast, 7)
    #expect(serve.reqs(.editQuickBatch).isEmpty, "not before its values are read")
    await until("read") { quick.ready }
    quick.set(.contrast, 7)
    quick.letGo()
    await quick.settle()
    #expect(serve.reqs(.editQuickBatch).first?["edit"]?["add"] == .bool(false))
    #expect(app.batch?.text == "Contrast 7 on 1 photo.")
}

@Test @MainActor
func prefer_saves_the_last_choice_once() async throws {
    let (app, model, serve) = try await editing()
    func side(_ temp: Int) -> String { #"{"label":"\#(temp)","doc":{"v":2,"ops":[{"basic":{"temp":\#(temp)}}]}}"# }
    let pair = #"{"step":0,"total":5,"a":\#(side(-12)),"b":\#(side(12))}"#
    model.startPrefer()
    await until("nothing to compare") { model.prefer == nil && app.toasts.count == 1 }
    #expect(model.offer == false && serve.reqs(.libraryCommit).isEmpty)

    serve.held = [.editPreferPair]
    model.startPrefer()
    await until("asked") { serve.reqs(.editPreferPair).count == 2 }
    let questions = try #require(model.prefer)
    await serve.letGo(.editPreferPair)
    await until("answered") { !questions.busy }
    // The pictures come through the frame ring; the choice does not need them.
    #expect(model.prefer == nil, "null is the end")

    serve.answers[.editPreferPair] = pair
    model.startPrefer()
    await until("no picture without a session") { model.prefer?.failure != nil && model.prefer?.busy == false }
    let open = try #require(model.prefer)
    let picture = NSImage()
    open.shown = .init(pair: try JSONDecoder().decode(PreferPair.self, from: Data(pair.utf8)), a: picture, b: picture)
    open.choose(.b)
    #expect(open.picked == nil, "not while the next pictures are missing")
    serve.answers[.editPreferPair] = "null"
    let next = PreferModel(model: model, hash: "h", start: model.doc)
    model.prefer = next
    next.shown = open.shown
    next.choose(.b)
    await until("the end") { model.prefer == nil }
    next.finish()
    await model.flush()
    #expect(serve.reqs(.libraryCommit).count == 1 && serve.reqs(.libraryCommit)[0]["origin"] == .string("edit"))
    #expect(DocPath.get(model.doc, "basic.temp")?.number == 12)
}
