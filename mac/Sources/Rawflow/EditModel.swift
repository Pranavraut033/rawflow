// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view's state and its calls to serve. No photo logic: values are set by S01 path and the core validates
// them; every text shown for a core error is the core's `message` (S14 §2.7). Render, histogram and commit timing
// come from `RenderSchedule`, driven by one tick per display refresh (S14 §2.6).
import AppKit
import Foundation
import RawflowProtocol
import Observation
import QuartzCore
import RawflowKit
import SwiftUI

@MainActor
@Observable
final class EditModel {
    /// The S14 §2.14 states the window shows instead of the editor.
    enum Phase: Equatable {
        case loading(String)
        case failed(String, retry: Bool)
        case engine(EngineCard)
        case ready
    }

    /// §2.14 "empty": photos exist but none is open.
    static let chooseText = "Choose a photo in the filmstrip, or press G for the grid."
    /// §2.14 "empty" with no photo in the library, until the Library slice (§7 Q6).
    static let noPhotosText = "No photos yet. Add a folder in rawflow's Library view."

    var phase: Phase = .loading("Starting rawflow…")
    var themeSetting = "system"
    var palette: ThemePalette?
    var router: KeyRouter?
    var panel: Panel?
    var items: [Item] = []
    var itemsError: String?
    var thumbs: [ItemKey: NSImage] = [:]
    var current: Item?
    var hash: String?
    var doc: JSON = .object(["v": .int(2)])
    var frame: CGImage?
    var baseThumb: NSImage?
    var opening = false
    var showBefore = false
    /// The before/after split mode (key Y, the rail's split button): the before frame left of the divider, the
    /// after frame right of it (S03 §2 row 18). The before toggle stays; turning one on turns the other off.
    var split = false
    var splitGeometry = SplitGeometry()
    /// The split's left half: the core's before document rendered on the main lane (`before: true`).
    var beforeFrame: CGImage?
    var histogram: Histogram?
    var history: [(entry: HistoryEntry, label: String)] = []
    var historyError: String?
    var banner: String?
    var offline = false
    /// The `--perf` record, nil without the flag (S14 §4).
    var perf: PerfLog? = CommandLine.arguments.contains("--perf") ? PerfLog() : nil
    var sweeping = false
    /// A slider's value field is being typed in: menu ⌘Z and the rest go to the field (S10-A32).
    var fieldEditing = false
    /// The panel's label column, measured once when the panel loads (`PanelView.labelWidth`).
    var labelWidth: CGFloat = 76

    private var client: ServeClient?
    private var session: SessionId?
    private var viewport = EditModel.view(width: 1600, height: 1067)
    private var schedule = RenderSchedule(gpu: false)
    private var lanes = LaneFilter()
    /// Before frames keep their own drop rule, so a newer after frame on the same lane never drops one.
    private var beforeLanes = LaneFilter()
    private var before = BeforeTracker<BeforeKey>()
    /// Counts document changes made here (edits, undo, redo, restore); a re-read that started before one is
    /// dropped, so it never puts back a document older than one already shown.
    private var docVersion = 0
    /// After renders sent and not answered yet; a before render waits until none is (`BeforeTracker`).
    private var afterInFlight = 0
    @ObservationIgnored private lazy var ticker = DisplayTicker { [weak self] now, interval in
        self?.tick(now, interval: interval)
    }
    /// The first input since the last render was sent, and the input time of the newest drawn frame waiting for
    /// the next display refresh (`--perf` slider→pixels).
    private var inputAt: Double?
    private var pixelsAt: Double?
    private var lastTick: Double?
    /// One reopen per `E_PREVIEW_SESSION` until a frame is drawn again.
    private var reopening = false
    /// A command answered `E_LIBRARY_BUSY`; the next success re-reads the open view (S09 §2.6, S14 §2.12 item 3).
    private var busySeen = false
    /// The last `library_commit` failed (for example `E_LIBRARY_BUSY`), so the document here is newer than the
    /// library's; a re-read must not put the older one back. The next commit that succeeds clears it.
    private var uncommitted = false

    var emptyText: String { items.isEmpty && itemsError == nil ? Self.noPhotosText : Self.chooseText }

