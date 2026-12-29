// SPDX-License-Identifier: GPL-3.0-or-later
// The version menu: its words and keys, and that a version command never races the edit it leaves.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

@Test
func version_words_and_places() throws {
    #expect(VersionTabs.shown("Version 1") == "Original")
    #expect(VersionTabs.shown("B&W") == "B&W")
    #expect([nil, 0, 1, 2, 5].map(VersionTabs.badge) == [nil, nil, nil, 2, 5])
    // ⌃2 is the second tab, whatever its slot: slots have gaps after a delete.
    #expect(VersionTabs.slot("version.open_2", in: [1, 4, 6]) == 4)
    #expect(VersionTabs.slot("version.open_4", in: [1, 4, 6]) == nil)
    #expect(VersionTabs.slot("edit.undo", in: [1]) == nil)
    let rows = try KeyRouter(repoFile("app/src/keys.json")).rows
    for (i, action) in VersionTabs.actions.enumerated() {
        #expect(rows.first { $0.action == action }?.keys == ["Ctrl+\(i + 1)"])
    }
    #expect(KeyMenuItem.symbols("Ctrl+1") == "⌃1")
}

private let two = #"{"open":4,"versions":[{"name":"Version 1","slot":1},{"name":"B&W","slot":4}]}"#

private func state(_ contrast: Int) -> String {
    #"{"document":{"Current":{"v":2,"ops":[{"basic":{"contrast":\#(contrast)}}]}},"flag":"none","hash":"h","look_source":"none","offline":false,"paths":[],"rating":0,"reason":null,"rev_edit":1,"rev_flag":0,"rev_rating":0}"#
}

/// Kept to the end of the run, as in `RetouchTests`: an Edit model does not own its app, and its timers ask for it.
@MainActor private var apps: [AppModel] = []

/// The open photo "h" with two versions, the first open.
@MainActor
private func versioned(_ app: AppModel) {
    apps.append(app)
    app.edit.current = Item(
        capturedAt: nil, edited: true, exportState: .changed, flag: .none, key: .hash("h"), kind: .raw, name: "a.arw",
        offline: false, path: nil, rating: 0, versions: 2)
    app.edit.hash = "h"
    app.edit.versions = PhotoVersions(
        photoVersionsOpen: 1, versions: [PhotoVersion(name: "Version 1", slot: 1), PhotoVersion(name: "B&W", slot: 4)])
}

/// Plays serve until `last` is answered; returns the commands in the order they came. A nil answer is an error.
@MainActor
private func play(
    _ pipe: FakeTransport, _ client: ServeClient, until last: Command, _ answers: [Command: String?]
) async -> [(cmd: String, req: JSON)] {
    var seen: [(cmd: String, req: JSON)] = []
    while let sent = await pipe.nextSent() {
        seen.append((sent.cmd, sent.req))
        let known = answers.first { $0.key.rawValue == sent.cmd }
        if let known, known.value == nil {
            await client.receive(Serve.err(sent.id, "E_LIBRARY_BUSY", "Busy."))
        } else {
            await client.receive(Serve.ok(sent.id, known?.value ?? "null"))
        }
        if sent.cmd == last.rawValue { break }
    }
    return seen
}

/// A slider to edit with, for models without a panel (three test files use it).
let subjectLight = PanelControl(
    fields: ["normalize.subject_lift"], front: true, group: nil, id: "normalize.subject_lift",
    kind: .slider(default: 0, hi: 1.5, lo: -1, step: 0.05), label: "Subject light", short: nil, track: nil)

@Test @MainActor
func version_switch_saves_the_waiting_edit_first_then_shows_the_other() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    versioned(app)
    let model = app.edit
    model.enter(subjectLight, 0.5)
    model.perform("version.open_2")
    #expect(model.disabled != nil, "no edit is taken while the switch is on its way")

    let seen = await play(
        pipe, client, until: .libraryVersionSwitch,
        [
            .libraryCommit: "true", .libraryHistoryRows: "[]",
            .libraryVersionSwitch: #"{"list":\#(two),"state":\#(state(30))}"#,
        ])
    let commit = try #require(seen.firstIndex { $0.cmd == Command.libraryCommit.rawValue })
    #expect(commit < seen.count - 1)
    #expect(seen.filter { $0.cmd == Command.libraryCommit.rawValue }.count == 1)
    #expect(seen.last?.req["slot"] == .int(4), "the slot, not the place")
    await until("switched") { model.disabled == nil }
    #expect(model.openVersion?.name == "B&W")
    #expect(DocPath.get(model.doc, "basic.contrast")?.number == 30)
    #expect(DocPath.get(model.doc, "normalize.subject_lift") == nil)
}

@Test @MainActor
func version_switch_stops_when_the_waiting_edit_cannot_be_saved() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    versioned(app)
    let model = app.edit
    model.enter(subjectLight, 0.5)
    model.openVersion(4)
    let doc = model.doc
    // The save is tried twice; then the version stays.
    for _ in 0..<2 {
        _ = await play(pipe, client, until: .libraryCommit, [.libraryCommit: nil as String?])
    }
    await until("given up") { model.disabled == nil }
    #expect(model.openVersion?.slot == 1 && model.doc == doc)
    #expect(app.toasts.last?.kind == .error)
}

