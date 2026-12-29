// SPDX-License-Identifier: GPL-3.0-or-later
// The History list (S15 §3.7, competitor-study.md §3.5): one request, going to a step, its name, its preview, and the
// photo a paste came from.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

/// Kept to the end of the run, as in `RetouchTests`.
@MainActor private var kept: [Any] = []

private func row(_ seq: Int, name: String? = nil, steps: [Int] = [], title: String = "Blacks") -> String {
    let folded = steps.map { #"{"created_at":"2026-12-28T10:00:00","new":"+2","old":"+1","seq":\#($0)}"# }
    return #"{"blocked":null,"created_at":"2026-12-28T10:00:00","detail":null,"is_current":false,"is_later":false,"kept":false,"name":\#(name.map { "\"\($0)\"" } ?? "null"),"new":"+2","old":"0","section":"light","seq":\#(seq),"steps":[\#(folded.joined(separator: ","))],"title":"\#(title)"}"#
}

private func current(_ row: String) -> String { row.replacingOccurrences(of: #""is_current":false"#, with: #""is_current":true"#) }

private let state =
    #"{"document":{"Current":{"v":2,"ops":[{"basic":{"contrast":30}}]}},"flag":"none","hash":"h","look_source":"none","offline":false,"paths":[],"rating":0,"reason":null,"rev_edit":1,"rev_flag":0,"rev_rating":0}"#

@Test
func step_times_are_short() {
    let zone = TimeZone(secondsFromGMT: 3600)!
    let now = try! Date("2026-12-28T23:30:00Z", strategy: .iso8601)  // 00:30 on the 29th there
    func short(_ iso: String) -> String { BackupWords.short(iso, now: now, zone: zone) }
    #expect(short("2026-12-28T23:05:00") == "00:05")
    #expect(short("2026-12-28T22:59:59") == "28 Dec")
    #expect(short("2025-12-30T12:00:00") == "30 Dec 2025")
    #expect(short("later") == "later")
}

@Test @MainActor
func stops_are_the_rows_and_open_folds_and_none_twice() throws {
    let app = AppModel()
    kept.append(app)
    let model = app.edit
    model.current = Item(
        capturedAt: nil, edited: true, exportState: .changed, flag: .none, key: .hash("h"), kind: .raw, name: "a",
        offline: false, path: nil, rating: 0, versions: nil)
    model.hash = "h"
    model.panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    model.panelTab = .history
    model.history = try JSONDecoder().decode(
        [HistoryRow].self, from: Data("[\(row(7, name: "Warm", steps: [7, 6, 5])),\(row(4))]".utf8))
    #expect(model.panelStops == [
        PanelStops(id: "history.named", controls: ["5"]), PanelStops(id: "history", controls: ["5", "4"]),
    ])
    model.openSteps = [5]
    #expect(model.panelStops.last == PanelStops(id: "history", controls: ["5", "step.7", "step.6", "step.5", "4"]))
    // Named just now: it goes to the top once its field closes.
    model.naming = StepNaming(seq: 7, section: "history", first: "Warm", text: "Warm", fresh: true)
    #expect(model.namedSteps.isEmpty)
    model.endNaming(save: false)
    #expect(model.namedSteps.map(\.seq) == [7])
}

@Test @MainActor
func a_click_goes_to_the_step_and_reads_the_list_once() async throws {
    let (_, model, serve) = try await editing()
    serve.answers.merge([.libraryHistoryGo: "true", .libraryState: state, .libraryHistoryRows: "[\(row(3))]"]) { $1 }
    model.hovering = .step(3)
    model.go(to: 3)
    await until("read again") { model.history?.count == 1 }
    #expect(serve.reqs(.libraryHistoryGo).map { $0["seq"] } == [.int(3)])
    #expect(serve.reqs(.libraryHistoryRows).count == 1)
    #expect(serve.asked([.libraryRestore, .editOriginLabel]).isEmpty)
    #expect(DocPath.get(model.doc, "basic.contrast")?.number == 30)
    #expect(model.hovering == nil, "the preview ends once the photo shows the step")
}

@Test @MainActor
func a_step_that_is_gone_is_said_and_the_list_read_again() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    kept += [app, ring]
    app.edit.current = Item(
        capturedAt: nil, edited: true, exportState: .changed, flag: .none, key: .hash("h"), kind: .raw, name: "a",
        offline: false, path: nil, rating: 0, versions: nil)
    app.edit.hash = "h"
    app.edit.go(to: 9)
    let go = try #require(await pipe.nextSent())
    #expect(go.cmd == Command.libraryHistoryGo.rawValue)
    await client.receive(Serve.err(go.id, "E_HISTORY_UNKNOWN", "Gone."))
    try await answer(pipe, client, .libraryHistoryRows, "[\(row(2))]")
    await until("read again") { app.edit.history?.map(\.seq) == [2] }
    #expect(app.edit.banner == "Gone.")
}

@Test @MainActor
func an_older_list_never_replaces_a_newer_one() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    kept += [app, ring]
    app.edit.hash = "h"
    let first = Task { await app.edit.loadHistory() }
    let older = try #require(await pipe.nextSent())
    let second = Task { await app.edit.loadHistory() }
    let newer = try #require(await pipe.nextSent())
    await client.receive(Serve.ok(newer.id, "[\(row(2)),\(row(1))]"))
    await second.value
    await client.receive(Serve.ok(older.id, "[\(row(1))]"))
    await first.value
    #expect(app.edit.history?.count == 2)
}