    // MARK: Start-up (S14 §2.9 item 1)

    func start() async {
        palette = try? ThemePalette.loadFromBundle()
        router = try? KeyRouter.loadFromBundle()
        #if DEBUG
            if palette == nil { palette = try? ThemePalette.load(Data(contentsOf: Self.repo("design/themes.json"))) }
            if router == nil { router = try? KeyRouter(Data(contentsOf: Self.repo("app/src/keys.json"))) }
        #endif
        phase = .loading("Starting rawflow…")
        let client: ServeClient
        do {
            if let old = self.client {
                self.client = nil
                client = try await ServeClient.restart(after: old) { try await ServeClient.start() }
            } else {
                client = try await ServeClient.start()
            }
        } catch ServeError.protocolMismatch {
            phase = .engine(.mismatch)
            return
        } catch {
            phase = .engine(.stopped(lastStderr: String(describing: error)))
            return
        }
        self.client = client
        Task { [weak self] in
            for await event in client.events { self?.handle(event) }
        }
        do {
            if case .string(let theme)? = try await client.settingsGet()["theme"] { themeSetting = theme }
            phase = .loading("Preparing library…")
            // Progress arrives as `job_progress`; the call returns at the job's end.
            try await client.waitJob(try await client.libraryMigrateV1(MigrateReq(dryRun: false)))
            let panel = try await client.editPanel()
            self.panel = panel
            labelWidth = PanelView.labelWidth(panel)
            schedule = RenderSchedule(gpu: try await client.previewBackend().isGPU)
            await loadItems()
            phase = .ready
        } catch let ServeError.ipc(err) {
            phase = .failed(err.message, retry: true)  // E_LIBRARY_BUSY and a failed migration both offer Retry
        } catch {
            phase = .failed(String(describing: error), retry: true)
        }
    }

    #if DEBUG
        static func repo(_ path: String) -> URL {
            URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../\(path)")
        }
    #endif

    /// Restart and Retry (S14 §2.7 item 4): the old client is stopped first, then a new serve starts and the photo
    /// reopens. The document is in the library, so the last commit is kept.
    func restart() async {
        session = nil
        activate(nil)
        let reopen = current
        await start()
        if let reopen, phase == .ready { await open(reopen) }
    }

    /// Goes through the app delegate, which waits for serve's clean exit (`shutdown`).
    func quit() {
        NSApp.terminate(nil)
    }

    /// Quit (S14 §2.9 item 2): a pending nudge commit goes first, then stdin closes and the app waits up to 12 s
    /// for serve to exit before SIGTERM. With `--perf`, one JSON summary line goes to stdout (S14 §4).
    func shutdown() async {
        ticker.run(false)
        if schedule.flushCommit() { await commit(.edit) }
        if let perf {
            let line = perf.summary(serveStartMs: await client?.startMs) + "\n"
            FileHandle.standardOutput.write(Data(line.utf8))
        }
        _ = await client?.shutdown()
        client = nil
    }

    private func handle(_ event: ClientEvent) {
        switch event {
        case .serve(.jobProgress(let p)):
            if case .loading = phase { phase = .loading("Preparing library… \(p.done) of \(p.total)") }
        case .serve(.jobDone), .serve(.jobFailed), .serve(.serveReady), .serve(.photoHashed):
            break  // the waiting call gets a job's end
        case .serve(.libraryChanged(let c)):
            if c.folders { Task { await loadItems() } }
            if let hash, c.hashes.contains(hash) { Task { await rereadPhoto() } }
        case .serve(.settingsChanged(let changed)):
            if changed.keys.contains("theme"), let client {
                Task {
                    if case .string(let t)? = try? await client.settingsGet()["theme"] { themeSetting = t }
                }
            }
        case .serve(.previewNotice(let notice)):
            banner = notice.text
        case .stopped(let last):
            ticker.run(false)
            phase = .engine(.stopped(lastStderr: last))
        }
    }

    /// A core error from a library command: its message on the banner unless it is silent; `E_LIBRARY_BUSY` marks
    /// the view for a re-read once a later command succeeds.
    private func failed(_ error: any Error) {
        guard case ServeError.ipc(let err) = error else { return }
        if err.code == .eLibraryBusy { busySeen = true }
        if !err.silent {
            banner = err.message
            announce(err.message)
        }
    }