@Test @MainActor
func versions_are_off_under_a_tool_and_in_a_batch() throws {
    let app = AppModel()
    versioned(app)
    #expect(!app.edit.versionsOff)
    app.edit.toggleRetouching()
    #expect(app.edit.versionsOff)
    app.edit.confirmRetouch()
    app.batchRunning = true
    #expect(app.edit.versionsOff)
}

@Test @MainActor
func a_new_version_says_so_and_an_unchanged_name_asks_nothing() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    versioned(app)
    let model = app.edit
    model.addVersion()
    _ = await play(
        pipe, client, until: .libraryVersionAdd,
        [.libraryVersionAdd: #"{"list":\#(two),"state":\#(state(0))}"#, .libraryHistoryRows: "[]"])
    await until("added") { app.toasts.last?.kind == .success && model.disabled == nil }
    #expect(model.renamingVersion == nil)
    model.beginRename(try #require(model.openVersion))
    #expect(model.versionDraft == "B&W")
    model.endRename(save: true)
    #expect(model.renamingVersion == nil)
    model.rename(1, to: "Original")  // what slot 1 is already shown as
    model.beginRename(try #require(model.versions?.versions.first))
    #expect(model.versionDraft == "Original")
    model.endRename(save: true)
    model.beginRename(try #require(model.openVersion))
    model.versionDraft = "Mono"
    model.endRename(save: true)
    let seen = await play(
        pipe, client, until: .libraryVersionRename,
        [.libraryVersionRename: #"{"list":\#(two),"state":null}"#, .libraryHistoryRows: "[]", .presetShelfQuery: nil as String?])
    #expect(seen.filter { $0.cmd == Command.libraryVersionRename.rawValue }.count == 1)
    #expect(seen.last?.req["name"] == .string("Mono"))
}

@Test @MainActor
func an_undo_that_opens_another_version_closes_the_tool_without_writing() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    versioned(app)
    let model = app.edit
    model.toggleRetouching()
    model.undo()
    let seen = await play(
        pipe, client, until: .libraryHistoryRows,
        [
            .libraryUndo: "true", .libraryState: state(30), .libraryVersions: two, .libraryHistoryRows: "[]",
        ])
    #expect(model.openVersion?.slot == 4 && !model.retouching)
    #expect(DocPath.get(model.doc, "basic.contrast")?.number == 30)
    let doc = model.doc
    model.cancelRetouch()
    #expect(model.doc == doc)
    #expect(!seen.contains { $0.cmd == Command.libraryCommit.rawValue })
}

/// Copy commits by itself; the switch waits for that and for what the copy reads.
@Test @MainActor
func version_switch_waits_for_a_copy_and_a_second_add_is_dropped() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    versioned(app)
    let model = app.edit
    model.enter(subjectLight, 0.5)
    model.copyEdits()
    model.addVersion()
    model.addVersion()
    let answers: [Command: String?] = [
        .libraryCommit: "true", .libraryHistoryRows: "[]", .libraryState: state(10),
        .libraryVersionAdd: #"{"list":\#(two),"state":\#(state(30))}"#,
    ]
    var seen = await play(pipe, client, until: .libraryVersionAdd, answers).map(\.cmd)
    let commit = try #require(seen.firstIndex(of: Command.libraryCommit.rawValue))
    let read = try #require(seen.firstIndex(of: Command.libraryState.rawValue))
    #expect(commit < read && read < seen.count - 1)
    await until("added") { model.openVersion?.slot == 4 && model.disabled == nil }
    model.openVersion(1)
    seen = await play(pipe, client, until: .libraryVersionSwitch, answers).map(\.cmd)
    #expect(!seen.contains(Command.libraryVersionAdd.rawValue))
}

@Test @MainActor
func export_counts_photos_once_whatever_their_versions() throws {
    let json =
        #"{"items":[{"action":"Write","edit_hash":"e","hash":"a","source_path":"/in/a.nef","target_path":"/out/a.jpg"}],"settings":{"dest":"/out"},"skipped":[[{"Hash":"a"},"E_PRESET_MISSING"],[{"Hash":"a"},"E_PRESET_MISSING"]]}"#
    let plan = try JSONDecoder().decode(ExportPlan.self, from: Data(json.utf8))
    #expect(ExportModel.unchanged(plan, of: 3) == 2)
    #expect(ExportModel.counted(2, files: true) == "2 files" && ExportModel.counted(1, files: false) == "1 photo")
}

/// The request went out while the photo was unedited; an edited version was opened before the answer.
@Test @MainActor
func a_thumbnail_asked_before_a_switch_is_asked_again() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    apps.append(app)
    func row(edited: Bool) -> Item {
        Item(
            capturedAt: nil, edited: edited, exportState: .changed, flag: .none, key: .hash("h"), kind: .raw, name: "a.arw",
            offline: false, path: nil, rating: 0, versions: 2)
    }
    app.items = [row(edited: false)]
    let asked = Task { await app.thumbnail(row(edited: false)) }
    let first = try #require(await pipe.nextSent())
    app.items = [row(edited: true)]
    await client.receive(Serve.ok(first.id, #""/none/base.jpg""#))
    let second = try #require(await pipe.nextSent())
    #expect(second.cmd == Command.libraryThumbnail.rawValue && first.req["kind"] != second.req["kind"])
    await client.receive(Serve.ok(second.id, #""/none/edited.jpg""#))
    await asked.value
}
