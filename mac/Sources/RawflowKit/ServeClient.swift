// SPDX-License-Identifier: GPL-3.0-or-later
// The client of one `rawflow serve` process (S14 §2.2, §2.3, §2.5, §2.9, §2.12): starts it, checks the protocol
// version, matches replies by `id`, routes events, buffers the events of job ids it has not seen yet, and keeps one
// rising counter for both `id` and `request_id`. A ServeClient is bound to one process through a `ServeTransport`;
// a restart makes a new one after `stop()` (S14 §2.5 item 11).
import Foundation
import RawflowProtocol
import os

public enum ServeError: Error, Sendable, Equatable, CustomStringConvertible {
    case ipc(IPCError)
    /// The protocol this client speaks is not in `serve_ready.supported` (S14 §2.3 item 5).
    case protocolMismatch
    case notFound
    case launch(String)
    /// Serve exited, crashed or broke the pipe, or the client was stopped while the request waited.
    case stopped
    case badReply(String)

    public var description: String {
        switch self {
        case .ipc(let e): e.message
        case .protocolMismatch: "protocol mismatch"
        case .notFound: "rawflow engine not found"
        case .launch(let why): "engine did not start: \(why)"
        case .stopped: "engine stopped"
        case .badReply(let why): "bad reply: \(why)"
        }
    }
}

/// The state card for an engine the app cannot use (S14 §2.3 item 5, §2.7 item 4, §2.14 "error"). The texts are
/// this sheet's own; the view draws `text` with `Text(verbatim:)` and one button per action.
public enum EngineCard: Equatable, Sendable {
    /// Serve stopped; `lastStderr` is its last stderr line, shown under the text (S14 §2.8 item 3).
    case stopped(lastStderr: String)
    case mismatch

    public enum Action: Equatable, Sendable {
        case restart
        case quit
    }

    public var text: String {
        switch self {
        case .stopped: "The rawflow engine stopped. Restart it to keep editing."
        case .mismatch: "This rawflow engine does not match the app. Reinstall rawflow."
        }
    }

    public var actions: [Action] {
        switch self {
        case .stopped: [.restart, .quit]
        case .mismatch: [.quit]
        }
    }
}

/// When a Raw row's request was written, its reply read and its frame copied out (seconds, `systemUptime`).
/// The `--perf` readout takes round trip, handoff and copy-out from these (S14 §4).
public struct FrameTiming: Sendable {
    public let written: Double
    public let replied: Double
    public let copied: Double
}

/// A Raw row's answer: the frames copied out of the ring, or nil when they were dropped (S14 §2.5 items 9-10).
public struct FrameResult: Sendable {
    public let frames: CopiedFrames?
    public let timing: FrameTiming
}