@Test @MainActor
func the_bookmark_names_at_once_then_takes_what_is_typed() async throws {
    let (app, model, serve) = try await editing()
    model.panelTab = .history
    serve.answers[.libraryHistoryRows] = "[\(row(3, name: "Blacks"))]"
    model.beginNaming(3, name: nil, title: "Blacks", in: "history")
    #expect(model.naming == nil, "the field opens once the name is stored")
    await until("the field opens") { model.naming?.text == "Blacks" }
    model.endNaming(save: false)  // Esc keeps the first name
    model.beginNaming(3, name: "Blacks", title: "Blacks", in: "history")
    model.naming?.text = "  "
    model.endNaming(save: true)  // nothing typed keeps it too
    model.beginNaming(3, name: "Blacks", title: "Blacks", in: "history")
    model.naming?.text = " Deep "
    model.endNaming(save: true)
    model.removeName(3, "Deep")
    await until("removed") { app.toasts.last?.action != nil }
    app.toasts.last?.action?.run()
    await until("four names sent") { serve.reqs(.libraryHistoryName).count == 4 }
    let names = serve.reqs(.libraryHistoryName).map { $0["name"]?.string }
    #expect(names == ["Blacks", "Deep", nil, "Deep"])
}

@Test @MainActor
func a_refused_name_comes_back_to_the_field() async throws {
    let (app, model, serve) = try await editing()
    model.panelTab = .history
    serve.refused = [.libraryHistoryName]
    model.beginNaming(3, name: "Blacks", title: "Blacks", in: "history")
    model.naming?.text = "Too long"
    model.endNaming(save: true)
    await until("open again") { model.naming?.text == "Too long" }
    #expect(app.toasts.last?.kind == .error)
}

@Test @MainActor
func a_preview_left_before_its_step_was_read_draws_nothing() async throws {
    let (_, model, serve) = try await editing()
    model.session = 1
    serve.held = [.libraryHistoryDoc]
    serve.answers[.libraryHistoryDoc] = #"{"v":2,"ops":[]}"#
    model.hover(.step(3))
    await until("asked") { serve.reqs(.libraryHistoryDoc).count == 1 }
    model.hover(nil)
    await serve.letGo(.libraryHistoryDoc)
    for _ in 0..<200 { await Task.yield() }
    #expect(serve.reqs(.previewHover).isEmpty)
    model.hover(.step(3))
    await until("drawn") { serve.reqs(.previewHover).count == 1 }
    #expect(serve.reqs(.previewHover).first?["preset_id"]?.string == nil)
    model.hover(nil)
    model.toggleRetouching()
    model.hover(.step(3))
    for _ in 0..<200 { await Task.yield() }
    #expect(serve.reqs(.libraryHistoryDoc).count == 2, "no preview while a tool is open")
}

@Test @MainActor
func a_copied_step_is_pasted_with_the_photo_it_came_from() async throws {
    let (app, model, serve) = try await editing()
    serve.answers[.libraryHistoryDoc] = #"{"v":2,"ops":[{"basic":{"contrast":12}}]}"#
    model.copyEdits(step: 3)
    await app.copying?.value
    #expect(app.copied.flatMap { DocPath.get($0, "basic.contrast")?.number } == 12 && app.copiedFrom == "h")
    app.pasteMode = .paste
    app.pasteInto([.light])
    await until("pasted") { serve.reqs(.workflowPasteBatch).count == 1 }
    #expect(serve.reqs(.workflowPasteBatch).first?["source"] == .string("h"))
}

@Test @MainActor
func a_paste_goes_to_the_photo_open_when_it_was_asked() async throws {
    let (app, model, serve) = try await editing()
    app.copied = .object(["v": .int(2)])
    serve.held = [.settingsGet]
    app.pasteNow()
    await until("asked") { serve.reqs(.settingsGet).count == 1 }
    model.current = Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: .hash("next"), kind: .raw, name: "next",
        offline: false, path: nil, rating: 0, versions: nil)
    model.hash = "next"
    await serve.letGo(.settingsGet)
    await until("pasted") { serve.reqs(.workflowPasteBatch).count == 1 }
    #expect(try serve.reqs(.workflowPasteBatch).first?["targets"] == JSON(encoding: [ItemKey.hash("h")]))
}

@Test @MainActor
func a_preview_asked_after_the_click_is_not_shown() async throws {
    let (_, model, serve) = try await editing()
    model.session = 1
    serve.answers.merge([.libraryHistoryGo: "true", .libraryState: state, .libraryHistoryRows: "[\(current(row(3)))]"]) { $1 }
    serve.held = [.libraryHistoryGo]
    model.go(to: 3)
    model.hover(.step(3))  // the pointer had rested long enough just after the click
    #expect(model.hovering == nil)
    await until("sent") { serve.reqs(.libraryHistoryGo).count == 1 }
    await serve.letGo(.libraryHistoryGo)
    await until("read again") { model.history?.first?.isCurrent == true && model.wholeEdits == 0 }
    model.hover(.step(3))
    #expect(model.hovering == nil && serve.reqs(.libraryHistoryDoc).isEmpty)
}
