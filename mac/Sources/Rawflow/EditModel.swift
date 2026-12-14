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
    unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    /// §2.14 "empty": photos exist but none is open.
    static let chooseText = "Choose a photo in the filmstrip, or press G for the grid."
    /// §2.14 "empty" with no photo in the library, until the Library slice (§7 Q6).
    static let noPhotosText = "No photos yet. Add a folder in rawflow's Library view."

    var panel: Panel?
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
    var sweeping = false
    /// A slider's value field is being typed in: menu ⌘Z and the rest go to the field (S10-A32).
    var fieldEditing = false
    /// The stored document is from a newer rawflow or cannot be read: the controls stay off until Reset.
    var stored: Stored = .ok
    enum Stored { case ok, newer, unreadable }
    /// A pending photo is being read (hashed) before it can be edited.
    var reading = false
    /// The Fine-tune fold under the Look section; kept across photos (Tauri `Edit.tsx`).
    var fineTune = false
    /// Why Auto chose this look, when the look is Auto's (`PhotoState.reason`).
    var autoReason: String?
    /// The adaptive panel's front and More lists from the core's run (S10 §2.4).
    var layout: PanelState?
    /// The panel's notice (promotion, Show everything, Reset layout) until Undo or Close.
    var panelNotice: String?
    /// Sections whose "More" is open: kept for the app run, never stored (S10-A21).
    var moreOpen: Set<String> = []
    /// Controls changed since the last commit; counted when the commit changes the photo (S10-A22).
    private var touched: Set<String> = []

    private var client: ServeClient? { app.client }
    private var phase: AppModel.Phase { app.phase }
    var items: [Item] { app.items }
    var itemsError: String? { app.itemsError }
    var thumbs: [ItemKey: NSImage] { app.thumbs }
    var perf: PerfLog? {
        get { app.perf }
        set { app.perf = newValue }
    }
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
    var busySeen = false
    /// The last `library_commit` failed (for example `E_LIBRARY_BUSY`), so the document here is newer than the
    /// library's; a re-read must not put the older one back. The next commit that succeeds clears it.
    private var uncommitted = false

    var emptyText: String { items.isEmpty && itemsError == nil ? Self.noPhotosText : Self.chooseText }

    /// Why the edit controls are off, or nil when they are on (Tauri `session.ts` disabled reasons).
    var disabled: String? {
        if current == nil { return Self.chooseText }
        if reading { return "Reading this photo…" }
        if hash == nil { return "This photo's file is not available." }
        switch stored {
        case .newer: return "This photo's edits are from a newer version, so the controls are off."
        case .unreadable:
            return "This photo's edits cannot be read, so the controls are off. Reset starts again from the original."
        case .ok: return opening ? "Loading this photo…" : nil
        }
    }

    /// The stored document, its status and Auto's reason from a photo state.
    private func take(_ state: PhotoState) {
        switch state.document {
        case .current: stored = .ok
        case .newer: stored = .newer
        case .unreadable: stored = .unreadable
        }
        doc = state.document.doc ?? .object(["v": .int(2)])
        offline = state.offline
        autoReason = state.lookSource == "auto" ? state.reason : nil
        requeryPresets()
    }

    // MARK: Start-up and stop (S14 §2.9)

    /// The panel and the preview backend, once serve is up.
    func load(_ client: ServeClient) async throws {
        let panel = try await client.editPanel()
        self.panel = panel
        // The panel works without its layout (the table's own front flags), so a failure here is shown, not fatal.
        do { show(try await client.editPanelState()) } catch { failed(error) }
        requeryPresets()
        schedule = RenderSchedule(gpu: try await client.previewBackend().isGPU)
    }

    /// Before a restart: the session is gone with the old serve. Returns the photo to open again.
    func detach() -> Item? {
        session = nil
        activate(nil)
        return current
    }

    /// Before quit: a pending nudge commit goes first.
    func flush() async {
        ticker.run(false)
        if schedule.flushCommit() { await commit(.edit) }
    }

    func stopped() {
        ticker.run(false)
    }

    /// Another front end, or a batch, changed photos; the open one is read again.
    func libraryChanged(_ c: LibraryChanged) {
        if let hash, c.hashes.contains(hash) { Task { await rereadPhoto() } }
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

    private func loadItems() async { await app.loadItems() }

    func thumbnail(_ item: Item) async { await app.thumbnail(item) }

    /// Reads the open view again: on window focus, after a busy command later succeeds, and when another front
    /// end changed this photo (S14 §2.12 item 3). An edit not yet committed keeps its document.
    func reread() async {
        guard phase == .ready else { return }
        await loadItems()
        await rereadPhoto()
    }

    /// The open photo's document, offline state and history.
    func rereadPhoto() async {
        guard phase == .ready, let client, let hash, !schedule.editing, !uncommitted else { return }
        let version = docVersion
        do {
            let state = try await client.libraryState(HashReq(hash: hash))
            // The user may have started an edit, or undone one, while the state was on its way.
            guard !schedule.editing, !uncommitted, hash == self.hash, version == docVersion else { return }
            let before = doc
            take(state)
            if doc != before { invalidate() }
            await loadHistory()
        } catch {
            failed(error)
        }
    }

    // MARK: Opening a photo

    func open(_ item: Item) async {
        guard let client else { return }
        if let session { try? await client.previewClose(PreviewCloseReq(session: session)) }
        current = item
        hash = item.key.hash
        touched = []
        stored = .ok
        autoReason = nil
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
        guard let path = item.path else {
            banner = "This photo's file is not available."
            return
        }
        do {
            // A pending photo is read first, so its edits have a key (Tauri `ensureHashed`).
            if hash == nil {
                reading = true
                defer { reading = false }
                if case .ensureHashed(let h)? = try await client.waitJob(
                    try await client.libraryEnsureHashed(EnsureHashedReq(path: path)))
                {
                    guard current?.key == item.key else { return }
                    hash = h
                }
            }
            if let hash {
                take(try await client.libraryState(HashReq(hash: hash)))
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
        lookLanes.activate(session)
        hoverLanes.activate(session)
        thumbPlan = LookThumbs()
        lookThumbs = [:]
        hoverFrame = nil
        hovering = nil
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
        pumpThumbs()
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
        touched.insert(control.id)
        doc = DocPath.set(doc, control.id, value)
        docVersion += 1
        stampInput()
        pumpThumbs()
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
        // A newer or unreadable stored edit is never written over; Reset is the way out.
        guard let client, let hash, stored == .ok else { return }
        let used = touched
        touched = []
        do {
            if try await client.libraryCommit(CommitReq(docJson: doc.text(), hash: hash, origin: origin, reason: nil)) {
                announce("Edit saved")
                if origin == .edit, !used.isEmpty {
                    do { try await client.editPanelUsed(PanelUsedReq(ids: used.sorted())) } catch { failed(error) }
                }
                await loadHistory()
            }
            uncommitted = false
            succeeded()
        } catch {
            touched.formUnion(used)
            uncommitted = true
            failed(error)
        }
    }

    // MARK: Adaptive panel (S10 §2.4): the rules are the core's; this only sends the change and shows the result.

    private func show(_ state: PanelState) {
        layout = state
        if let notice = state.notice { panelNotice = notice }
    }

    /// Whether a control shows before its section's "More".
    func isFront(_ id: String) -> Bool { layout?.sections.contains { $0.front.contains(id) } ?? false }

    /// Pin, Unpin, Show everything, Reset layout, or Undo of the notice.
    func panelChange(_ change: PanelChange, _ id: String? = nil) {
        guard let client else { return }
        Task {
            do {
                let state = try await client.editPanelChange(PanelChangeReq(change: change, id: id))
                if change == .undo { panelNotice = nil }
                show(state)
            } catch { failed(error) }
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
                    take(try await client.libraryState(HashReq(hash: hash)))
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

    /// Auto picks a look for this photo and says why (key A, the Auto card); one commit with origin auto.
    func auto() {
        guard let client, let hash, disabled == nil else { return }
        Task {
            if schedule.flushCommit() { await commit(.edit) }
            do {
                let a = try await client.workflowAuto(HashReq(hash: hash))
                let next = try JSON(encoding: a.doc)
                _ = try await client.libraryCommit(
                    CommitReq(docJson: next.text(), hash: hash, origin: .auto, reason: a.reason))
                guard hash == self.hash else { return }
                doc = next
                docVersion += 1
                uncommitted = false
                autoReason = a.reason
                app.notice = AppModel.Notice(text: a.reason, alert: false)
                announce(a.reason)
                invalidate()
                await loadHistory()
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
        let touchedBefore = touched  // the sweep is not the user's use of Exposure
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
        touched = touchedBefore
        schedule.change(at: now())
        gesture(false)
    }

    // MARK: Look panel (Tauri `LookPanel.tsx`): the shelves, search and which presets are shown are the core's.

    var shelves: PresetShelves?
    var shelf = "All"
    var query = ""
    /// Preset id → its card drawn on this photo; a card keeps its old image until the new one comes.
    var lookThumbs: [String: CGImage] = [:]
    /// The hovered preset on the whole photo, drawn over the main frame while the pointer is on its card.
    var hoverFrame: CGImage?
    /// The "Find a preset" field takes focus (key `go.preset_search`).
    var searchFocus = false
    private var thumbPlan = LookThumbs()
    /// Thumbs and hover keep their own drop rules, apart from the main lane's.
    private var lookLanes = LaneFilter()
    private var hoverLanes = LaneFilter()
    private var hovering: String?
    private var thumbTimer: Task<Void, Never>?

    /// The shown presets for the current shelf and search; also after a photo state, a favourite or hidden change.
    func requeryPresets() {
        guard let client else { return }
        let req = ShelfQueryReq(docPreset: DocPath.get(doc, "preset")?.string, query: query, shelf: shelf)
        Task {
            do {
                let found = try await client.presetShelfQuery(req)
                guard req.query == query, req.shelf == shelf else { return }  // a newer query is on its way
                shelves = found
                pumpThumbs()
            } catch {
                failed(error)
            }
        }
    }

    /// Asks for the next batch of card thumbs when `LookThumbs` allows; while it settles, looks again afterwards.
    private func pumpThumbs() {
        guard let client, let session, let shown = shelves?.shown else { return }
        // The core ignores preset and strength in the thumbs document, so they are not part of the key either.
        let key = DocPath.set(DocPath.set(doc, "preset", nil), "strength", nil).text()
        let ids = shown.filter { $0.state == .ok }.map(\.id)
        let batch = thumbPlan.next(key: key, ids: ids, now: now())
        guard !batch.isEmpty else {
            let wait = thumbPlan.remaining(at: now())
            guard wait > 0 else { return }
            thumbTimer?.cancel()
            thumbTimer = Task {
                try? await Task.sleep(for: .seconds(wait + 0.02))
                if !Task.isCancelled { pumpThumbs() }
            }
            return
        }
        let text = doc.text()
        Task {
            do {
                let result = try await client.previewLookThumbs { id in
                    PreviewLookThumbsReq(docJson: text, longEdge: 160, presetIds: batch, requestId: id, session: session)
                }
                // One admit for the reply, on its first frame: the frames of a reply share a request id.
                if self.session == session, let copied = result.frames, let first = copied.frames.first,
                    lookLanes.admit(session: first.session, kind: first.kind, requestId: first.requestId)
                {
                    for (id, f) in zip(batch, copied.frames) {
                        if let image = Self.image(copied, f) { lookThumbs[id] = image }
                    }
                }
            } catch {
                failed(error)
            }
            guard self.session == session else { return }  // a new session started its own plan
            thumbPlan.done(batch, key: key)
            pumpThumbs()
        }
    }

    /// The pointer is on a card (or left it): the preset on the whole photo, over the main frame.
    func hover(_ id: String?) {
        hovering = id
        guard let id else {
            hoverFrame = nil
            return
        }
        guard let client, let session, disabled == nil else { return }
        let text = doc.text()
        Task {
            do {
                let result = try await client.previewHover { rid in
                    PreviewHoverReq(docJson: text, presetId: id, requestId: rid, session: session)
                }
                guard hovering == id, self.session == session, let copied = result.frames,
                    let f = copied.frames.first,
                    hoverLanes.admit(session: f.session, kind: f.kind, requestId: f.requestId),
                    let image = Self.image(copied, f)
                else { return }
                hoverFrame = image
            } catch {
                failed(error)
            }
        }
    }

    /// A card was clicked: the preset is applied (one commit in the core), the pending edit going first.
    func applyPreset(_ entry: PresetEntry) {
        guard let client, let hash, disabled == nil, entry.state == .ok else { return }
        hovering = nil
        hoverFrame = nil
        Task {
            if schedule.flushCommit() { await commit(.edit) }
            do {
                let state = try await client.libraryApplyPreset(ApplyPresetReq(hash: hash, presetId: entry.id))
                guard hash == self.hash else { return }
                take(state)  // also asks the shelves again: the active card moves
                docVersion += 1
                uncommitted = false
                invalidate()
                await loadHistory()
                announce("\(entry.name) applied")
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    // MARK: Keys and menus (S14 §2.13 item 5)

    /// The actions this slice runs; every other `keys.json` row keeps its menu item, disabled.
    static let built: Set<String> = [
        "edit.undo", "edit.redo", "photo.prev", "photo.next", "view.before_hold", "view.split", "edit.reset_all",
        "edit.auto", "go.preset_search",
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
        case "edit.auto": auto()
        case "go.preset_search": searchFocus = true
        default: break
        }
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
