// SPDX-License-Identifier: GPL-3.0-or-later
// S10-A74: Settings › Extras on a FakeTransport: a download, its cancel, its failure, and what follows it in Edit.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private func info(_ state: String) -> String {
    #"{"id":"subject","name":"Finding people","purpose":"p","bytes":175997641,"license":"Apache-2.0","source":"https://x/","state":"\#(state)"}"#
}

private func done(_ job: Int, _ state: String) -> Data {
    Serve.event("job_done", #"{"kind":"\#(JobKind.modelFetch.rawValue)","job":\#(job),"result":{"kind":"\#(JobKind.modelFetch.rawValue)","value":\#(info(state))}}"#)
}

/// Photo "h" open in session 7 without the people model, and its model listed.
@MainActor
private func listed() async throws -> (app: AppModel, client: ServeClient, serve: Player, model: ModelInfo) {
    let (app, edit, serve) = try await editing()
    edit.session = 7
    serve.answers.merge([
        .modelsStatus: "[\(info("not_installed"))]", .modelFetch: "5", .jobCancel: "true",
        .subjectModelAvailable: "true", .previewOpen: "8",
    ]) { $1 }
    await app.extras.load()
    return (app, try #require(app.client), serve, try #require(app.extras.models?.first))
}

@Test @MainActor
func s10_a74_a_download_makes_subject_light_work_at_once() async throws {
    let (app, client, serve, model) = try await listed()
    #expect(serve.reqs(.modelFetch).isEmpty, "nothing downloads without a click")
    let run = Task { await app.extras.download(model) }
    await until("started") { app.extras.run.job == 5 }
    #expect(serve.reqs(.modelFetch).map { $0["id"] } == [.string("subject")])
    await app.extras.download(model)
    #expect(serve.reqs(.modelFetch).count == 1, "one at a time")
    await client.receive(done(5, "installed"))
    await run.value
    #expect(app.extras.models?.first?.state == .installed && app.extras.run.idle)
    // The row shows, and the photo is drawn in a new session: the old one keeps "no people".
    #expect(app.edit.subjectModelAvailable && app.edit.session == 8)
    #expect(serve.reqs(.previewClose).map { $0["session"] } == [.int(7)])
    #expect(app.toasts.last?.text == "Finding people is ready to use.")
}

@Test @MainActor
func s10_a74_cancel_counts_also_before_the_job_has_its_id() async throws {
    let (app, client, serve, model) = try await listed()
    serve.held = [.modelFetch]
    let run = Task { await app.extras.download(model) }
    await until("asked") { serve.reqs(.modelFetch).count == 1 }
    app.extras.stop()
    #expect(app.extras.stopping && serve.reqs(.jobCancel).isEmpty)
    await serve.letGo(.modelFetch)
    await until("cancelled") { serve.reqs(.jobCancel).map { $0["job"] } == [.int(5)] }
    await client.receive(done(5, "not_installed"))
    await run.value
    #expect(app.extras.run.idle && app.extras.models?.first?.state == .notInstalled)
    #expect(app.toasts.isEmpty && app.edit.session == 7)
}

@Test @MainActor
func s10_a74_a_failure_shows_the_cores_words_and_is_said_away_from_settings() async throws {
    let (app, client, _, model) = try await listed()
    let run = Task { await app.extras.download(model) }
    await until("started") { app.extras.run.job == 5 }
    await client.receive(
        Serve.event("job_failed", #"{"kind":"\#(JobKind.modelFetch.rawValue)","job":5,"error":{"code":"E_MODEL_OFFLINE","message":"You're offline.","detail":null}}"#))
    await run.value
    #expect(app.extras.run.error == "You're offline." && app.extras.asked == "subject")
    #expect(app.toasts.last?.text == "Finding people was not downloaded. You're offline.")
}

/// The CLI is at it, which the list read before did not say yet: the row tells, and nothing reads as failed.
@Test @MainActor
func s10_a74_a_download_elsewhere_is_no_failure() async throws {
    let (app, client, serve, model) = try await listed()
    let run = Task { await app.extras.download(model) }
    await until("started") { app.extras.run.job == 5 }
    serve.answers[.modelsStatus] = "[\(info("downloading"))]"
    await client.receive(
        Serve.event("job_failed", #"{"kind":"\#(JobKind.modelFetch.rawValue)","job":5,"error":{"code":"E_JOB_BUSY","message":"This is already being downloaded.","detail":null}}"#))
    await run.value
    #expect(app.extras.run.idle && app.extras.models?.first?.state == .downloading && app.toasts.isEmpty)
}

@Test @MainActor
func s10_a74_removing_takes_subject_light_away() async throws {
    let (app, _, serve, model) = try await listed()
    app.edit.subjectModelAvailable = true
    serve.answers[.modelRemove] = info("not_installed")
    serve.answers[.subjectModelAvailable] = "false"
    await app.extras.remove(model)
    #expect(serve.reqs(.modelRemove).map { $0["id"] } == [.string("subject")])
    #expect(!app.edit.subjectModelAvailable && app.edit.session == 8 && app.extras.removing == nil)
    #expect(ExtrasModel.sentence(model).hasSuffix("It frees 176 MB."))
}

@Test
func s10_a74_downloads_count_megabytes() {
    func p(_ kind: JobKind) -> JobProgress {
        JobProgress(current: nil, done: 40_200_000, job: 1, kind: kind, total: 175_997_641)
    }
    #expect(Navigation.count(p(.modelFetch)) == "40 of 176 MB")
    #expect(Navigation.count(p(.exportRun)) == "40200000 of 175997641")
    #expect(Navigation.tray([1: p(.modelFetch)], view: .edit).map(\.label) == ["Downloading…"])
    #expect(Navigation.tray([1: p(.modelFetch)], view: .settings).isEmpty)
}
