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
    defer { withExtendedLifetime(ring) {} }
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
    defer { withExtendedLifetime(ring) {} }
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
    defer { withExtendedLifetime(ring) {} }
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

@MainActor
@Test
func the_backup_destination_comes_back_from_the_saved_value() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.card

    async let read: Void = model.readBackupPlan()
    let get = try await answer(pipe, client, .localGet, #"{"kind":"remote","value":"b2:Photos"}"#)
    guard case .object(let o) = get else { Issue.record("local_get request is not an object"); return }
    #expect(o["key"] == .string("backup_dest"))
    let sent = try #require(await pipe.nextSent())
    #expect(sent.cmd == Command.cardBackupPlan.rawValue)
    await client.receive(Serve.err(sent.id, "E_INTERNAL", "no plan in this test"))
    await read
    #expect(model.dest == .remote)
    #expect(model.remote == "b2:Photos")
}

private let savedRun = #"{"src":"/Volumes/CARD","trips":[{"name":"Lisbon","folder":7}],"finished":["import","cull"]}"#

@MainActor
@Test
func the_card_run_comes_back_when_its_trip_is_still_in_the_library() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.card

    async let loaded: Void = model.loadRun()
    try await answer(pipe, client, .localGet, savedRun)
    try await answer(pipe, client, .libraryTrips, #"[{"dir":"/lib/Lisbon","folder":7,"name":"Lisbon"}]"#)
    await loaded
    #expect(model.shoots == ["Lisbon"])
    #expect(model.step == .backup)
    #expect(model.restored)
}

@MainActor
@Test
func the_card_run_is_dropped_when_its_trip_left_the_library() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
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
