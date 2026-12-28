// SPDX-License-Identifier: GPL-3.0-or-later
// The Export view model on a FakeTransport: what was kept is read back, presets and the sample are the engine's, a photo is
// saved only once the engine says so, and a cancelled run ends.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private let plan =
    #"{"items":[{"action":"Write","edit_hash":"e1","hash":"h1","source_path":"/in/a.nef","target_path":"/out/a.jpg"}],"settings":{"dest":"/out"},"skipped":[]}"#

private func presets(
    _ current: String? = "Full size", from: String? = nil, own: String = "", quality: Int = 90, edge: String = #""Original""#,
    dest: String = "/out"
) -> String {
    func built(_ name: String, _ quality: Int, _ resize: String) -> String {
        #"{"name":"\#(name)","built_in":true,"format":"jpeg","quality":\#(quality),"resize":\#(resize),"metadata":null,"dest":null}"#
    }
    func quoted(_ name: String?) -> String { name.map { "\"\($0)\"" } ?? "null" }
    let list = [built("Full size", 90, #""Original""#), built("Messages", 80, #"{"LongEdge":2048}"#), own].filter { !$0.isEmpty }
    return
        #"{"presets":[\#(list.joined(separator: ","))],"current":\#(quoted(current)),"changed_from":\#(quoted(from)),"recent_dests":["/old"],"settings":{"dest":"\#(dest)","enlarge":"None","every_version":false,"format":"jpeg","jobs":2,"metadata":"all","name":"{name}","quality":\#(quality),"resize":\#(edge),"scope":"pending"}}"#
}

@MainActor
private func photo(_ hash: String) -> Item {
    Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: .hash(hash), kind: .raw, name: "\(hash).nef",
        offline: false, path: nil, rating: 0, versions: nil)
}

/// A loaded page with these files planned.
@MainActor
private func planned(
    _ files: [(hash: String, version: Int?)], _ app: AppModel, _ pipe: FakeTransport, _ client: ServeClient
) async throws -> ExportModel {
    app.items = Set(files.map(\.hash)).sorted().map(photo)
    let model = app.export
    async let loaded: Void = model.load()
    try await answer(pipe, client, .exportPresets, presets())
    await loaded
    let items = files.map {
        #"{"action":"Write","edit_hash":"e","hash":"\#($0.hash)","source_path":"/in/\#($0.hash).nef","target_path":"/out/x.jpg","version":\#($0.version.map(String.init) ?? "null")}"#
    }
    try await answer(
        pipe, client, .exportPlan, #"{"items":[\#(items.joined(separator: ","))],"settings":{"dest":"/out"},"skipped":[]}"#)
    await until("plan ready") { !model.checking }
    return model
}

private func news(_ steps: String, job: Int = 3) -> Data {
    Serve.event("job_progress", #"{"current":null,"done":1,"files":[\#(steps)],"job":\#(job),"kind":"\#(JobKind.exportRun.rawValue)","total":3}"#)
}

@MainActor
@Test
func a_photo_is_saved_only_once_the_engine_says_so() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = try await planned([("h1", nil), ("h1", 0), ("h2", nil)], app, pipe, client)
    model.start()
    let run = try #require(await pipe.nextSent())
    func progress(_ data: Data) throws {
        guard case .jobProgress(let p) = try JSONDecoder().decode(ServeEvent.self, from: data) else { return }
        model.progress(p)
    }
    // Before the reply that names the job, and for the version in slot 0, not for the open one.
    try progress(news(#"{"hash":"h1","path":"/in/h1.nef","state":"written","version":0}"#))
    #expect(model.tray.outcomes == [.waiting, .saved, .waiting])
    try progress(news(#"{"hash":"h1","path":"/in/h1.nef","state":"failed","reason":"E_DOC_PARSE"}"#))
    #expect(model.tray.outcomes == [.failed("E_DOC_PARSE"), .saved, .waiting])

    await client.receive(Serve.ok(run.id, "3"))
    // The report says h1 failed and was written; that undoes nothing.
    await client.receive(
        Serve.event(
            "job_done",
            #"{"kind":"\#(JobKind.exportRun.rawValue)","job":3,"result":{"kind":"\#(JobKind.exportRun.rawValue)","value":{"cancelled":true,"failed":[["h1","E_DOC_PARSE"]],"stopped":null,"written":["h1"]}}}"#
        ))
    await until("run ended") { if case .done = model.run { true } else { false } }
    #expect(model.tray.outcomes == [.failed("E_DOC_PARSE"), .saved, .waiting])
    // News that was still on its way counts too, but not for the next run.
    try progress(news(#"{"hash":"h2","path":"/in/h2.nef","state":"unchanged"}"#))
    #expect(model.tray.saved == 2)
    model.exportMissing()
    try progress(news(#"{"hash":"h1","path":"/in/h1.nef","state":"written"}"#))
    #expect(model.tray.outcomes == [.waiting, .saved, .saved])
}

@MainActor
@Test
func a_preset_is_used_changed_and_kept_by_the_engine() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = try await planned([("h1", nil)], app, pipe, client)
    model.name = "typed"
    model.use(model.presets[1])
    model.metadata = .noGps
    model.commit("metadata")
    let used = try await answer(
        pipe, client, .exportPresetUse, presets("Messages", quality: 80, edge: #"{"LongEdge":2048}"#))
    #expect(used["name"] == .string("Messages"))
    // What was changed and typed meanwhile is kept, on the preset's choices. The plan is read beside it.
    var kept: JSON?
    while kept == nil {
        let sent = try #require(await pipe.nextSent())
        if sent.cmd == Command.settingsSet.rawValue { kept = sent.req["value"] }
        await client.receive(sent.cmd == Command.settingsSet.rawValue ? Serve.ok(sent.id, "null") : Serve.err(sent.id, "E_INTERNAL"))
    }
    #expect(kept?["quality"] == .int(80) && kept?["metadata"] == .string("no_gps") && kept?["name"] == .string("typed"))
    #expect(model.presetName == "Messages")

    model.presetDraft = "messages"
    async let keeping: Void = model.keepPreset()
    while true {
        let sent = try #require(await pipe.nextSent())
        if sent.cmd == Command.exportPresetSave.rawValue {
            await client.receive(Serve.err(sent.id, "E_EXPORT_SETTING", "preset: there is already one called 'Messages'."))
            break
        }
        await client.receive(Serve.err(sent.id, "E_INTERNAL"))
    }
    await keeping
    #expect(model.errors["preset"] == "There is already one called 'Messages'." && model.tries["preset"] == 1)
    #expect(model.presetDraft == "messages" && !model.checking)
}

@MainActor
@Test
func one_sample_at_a_time_and_the_newest_wins() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = try await planned([("h1", nil), ("h2", nil)], app, pipe, client)
    let first = try #require(model.sampleAsk)
    func other(_ quality: Int) -> ExportModel.SampleAsk {
        ExportModel.SampleAsk(
            key: first.key, all: first.all,
            settings: ExportSettings(
                dest: nil, enlarge: nil, everyVersion: nil, format: .jpeg, jobs: nil, metadata: nil, name: nil, quality: quality,
                resize: nil, scope: nil), edit: nil)
    }
    let made = { (bytes: Int) in
        #"{"files":2,"picture":{"path":"/none.jpg","width":3,"height":2,"bytes":\#(bytes),"estimated_bytes":\#(bytes * 2)},"problem":null}"#
    }
    model.measure(first)
    #expect(model.sampleWords(first) == "Measuring…")
    let sent = try #require(await pipe.nextSent())
    let count = pipe.sentCount
    model.measure(other(50))
    model.measure(other(70))
    #expect(pipe.sentCount == count)
    await client.receive(Serve.ok(sent.id, made(9_000_000)))
    let next = try await answer(pipe, client, .exportSample, made(2_400_000))
    #expect(next["settings"]?["quality"] == .int(70))
    await until("measured") { model.sample != nil }
    #expect(model.sampleWords(other(70)) == "2.4 MB for this photo, about 4.8 MB for all 2")
    #expect(model.sampleWords(first) == "Measuring…" && model.sampleWords(nil) == " ")

    model.measure(first)
    try await answer(pipe, client, .exportSample, #"{"files":2,"picture":null,"problem":"E_EXPORT_OFFLINE"}"#)
    await until("said why") { model.sampleWords(first) != "Measuring…" }
    #expect(model.sampleWords(first) == "This photo cannot be exported: the original is not on disk; reconnect it.")
}

@MainActor
@Test
func the_saved_export_destination_is_loaded() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.export

    async let loaded: Void = model.load()
    try await answer(pipe, client, .exportPresets, presets(dest: "/Volumes/Out"))
    await loaded
    #expect(model.dest == "/Volumes/Out" && model.presetName == "Full size" && !model.changed)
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
    try await answer(pipe, client, .exportPresets, presets())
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
    guard case .done(let report) = model.run else { Issue.record("run did not end done"); return }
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
    try await answer(pipe, client, .exportPresets, presets())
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
