// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A19 and S14-A20: the client's drop rule and its render, histogram and commit timing, on a fake clock.
import Foundation
import RawflowProtocol
import Testing

@testable import RawflowKit

@Test
func s14_a19_lane_drop_rule() async throws {
    let a: UInt64 = 1
    let b: UInt64 = 2
    var lanes = LaneFilter()
    func pass(_ session: UInt64, _ kind: UInt8, _ id: UInt64) -> Bool {
        lanes.admit(session: session, kind: kind, requestId: id)
    }

    // Session A: main 5 then 4 passes only 5.
    lanes.activate(a)
    #expect(pass(a, 0, 5))
    #expect(!pass(a, 0, 4))

    // After switching to B, A's late frame 40 is dropped and B's 1 passes.
    lanes.activate(b)
    #expect(!pass(a, 0, 40))
    #expect(pass(b, 0, 1))

    // With main 40 passed, hover 3 passes (its own lane) and a hover 2 after it is dropped.
    #expect(pass(b, 0, 40))
    #expect(pass(b, 1, 3))
    #expect(!pass(b, 1, 2))
    #expect(!pass(b, 0, 40))  // not above the newest drawn

    // An E_PREVIEW_SUPERSEDED reply reaches the caller as a silent error and posts no event.
    let ring = try RingFile()
    let pipe = FakeTransport()
    let client = try await readyClient(pipe, ring: ring)
    let session = Int(b)
    async let render = client.previewRender { id in
        PreviewRenderReq(
            before: false, clipHighlights: false, clipShadows: false, docJson: #"{"v":2}"#, dragging: true,
            requestId: id, session: session, showMask: nil, uncropped: nil, view: View(center: [0.5, 0.5], viewport: [4, 4], zoom: .fit))
    }
    let req = try #require(await pipe.nextSent())
    await client.receive(Serve.err(req.id, "E_PREVIEW_SUPERSEDED"))
    do {
        _ = try await render
        Issue.record("a superseded render gave a frame")
    } catch let ServeError.ipc(err) {
        #expect(err.silent)
        #expect(err.message.isEmpty)
    }
    #expect(IPCError(code: .ePreviewSession, detail: nil, message: "").silent)
    #expect(!IPCError(code: .eDocRange, detail: nil, message: "Exposure is out of range.").silent)
    await client.stop()
    var events = client.events.makeAsyncIterator()
    #expect(await events.next() == nil)

    // A torn frame (S14-A8) is dropped, never drawn.
    let file = try RingFile()
    let frames = try FrameRing(path: file.url.path, slots: file.slots, slotBytes: file.slotBytes)
    let payload = RingFile.frame(requestId: 41, session: b, w: 4, h: 4)
    try file.write(slot: 2, gen: 3, len: payload.count, payload: payload)
    frames.afterCopy = { try? file.setGen(slot: 2, 7) }
    let copy = frames.copyOut(
        slot: 2, gen: 3, len: payload.count, count: 1, width: 4, height: 4, kind: 0, requestId: 41, session: Int(b))
    guard case .dropped(.torn) = copy else {
        Issue.record("a torn frame was not dropped")
        return
    }
}

/// Runs one mutating call on a schedule outside `#expect`, which cannot hold one.
private func step(
    _ schedule: inout RenderSchedule, _ call: (inout RenderSchedule) -> [RenderSchedule.Action]
) -> [RenderSchedule.Action] {
    call(&schedule)
}

/// What a schedule did at one instant.
private struct Step: Equatable {
    let t: Double
    let action: RenderSchedule.Action
}

/// Runs `schedule` on a fake 60 Hz display clock from 0 to `end`. Changes and the release happen at their times;
/// each render's frame is drawn at once and each histogram answers at once.
private func simulate(
    _ schedule: inout RenderSchedule, changes: [Double], release: Double?, end: Double
) -> [Step] {
    let refresh = 1.0 / 60
    var steps: [Step] = []
    var inputs = changes.map { ($0, false) } + (release.map { [($0, true)] } ?? [])
    inputs.sort { $0.0 < $1.0 }
    schedule.begin()
    var tick = 0
    while Double(tick) * refresh <= end {
        let now = Double(tick) * refresh
        while let (t, isRelease) = inputs.first, t <= now {
            inputs.removeFirst()
            if isRelease { schedule.release(at: t) } else { schedule.change(at: t) }
        }
        var queue = schedule.tick(at: now)
        while !queue.isEmpty {
            let action = queue.removeFirst()
            steps.append(Step(t: now, action: action))
            switch action {
            case .render(let dragging):
                schedule.renderDone()
                queue += schedule.frameDrawn(dragging: dragging)
            case .histogram: queue += schedule.histogramDone()
            case .commit: break
            }
        }
        tick += 1
    }
    return steps
}

private func renders(_ steps: [Step]) -> [(t: Double, dragging: Bool)] {
    steps.compactMap { if case .render(let d) = $0.action { ($0.t, d) } else { nil } }
}

