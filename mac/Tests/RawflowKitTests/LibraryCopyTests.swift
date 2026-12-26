// SPDX-License-Identifier: GPL-3.0-or-later
// S04-A80: Settings › Library copies: its words, and going back to a copy on a FakeTransport.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private let daily = LibraryCopy(
    bytes: 1_200_000, date: "2026-12-03", edits: 1, id: "library-2026-12-03", kind: .daily, photos: 120, problem: nil)
private let kept = LibraryCopy(
    bytes: 1, date: "2026-12-04T14:05:09", edits: 0, id: "library-2026-12-04-140509-before-restore", kind: .beforeRestore,
    photos: 1, problem: nil)

@Test
func s04_a80_words() {
    #expect(CopyWords.title(daily) == "03 Dec 2026")
    #expect(CopyWords.title(kept) == "04 Dec 2026 at 14:05, before a restore")
    #expect(CopyWords.holds(daily) == "120 photos, 1 edited · 1.2 MB")
    #expect(CopyWords.last([kept, daily]) == "Last copy: 04 Dec 2026 at 14:05, before a restore")
    #expect(CopyWords.last([]).hasPrefix("No copies yet."))
    #expect(CopyWords.question(kept) == "Go back to the library of 04 Dec 2026 at 14:05?")
    let text = CopyWords.sentence(CopyPlan(copy: daily, editsNow: 40, photosNow: 130))
    #expect(text.contains("were then (120 photos, 1 edited)") && text.contains("as it is now (130 photos, 40 edited)"))
    #expect(text.hasSuffix("Your photo files are not touched."))
    #expect(!CopyWords.sentence(CopyPlan(copy: daily, editsNow: nil, photosNow: nil)).contains("now ("))
    #expect(CopyWords.restored(daily, damaged: "/d/x.db").hasSuffix("The damaged one is kept as /d/x.db."))
}

