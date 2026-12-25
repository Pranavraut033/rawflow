// SPDX-License-Identifier: GPL-3.0-or-later
// The Export view model on a FakeTransport: what was kept is read back, and a cancelled run ends.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private let plan =
    #"{"items":[{"action":"Write","edit_hash":"e1","hash":"h1","source_path":"/in/a.nef","target_path":"/out/a.jpg"}],"settings":{"dest":"/out"},"skipped":[]}"#

@MainActor
@Test
func the_saved_export_destination_is_loaded() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.export

    async let loaded: Void = model.load()
    try await answer(pipe, client, .settingsGet, "{}")
    let get = try await answer(pipe, client, .localGet, #""/Volumes/Out""#)
    guard case .object(let o) = get else { Issue.record("local_get request is not an object"); return }
    #expect(o["key"] == .string("export_dest"))
    await loaded
    #expect(model.dest == "/Volumes/Out")
}

@MainActor
@Test
func a_cancelled_export_run_ends_not_running() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    app.items = [
        Item(
            capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: .hash("h1"), kind: .raw,
            name: "a.nef", offline: false, path: nil, rating: 0, versions: nil)
    ]
    let model = app.export

    async let loaded: Void = model.load()
    try await answer(pipe, client, .settingsGet, "{}")
    try await answer(pipe, client, .localGet, #""/out""#)
    await loaded
    try await answer(pipe, client, .exportPlan, plan)
    await until("plan ready") { if case .ready = model.plan { true } else { false } }

    model.start()
    let run = try #require(await pipe.nextSent())
    #expect(run.cmd == Command.exportRun.rawValue)
    await client.receive(Serve.ok(run.id, "3"))
    await client.receive(
        Serve.event(
            "job_done",
            #"{"kind":"\#(JobKind.exportRun.rawValue)","job":3,"result":{"kind":"\#(JobKind.exportRun.rawValue)","value":{"cancelled":true,"failed":[],"stopped":null,"written":[]}}}"#
        ))
    await until("run ended") { if case .running = model.run { false } else { true } }
    guard case .done(let report, _) = model.run else { Issue.record("run did not end done"); return }
    #expect(report.cancelled)
    await until("job id cleared") { model.jobId == nil }
}

@MainActor
@Test
func a_finished_export_goes_to_the_album() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    app.items = [
        Item(
            capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: .hash("h1"), kind: .raw,
            name: "a.nef", offline: false, path: nil, rating: 0, versions: nil)
    ]
    async let places: Void = app.cloud.load()
    try await answer(pipe, client, .localGet, #""gp""#)
    try await answer(
        pipe, client, .cloudPlaces,
        #"{"accounts":[{"backup":null,"label":"Google Photos","name":"gp","provider":"google_photos"}],"error":null,"icloud":null}"#)
    await places
    #expect(app.cloud.album == "gp")

    let model = app.export
    async let loaded: Void = model.load()
    try await answer(pipe, client, .settingsGet, "{}")
    try await answer(pipe, client, .localGet, #""/out""#)
    await loaded
    try await answer(pipe, client, .exportPlan, plan)
    await until("plan ready") { if case .ready = model.plan { true } else { false } }
    model.album = "Rome"
    model.start()
    let run = try #require(await pipe.nextSent())
    await client.receive(Serve.ok(run.id, "3"))
    await client.receive(
        Serve.event(
            "job_done",
            #"{"kind":"\#(JobKind.exportRun.rawValue)","job":3,"result":{"kind":"\#(JobKind.exportRun.rawValue)","value":{"cancelled":false,"failed":[],"stopped":null,"written":["h1"]}}}"#
        ))
    let sent = try await answer(pipe, client, .cloudAlbum, "4")
    #expect(
        sent
            == .object([
                "account": .string("gp"), "album": .string("Rome"), "folder": .string("/out"), "photos": .array([.string("h1")]),
            ]))
}
