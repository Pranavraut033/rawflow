// SPDX-License-Identifier: GPL-3.0-or-later
// A ServeTransport with no process: it records the lines the client writes, and the test plays serve by calling
// the client's own entry points (`receive`, `ended`). Nothing waits on a sleep: a test awaits `nextSent()`.
import Foundation
import RawflowProtocol
import Synchronization

@testable import RawflowKit

final class FakeTransport: ServeTransport {
    private struct State {
        var inputClosed = false
        var running = true
        var terminated = false
        var sentCount = 0
    }

    private let state = Mutex(State())
    private let sentLines: AsyncStream<Data>
    private let sink: AsyncStream<Data>.Continuation

    init() {
        (sentLines, sink) = AsyncStream.makeStream(of: Data.self)
    }

    func send(_ line: Data) throws {
        try state.withLock { s in
            if s.inputClosed { throw CocoaError(.fileWriteUnknown) }
            s.sentCount += 1
        }
        sink.yield(line)
    }

    func closeInput() {
        state.withLock { $0.inputClosed = true }
        sink.finish()
    }

    var running: Bool { state.withLock { $0.running } }
    func terminate() { state.withLock { $0.terminated = true } }

    var inputClosed: Bool { state.withLock { $0.inputClosed } }
    var sentCount: Int { state.withLock { $0.sentCount } }

    /// Serve exits (the test decides when).
    func exit() { state.withLock { $0.running = false } }

    /// The next request the client wrote, parsed; nil once stdin is closed and every line is read.
    func nextSent() async -> (id: Int, cmd: String, req: JSON)? {
        var it = sentLines.makeAsyncIterator()
        guard let line = await it.next(),
            case .object(let o) = try? JSONDecoder().decode(JSON.self, from: line),
            case .int(let id)? = o["id"], case .string(let cmd)? = o["cmd"]
        else { return nil }
        return (Int(id), cmd, o["req"] ?? .null)
    }
}

/// Lines serve would write.
enum Serve {
    static func ready(ring: RingFile, supported: [UInt32] = [1]) -> Data {
        line(
            #"{"event":"serve_ready","payload":{"protocol":\#(supported.max() ?? 1),"supported":\#(supported),"pid":4242,"ring":"\#(ring.url.path)","slots":\#(ring.slots),"slot_bytes":\#(ring.slotBytes),"backend":{"cpu":{"reason":"test"}}}}"#
        )
    }

    static func ok(_ id: Int, _ json: String) -> Data { line(#"{"id":\#(id),"ok":\#(json)}"#) }

    static func err(_ id: Int, _ code: String, _ message: String = "") -> Data {
        line(#"{"id":\#(id),"err":{"code":"\#(code)","message":"\#(message)","detail":null}}"#)
    }

    static func event(_ name: String, _ payload: String) -> Data {
        line(#"{"event":"\#(name)","payload":\#(payload)}"#)
    }

    static func frameRef(slot: Int, gen: Int, len: Int, requestId: Int, session: Int, w: Int, h: Int) -> String {
        #"{"slot":\#(slot),"gen":\#(gen),"len":\#(len),"count":1,"request_id":\#(requestId),"session":\#(session),"w":\#(w),"h":\#(h),"kind":0,"backend":1,"embedded":false,"ms":2.5}"#
    }

    private static func line(_ text: String) -> Data { Data(text.utf8) }
}

/// A client over a fake transport whose ring is a test `RingFile`, past its handshake.
func readyClient(_ transport: FakeTransport, ring: RingFile) async throws -> ServeClient {
    let client = ServeClient(transport: transport)
    await client.receive(Serve.ready(ring: ring))
    try await client.handshake()
    return client
}