    private func succeeded() {
        guard busySeen else { return }
        busySeen = false
        Task { await reread() }
    }

    private func loadItems() async {
        guard let client else { return }
        do {
            let folder = try await client.localGet(LocalGetReq(key: "last_folder"))
            // `Query` has no serde defaults, so every field is sent.
            let filter = Filter(edited: nil, export: nil, flags: nil, kinds: nil, minRating: 0, offline: nil)
            items = try await client.libraryQuery(
                Query(
                    descending: false, filter: filter, folder: { if case .int(let i) = folder { Int(i) } else { nil } }(),
                    showPairedJpegs: false, sort: .captureTime))
            itemsError = nil
        } catch let ServeError.ipc(err) {
            itemsError = err.message
            if err.code == .eLibraryBusy { busySeen = true }
        } catch {
            itemsError = String(describing: error)
        }
    }

    func thumbnail(_ item: Item) async {
        guard thumbs[item.key] == nil, let client else { return }
        if let path = try? await client.libraryThumbnail(ThumbnailReq(key: item.key, kind: .base)), let image = NSImage(contentsOfFile: path) {
            thumbs[item.key] = image
        }
    }

    /// Reads the open view again: on window focus, after a busy command later succeeds, and when another front
    /// end changed this photo (S14 §2.12 item 3). An edit not yet committed keeps its document.
    func reread() async {
        guard phase == .ready else { return }
        await loadItems()
        await rereadPhoto()
    }

    /// The open photo's document, offline state and history.
    private func rereadPhoto() async {
        guard phase == .ready, let client, let hash, !schedule.editing, !uncommitted else { return }
        let version = docVersion
        do {
            let state = try await client.libraryState(HashReq(hash: hash))
            // The user may have started an edit, or undone one, while the state was on its way.
            guard !schedule.editing, !uncommitted, hash == self.hash, version == docVersion else { return }
            if let d = state.document.doc, d != doc {
                doc = d
                invalidate()
            }
            offline = state.offline
            await loadHistory()
        } catch {
            failed(error)
        }
    }

    // MARK: Opening a photo

    func open(_ item: Item) async {
        guard let client, let path = item.path else { return }
        if let session { try? await client.previewClose(PreviewCloseReq(session: session)) }
        current = item
        hash = item.key.hash
        uncommitted = false
        session = nil
        activate(nil)
        frame = nil
        histogram = nil
        history = []
        banner = nil
        opening = true
        offline = item.offline
        baseThumb = thumbs[item.key]
        defer { opening = false }
        do {
            if let hash {
                let state = try await client.libraryState(HashReq(hash: hash))
                doc = state.document.doc ?? .object(["v": .int(2)])
                offline = state.offline
                await loadHistory()
            }
            let opened = try await client.previewOpen(PreviewOpenReq(path: path, wb: .asShot))
            guard current?.key == item.key else {  // another photo was chosen meanwhile
                try? await client.previewClose(PreviewCloseReq(session: opened))
                return
            }
            session = opened
            activate(UInt64(opened))
            invalidate()
        } catch {
            failed(error)
        }
    }

    /// Makes `session` the one whose frames are drawn; the before frame of another session is gone.
    private func activate(_ session: UInt64?) {
        lanes.activate(session)
        beforeLanes.activate(session)
        before.reset()
        beforeFrame = nil
    }

    /// `E_PREVIEW_SESSION` (S14 §2.7 item 3): the engine lost the session, so the photo opens again with the
    /// current document. Once per loss: a second loss before a frame is drawn is left alone.
    private func reopenSession() async {
        guard !reopening, let client, let path = current?.path else { return }
        reopening = true
        do {
            let opened = try await client.previewOpen(PreviewOpenReq(path: path, wb: .asShot))
            session = opened
            activate(UInt64(opened))
            invalidate()
        } catch {
            failed(error)
        }
    }