@Test
func s14_a20_drag_and_histogram_schedule() {
    let refresh = 1.0 / 60
    // A 10-step drag: one change every 8 ms, faster than the display refreshes.
    let changes = (0..<10).map { Double($0) * 0.008 }
    let last = changes[changes.count - 1]

    for gpu in [true, false] {
        // Held past the quiet time, released at 0.4 s.
        var held = RenderSchedule(gpu: gpu)
        let steps = simulate(&held, changes: changes, release: 0.4, end: 1)
        let sent = renders(steps)
        // At most one render per display refresh, all `dragging: true` while the drag runs.
        #expect(Set(sent.map(\.t)).count == sent.count)
        #expect(sent.filter(\.dragging).count < changes.count)
        // Exactly one `dragging: false` render, at the first refresh 150 ms after the last change.
        let final = sent.filter { !$0.dragging }
        #expect(final.count == 1)
        if let f = final.first {
            #expect(f.t >= last + RenderSchedule.dragQuiet && f.t < last + RenderSchedule.dragQuiet + refresh)
            #expect(sent.last?.t == f.t)
        }
        // One commit, at release.
        let commits = steps.filter { $0.action == .commit }
        #expect(commits.count == 1)
        #expect(commits.first.map { $0.t >= 0.4 && $0.t < 0.4 + refresh } ?? false)

        let histograms = steps.filter { $0.action == .histogram }
        if gpu {
            // GPU: none while dragging, one ask after the full frame that follows the drag.
            #expect(histograms.count == 1)
            if let h = histograms.first, let f = final.first { #expect(h.t == f.t) }
        } else {
            // CPU: none during the drag, one 150 ms after it, after the full frame.
            #expect(histograms.count == 1)
            if let h = histograms.first, let f = final.first {
                #expect(h.t >= last + RenderSchedule.histogramQuiet && h.t >= f.t)
            }
        }

        // Released before the quiet time: the one `dragging: false` render comes at release.
        var quick = RenderSchedule(gpu: gpu)
        let early = renders(simulate(&quick, changes: changes, release: 0.1, end: 1))
        let quickFinal = early.filter { !$0.dragging }
        #expect(quickFinal.count == 1)
        #expect(quickFinal.first.map { $0.t >= 0.1 && $0.t < 0.1 + refresh } ?? false)
        #expect(early.last.map { !$0.dragging } ?? false)
    }

    // GPU histogram: at most one in flight, and only the newest pending ask is remembered.
    var gpu = RenderSchedule(gpu: true)
    #expect(step(&gpu, { $0.frameDrawn(dragging: true) }) == [], "no histogram render during a drag")
    #expect(step(&gpu, { $0.frameDrawn(dragging: false) }) == [.histogram])
    #expect(step(&gpu, { $0.frameDrawn(dragging: false) }) == [])
    #expect(step(&gpu, { $0.frameDrawn(dragging: false) }) == [])
    #expect(step(&gpu, { $0.histogramDone() }) == [.histogram])
    #expect(step(&gpu, { $0.histogramDone() }) == [])

    // A keyboard nudge renders at once, full quality, and commits 600 ms after the last nudge (S14 §2.6 item 5).
    var keys = RenderSchedule(gpu: true)
    #expect(step(&keys, { $0.tick(at: 0) }) == [])
    keys.nudge(at: 0.01)
    #expect(step(&keys, { $0.tick(at: 0.02) }) == [.render(dragging: false)])
    keys.renderDone()
    keys.nudge(at: 0.30)
    #expect(step(&keys, { $0.tick(at: 0.31) }) == [.render(dragging: false)])
    #expect(step(&keys, { $0.tick(at: 0.80) }) == [])  // 0.5 s after the last nudge: not yet
    #expect(step(&keys, { $0.tick(at: 0.91) }) == [.commit])
    #expect(step(&keys, { $0.tick(at: 1.5) }) == [])
    #expect(!keys.needsTicks)

    // A reset commits at the next refresh.
    var reset = RenderSchedule(gpu: true)
    reset.set(at: 0)
    #expect(step(&reset, { $0.tick(at: 0.016) }) == [.render(dragging: false), .commit])
}

@Test
func s14_a20_commit_in_flight_counts_as_editing() {
    // A re-read on window focus (S14 §2.12 item 3) must not put the older document back while the commit of the
    // newer one is on its way: `editing` stays true from the nudge until the commit answers.
    var s = RenderSchedule(gpu: true)
    func flush(_ s: inout RenderSchedule) -> Bool { s.flushCommit() }
    #expect(!s.editing)
    s.nudge(at: 0)
    #expect(s.editing)
    #expect(step(&s, { $0.tick(at: 0.01) }) == [.render(dragging: false)])
    s.renderDone()
    #expect(step(&s, { $0.tick(at: 0.61) }) == [.commit])
    #expect(s.editing, "the commit was handed out but has not answered")
    s.commitDone()
    #expect(!s.editing)

    // Two commits overlap (a nudge commit on its way, then a reset): editing until both answer.
    s.nudge(at: 2)
    #expect(step(&s, { $0.tick(at: 2.61) }) == [.render(dragging: false), .commit])
    s.renderDone()
    s.set(at: 2.7)
    #expect(step(&s, { $0.tick(at: 2.71) }) == [.render(dragging: false), .commit])
    s.commitDone()
    #expect(s.editing, "one commit still on its way")
    s.commitDone()
    #expect(!s.editing)
    s.commitDone()
    #expect(!s.editing, "an extra answer never goes below zero")

    // The quit flush counts the same way.
    s.set(at: 1)
    #expect(flush(&s))
    #expect(s.editing)
    s.commitDone()
    #expect(!s.editing)
    #expect(!flush(&s))
    #expect(!s.editing)
}

@Test
func s14_a19_before_frame_refresh() {
    struct Key: Equatable, Sendable {
        let session: Int
        let viewport: [Int]
        let doc: String
    }
    let k1 = Key(session: 1, viewport: [800, 600], doc: "{\"v\":2}")
    var t = BeforeTracker<Key>()
    func want(_ key: Key, busy: Int = 0) -> Bool { t.want(key, afterInFlight: busy) }
    func admit(_ lanes: inout LaneFilter, session: UInt64, kind: UInt8, requestId: UInt64) -> Bool {
        lanes.admit(session: session, kind: kind, requestId: requestId)
    }

    // While an after render is on its way, nothing goes (it would supersede that render on the main lane), and
    // nothing is marked pending, so the next settled frame asks again.
    #expect(!want(k1, busy: 1))
    #expect(t.pending == nil)
    // The first settled after frame with the lane free asks for a before render; a second one with the same key
    // while it is on its way does not.
    #expect(want(k1))
    #expect(!want(k1))
    t.drawn(k1)
    #expect(t.drawn == k1 && t.pending == nil)
    // A slider change leaves the before document unchanged: no before render.
    #expect(!want(k1))

    // A new viewport (or geometry op, or session) asks again; a superseded render is asked again next time.
    let k2 = Key(session: 1, viewport: [1200, 900], doc: "{\"v\":2}")
    #expect(want(k2))
    t.failed(k2)
    #expect(t.pending == nil && t.drawn == k1)
    #expect(want(k2))
    // A late answer for an older key does not clear the newer pending one.
    t.failed(k1)
    #expect(t.pending == k2)
    t.drawn(k2)
    #expect(!want(k2))

    // Opening another photo forgets both.
    t.reset()
    #expect(t.drawn == nil && t.pending == nil)
    #expect(want(k2))

    // Before frames keep their own drop rule: a separate filter, so an after frame with a higher id never drops
    // the before frame of the same lane.
    var after = LaneFilter()
    var before = LaneFilter()
    after.activate(1)
    before.activate(1)
    #expect(admit(&after, session: 1, kind: 0, requestId: 11))
    #expect(admit(&before, session: 1, kind: 0, requestId: 10))
    #expect(!admit(&before, session: 1, kind: 0, requestId: 9))
    before.activate(2)
    #expect(!admit(&before, session: 1, kind: 0, requestId: 12))
}

@Test
func slider_drag_backpressure_and_histogram() {
    // A change while a render is in flight sends nothing; the newest document goes once, after the reply.
    var s = RenderSchedule(gpu: true)
    s.begin()
    s.change(at: 0)
    #expect(step(&s, { $0.tick(at: 0.01) }) == [.render(dragging: true)])
    s.change(at: 0.02)
    s.change(at: 0.03)
    #expect(step(&s, { $0.tick(at: 0.04) }) == [], "one render in flight")
    #expect(s.needsTicks, "the waiting change keeps the ticks going")
    s.renderDone()
    #expect(step(&s, { $0.tick(at: 0.05) }) == [.render(dragging: true)], "once, for both changes")
    #expect(step(&s, { $0.tick(at: 0.06) }) == [])

    // A failure (or a supersede) clears the flight too, so the document waiting is not lost.
    s.change(at: 0.07)
    s.renderDone()  // the reply of the second render came back as an error
    #expect(step(&s, { $0.tick(at: 0.08) }) == [.render(dragging: true)])

    // A reply for an old request (dropped by the lane filter) still clears it; the release's full render follows.
    s.release(at: 0.09)
    #expect(step(&s, { $0.tick(at: 0.10) }) == [.commit], "the commit goes; the final render waits for the flight")
    s.renderDone()
    #expect(step(&s, { $0.tick(at: 0.11) }) == [.render(dragging: false)])
    // No histogram for the dragging frames; one for the full frame.
    #expect(step(&s, { $0.frameDrawn(dragging: true) }) == [])
    #expect(step(&s, { $0.frameDrawn(dragging: false) }) == [.histogram])
}