/// Photo "h" open with an edit not saved yet, and a serve whose library opens again. The ends of its jobs are there
/// already: 1 the restore, 2 the migration, 3 the day's copy.
@MainActor
private func beforeRestore(migrated: Int = 0, damaged: String = "null") async throws -> (app: AppModel, model: EditModel, serve: Player) {
    let (app, model, serve) = try await editing()
    serve.answers.merge([
        .settingsGet: "{}", .libraryMigrateV1: "2", .libraryCopyDaily: "3", .libraryCopyRestore: "1",
        .editPanel: String(decoding: try repoFile("mac/Tests/Fixtures/panel.json"), as: UTF8.self),
        .editPanelState: #"{"sections":[]}"#, .previewBackend: #"{"cpu":{"reason":"test"}}"#,
    ]) { $1 }
    let client = try #require(app.client)
    let copy = #"{"bytes":1,"date":"2026-12-03","edits":1,"id":"library-2026-12-03","kind":"daily","photos":1,"problem":null}"#
    for (job, kind, value) in [
        (1, Command.libraryCopyRestore.rawValue, #"{"copy":\#(copy),"kept":"k","damaged":\#(damaged)}"#),
        (2, "migrate", #"{"photos":\#(migrated),"shoots":0,"skipped":[],"unreadable":[]}"#), (3, Command.libraryCopyDaily.rawValue, "null"),
    ] {
        await client.receive(
            Serve.event("job_done", #"{"kind":"\#(kind)","job":\#(job),"result":{"kind":"\#(kind)","value":\#(value)}}"#))
    }
    app.go(.settings)
    let open = try #require(model.current)
    app.items = [open]
    app.folder = 3
    app.selection.selectOne(open.itemId, in: app.items)
    app.marks.add([MarkChange(item: open, old: .rating(0), new: .rating(3))])
    app.copied = .object(["v": .int(2)])
    app.say(.success, "2 photos kept.", action: KitAction("Undo") {})
    serve.held = [.libraryCommit]
    model.enter(EditModel.subjectLightControl, 0.5)
    return (app, model, serve)
}

@Test @MainActor
func s04_a80_a_restore_saves_the_edit_then_reads_everything_again() async throws {
    let (app, model, serve) = try await beforeRestore()
    let restore = Task { await app.restoreLibrary(daily) }
    await until("the edit is being saved") { serve.reqs(.libraryCommit).count == 1 }
    #expect(app.phase == .loading("Restoring your library…") && serve.reqs(.libraryCopyRestore).isEmpty)
    await serve.letGo(.libraryCommit)
    await restore.value
    #expect(serve.reqs(.libraryCopyRestore).map { $0["id"] } == [.string(daily.id)])
    #expect(app.phase == .ready && app.view == .settings)
    #expect(app.edit !== model && app.edit.current == nil && app.edit.hash == nil)
    #expect(app.items.isEmpty && app.folder == nil && app.selection.keys.isEmpty)
    #expect(!app.marks.canUndo && app.copied == nil)
    #expect(app.toasts.map(\.text) == ["Your library is back to 03 Dec 2026."])
    await until("the day's copy is asked for") { !serve.reqs(.libraryCopyDaily).isEmpty }
    // The old library's edit is never saved into this one.
    model.commitNow()
    #expect(serve.reqs(.libraryCommit).count == 1)
}

@Test @MainActor
func s04_a80_a_refused_restore_changes_nothing() async throws {
    for refused in [Command.libraryCopyRestore, .libraryCommit] {
        let (app, model, serve) = try await beforeRestore()
        serve.refused = [refused]
        serve.held = []
        await app.restoreLibrary(daily)
        #expect(app.phase == .ready && app.edit === model && model.hash == "h" && app.folder == 3)
        #expect(app.toasts.last?.kind == .error)
        #expect(serve.reqs(.libraryCopyRestore).count == (refused == .libraryCommit ? 0 : 1))
        #expect(serve.reqs(.libraryMigrateV1).isEmpty)
    }
}

/// The photos of a card imported after the copy come in again: what the restore did is said all the same.
@Test @MainActor
func s04_a80_a_restore_is_said_also_when_edits_of_rawflow_1_come_in() async throws {
    let (app, _, serve) = try await beforeRestore(migrated: 300, damaged: #""/d/x.db""#)
    serve.held = []
    await app.restoreLibrary(daily)
    guard case .migrated = app.phase else { return #expect(Bool(false), "\(app.phase)") }
    #expect(app.toasts.map(\.text) == ["Your library is back to 03 Dec 2026. The damaged one is kept as /d/x.db."])
}

/// Auto still looks for a photo's look, also one that was left since: its edit is of the library before the restore.
@Test @MainActor
func s04_a80_a_restore_waits_for_auto() async throws {
    let (app, model, serve) = try await beforeRestore()
    serve.held = []
    await model.flush()
    let before = serve.reqs(.libraryCommit).count
    serve.answers[.workflowAuto] = #"{"doc":{"v":2,"ops":[]},"expect_cursor":null,"reason":"Sunny"}"#
    serve.held = [.workflowAuto]
    model.auto()
    await until("asked") { serve.reqs(.workflowAuto).count == 1 }
    model.autoHash = nil  // as after the next photo's Auto
    let restore = Task { await app.restoreLibrary(daily) }
    await until("restoring") { app.phase != .ready }
    try await Task.sleep(for: .milliseconds(50))
    #expect(serve.reqs(.libraryCopyRestore).isEmpty)
    await serve.letGo(.workflowAuto)
    await restore.value
    #expect(serve.reqs(.libraryCommit).count == before + 1)
    #expect(serve.asked([.libraryCommit, .libraryCopyRestore]).last == Command.libraryCopyRestore.rawValue)
    #expect(app.phase == .ready)
}

/// The day's copy fails: the library is open all the same, and the reason is said. Asked once a day.
@Test @MainActor
func s04_a80_a_failed_copy_is_said_and_stops_nothing() async throws {
    let (app, _, serve) = try await beforeRestore()
    serve.refused = [.libraryCopyDaily]
    serve.held = []
    let client = try #require(app.client)
    await app.openUp(client)
    #expect(app.phase == .ready)
    await until("said") { app.toasts.last?.text == "no" }
    #expect(app.toasts.last?.kind == .warning)
    app.copyLibrary()
    for _ in 0..<200 { await Task.yield() }
    #expect(serve.reqs(.libraryCopyDaily).count == 1)
}