    func setViewport(_ size: CGSize, scale: CGFloat) {
        let w = Int(size.width * scale)
        let h = Int(size.height * scale)
        let long = max(w, h)
        // S03 §3.3: the long edge is capped at 2560.
        let k = long > 2560 ? 2560 / Double(long) : 1
        let next = Self.view(width: max(1, Int(Double(w) * k)), height: max(1, Int(Double(h) * k)))
        guard next != viewport else { return }
        viewport = next
        invalidate()
    }

    /// The `preview::View` of a render: fit to `width × height` device pixels.
    private static func view(width: Int, height: Int) -> RawflowProtocol.View {
        RawflowProtocol.View(center: [0.5, 0.5], viewport: [width, height], zoom: .fit)
    }

    // MARK: Rendering (S14 §2.6)

    private func invalidate() {
        schedule.invalidate()
        ticker.run(true)
    }

    /// One display refresh: draws the `--perf` pixel time of the last committed frame, then runs the schedule.
    private func tick(_ now: Double, interval: Double) {
        if perf != nil {
            if let last = lastTick, interval > 0, now - last > 1.5 * interval { perf?.hitch() }
            if let at = pixelsAt { perf?.record(.sliderToPixels, (now - at) * 1000) }
        }
        pixelsAt = nil
        for action in schedule.tick(at: now) { run(action) }
        let more = schedule.needsTicks
        lastTick = more ? now : nil
        ticker.run(more)
    }

    private func run(_ action: RenderSchedule.Action) {
        switch action {
        case .render(let dragging): sendRender(dragging: dragging)
        case .histogram: Task { await fetchHistogram() }
        case .commit: Task { await commit(.edit) }
        }
    }

    private func sendRender(dragging: Bool) {
        guard let client, let session else { return }
        let input = inputAt
        inputAt = nil
        let (text, view, before) = (doc.text(), viewport, showBefore && !split)
        afterInFlight += 1
        Task {
            defer { afterInFlight -= 1 }
            do {
                let result = try await client.previewRender { id in
                    PreviewRenderReq(
                        before: before, clipHighlights: false, clipShadows: false, docJson: text, dragging: dragging,
                        requestId: id, session: session, view: view)
                }
                draw(result, dragging: dragging, input: input)
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
                if self.session == session { await reopenSession() }
            } catch {
                failed(error)
            }
        }
    }

    private func draw(_ result: FrameResult, dragging: Bool, input: Double?) {
        guard let copied = result.frames, let f = copied.frames.first,
            lanes.admit(session: f.session, kind: f.kind, requestId: f.requestId),
            let image = Self.image(copied, f)
        else { return }
        frame = image
        reopening = false
        if perf != nil {
            let t = result.timing
            let engine = Double(f.ms)
            perf?.record(.roundTrip, (t.replied - t.written) * 1000)
            perf?.record(.engine, engine)
            perf?.record(.handoff, (t.copied - t.written) * 1000 - engine)
            perf?.record(.copyOut, (t.copied - t.replied) * 1000)
            if let input { pixelsAt = input }
        }
        for action in schedule.frameDrawn(dragging: dragging) { run(action) }
        ticker.run(true)
        if split, !dragging { refreshBefore() }
    }

    /// What a before frame shows: the core's before document (geometry and optics ops only, S05 §2.14) in a
    /// session and a view. A slider change leaves it alone, so the before frame is not rendered again for one.
    private struct BeforeKey: Equatable, Sendable {
        let session: SessionId
        let view: RawflowProtocol.View
        let doc: EditDoc
    }

    /// After a settled after frame in split mode: asks the core for the before document and renders it when it,
    /// the view or the session changed. It goes only after the after frame is drawn, so it never supersedes that
    /// render on the engine's main lane; a superseded or dropped before render is asked again next time.
    private func refreshBefore() {
        guard let client, let session else { return }
        let (text, view) = (doc.text(), viewport)
        Task {
            let key: BeforeKey
            do {
                key = BeforeKey(
                    session: session, view: view, doc: try await client.editBeforeDoc(BeforeDocReq(docJson: text)))
            } catch {
                return failed(error)
            }
            guard split, self.session == session, before.want(key, afterInFlight: afterInFlight) else { return }
            do {
                // `before: true` renders the same before document in the core (S03 §2 row 18), so the app never
                // re-encodes the document it was given.
                let result = try await client.previewRender { id in
                    PreviewRenderReq(
                        before: true, clipHighlights: false, clipShadows: false, docJson: text, dragging: false,
                        requestId: id, session: session, view: view)
                }
                if drawBefore(result) { before.drawn(key) } else { before.failed(key) }
            } catch {
                before.failed(key)
                failed(error)
            }
        }
    }

