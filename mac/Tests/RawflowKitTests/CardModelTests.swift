// SPDX-License-Identifier: GPL-3.0-or-later
// The Card view model, driven through a ServeClient on a FakeTransport: the test plays serve, one request at a time.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

/// An app model whose client is on a fake transport; `ring` must stay alive as long as the client does.
@MainActor
func fakeApp() async throws -> (app: AppModel, pipe: FakeTransport, client: ServeClient, ring: RingFile) {
    let ring = try RingFile()
    let pipe = FakeTransport()
    let client = try await readyClient(pipe, ring: ring)
    let app = AppModel()
    app.attach(client)
    return (app, pipe, client, ring)
}

/// The next request, checked to be `cmd`, answered with `json`; returns its `req`.
@discardableResult
func answer(_ pipe: FakeTransport, _ client: ServeClient, _ cmd: Command, _ json: String) async throws -> JSON {
    let sent = try #require(await pipe.nextSent())
    #expect(sent.cmd == cmd.rawValue)
    await client.receive(Serve.ok(sent.id, json))
    return sent.req
}

/// Waits (by yielding, never sleeping) until `done`; fails the test if it never comes.
@MainActor
func until(_ what: String, _ done: () -> Bool) async {
    for _ in 0..<10_000 where !done() { await Task.yield() }
    #expect(done(), "\(what)")
}

private func freePlan(_ id: String) -> String {
    #"{"bytes":10,"files":[{"card_path":"/c/a.nef","size":10}],"only_copy":[],"plan_id":"\#(id)","remotes":[],"shoot":"Lisbon","skipped":[]}"#
}

private func freeDone(job: Int, deleted: String, refused: String) -> Data {
    Serve.event(
        "job_done",
        #"{"kind":"card_free","job":\#(job),"result":{"kind":"card_free","value":{"bytes":10,"cancelled":false,"deleted":\#(deleted),"errors":[],"refused":\#(refused)}}}"#
    )
}

