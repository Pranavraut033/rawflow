// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A6, S14-A33 and S14-A39: ServeClient on a fake transport. The test plays serve through the client's own
// entry points, and every step waits on a line the client wrote, never on a sleep.
import Foundation
import RawflowProtocol
import Testing

@testable import RawflowKit

/// A `preview_render` request for session 1 at 4 × 4 with the empty document.
@Sendable private func render4(_ id: Int) -> PreviewRenderReq {
    PreviewRenderReq(
        before: false, clipHighlights: false, clipShadows: false, docJson: #"{"v":2}"#, dragging: false,
        requestId: id, session: 1, showMask: nil, uncropped: nil, view: View(center: [0.5, 0.5], viewport: [4, 4], zoom: .fit))
}

@Test
func s14_a6_buffers_unknown_job_events() async throws {
    let ring = try RingFile()
    let pipe = FakeTransport()
    let client = try await readyClient(pipe, ring: ring)
    var events = client.events.makeAsyncIterator()

    async let started = client.libraryScan(ScanReq(folder: 1, showPairedJpegs: false))
    let req = try #require(await pipe.nextSent())
    #expect(req.cmd == Command.libraryScan.rawValue)

    // Job 9's events reach the client before the reply that carries JobId 9: they wait.
    await client.receive(Serve.event("job_progress", #"{"kind":"scan","job":9,"done":1,"total":3}"#))
    await client.receive(
        Serve.event("job_done", #"{"kind":"scan","job":9,"result":{"kind":"scan","value":\#(scanReport)}}"#))
    #expect(await client.bufferedJobs == [9])

    // The reply arrives: both are applied, in order, before the caller resumes.
    await client.receive(Serve.ok(req.id, "9"))
    #expect(try await started == 9)
    #expect(await client.bufferedJobs.isEmpty)
    #expect(
        await events.next() == .serve(.jobProgress(JobProgress(current: nil, done: 1, job: 9, kind: .scan, total: 3))))
    guard case .serve(.jobDone(let done))? = await events.next() else {
        Issue.record("job_done not applied")
        return
    }
    let report = try JSONDecoder().decode(ScanReport.self, from: Data(scanReport.utf8))
    #expect(done.job == 9 && done.result == .scan(value: report))
    try await client.waitJob(9)  // its end was applied, so this returns at once

    // A job end whose payload does not decode still ends the job, as a failure, so a waiter never hangs.
    async let again = client.libraryScan(ScanReq(folder: 1, showPairedJpegs: false))
    let req2 = try #require(await pipe.nextSent())
    await client.receive(Serve.ok(req2.id, "10"))
    #expect(try await again == 10)
    await client.receive(Serve.event("job_done", #"{"kind":"scan","job":10,"result":{"kind":"scan","value":5}}"#))
    guard case .serve(.jobFailed(let failed))? = await events.next() else {
        Issue.record("unreadable job_done not ended as a failure")
        return
    }
    #expect(failed.job == 10 && failed.error.code == .eInternal)
    await #expect(throws: ServeError.self) { try await client.waitJob(10) }

    // Events for a job id whose reply never comes are dropped at quit, never applied.
    await client.receive(Serve.event("job_progress", #"{"kind":"scan","job":77,"done":1,"total":2}"#))
    await client.receive(Serve.event("job_failed", #"{"kind":"scan","job":77,"error":{"code":"E_INTERNAL","message":"x"}}"#))
    #expect(await client.bufferedJobs == [77])
    await client.stop()
    #expect(await client.bufferedJobs.isEmpty)
    #expect(await events.next() == nil)
}

@Test
func s14_a33_restart_discards_old_replies() async throws {
    let ringA = try RingFile()
    let ringB = try RingFile()
    let oldPipe = FakeTransport()
    let old = try await readyClient(oldPipe, ring: ringA)
    #expect(await old.ringPath == ringA.url.path)

    // A render is waiting when the process stops.
    let render = Task { try await old.previewRender(render4) }
    let req = try #require(await oldPipe.nextSent())
    #expect(req.cmd == Command.previewRender.rawValue)
    oldPipe.exit()

    // Both rings hold, at slot 0 gen 1, a valid frame for that request: a late reply read from either mapping
    // would give pixels.
    let payload = RingFile.frame(requestId: UInt64(req.id), session: 1, w: 4, h: 4)
    try ringA.write(slot: 0, gen: 1, len: payload.count, payload: payload)
    try ringB.write(slot: 0, gen: 1, len: payload.count, payload: payload)

    // Restart: the old client closes its pipes and unmaps its ring before the new process starts.
    let newPipe = FakeTransport()
    let readyB = Serve.ready(ring: ringB)
    let fresh = try await ServeClient.restart(after: old) {
        #expect(await old.ringPath == nil)
        #expect(oldPipe.inputClosed)
        let client = ServeClient(transport: newPipe)
        await client.receive(readyB)
        try await client.handshake()
        return client
    }

    // The waiting request failed with "engine stopped".
    let failure = await render.result
    #expect(throws: ServeError.stopped) { try failure.get() }
    #expect(String(describing: ServeError.stopped) == "engine stopped")

    // The FrameRef arrives late on the old pipe: the stopped client ignores it and the new one never sees it.
    let ref = Serve.frameRef(slot: 0, gen: 1, len: payload.count, requestId: req.id, session: 1, w: 4, h: 4)
    await old.receive(Serve.ok(req.id, ref))
    #expect(await old.waitingCount == 0)
    #expect(await old.ringPath == nil)
    #expect(await fresh.waitingCount == 0)
    #expect(newPipe.sentCount == 0)
    #expect(await fresh.ringPath == ringB.url.path)
    var oldEvents = old.events.makeAsyncIterator()
    #expect(await oldEvents.next() == nil)  // no "stopped" card from the old process

    // The new client reads its own ring for its own requests.
    let next = Task { try await fresh.previewRender(render4) }
    let req2 = try #require(await newPipe.nextSent())
    let payload2 = RingFile.frame(requestId: UInt64(req2.id), session: 1, w: 4, h: 4, fill: 0x11)
    try ringB.write(slot: 1, gen: 2, len: payload2.count, payload: payload2)
    await fresh.receive(
        Serve.ok(
            req2.id, Serve.frameRef(slot: 1, gen: 2, len: payload2.count, requestId: req2.id, session: 1, w: 4, h: 4)))
    #expect(try await next.value.frames?.bytes == payload2)
}

@Test
func s14_a39_protocol_mismatch() async throws {
    let ring = try RingFile()

    // `supported` [2]: no request is sent, stdin is closed, and the error card is the sheet's, with Quit only.
    let pipe = FakeTransport()
    let client = ServeClient(transport: pipe)
    await client.receive(Serve.ready(ring: ring, supported: [2]))
    await #expect(throws: ServeError.protocolMismatch) { try await client.handshake() }
    #expect(pipe.sentCount == 0)
    #expect(pipe.inputClosed)
    #expect(await client.ringPath == nil)
    await #expect(throws: ServeError.stopped) { _ = try await client.previewBackend() }
    #expect(pipe.sentCount == 0)
    #expect(EngineCard.mismatch.text == "This rawflow engine does not match the app. Reinstall rawflow.")
    #expect(EngineCard.mismatch.actions == [.quit])

    // `supported` [1, 2]: it carries on.
    let pipe2 = FakeTransport()
    let client2 = ServeClient(transport: pipe2)
    await client2.receive(Serve.ready(ring: ring, supported: [1, 2]))
    try await client2.handshake()
    #expect(!pipe2.inputClosed)
    #expect(await client2.ringPath == ring.url.path)
    async let backend = client2.previewBackend()
    let req = try #require(await pipe2.nextSent())
    #expect(req.cmd == Command.previewBackend.rawValue)
    #expect(req.req == .null)
    await client2.receive(Serve.ok(req.id, #"{"gpu":{"adapter":"Apple M1 Pro"}}"#))
    #expect(try await backend == .gpu(adapter: "Apple M1 Pro"))
}

/// S14 §3.7 and S14-A1's envelope rule on the client side: a reply holds exactly one of `ok` or `err`, and
/// `"ok":null` is a reply. Serve's own `ReplyLine` reader refuses the same lines.
@Test
func s14_a1_reply_holds_one_of_ok_or_err() async throws {
    let ring = try RingFile()
    let pipe = FakeTransport()
    let client = try await readyClient(pipe, ring: ring)

    func isBadReply(_ line: (Int) -> Data) async throws -> Bool {
        async let unit: Void = client.previewClose(PreviewCloseReq(session: 1))
        let req = try #require(await pipe.nextSent())
        await client.receive(line(req.id))
        do {
            try await unit
            return false
        } catch ServeError.badReply {
            return true
        }
    }
    #expect(try await isBadReply { Data(#"{"id":\#($0),"ok":1,"err":{"code":"E_INTERNAL","message":"x"}}"#.utf8) })
    #expect(try await isBadReply { Data(#"{"id":\#($0)}"#.utf8) })
    #expect(try await !isBadReply { Serve.ok($0, "null") })
    await client.stop()
}

/// A `ScanReport` as serve writes it.
private let scanReport =
    #"{"cancelled":false,"known":0,"listed":3,"new_pending":3,"pending":3,"unreadable":0,"vanished":0}"#