    private func drawBefore(_ result: FrameResult) -> Bool {
        guard let copied = result.frames, let f = copied.frames.first,
            beforeLanes.admit(session: f.session, kind: f.kind, requestId: f.requestId),
            let image = Self.image(copied, f)
        else { return false }
        beforeFrame = image
        return true
    }

    private static func image(_ copied: CopiedFrames, _ f: RingFrame) -> CGImage? {
        let size = f.width * f.height * 4
        guard f.pixelOffset + size <= copied.bytes.count else { return nil }
        let data = Data(copied.bytes[f.pixelOffset..<f.pixelOffset + size]) as CFData
        guard let provider = CGDataProvider(data: data), let space = CGColorSpace(name: CGColorSpace.sRGB) else {
            return nil
        }
        return CGImage(
            width: f.width, height: f.height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: f.width * 4,
            space: space, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
            provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    private func fetchHistogram() async {
        if let client, let session,
            let h = try? await client.previewHistogram(PreviewHistogramReq(docJson: doc.text(), session: session))
        {
            histogram = h
        }
        for action in schedule.histogramDone() { run(action) }
    }

    // MARK: Editing

    func value(_ control: PanelControl) -> Double {
        if let v = DocPath.get(doc, control.id)?.number { return v }
        if case .slider(let d, _, _, _) = control.kind { return d ?? 0 }
        return 0
    }

    /// The value text of a slider: two decimals below a step of 1.
    static func format(_ v: Double, step: Double) -> String {
        step < 1 ? String(format: "%.2f", v) : String(format: "%.0f", v)
    }

    private func now() -> Double { CACurrentMediaTime() }

    /// Input stamps the slider→pixels clock once per render (`--perf`).
    private func stampInput() {
        if perf != nil, inputAt == nil { inputAt = now() }
    }

    private func put(_ control: PanelControl, _ value: JSON?) {
        doc = DocPath.set(doc, control.id, value)
        docVersion += 1
        stampInput()
    }

    /// A slider gesture starts or ends (S14 §2.6 items 2 and 5).
    func gesture(_ active: Bool) {
        if active {
            schedule.begin()
        } else {
            schedule.release(at: now())
        }
        ticker.run(true)
    }

    /// A slider value from the native control: `dragging: true` while the gesture runs, false 150 ms after the
    /// last change or at release. A change outside a gesture (VoiceOver increment) counts as a nudge.
    func change(_ control: PanelControl, to value: Double) {
        put(control, .number(value))
        schedule.change(at: now())
        ticker.run(true)
    }

    /// Arrow keys on a focused slider: one panel step, ten with ⇧ (S10 §2.2); commits after 600 ms of quiet.
    func nudge(_ control: PanelControl, steps: Int) {
        guard case .slider(_, let hi, let lo, let step) = control.kind else { return }
        put(control, .number(Self.snap(value(control) + Double(steps) * step, lo: lo, hi: hi, step: step)))
        schedule.nudge(at: now())
        ticker.run(true)
    }

    /// A typed value (Enter in the value field): clamped to the panel range and snapped to its step, then
    /// committed at once. Text that is not a number changes nothing.
    func type(_ control: PanelControl, _ text: String) {
        guard case .slider(_, let hi, let lo, let step) = control.kind,
            let typed = Double(text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: "."))
        else { return }
        put(control, .number(Self.snap(typed, lo: lo, hi: hi, step: step)))
        schedule.set(at: now())
        ticker.run(true)
    }

    /// Clamps to the range and snaps to the step from `lo`; rounded to 1e-6 so 0.05 steps stay short in the JSON.
    static func snap(_ v: Double, lo: Double, hi: Double, step: Double) -> Double {
        let stepped = step > 0 ? lo + ((v - lo) / step).rounded() * step : v
        return (min(hi, max(lo, stepped)) * 1e6).rounded() / 1e6
    }

    /// Backspace or double-click: the panel default, or the field removed when the default is null; commits at once.
    func reset(_ control: PanelControl) {
        let value: JSON? =
            switch control.kind {
            case .slider(let d, _, _, _): d.map(JSON.number)
            case .switch(let d): .bool(d)
            case .choice(let d, _): .string(d)
            case .curve, .hsl, .splitTone, .crop, .rotate, .wbPicker, .auto: nil
            }
        put(control, value)
        schedule.set(at: now())
        ticker.run(true)
    }

    func setToggle(_ control: PanelControl, _ on: Bool) {
        put(control, .bool(on))
        schedule.set(at: now())
        ticker.run(true)
    }

    func setChoice(_ control: PanelControl, _ option: String) {
        put(control, .string(option))
        schedule.set(at: now())
        ticker.run(true)
    }

    private func commit(_ origin: Origin) async {
        defer { schedule.commitDone() }
        guard let client, let hash else { return }
        do {
            if try await client.libraryCommit(CommitReq(docJson: doc.text(), hash: hash, origin: origin, reason: nil)) {
                announce("Edit saved")
                await loadHistory()
            }
            uncommitted = false
            succeeded()
        } catch {
            uncommitted = true
            failed(error)
        }
    }

    func undo() { history(step: { try await $0.libraryUndo(HashReq(hash: $1)) }, said: "Undone") }
    func redo() { history(step: { try await $0.libraryRedo(HashReq(hash: $1)) }, said: "Redone") }
    func resetAll() { history(step: { try await $0.libraryReset(HashReq(hash: $1)) }, said: "Reset") }
    func restore(_ seq: Int) {
        history(step: { try await $0.libraryRestore(RestoreReq(hash: $1, seq: seq)) }, said: "Restored")
    }

    private func history(step: @escaping (ServeClient, String) async throws -> Bool, said: String) {
        guard let client, let hash else { return }
        Task {
            do {
                if try await step(client, hash) {
                    doc = try await client.libraryState(HashReq(hash: hash)).document.doc ?? doc
                    docVersion += 1
                    uncommitted = false
                    announce(said)
                    invalidate()
                    await loadHistory()
                }
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    private func loadHistory() async {
        guard let client, let hash else { return }
        do {
            let entries = try await client.libraryHistory(HashReq(hash: hash))
            var rows: [(HistoryEntry, String)] = []
            for e in entries {
                let req = OriginLabelReq(deviceName: nil, label: e.label, origin: e.origin, presetName: nil)
                rows.append((e, (try? await client.editOriginLabel(req)) ?? e.origin))
            }
            history = rows.map { (entry: $0.0, label: $0.1) }
            historyError = nil
        } catch let ServeError.ipc(err) {
            historyError = err.message
            if err.code == .eLibraryBusy { busySeen = true }
        } catch {}
    }

    func toggleBefore() {
        showBefore.toggle()
        if showBefore { split = false }
        invalidate()
    }

    /// The split mode on or off. Turning it on renders a settled after frame, after which the before frame goes.
    func toggleSplit() {
        split.toggle()
        if split { showBefore = false }
        invalidate()
    }

    func step(_ by: Int) {
        guard let current, let i = items.firstIndex(where: { $0.key == current.key }) else {
            if let first = items.first { Task { await open(first) } }
            return
        }
        let j = i + by
        guard items.indices.contains(j) else { return }
        Task { await open(items[j]) }
    }

    // MARK: --perf sweep (S14 §4)

    /// Sweeps Exposure at 120 changes a second for 3 s through the drag path, under an activity assertion so App
    /// Nap cannot stall it (K7b run 3). It ends like a drag, with one release, after putting the starting value
    /// back, so the photo's look is unchanged.
    func sweep() async {
        guard !sweeping, session != nil,
            let control = panel?.sections.flatMap(\.controls).first(where: { $0.id == "basic.exposure_ev" }),
            case .slider(_, let hi, let lo, let step) = control.kind
        else { return }
        sweeping = true
        let activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .latencyCritical], reason: "rawflow --perf sweep")
        defer {
            ProcessInfo.processInfo.endActivity(activity)
            sweeping = false
        }
        let before = DocPath.get(doc, control.id)
        let clock = ContinuousClock()
        let start = clock.now
        gesture(true)
        for i in 0..<360 {
            let phase = sin(Double(i) / 120 * 2 * .pi)  // one full swing a second
            change(control, to: Self.snap((lo + hi) / 2 + phase * (hi - lo) / 4, lo: lo, hi: hi, step: step))
            try? await clock.sleep(until: start + .microseconds(8333 * (i + 1)))
        }
        put(control, before)
        schedule.change(at: now())
        gesture(false)
    }

    // MARK: Keys and menus (S14 §2.13 item 5)

    /// The actions this slice runs; every other `keys.json` row keeps its menu item, disabled.
    static let built: Set<String> = [
        "edit.undo", "edit.redo", "photo.prev", "photo.next", "view.before_hold", "view.split", "edit.reset_all",
    ]

    func perform(_ action: String) {
        switch action {
        case "edit.undo": undo()
        case "edit.redo": redo()
        case "photo.prev": step(-1)
        case "photo.next": step(1)
        case "view.before_hold": toggleBefore()
        case "view.split": toggleSplit()
        case "edit.reset_all": resetAll()
        default: break
        }
    }

    func menu(_ action: String) {
        guard var router else { return }
        let route = router.menu(action, focus: fieldEditing ? .textField : .canvas, modalOpen: false, at: .now)
        self.router = router
        switch route {
        case .run: perform(action)
        case .toField(let edit): NSApp.sendAction(Self.selector(edit), to: nil, from: nil)
        case .ignore: break
        }
    }

    /// The responder action of a text field's standard edit.
    private static func selector(_ edit: FieldEdit) -> Selector {
        switch edit {
        case .undo: Selector(("undo:"))
        case .redo: Selector(("redo:"))
        case .selectAll: #selector(NSText.selectAll(_:))
        case .copy: #selector(NSText.copy(_:))
        case .paste: #selector(NSText.paste(_:))
        case .cut: #selector(NSText.cut(_:))
        }
    }

    func key(_ press: KeyPress, focus: KeyFocus) -> KeyPress.Result {
        guard var router else { return .ignored }
        let name: String =
            switch press.key {
            case .leftArrow: "ArrowLeft"
            case .rightArrow: "ArrowRight"
            case .upArrow: "ArrowUp"
            case .downArrow: "ArrowDown"
            case .return: "Enter"
            case .delete: "Backspace"
            default: press.characters.uppercased()
            }
        let combo = KeyCombo(
            key: name, command: press.modifiers.contains(.command), shift: press.modifiers.contains(.shift),
            option: press.modifiers.contains(.option), control: press.modifiers.contains(.control))
        let hit = router.route(combo, focus: focus, modalOpen: false, at: .now)
        self.router = router
        guard let hit, Self.built.contains(hit.action) else { return .ignored }
        perform(hit.action)
        return .handled
    }

    private func announce(_ text: String) {
        AccessibilityNotification.Announcement(text).post()
    }
}

/// One callback per display refresh while running (S14 §2.6 item 1), from the main screen's `CADisplayLink`.
@MainActor
final class DisplayTicker: NSObject {
    private let onTick: @MainActor (_ now: Double, _ interval: Double) -> Void
    private var link: CADisplayLink?

    init(_ onTick: @escaping @MainActor (_ now: Double, _ interval: Double) -> Void) {
        self.onTick = onTick
    }

    /// Starts or pauses the ticks. ponytail: the link follows `NSScreen.main` at creation; a window moved to a
    /// display with another refresh rate keeps the first screen's rate until relaunch.
    func run(_ on: Bool) {
        if on, link == nil, let screen = NSScreen.main {
            let link = screen.displayLink(target: self, selector: #selector(step(_:)))
            link.add(to: .main, forMode: .common)
            self.link = link
        }
        link?.isPaused = !on
    }

    @objc private func step(_ link: CADisplayLink) {
        onTick(CACurrentMediaTime(), link.duration)
    }
}