@MainActor
@Test
func free_card_applies_only_by_the_confirmed_plan_id() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card

    async let opened: Void = model.openConfirm()
    try await answer(pipe, client, .cardFreePlan, freePlan("plan-7"))
    await opened
    let plan = try #require(model.confirm)
    #expect(plan.planId == "plan-7")

    async let freed: Void = model.free(plan)
    let apply = try #require(await pipe.nextSent())
    #expect(apply.cmd == Command.cardFreeApply.rawValue)
    guard case .object(let o) = apply.req else { Issue.record("apply request is not an object"); return }
    #expect(o["plan_id"] == .string("plan-7") && o.count == 1)
    await client.receive(Serve.ok(apply.id, "5"))
    await client.receive(freeDone(job: 5, deleted: #"["/c/a.nef"]"#, refused: "[]"))
    await freed
    #expect(model.finished.contains(.free))
}

@MainActor
@Test
func free_card_apply_sends_nothing_without_a_confirmed_plan() async throws {
    let (app, pipe, _, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card
    let plan = CardFreePlan(
        bytes: 1, files: [], freed: nil, onlyCopy: [], planId: "never-confirmed", remotes: [], shoot: "Lisbon", skipped: [])
    await model.free(plan)
    #expect(model.confirm == nil && pipe.sentCount == 0)
}

@MainActor
@Test
func a_refused_free_result_is_shown_not_treated_as_success() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card

    async let opened: Void = model.openConfirm()
    try await answer(pipe, client, .cardFreePlan, freePlan("plan-8"))
    await opened
    let plan = try #require(model.confirm)

    async let freed: Void = model.free(plan)
    let apply = try #require(await pipe.nextSent())
    await client.receive(Serve.ok(apply.id, "6"))
    await client.receive(
        freeDone(job: 6, deleted: #"["/c/a.nef"]"#, refused: #"[{"card_path":"/c/b.nef","why":"not backed up"}]"#))
    await freed
    #expect(model.freeRun.value?.refused.count == 1)
    #expect(!model.finished.contains(.free))
    #expect(pipe.sentCount == 2)  // plan and apply; no `card_run` clear, as after a success
}

/// A trip's status as the core sends it.
private func tripStatus(exports: Int, trip: String = #""Lisbon""#) -> String {
    let card = trip == "null" ? "null" : #"{"freeable":0,"freeable_bytes":0,"freed":false,"on_card":3,"present":true}"#
    return #"{"also":null,"also_without_backup":null,"backup":{"edits":{"files":1,"saved":0},"exports":{"files":\#(exports),"saved":0},"last_run":null,"raw_dests":[],"raws":{"files":3,"saved":0},"videos":{"files":0,"saved":0}},"card":\#(card),"changed":0,"culled":true,"edited":3,"exported":\#(exports),"exports_dirs":[],"folder":7,"name":"Lisbon","never_exported":\#(3 - exports),"next":"back_up","next_without_backup":"done","photos":3,"rejects":0,"trip":\#(trip)}"#
}

private let lisbon = TripStatusReq(folder: 7, trip: nil)

@MainActor
@Test
func a_backup_starts_with_the_last_places_chosen() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.backUp
    model.open(lisbon)
    async let status: Void = app.flow.read(lisbon)
    try await answer(pipe, client, .libraryTripStatus, tripStatus(exports: 3))
    await status
    #expect(model.req == nil)  // no place yet

    async let read: Void = model.readPlan()
    let raws = try await answer(pipe, client, .localGet, #"{"kind":"local","value":"/Volumes/SSD/backup"}"#)
    #expect(raws["key"] == .string("backup_dest"))
    let exports = try await answer(pipe, client, .localGet, #"{"kind":"remote","value":"b2:Photos"}"#)
    #expect(exports["key"] == .string("backup_dest_exports"))
    let sent = try #require(await pipe.nextSent())
    #expect(sent.cmd == Command.cardBackupPlan.rawValue)
    #expect(sent.req["shoots"] == .array([.string("Lisbon")]))
    #expect(sent.req["parts"] == .object(["raws": .bool(true), "edits": .bool(true), "exports": .bool(true)]))
    await client.receive(Serve.err(sent.id, "E_INTERNAL", "no plan in this test"))
    await read
    #expect(model.dest(.raws) == .local(value: "/Volumes/SSD/backup"))
    #expect(model.req?.exportsDest == .remote(value: "b2:Photos"))

    model.withExports = false
    #expect(model.req?.parts?.exports == false && model.req?.exportsDest == nil)
}

@MainActor
@Test
func an_added_folder_backs_up_its_exports_only() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.backUp
    model.open(lisbon)
    async let status: Void = app.flow.read(lisbon)
    try await answer(pipe, client, .libraryTripStatus, tripStatus(exports: 2, trip: "null"))
    await status
    model.choose(.local(value: "/b"), for: .exports)
    let kept = try await answer(pipe, client, .localSet, "null")
    #expect(kept["key"] == .string("backup_dest_exports"))
    #expect(kept["value"] == .object(["kind": .string("local"), "value": .string("/b")]))
    await until("saved") { !model.saving }
    #expect(model.req?.folder == 7 && model.req?.shoots == nil)
    #expect(model.req?.parts == BackupParts(edits: false, exports: true, raws: false))
}

@MainActor
@Test
func a_status_is_not_fresh_after_a_change_and_is_never_asked_for_no_trip() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    await app.flow.read(TripStatusReq(folder: nil, trip: nil))
    #expect(pipe.sentCount == 0)

    async let read: Void = app.flow.read(lisbon)
    try await answer(pipe, client, .libraryTripStatus, tripStatus(exports: 0))
    await read
    #expect(app.flow.fresh(lisbon) != nil)
    app.flow.changed()
    #expect(app.flow.fresh(lisbon) == nil && app.flow.status(lisbon) != nil)

    // A failed read keeps the last answer: a running backup is drawn from it.
    async let failed: Void = app.flow.read(lisbon)
    let sent = try #require(await pipe.nextSent())
    await client.receive(Serve.err(sent.id, "E_INTERNAL", "busy"))
    await failed
    #expect(app.flow.fresh(lisbon) == nil && app.flow.status(lisbon) != nil && app.flow.errors[lisbon] == "busy")
}

@MainActor
@Test
func card_takes_any_trip_and_forgets_the_last_ones_results() async throws {
    let (app, _, _, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card
    #expect(model.choose(TripFolder(folder: 7, name: "Lisbon")))
    model.freeRun = .done(FreeResult(bytes: 1, cancelled: false, deleted: ["/c/a.nef"], errors: [], refused: []))
    #expect(model.choose(TripFolder(folder: 7, name: "Lisbon")) && !model.freeRun.idle)
    model.freeRejects = true
    model.restored = true
    #expect(model.choose(TripFolder(folder: 8, name: "Rome")))
    #expect(model.shoots == ["Rome"] && model.freeRun.idle && !model.freeRejects && !model.restored)
    model.cullRun = .running(3)
    #expect(!model.choose(TripFolder(folder: 7, name: "Lisbon")) && model.shoots == ["Rome"])
}

@MainActor
@Test
func a_free_plan_that_comes_after_a_trip_change_is_dropped() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card
    #expect(model.choose(TripFolder(folder: 7, name: "Lisbon")))
    async let opened: Void = model.openConfirm()
    let sent = try #require(await pipe.nextSent())
    #expect(model.choose(TripFolder(folder: 8, name: "Rome")))
    await client.receive(Serve.ok(sent.id, freePlan("plan-9")))
    await opened
    #expect(model.confirm == nil && model.freePlan.none && !model.opening)
}

@MainActor
@Test
func the_saved_run_keeps_a_trips_steps_with_that_trip() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card
    async let loaded: Void = model.loadRun()
    try await answer(
        pipe, client, .localGet,
        #"{"src":"/c","trips":[{"name":"Lisbon","folder":7},{"name":"Rome","folder":8}],"finished":["import"]}"#)
    try await answer(
        pipe, client, .libraryTrips,
        #"[{"dir":"/lib/Lisbon","folder":7,"name":"Lisbon"},{"dir":"/lib/Rome","folder":8,"name":"Rome"}]"#)
    await loaded
    #expect(model.choose(TripFolder(folder: 8, name: "Rome")))
    model.finish(.cull)
    let saved = try await answer(pipe, client, .localSet, "null")
    // A relaunch opens the first trip, with these steps done.
    #expect(saved["value"]?["finished"] == .array([.string("import"), .string("cull")]))
    guard case .array(let trips)? = saved["value"]?["trips"] else { Issue.record("no trips"); return }
    #expect(trips.map { $0["name"] } == [.string("Rome"), .string("Lisbon")])
}

@MainActor
@Test
func a_backup_that_fails_out_of_sight_is_told_and_kept() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.backUp
    model.open(lisbon)
    async let status: Void = app.flow.read(lisbon)
    try await answer(pipe, client, .libraryTripStatus, tripStatus(exports: 3))
    await status
    model.choose(.local(value: "/b"), for: .raws)
    try await answer(pipe, client, .localSet, "null")
    await until("saved") { !model.saving }

    async let ended: Void = model.start()
    // The exports went with the RAW files: their place is kept too. The two requests come in either order.
    var seen: [String] = []
    for _ in 0..<2 {
        let sent = try #require(await pipe.nextSent())
        seen.append(sent.cmd)
        if sent.cmd == Command.localSet.rawValue {
            #expect(sent.req["key"] == .string("backup_dest_exports"))
            await client.receive(Serve.ok(sent.id, "null"))
        } else {
            await client.receive(Serve.err(sent.id, "E_INTERNAL", "The drive is full."))
        }
    }
    await ended
    await until("saved") { !model.saving }
    #expect(Set(seen) == [Command.localSet.rawValue, Command.cardBackupApply.rawValue])
    #expect(app.toasts.last?.kind == .error && app.toasts.last?.action != nil)
    model.withExports = false
    model.open(lisbon)
    #expect(model.run.error == "The drive is full." && !model.withExports)
}

private let savedRun = #"{"src":"/Volumes/CARD","trips":[{"name":"Lisbon","folder":7}],"finished":["import","cull"]}"#

@MainActor
@Test
func the_card_run_comes_back_when_its_trip_is_still_in_the_library() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card

    async let loaded: Void = model.loadRun()
    try await answer(pipe, client, .localGet, savedRun)
    try await answer(pipe, client, .libraryTrips, #"[{"dir":"/lib/Lisbon","folder":7,"name":"Lisbon"}]"#)
    await loaded
    #expect(model.shoots == ["Lisbon"])
    #expect(model.step == .free)
    #expect(model.restored)
}

@MainActor
@Test
func the_card_run_is_dropped_when_its_trip_left_the_library() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime((app, ring)) {} }
    let model = app.card

    async let loaded: Void = model.loadRun()
    try await answer(pipe, client, .localGet, savedRun)
    try await answer(pipe, client, .libraryTrips, #"[{"dir":"/lib/Rome","folder":8,"name":"Rome"}]"#)
    await loaded
    #expect(model.shoots.isEmpty)
    #expect(model.step == .import)
    #expect(!model.restored)

    let clear = try #require(await pipe.nextSent())
    #expect(clear.cmd == Command.localSet.rawValue)
    guard case .object(let o) = clear.req else { Issue.record("local_set request is not an object"); return }
    #expect(o["key"] == .string("card_run") && o["value"] == JSON.null)
    await client.receive(Serve.ok(clear.id, "null"))
}

@MainActor
@Test
func a_card_opened_without_a_copy_joins_the_library_and_imports_nothing() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    app.card.src = "/Volumes/EOS"
    app.card.openFromCard()
    #expect(app.view == .library)
    // Library reads other things as it opens; the card's own call is the folder.
    var sent = try #require(await pipe.nextSent())
    while sent.cmd != Command.libraryAddFolder.rawValue {
        #expect(sent.cmd != Command.cardImportTrips.rawValue)
        await client.receive(Serve.ok(sent.id, "null"))
        sent = try #require(await pipe.nextSent())
    }
    guard case .object(let o) = sent.req else { Issue.record("not an object"); return }
    #expect(o["path"] == .string("/Volumes/EOS"))
}