public actor ServeClient: Calls {
    public typealias Frames = FrameResult
    public static let protocolVersion = 1
    /// How long quit waits for serve's clean exit before SIGTERM (S14 §2.9 item 2).
    public static let quitLimit: Duration = .seconds(12)

    public nonisolated let events: AsyncStream<ClientEvent>
    private let sink: AsyncStream<ClientEvent>.Continuation
    private let transport: any ServeTransport
    private var ring: FrameRing?
    /// The ring file this client has mapped, nil once it is unmapped (S14 §2.5 item 11).
    public private(set) var ringPath: String?
    private var nextId = 1
    private var waiting: [Int: CheckedContinuation<Data, any Error>] = [:]
    /// Ids of job requests: their reply is a `JobId` (S14 §3.1).
    private var jobRequests: Set<Int> = []
    /// Job ids whose `JobId` reply has come; their events are applied at once.
    private var knownJobs: Set<JobId> = []
    /// Events for job ids whose reply has not come yet, in serve's order (S09 §2.6, S14 §2.2 item 3).
    private var buffered: [JobId: [ServeEvent]] = [:]
    private var jobs: [JobId: CheckedContinuation<JobResult?, any Error>] = [:]
    /// Job ends applied before anyone waited for them.
    /// ponytail: never evicted until the client stops; every caller that starts a job awaits `waitJob`, which
    /// removes its entry. A caller that starts jobs without waiting must drop them here.
    private var finished: [JobId: Result<JobResult?, IPCError>] = [:]
    private var ready: CheckedContinuation<ServeReady, any Error>?
    private var stderrTail = Data()
    private var alive = true
    private let launched = ProcessInfo.processInfo.systemUptime
    public private(set) var info: ServeReady?
    /// Serve start → `serve_ready`, in milliseconds (S14 §4).
    public private(set) var startMs: Double?
    private let log = Logger(subsystem: "rawflow", category: "serve")

    /// The serve binary: in the bundle, or in a debug build `RAWFLOW_SERVE_BIN`, then the N1 target folder.
    /// A release build ignores the environment, so it can never swap the engine of an installed app (S14 §2.9).
    public static func binary() -> URL? {
        #if DEBUG
            if let path = ProcessInfo.processInfo.environment["RAWFLOW_SERVE_BIN"] {
                return URL(fileURLWithPath: path)
            }
        #endif
        if let url = Bundle.main.url(forAuxiliaryExecutable: "rawflow") { return url }
        #if DEBUG
            return URL(fileURLWithPath: "/Volumes/ExtSSD/rawflow/target/n1/release/rawflow")
        #else
            return nil
        #endif
    }

    /// A client over `transport`. Lines from serve arrive through `receive(_:)` and its end through `ended()`.
    public init(transport: any ServeTransport) {
        (events, sink) = AsyncStream.makeStream(of: ClientEvent.self)
        self.transport = transport
    }

    /// Launches `rawflow serve` and runs the handshake. `environment` replaces the app's for serve (tests only).
    public static func start(environment: [String: String]? = nil) async throws -> ServeClient {
        guard let url = binary() else { throw ServeError.notFound }
        let transport: ProcessTransport
        do {
            transport = try ProcessTransport(binary: url, environment: environment)
        } catch {
            throw ServeError.launch(String(describing: error))
        }
        let client = ServeClient(transport: transport)
        transport.attach(client)
        try await client.handshake()
        return client
    }

    /// Restart (S14 §2.5 item 11, §2.7 item 4): the old client closes its pipes, fails every waiting request with
    /// "engine stopped" and unmaps its ring; only then does `launch` start the next serve.
    public static func restart(
        after old: ServeClient, launch: @Sendable () async throws -> ServeClient
    ) async throws -> ServeClient {
        await old.stop()
        return try await launch()
    }

    /// Waits for `serve_ready`, checks the version and maps the ring. On a version this client does not speak it
    /// sends no request, closes serve's stdin and throws `protocolMismatch` (S14 §2.3 item 5).
    public func handshake() async throws {
        let ready = try await waitReady()
        guard ready.supported.contains(Self.protocolVersion) else {
            stop()
            throw ServeError.protocolMismatch
        }
        do {
            ring = try FrameRing(path: ready.ring, slots: ready.slots, slotBytes: ready.slotBytes)
            ringPath = ready.ring
        } catch {
            stop()
            throw ServeError.launch("frame ring: \(error)")
        }
    }

    func keepStderr(_ chunk: Data) {
        stderrTail.append(chunk)
        if stderrTail.count > 4096 { stderrTail = stderrTail.suffix(4096) }
    }

    private func waitReady() async throws -> ServeReady {
        if let info { return info }
        guard alive else { throw ServeError.stopped }
        return try await withCheckedThrowingContinuation { ready = $0 }
    }

    // MARK: Lines in

    /// One line from serve's stdout. Lines after `stop()` are ignored: a stopped client reads nothing more from
    /// its old process (S14 §2.5 item 11).
    public func receive(_ data: Data) {
        guard alive else { return }
        let decoder = JSONDecoder()
        if let keys = try? decoder.decode(ReplyKeys.self, from: data), let id = keys.id {
            reply(id, Result { try decoder.decode(ReplyLine.self, from: data) }, hasOk: keys.hasOk, data)
            return
        }
        do {
            event(try decoder.decode(ServeEvent.self, from: data))
        } catch {
            // An unreadable line, or an event this client does not know (S14 §2.3 item 5).
            log.error("unread line from serve: \(String(describing: error), privacy: .public)")
            // A job end whose payload does not decode still ends its job, as a failure, so `waitJob` returns.
            if let end = try? decoder.decode(UnreadJobEnd.self, from: data).payload,
                end.result != nil || end.error != nil
            {
                let why = IPCError(code: .eInternal, detail: nil, message: "unreadable job end: \(error)")
                event(.jobFailed(JobFailed(error: why, job: end.job, kind: end.kind)))
            }
        }
    }

    private func reply(_ id: Int, _ read: Result<ReplyLine, any Error>, hasOk: Bool, _ data: Data) {
        guard let waiter = waiting.removeValue(forKey: id) else {
            log.error("reply for unknown id \(id)")
            return
        }
        let isJob = jobRequests.remove(id) != nil
        let line: ReplyLine
        do {
            line = try read.get()
        } catch {
            waiter.resume(throwing: ServeError.badReply("reply \(id): \(error)"))
            return
        }
        guard hasOk != (line.err != nil) else {
            waiter.resume(throwing: ServeError.badReply("reply \(id) must hold exactly one of ok or err"))
            return
        }
        if let err = line.err {
            waiter.resume(throwing: ServeError.ipc(err))
            return
        }
        // A job's events may have come before this reply: they are applied now, in order, before the caller
        // resumes (S14-A6).
        if isJob, let job = try? JSONDecoder().decode(OkBox<JobId>.self, from: data).ok {
            knownJobs.insert(job)
            for e in buffered.removeValue(forKey: job) ?? [] { apply(e) }
        }
        waiter.resume(returning: data)
    }

    private func event(_ e: ServeEvent) {
        switch e {
        case .serveReady(let r):
            info = r
            startMs = (ProcessInfo.processInfo.systemUptime - launched) * 1000
            ready?.resume(returning: r)
            ready = nil
        case .jobProgress(let p): job(p.job, e)
        case .jobDone(let d): job(d.job, e)
        case .jobFailed(let f): job(f.job, e)
        case .libraryChanged, .settingsChanged, .previewNotice, .photoHashed: sink.yield(.serve(e))
        }
    }

    private func job(_ id: JobId, _ e: ServeEvent) {
        if knownJobs.contains(id) { apply(e) } else { buffered[id, default: []].append(e) }
    }

    private func apply(_ e: ServeEvent) {
        sink.yield(.serve(e))
        switch e {
        case .jobDone(let d): finishJob(d.job, .success(d.result))
        case .jobFailed(let f): finishJob(f.job, .failure(f.error))
        default: break
        }
    }

    private func finishJob(_ job: JobId, _ end: Result<JobResult?, IPCError>) {
        knownJobs.remove(job)
        guard let waiter = jobs.removeValue(forKey: job) else {
            finished[job] = end
            return
        }
        waiter.resume(with: end.mapError { ServeError.ipc($0) })
    }

    /// Job ids whose events wait for a reply that has not come.
    var bufferedJobs: [JobId] { buffered.keys.sorted() }

    /// Waits for `job_done` or `job_failed` of `job`, which may already have come; the job's result.
    @discardableResult
    public func waitJob(_ job: JobId) async throws -> JobResult? {
        if let done = finished.removeValue(forKey: job) { return try done.mapError { ServeError.ipc($0) }.get() }
        guard alive else { throw ServeError.stopped }
        return try await withCheckedThrowingContinuation { jobs[job] = $0 }
    }

    /// End of serve's stdout: it exited, crashed or broke the pipe.
    public func ended() {
        guard alive else { return }
        alive = false
        failAll()
        let last = String(decoding: stderrTail, as: UTF8.self).split(separator: "\n").last.map(String.init) ?? ""
        sink.yield(.stopped(lastStderr: last))
        sink.finish()
    }

    private func failAll() {
        for (_, w) in waiting { w.resume(throwing: ServeError.stopped) }
        waiting = [:]
        jobRequests = []
        for (_, w) in jobs { w.resume(throwing: ServeError.stopped) }
        jobs = [:]
        ready?.resume(throwing: ServeError.stopped)
        ready = nil
    }

    /// Requests sent and not answered yet.
    var waitingCount: Int { waiting.count }

    // MARK: Requests out

    private func takeId() -> Int {
        defer { nextId += 1 }
        return nextId
    }

    private func send(_ cmd: Command, id: Int, _ req: some Encodable, job: Bool = false) async throws -> Data {
        guard alive else { throw ServeError.stopped }
        let body: JSON
        do {
            body = try JSON(encoding: req)
        } catch {
            throw ServeError.badReply("\(cmd.rawValue): request not encodable: \(error)")
        }
        var line = try JSONEncoder().encode(Request(cmd: cmd.rawValue, id: id, req: body, v: Self.protocolVersion))
        line.append(0x0A)
        return try await withCheckedThrowingContinuation { cont in
            waiting[id] = cont
            if job { jobRequests.insert(id) }
            do {
                try transport.send(line)
            } catch {
                waiting.removeValue(forKey: id)
                jobRequests.remove(id)
                cont.resume(throwing: ServeError.stopped)
            }
        }
    }

    private func ok<T: Decodable>(_ cmd: Command, _ data: Data) throws -> T {
        do {
            return try JSONDecoder().decode(OkBox<T>.self, from: data).ok
        } catch {
            throw ServeError.badReply("\(cmd.rawValue): \(error)")
        }
    }

    /// A Quick row: sends the request and decodes the reply's `ok` as `Res`.
    public func quick<Req: Encodable & Sendable, Res: Decodable & Sendable>(
        _ cmd: Command, _ req: Req
    ) async throws -> Res {
        try ok(cmd, try await send(cmd, id: takeId(), req))
    }

    /// A Job row: returns its `JobId`. Events for that id that came before the reply have already been applied, in
    /// order, when this returns (S14-A6); its end is awaited with `waitJob`.
    public func job<Req: Encodable & Sendable>(_ cmd: Command, _ req: Req) async throws -> JobId {
        try ok(cmd, try await send(cmd, id: takeId(), req, job: true))
    }

    /// A Raw row: the message id doubles as the request id, so `request_id` rises for every lane. The frame is
    /// copied out of the ring here, before anything reaches the UI; `frames` is nil when it was dropped (S14 §2.5
    /// items 9-10).
    public func raw<Req: Encodable & Sendable>(
        _ cmd: Command, _ req: @escaping @Sendable (Int) -> Req
    ) async throws -> FrameResult {
        let id = takeId()
        let written = ProcessInfo.processInfo.systemUptime
        let data = try await send(cmd, id: id, req(id))
        let replied = ProcessInfo.processInfo.systemUptime
        let ref: FrameRef = try ok(cmd, data)
        // ponytail: the copy runs on this actor, not on the reading thread itself; same ordering, one hop later.
        // A stopped client has no ring, so a reply from its old process is never read from a new mapping.
        let copy = ring?.copyOut(
            slot: ref.slot, gen: ref.gen, len: ref.len, count: ref.count, width: ref.w, height: ref.h,
            kind: ref.kind, requestId: ref.requestId, session: ref.session)
        let copied: CopiedFrames? = if case .frames(let c)? = copy { c } else { nil }
        return FrameResult(
            frames: copied,
            timing: FrameTiming(written: written, replied: replied, copied: ProcessInfo.processInfo.systemUptime))
    }

    // MARK: Quit

    /// Closes stdin, fails every waiter, drops buffered job events and unmaps the ring. SIGTERM follows if serve is
    /// still alive 12 s later; this does not wait for that (restart, S14 §2.5 item 11).
    public func stop() {
        close()
        let transport = transport
        Task.detached {
            if await !Self.exited(transport, within: Self.quitLimit) { transport.terminate() }
        }
    }

    /// Quit (S14 §2.9 item 2): closes stdin and waits up to 12 s for serve's clean exit, then sends SIGTERM.
    /// Returns true when serve exited on its own.
    public func shutdown() async -> Bool {
        close()
        if await Self.exited(transport, within: Self.quitLimit) { return true }
        transport.terminate()
        return false
    }

    private func close() {
        transport.closeInput()
        alive = false
        failAll()
        buffered = [:]
        knownJobs = []
        ring = nil
        ringPath = nil
        sink.finish()
    }

    /// Polls for the process's exit. ponytail: a 50 ms poll, not `terminationHandler`; quit is rare and the
    /// limit is 12 s, so at most 50 ms of extra wait.
    private static func exited(_ transport: any ServeTransport, within limit: Duration) async -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + limit
        while transport.running {
            if clock.now >= deadline { return false }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return true
    }
}
