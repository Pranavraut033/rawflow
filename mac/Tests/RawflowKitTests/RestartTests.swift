// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A26, test half: a real `rawflow serve` (from `RAWFLOW_SERVE_BIN`) killed with SIGKILL. The client reports the
// stop, the card is the sheet's text with Restart and Quit, and Restart starts a new serve on which the photo opens
// again with its last commit. The app's `EditModel.restart()` runs these same client calls; the window itself is the
// manual half. Serve runs in temp data, cache and home folders, never the owner's library.
import Darwin
import Foundation
import RawflowProtocol
import Testing

@testable import RawflowKit

/// The serve binary for tests that spawn one (S14 §2.16 item 2), or nil after the S11 §4 skip.
/// ponytail: kind `platform`, the nearest of S11's kinds; a missing serve build has none of its own.
private func serveBinary() -> String? {
    if let bin = ProcessInfo.processInfo.environment["RAWFLOW_SERVE_BIN"] { return bin }
    skip("platform", "RAWFLOW_SERVE_BIN is not set; S14-A26 needs a built rawflow")
    return nil
}

/// Temp folders for serve and one photo, a copy of the serve tests' JPEG.
private struct Sandbox {
    let root: URL
    let photo: URL
    let environment: [String: String]

    init(binary: String) throws {
        let fm = FileManager.default
        root = fm.temporaryDirectory.appendingPathComponent("rawflow-a26-\(UUID().uuidString)").resolvingSymlinksInPath()
        let shoot = root.appendingPathComponent("photos/shoot")
        for dir in ["data", "cache", "home"] {
            try fm.createDirectory(at: root.appendingPathComponent(dir), withIntermediateDirectories: true)
        }
        try fm.createDirectory(at: shoot, withIntermediateDirectories: true)
        photo = shoot.appendingPathComponent("p0.jpg")
        try repoFile("crates/cli/tests/fixtures/serve/photo.jpg").write(to: photo)
        var env = ProcessInfo.processInfo.environment
        env["RAWFLOW_SERVE_BIN"] = binary
        env["RAWFLOW_DATA_DIR"] = root.appendingPathComponent("data").path
        env["RAWFLOW_CACHE_DIR"] = root.appendingPathComponent("cache").path
        env["HOME"] = root.appendingPathComponent("home").path
        env["RAWFLOW_NO_GPU"] = "1"
        var repo = URL(fileURLWithPath: #filePath)
        for _ in 0..<4 { repo.deleteLastPathComponent() }
        env["RAWFLOW_PRESETS_DIR"] = repo.appendingPathComponent("presets").path
        env["RAWFLOW_PHOTO_DIR"] = nil
        env["RAWFLOW_FAILPOINTS"] = nil
        environment = env
    }
}

/// The next event that `match` accepts; nil when the stream ends first.
private func next<T>(
    _ events: inout AsyncStream<ClientEvent>.Iterator, _ match: (ClientEvent) -> T?
) async -> T? {
    while let e = await events.next() {
        if let found = match(e) { return found }
    }
    return nil
}

@Test(.timeLimit(.minutes(3)))
func s14_a26_restart_after_serve_dies() async throws {
    guard let binary = serveBinary() else { return }
    let box = try Sandbox(binary: binary)
    defer { try? FileManager.default.removeItem(at: box.root) }
    let env = box.environment
    let launch: @Sendable () async throws -> ServeClient = { try await ServeClient.start(environment: env) }

    // A photo in the library, open in a preview session, with one committed edit.
    let first = try await launch()
    var events = first.events.makeAsyncIterator()
    _ = try await first.libraryAddFolder(AddFolderReq(path: box.photo.deletingLastPathComponent().path))
    let job = try await first.libraryEnsureHashed(EnsureHashedReq(path: box.photo.path))
    let hash = try #require(
        await next(&events) { e -> String? in
            if case .serve(.jobDone(let d)) = e, d.job == job, case .ensureHashed(let h) = d.result { h } else { nil }
        })
    try await first.waitJob(job)
    _ = try await first.previewOpen(PreviewOpenReq(path: box.photo.path, wb: .asShot))
    let edit = #"{"v":2,"ops":[{"basic":{"exposure_ev":0.5}}]}"#
    #expect(try await first.libraryCommit(CommitReq(docJson: edit, hash: hash, origin: .edit, reason: nil)))
    let committed = try await first.libraryState(HashReq(hash: hash)).document.doc
    #expect(committed?["ops"] != nil)

    // SIGKILL: the client reports the stop, and the card is the sheet's, with Restart and Quit.
    let pid = try #require(await first.info?.pid)
    #expect(kill(pid_t(pid), SIGKILL) == 0)
    let last = try #require(
        await next(&events) { e -> String? in if case .stopped(let last) = e { last } else { nil } })
    let card = EngineCard.stopped(lastStderr: last)
    #expect(card.text == "The rawflow engine stopped. Restart it to keep editing.")
    #expect(card.actions == [.restart, .quit])
    await #expect(throws: ServeError.stopped) { _ = try await first.previewBackend() }

    // Restart: a new serve, and the photo opens again with its last commit, as `EditModel.restart()` does it.
    let second = try await ServeClient.restart(after: first, launch: launch)
    #expect(await second.info?.pid != pid)
    #expect(try await second.libraryState(HashReq(hash: hash)).document.doc == committed)
    let session = try await second.previewOpen(PreviewOpenReq(path: box.photo.path, wb: .asShot))
    let result = try await second.previewRender { id in
        PreviewRenderReq(
            before: false, clipHighlights: false, clipShadows: false, docJson: edit, dragging: false,
            requestId: id, session: session, showMask: nil, uncropped: nil, view: View(center: [0.5, 0.5], viewport: [64, 64], zoom: .fit))
    }
    #expect(result.frames?.frames.first?.session == UInt64(session))
    #expect(await second.shutdown())
}