@MainActor
@Test
func the_chosen_import_folder_is_kept() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    app.card.setRoot("/Volumes/SSD/Photos")
    #expect(app.card.root == "/Volumes/SSD/Photos")
    let set = try await answer(pipe, client, .localSet, "null")
    guard case .object(let o) = set else { Issue.record("not an object"); return }
    #expect(o["key"] == .string("import_root"))
    #expect(o["value"] == .string("/Volumes/SSD/Photos"))
}

/// The import's news reaches the film the page draws, also when Import was pressed before the photos were listed.
@MainActor
@Test
func the_film_is_the_cards_photos_and_follows_the_steps() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.card
    let trip = #""already":0,"bytes":2,"end":"2026-12-09","joins":null,"name":"Lisbon","photos":2,"start":"2026-12-09","videos":0"#
    let serve = Player(pipe, client)
    serve.answers = [
        .cardTripsPlan: #"{"already":0,"default_root":"/p","left_out":{},"src":"/c","trips":[{\#(trip)}]}"#,
        .cardTripsRows: #"{"problem":null,"rows":[{\#(trip),"include":true}],"selected":[],"tags":["new_trip"]}"#,
        .cardPhotos: #"[{"already":false,"bytes":1,"day":"2026-12-09","name":"A.NEF","path":"/c/A.NEF"},{"already":true,"bytes":1,"day":"2026-12-09","name":"B.NEF","path":"/c/B.NEF"}]"#,
    ]
    serve.held = [.cardPhotos]
    let read = Task { await model.read("/c") }
    await until("asked") { serve.reqs(.cardPhotos).count == 1 }
    let film = try #require(model.film)
    #expect(model.importPlan.value != nil && film.reading)
    film.reel.apply([FileStep(hash: nil, path: "/c/A.NEF", reason: nil, state: .checked, version: nil)])
    await serve.letGo(.cardPhotos)
    await read.value
    #expect(film.reel.frames.map(\.state) == [.checked, .waiting] && !film.reading && model.film === film)
}
