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

    var panel: Panel?
    var current: Item?
    var hash: String?
    var doc: JSON = .object(["v": .int(2)])
    /// The document's `curve` subtree, assigned only when it changes, so the curve row does not follow every slider.
    var curveDoc: JSON?
    /// Counts committed document changes (a commit, history, Auto), not drag ticks: the Explain popover refreshes on it.
    var docStamp = 0 {
        didSet {
            if case .step = hovering { hover(nil) }  // the step under a resting pointer is shown over the edit before
            notesSoon()
            closeupsSoon()
            focusMapSoon()
            fetchMarks()
            fetchMaskMarks()
            autoDocChanged()
            handSoon()
        }
    }
    var frame: CGImage?
    var baseThumb: NSImage?
    var opening = false
    var showBefore = false
    /// The frame on screen is the photo before its edits.
    private(set) var beforeShown = false
    /// The before/after split mode (key Y, the split button beside Before): the before frame left of the divider, the
    /// after frame right of it (S03 §2 row 18). The before toggle stays; turning one on turns the other off.
    var split = false
    var splitGeometry = SplitGeometry()
    /// The split's left half: the core's before document rendered on the main lane (`before: true`).
    var beforeFrame: CGImage?
    var histogram: Histogram?
    /// The histogram's clipping switches: the render marks the highlights or shadows that clip (`PreviewRenderReq`).
    var clipHighlights = false { didSet { if clipHighlights != oldValue { invalidate() } } }
    var clipShadows = false { didSet { if clipShadows != oldValue { invalidate() } } }
    /// The History list as the core gives it, newest first; nil until read.
    var history: [HistoryRow]?
    /// The part of the light (`CurveRow.parts`) whose places the photo shows, while the pointer is on its name.
    var litPart: Int? { didSet { if litPart != oldValue { invalidate() } } }
    /// It is a name under the curve: the part is of what the curve starts from, not of the finished photo.
    @ObservationIgnored var litOnCurve = false
    var historyError: String?
    @ObservationIgnored var historyAsks = 0
    /// The folded steps that are open, by `HistoryRow.key`.
    var openSteps: Set<Int> = []
    /// The History step whose name is being typed.
    var naming: StepNaming?
    @ObservationIgnored var namingTask: Task<Void, Never>?
    var banner: String?
    var offline = false
    var sweeping = false
    /// A slider's value field is being typed in: menu ⌘Z and the rest go to the field (S10-A32).
    var fieldEditing = false
    /// The stored document is from a newer rawflow or cannot be read: the controls stay off until Reset.
    var stored: Stored = .ok
    /// `unread`: `doc` is not this photo's yet, so nothing may be changed or saved.
    enum Stored { case ok, newer, unreadable, unread }
    /// A pending photo is being read (hashed) before it can be edited.
    var reading = false
    /// The right column's tab; kept across photos. Fine-tune shows each field's total over the preset.
    var panelTab: PanelTab = .fineTune {
        didSet {
            guard panelTab != oldValue else { return }
            if panelTab == .details { closeupsSoon() }
            guard panelTab == .fineTune else { return }
            hover(nil)  // a card's preview is not shown over the fine-tune values
            refreshFine()
        }
    }
    /// The core's fine-tune values by path (`edit_fine_tune`), read with the photo and after each commit, whatever tab is
    /// open: Look and Details show `fineMeta` too. A drag reads the live document instead (`value`).
    var fine: [String: FineField] = [:]
    var fineMeta: FineTune?
    var fineBusy = false
    /// Why Auto chose this look, when the look is Auto's (`PhotoState.reason`).
    var autoReason: String?
    /// The adaptive panel's front and More lists from the core's run (S10 §2.4).
    var layout: PanelState?
    /// The panel's notice (promotion, Show everything, Reset layout) until Undo or Close.
    var panelNotice: String?
    /// Whether the subject segmentation model is installed and available for Subject light.
    var subjectModelAvailable = false
    /// Sections whose "More" is open: kept for the app run, never stored (S10-A21).
    var moreOpen: Set<String> = []
    /// The open sections and Photo notes, kept for the app run. Light, White balance and Colour start open. "look" is the
    /// Look tab's Strength and the others are the Details groups: always in here, though Close-ups has its own `closeupsOpen`. "All details" starts closed.
    var openSections: Set<String> = [
        "look", "light", "wb", "colour", DetailsPanel.closeups, DetailsPanel.description, DetailsPanel.important,
    ]
    /// The white balance picker is on: a click on the photo picks (S10 §2.5).
    var picking = false {
        didSet {
            if picking { hover(nil) }  // the click is on the photo itself
            if picking != oldValue, viewPos != .fit { invalidate() }  // Fit while it is on, the view after
        }
    }
    /// How much the picker's loupe enlarges the photo under the pointer; scroll changes it.
    var pickZoom = 6.0
    /// The crop & rotate tool is on (rail, key R): the photo shows whole under it and `cropDraft` is the frame.
    var cropping = false
    /// The frame being drawn, as fractions of the whole picture (x, y, w, h).
    var cropDraft: [Double] = [0, 0, 1, 1]
    /// True while a straighten or transform control is moved (its `onEditingChanged` sets it): the finer alignment grid
    /// shows over the crop frame.
    var geometryMoving = false
    /// The document as the library has it while Crop & rotate is open. Cancel (Esc) restores its `geometry` op.
    var cropEntry = JSON.null
    /// Turns and flips asked before the tool opened and not answered yet: it opens after them, so they are no part of it.
    @ObservationIgnored var turning = 0
    @ObservationIgnored var cropWanted = false
    /// What Undo and Redo step through while the tool is open; none of it is in the photo's history.
    var cropSteps = UndoStack<CropStep>()
    /// The tool's state as the newest step left it; what differs from it is not a step yet.
    var cropBase = CropState()
    /// The pointer holds the frame or a handle: the drag is one step, taken at its end.
    @ObservationIgnored var cropDragging = false
    /// An odd turn whose picture is not on screen yet; a locked ratio is fitted again with it.
    @ObservationIgnored var cropTurned = false
    /// What opens once the tool has closed with its crop kept.
    @ObservationIgnored var afterCrop: (() -> Void)?
    /// Focus peek overlay toggle (rail `scope` button): off by default.
    var focusPeek = false
    /// Sharpness grid for the open photo while Focus peek is on; nil when off or before the reply arrives.
    var focusMap: FocusMap?
    @ObservationIgnored var focusTimer: Task<Void, Never>?
    /// The core's crop space (`preview_crop_frame`) of the frame on screen when it shows the whole turned picture,
    /// set with that frame; nil for a kept frame. Its `inscribed` is where the photo sits in the fitted frame.
    private(set) var shownCrop: CropFrame?
    /// The ratio menu's pick (`CropRatio.id`; "free" is no ratio) and Lock: nudges send the ratio while locked.
    var ratioId = "free"
    var locked = false
    /// The menu ratio the free frame has or snapped to (`CropNudge.ratio`); nil is "Free".
    var matchedRatio: String?
    /// The crop tool's lines: Draw a line and Guided.
    var level = LevelState()
    /// `DocPath.geometryKey` of the uncropped frame on screen: where a line is on it holds for that geometry only.
    private(set) var shownGeometry: String?
    /// Lock on Free keeps the shape the frame had when Lock went on.
    var lockFrac: Double?
    /// Controls changed since the last commit; counted when the commit changes the photo (S10-A22).
    var touched: Set<String> = []

    var client: ServeClient? { app.client }
    private var phase: AppModel.Phase { app.phase }
    var items: [Item] { app.items }
    var itemsError: String? { app.itemsError }
    var thumbs: [ItemKey: NSImage] { app.thumbs }
    var perf: PerfLog? {
        get { app.perf }
        set { app.perf = newValue }
    }
    var session: SessionId?
    var viewport = EditModel.view(width: 1600, height: 1067)
    /// Device pixels per point of the canvas (the viewport is capped at 2560), for pointer maths and the stand-in.
    var pointScale = 1.0
    /// The zoom and centre asked of the core (nil zoom = Fit); `shownPos` is what a render asks for.
    var viewPos = ViewPos.fit
    /// The view the frame on screen was rendered for; the stand-in transform runs from it to `shownPos`.
    private(set) var drawnPos = ViewPos.fit
    /// The open photo's size and orientation, for the zoom arithmetic (`library_metadata`).
    var meta: Meta?
    var schedule = RenderSchedule(gpu: false)
    private var lanes = LaneFilter()
    /// Before frames keep their own drop rule, so a newer after frame on the same lane never drops one.
    private var beforeLanes = LaneFilter()
    private var before = BeforeTracker<BeforeKey>()
    /// Counts document changes made here (edits, undo, redo, restore); a re-read that started before one is
    /// dropped, so it never puts back a document older than one already shown.
    var docVersion = 0 {
        // Before stays on after a click on its button, so a change must end it, or a slider would seem to do nothing.
        didSet { if showBefore, docVersion != oldValue { showBefore = false } }
    }
    /// Bumped by every document change that is not the curve's own (open, history, Auto, a slider); a curve reply
    /// asked of an older epoch, or of another photo, is dropped.
    var epoch = EditEpoch()
    /// After renders sent and not answered yet; a before render waits until none is (`BeforeTracker`).
    var afterInFlight = 0
    @ObservationIgnored lazy var ticker = DisplayTicker { [weak self] now, interval in
        self?.tick(now, interval: interval)
    }
    /// The first input since the last render was sent, and the input time of the newest drawn frame waiting for
    /// the next display refresh (`--perf` slider→pixels).
    var inputAt: Double?
    private var pixelsAt: Double?
    private var lastTick: Double?
    /// One reopen per `E_PREVIEW_SESSION` until a frame is drawn again.
    private var reopening = false
    /// A command answered `E_LIBRARY_BUSY`; the next success re-reads the open view (S09 §2.6, S14 §2.12 item 3).
    var busySeen = false
    /// The last `library_commit` failed (for example `E_LIBRARY_BUSY`), so the document here is newer than the
    /// library's; a re-read must not put the older one back. The next commit that succeeds clears it.
    var uncommitted = false

    /// Why the edit controls are off, or nil when they are on (Tauri `session.ts` disabled reasons).
    var disabled: String? {
        if current == nil { return Self.chooseText }
        if reading { return "Reading this photo…" }
        if hash == nil { return "This photo's file is not available." }
        if let key = current?.key, app.batchKeys.contains(key) { return "This photo is being changed with the others…" }
        switch stored {
        case .newer: return "This photo's edits are from a newer version, so the controls are off."
        case .unreadable:
            return "This photo's edits cannot be read, so the controls are off. Reset starts again from the original."
        case .unread where !opening: return openFailure ?? "This photo's edits could not be read, so the controls are off."
        case .ok, .unread: return opening ? "Loading this photo…" : versionSteps > 0 ? "Opening this version…" : nil
        }
    }

    /// The loading clock's stage of the photo being opened, kept by the Edit view.
    var openStage = LoadPhase.Stage.hidden
    /// The controls look off. A photo that opens fast never shows it; until it does, the panel takes no input either
    /// (`PanelView`), because `disabled` holds from the first moment.
    var controlsOff: Bool { disabled != nil && (!waiting || openStage != .hidden) }
    /// A photo or a version is being opened.
    var waiting: Bool { opening || versionSteps > 0 }
    /// A reason that waiting will not end; nil while a photo opens.
    var offReason: String? { current == nil || waiting ? nil : disabled }
    /// Why the open photo could not be opened; the canvas shows it when it has no picture.
    private(set) var openFailure: String?
    /// The Auto button whose request is running.
    var autoEditing: AutoEdit?
    enum AutoEdit: Equatable { case fix(AutoScope), back(AutoPartId) }
    /// What the last Auto did (`autoShown`), and the hand-set values each Auto button would replace.
    var autoList: AutoList?
    var autoHand: [AutoScope: AutoReplaces] = [:]
    @ObservationIgnored var handTimer: Task<Void, Never>?
    /// "Which do you prefer?" while its sheet is open, and whether Fine-tune offers it (nil: not asked yet).
    var prefer: PreferModel?
    var offer: Bool?
    /// The photo Auto is picking a look for; the next photo's Auto may start meanwhile.
    var autoHash: String?
    /// Auto look, light and noise steps on the way, those of photos left since too.
    @ObservationIgnored var autosRunning = 0

    /// The stored document, its status and Auto's reason from a photo state.
    func take(_ state: PhotoState) {
        switch state.document {
        case .current: stored = .ok
        case .newer: stored = .newer
        case .unreadable: stored = .unreadable
        }
        let older = doc
        adopt(state.document.doc ?? .object(["v": .int(2)]))
        syncCurve()
        if doc != older {
            dropMaskWork()  // an ask or a drag of the masks that were there before
            epoch.bump()
            docStamp += 1
        }
        offline = state.offline
        autoReason = state.lookSource == "auto" ? state.reason : nil
        requeryPresets()
        refreshFine()
        handSoon()
    }

    /// The Details tab's rows (`library_details`) of the photo shown; nil until read, and cleared on a photo switch.
    var details: Details?
    var detailsFailed = false

    /// The Details filter's text; here because the arrows skip the rows it hides.
    var detailsFilter = ""

    /// The open photo's description as the core last gave it, and the fields still being saved, oldest first.
    var storedInfo: PhotoInfo?
    var unsavedInfo: [(id: Int, field: InfoField, text: String)] = []
    var infoSaves = 0
    var infoSaving: Task<String?, Never>?
    /// Why the description could not be read.
    var infoError: String?
    /// Fields of the open photo the core refused to save: its reason, and the text, which the next edit starts with.
    /// Kept here because a row goes away with its tab.
    var refusedInfo: [InfoField: (reason: String, text: String)] = [:]
    /// Goes up when `open` is asked, before it waits for the photo being left.
    @ObservationIgnored private var openAsks = 0
    /// Goes up with every `open`: the Details tab reads again even when the same photo was opened again.
    var openings = 0

    // MARK: Start-up and stop (S14 §2.9)

    /// The panel and the preview backend, once serve is up.
    func load(_ client: ServeClient) async throws {
        let panel = try await client.editPanel()
        self.panel = panel
        subjectModelAvailable = (try? await client.subjectModelAvailable()) ?? false
        // The panel works without its layout (the table's own front flags), so a failure here is shown, not fatal.
        do { show(try await client.editPanelState()) } catch { failed(error) }
        requeryPresets()
        if case .bool(let on)? = try? await client.localGet(LocalGetReq(key: "closeups_open")) { closeupsOpen = on }
        if case .bool(let on)? = try? await client.localGet(LocalGetReq(key: "loupe_on")) { loupeOn = on }
        schedule = RenderSchedule(gpu: try await client.previewBackend().isGPU)
    }

    /// Before a restart: the session is gone with the old serve. Returns the photo to open again.
    func detach() -> Item? {
        session = nil
        activate(nil)
        fine = [:]
        fineMeta = nil
        focusTimer?.cancel()
        focusTimer = nil
        focusMap = nil
        return current
    }

    /// The newest commit, which ends after all those before it; `flush` waits for it.
    @ObservationIgnored private var commitTask: Task<Void, Never>?

    /// What waits in a control is committed: the commit already under way ends first, then a pending one goes. The
    /// render ticker keeps running, so an edit made meanwhile still draws. An open crop tool closes and keeps its crop:
    /// whatever needs the photo saved (Copy, Paste, Auto, quit) takes it as it is shown.
    func flush() async {
        confirmCrop()
        for _ in 0..<40 where cropping { try? await Task.sleep(for: .milliseconds(5)) }  // an answer on its way
        keepCropNow()
        _ = await masksEnded()  // a stroke just painted
        await commitTask?.value
        await settle()
    }

    /// What waits is saved, and every commit on its way has ended. An open crop tool stays open.
    func settle() async {
        commitNow()
        await commitTask?.value
    }

    /// Auto, preset, undo and version steps on the way have ended, each with what it saves; `flush` waits only for
    /// commits already asked for. Auto waits for a held slider, so while one is held this does not wait for Auto.
    func stepsEnded() async {
        while autosRunning + wholeEdits + versionSteps > 0, !schedule.inGesture {
            try? await Task.sleep(for: .milliseconds(5))
        }
    }

    /// Before quit: the commit as `flush`, and the ticker stops.
    func shutdownFlush() async {
        endNaming(save: true)
        await namingTask?.value
        await flush()
        ticker.run(false)
    }

    func stopped() {
        ticker.run(false)
    }

    /// Another front end, or a batch, changed photos; the open one is read again.
    func libraryChanged(_ c: LibraryChanged) {
        guard let hash, c.hashes.contains(hash) else { return }
        Task { await rereadPhoto() }
        if storedInfo != nil { Task { await loadInfo() } }
    }

    /// A core error from a library command: its message on the banner unless it is silent; `E_LIBRARY_BUSY` marks
    /// the view for a re-read once a later command succeeds.
    func failed(_ error: any Error) {
        guard case ServeError.ipc(let err) = error else { return }
        if err.code == .eLibraryBusy { busySeen = true }
        if !err.silent {
            banner = err.message
            announce(err.message)
        }
    }

    func succeeded() {
        guard busySeen else { return }
        busySeen = false
        Task { await reread() }
    }

    private func loadItems() async { await app.loadItems() }

    /// Reads the open view again: on window focus, after a busy command later succeeds, and when another front
    /// end changed this photo (S14 §2.12 item 3). An edit not yet committed keeps its document.
    func reread() async {
        guard phase == .ready else { return }
        await loadItems()
        await rereadPhoto()
    }

    /// The open photo's document, offline state and history.
    func rereadPhoto() async {
        // Auto brings its own answer; its edit read here first would look like a change made meanwhile.
        guard phase == .ready, let client, let hash, !schedule.editing, !uncommitted, !masksPending, autoEditing == nil else { return }
        let version = docVersion
        do {
            let state = try await client.libraryState(HashReq(hash: hash))
            let list = await readVersions()
            // The user may have started an edit, or undone one, while the state was on its way.
            guard !schedule.editing, !uncommitted, !masksPending, autoEditing == nil, hash == self.hash, version == docVersion
            else { return }
            let before = doc
            take(state, list)
            if doc != before { invalidate() }
            await loadHistory()
        } catch {
            failed(error)
        }
    }

    // MARK: Opening a photo

    func open(_ item: Item) async {
        guard let client else { return }
        endRename(save: true)
        endNaming(save: true)
        // First, so the crop is kept, a gesture ends and what waits is saved while the old photo is still the open one.
        afterCrop = nil
        keepCropNow()
        confirmMasks()
        openAsks += 1
        if masksPending {
            let ask = openAsks
            opening = true  // no more changes while the last ones come
            if await !masksEnded(), ask == openAsks {
                app.say(.error, "Your last change to the masks took too long and was not saved.")
            }
            guard ask == openAsks else { return }  // another photo was chosen meanwhile
        }
        if schedule.inGesture { gesture(false) }
        resetTools()
        commitNow()
        opening = true  // from here on the controls are off: a change now would be the old photo's
        docVersion += 1  // and so would an answer still on its way
        defer {
            if current?.itemId == item.itemId {  // else the photo chosen after it is loading
                opening = false
                if stored == .unread {  // it did not open: the old photo's values must not show as its own
                    doc = .object(["v": .int(2)])
                    syncCurve()
                }
            }
        }
        if let session { try? await client.previewClose(PreviewCloseReq(session: session)) }
        current = item
        hash = item.key.hash
        (showBefore, beforeShown) = (false, false)  // a held `\` ends with the photo it was held on
        touched = []
        stored = .unread
        autoReason = nil
        uncommitted = false
        session = nil
        activate(nil)
        fine = [:]  // the last photo's values must not show over this one's document
        fineMeta = nil
        viewPos = .fit
        drawnPos = .fit
        meta = nil
        details = nil
        detailsFailed = false
        storedInfo = nil
        unsavedInfo = []
        refusedInfo = [:]
        infoError = nil
        openings += 1
        autoEditing = nil  // an Auto still running is for the photo left
        frame = nil
        histogram = nil
        focusTimer?.cancel()
        focusTimer = nil
        focusMap = nil
        notes = nil
        notesFailed = false
        tried = nil
        resetCloseups()
        (history, historyError, openSteps) = (nil, nil, [])
        versions = nil
        deletingVersion = nil
        banner = nil
        openFailure = nil
        offline = item.offline
        baseThumb = thumbs[item.key]
        guard let path = item.path else {
            banner = "This photo's file is not available."
            openFailure = banner
            return
        }
        Task {  // the zoom arithmetic needs the photo's size; Fit does not, so nothing waits for it
            let m = try? await client.libraryMetadata(MetadataReq(path: path))
            if current?.itemId == item.itemId { meta = m }
        }
        do {
            // A pending photo is read first, so its edits have a key (Tauri `ensureHashed`).
            if hash == nil {
                reading = true
                defer { reading = false }
                if case .ensureHashed(let h)? = try await client.waitJob(
                    try await client.libraryEnsureHashed(EnsureHashedReq(path: path)))
                {
                    guard current?.itemId == item.itemId else { return }
                    hash = h
                }
            }
            if let hash {
                await commitTask?.value  // the photo may be the one just left, or the one before it
                let state = try await client.libraryState(HashReq(hash: hash))
                guard hash == self.hash else { return }  // another photo was chosen meanwhile
                take(state)
                uncommitted = false
                if let list = await readVersions(), hash == self.hash { versions = list }
                await loadHistory()
            }
            let opened = try await client.previewOpen(PreviewOpenReq(path: path, wb: .asShot))
            guard current?.itemId == item.itemId else {  // another photo was chosen meanwhile
                try? await client.previewClose(PreviewCloseReq(session: opened))
                return
            }
            session = opened
            activate(UInt64(opened))
            invalidate()
            notesSoon()
            closeupsSoon()
            focusMapSoon()
        } catch {
            if current?.itemId == item.itemId {
                openFailure = AppModel.errorText(error)
                (notesFailed, facesFailed) = (true, true)  // neither is read without a session
            }
            failed(error)
        }
    }

    /// Makes `session` the one whose frames are drawn; the before frame of another session is gone.
    private func activate(_ session: UInt64?) {
        // A render of the session before may still run the people model: nothing of the next one waits for it.
        afterInFlight = 0
        schedule.renderDone()
        lanes.activate(session)
        beforeLanes.activate(session)
        before.reset()
        beforeFrame = nil
        lookLanes.activate(session)
        hoverLanes.activate(session)
        explainLanes.activate(session)
        closeLanes.activate(session)
        thumbPlan = LookThumbs()
        lookThumbs = [:]
        lookThumbsFailed = []
        hoverFrame = nil
        hovering = nil
        (skippedMasks, nobodyFound, peopleLooked) = (0, false, false)
    }

    /// `E_PREVIEW_SESSION` (S14 §2.7 item 3): the engine lost the session, so the photo opens again with the
    /// current document. Once per loss: a second loss before a frame is drawn is left alone.
    private func reopenSession() async {
        guard !reopening, let client, let path = current?.path else { return }
        reopening = true
        do {
            draw(try await client.previewOpen(PreviewOpenReq(path: path, wb: .asShot)))
        } catch {
            failed(error)
        }
    }

    /// The photo goes on in a new session of its own.
    private func draw(_ opened: SessionId) {
        session = opened
        activate(UInt64(opened))
        invalidate()
        focusMapSoon()
        fetchMarks()
        fetchMaskMarks()
    }

    /// The people model was downloaded or removed: Subject light's row follows. The open photo gets a new session,
    /// because the engine keeps what it found, also "no people", for as long as a session is open.
    func subjectModelChanged() async {
        guard let client else { return }
        if let there = try? await client.subjectModelAvailable() { subjectModelAvailable = there }
        guard let old = session, let path = current?.path,
            let opened = try? await client.previewOpen(PreviewOpenReq(path: path, wb: .asShot))
        else { return }
        // Another photo, or a session made meanwhile, already sees the change.
        let stale = session == old
        if stale { draw(opened) }
        closeupsSoon()
        try? await client.previewClose(PreviewCloseReq(session: stale ? old : opened))
    }

    func setViewport(_ size: CGSize, scale: CGFloat) {
        let w = Int(size.width * scale)
        let h = Int(size.height * scale)
        let long = max(w, h)
        // S03 §3.3: the long edge is capped at 2560.
        let k = long > 2560 ? 2560 / Double(long) : 1
        pointScale = scale * k
        let next = Self.view(width: max(1, Int(Double(w) * k)), height: max(1, Int(Double(h) * k)))
        guard next != viewport else { return }
        viewport = next
        hoverFrame = nil  // rendered for the old viewport
        invalidate()
        if let hovering { hover(hovering) }
    }

    /// The `preview::View` of a render: fit to `width × height` device pixels.
    private static func view(width: Int, height: Int) -> RawflowProtocol.View {
        RawflowProtocol.View(center: [0.5, 0.5], viewport: [width, height], zoom: .fit)
    }

    /// Space is held on the canvas: shows the hand tool and drags pan even when another tool is active.
    var spaceHeld = false
    /// The keyboard is in the panel of Crop, Retouch or Masks, where Space presses the focused button.
    @ObservationIgnored var toolPanelFocused = false

    // MARK: Rendering (S14 §2.6)

    func invalidate() {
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
        case .commit:
            if !cropping { pumpThumbs() }
            sendCommit()
        }
    }

    private func sendRender(dragging: Bool) {
        guard let client, let session else { return schedule.renderDone() }
        let input = inputAt
        inputAt = nil
        // While the crop frame or Level is on, the core renders the whole turned picture (`uncropped`).
        let (text, shown, before, uncropped) = (doc.text(), shownPos, showBefore, self.uncropped)
        let (clipH, clipS) = (clipHighlights, clipShadows)
        let shownMask = shownMask
        let tones = dragging ? nil : litPart.map { CurveRow.range(of: $0) }
        let onCurve = tones != nil && litOnCurve
        let people = shownMask.map { MaskLayout.findsPeople(masks[$0]) } ?? false
        let view = wire(shown)
        let geometry = uncropped ? DocPath.geometryKey(doc) : nil
        afterInFlight += 1
        Task {
            defer {
                if self.session == session {
                    afterInFlight -= 1
                    schedule.renderDone()  // a newer document waiting in `dirty` goes at the next tick
                }
            }
            do {
                // The frame's crop space is asked beside the render and shown with it, so the two always match.
                async let space = cropSpace(client, session, text, geometry)
                let result = try await client.previewRender { id in
                    PreviewRenderReq(
                        before: before, clipHighlights: clipH, clipShadows: clipS, docJson: text, dragging: dragging,
                        requestId: id, session: session, showMask: shownMask, showTones: tones, tonesBeforeCurve: onCurve,
                        uncropped: uncropped, view: view)
                }
                draw(
                    result, dragging: dragging, input: input, shown: shown, space: await space, geometry: geometry,
                    before: before, people: people)
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
                if self.session == session { await reopenSession() }
            } catch {
                failed(error)
            }
        }
    }

    /// Whether a render shows the whole turned picture: the crop & rotate tool is on.
    var uncropped: Bool { cropping }
    private var lastSpace: (session: SessionId, key: String, frame: CropFrame)?

    /// The core's `preview_crop_frame` for an uncropped render (nil for a kept one): where the turned photo sits on
    /// the canvas, the picture's aspect and the ratio menu. Asked again only when the geometry changed.
    private func cropSpace(_ client: ServeClient, _ session: SessionId, _ text: String, _ key: String?) async
        -> CropFrame?
    {
        guard let key else { return nil }
        if let last = lastSpace, last.session == session, last.key == key { return last.frame }
        do {
            let space = try await client.previewCropFrame(PreviewHistogramReq(docJson: text, session: session))
            lastSpace = (session, key, space)
            return space
        } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
            return nil  // the render's own catch reopens the session
        } catch {
            failed(error)
            return nil
        }
    }

    /// `people`: the masks drawn include the shown one, which looks for people.
    private func draw(
        _ result: FrameResult, dragging: Bool, input: Double?, shown: ViewPos, space: CropFrame?, geometry: String?,
        before: Bool, people: Bool
    ) {
        guard let copied = result.frames, let f = copied.frames.first,
            lanes.admit(session: f.session, kind: f.kind, requestId: f.requestId),
            let image = Self.image(copied, f)
        else { return }
        frame = image
        if beforeShown != before { beforeShown = before }
        if !before {  // the before frame has no masks
            if skippedMasks != f.skippedMasks { skippedMasks = f.skippedMasks }
            if f.nobodyFound, !nobodyFound { nobodyFound = true }
            if people, !peopleLooked { peopleLooked = true }
        }
        if !laidStrokes.isEmpty, !masksPending { laidStrokes = [] }
        let turned = cropping && cropTurned && space != nil && shownCrop != nil && space?.aspect != shownCrop?.aspect
        shownCrop = space
        shownGeometry = geometry
        if turned { refitTurned() }
        drawnPos = shown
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
        let uncropped: Bool
    }

    /// After a settled after frame in split mode: asks the core for the before document and renders it when it,
    /// the view or the session changed. It goes only after the after frame is drawn, so it never supersedes that
    /// render on the engine's main lane; a superseded or dropped before render is asked again next time.
    private func refreshBefore() {
        guard let client, let session else { return }
        let (text, view, uncropped) = (doc.text(), wire(shownPos), self.uncropped)
        Task {
            let key: BeforeKey
            do {
                key = BeforeKey(
                    session: session, view: view, doc: try await client.editBeforeDoc(BeforeDocReq(docJson: text)),
                    uncropped: uncropped)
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
                        requestId: id, session: session, showMask: nil, showTones: nil, uncropped: uncropped, view: view)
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

    /// Holds a reply's bytes for as long as an image reads them.
    private final class Pixels { let bytes: [UInt8]; init(_ bytes: [UInt8]) { self.bytes = bytes } }

    /// The frame's pixels are read in place: the reply's array is kept alive by the image, not copied again.
    /// ponytail: relies on a native array's buffer staying put while unmutated and retained.
    nonisolated static func image(_ copied: CopiedFrames, _ f: RingFrame) -> CGImage? {
        let size = f.width * f.height * 4
        guard f.pixelOffset + size <= copied.bytes.count, let space = CGColorSpace(name: CGColorSpace.sRGB) else {
            return nil
        }
        let keep = Unmanaged.passRetained(Pixels(copied.bytes))
        guard let base = keep.takeUnretainedValue().bytes.withUnsafeBufferPointer({ $0.baseAddress }),
            let provider = CGDataProvider(
                dataInfo: keep.toOpaque(), data: base + f.pixelOffset, size: size,
                releaseData: { info, _, _ in if let info { Unmanaged<Pixels>.fromOpaque(info).release() } })
        else {
            keep.release()
            return nil
        }
        return CGImage(
            width: f.width, height: f.height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: f.width * 4,
            space: space, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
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

    var rotates = RotateQueue()
    /// A press of the panel row's Rotate is among the turns not applied yet.
    var rotateCounted = false

    var crop = NudgeQueue<CropHandle>()

    var curveChannel: CurveChannel = .luma
    /// The open channel's points (x, y in 0...1) and drawn line, as the core last answered.
    var curvePoints: [[Double]] = [[0, 0], [1, 1]]
    var curveSamples: [Double] = []
    var curveCanAdd = true
    /// The point the readout shows: the one pressed, dragged or focused.
    var curveActive: Int?
    /// The panel section whose curve has a point with the keyboard focus. `curveActive` can outlive that focus.
    var curveFocus: String?

    var curveDrag: CurveDrag?
    /// The newest place asked for and not sent yet; one `move` is in flight at most.
    var curveWant: CGPoint?
    /// Where the keys have taken the point, while their replies are on the way.
    var curveTarget: CGPoint?
    var curveBusy = false
    /// A read was asked for while a request was in flight; it goes when that one is done.
    var curveReadWanted = false

    /// Ends every tool of the photo or version being left: retouch, the masks, the picker, the curve gesture and Rotate presses, and
    /// crop & rotate, whose crop is dropped here: who keeps it closes the tool first (`keepCrop`, `keepCropNow`). Replies
    /// still on their way find the epoch changed or their queue reset, and are dropped.
    func resetTools() {
        endCurve()
        closeTool()
        dropMaskWork()
        retouchVisit += 1  // a spot still on its way belongs to the photo being left
        curveActive = nil
        if cropping {
            let restore = DocPath.op(cropEntry, "geometry")
            leaveCrop()
            if DocPath.op(doc, "geometry") != restore {
                doc = DocPath.setOp(doc, "geometry", restore)
            }
        }
        crop.reset()
        rotates.reset()
        rotateCounted = false
        cropWanted = false
        picking = false
        geometryMoving = false
        explainClose()
        (autoList, autoHand) = (nil, [:])
        epoch.bump()
    }

    /// The retouch tool is on (rail, key B). Each click, drag or slider gesture is one commit, as a slider's.
    var retouching = false
    /// What a click adds.
    var retouchMode = SpotKind.heal
    /// The spots' rings are drawn, and take the pointer.
    var retouchShown = true
    /// Where the spots lie on the shown output, from the core; moved here during a drag and asked again after it.
    var retouchMarks: RetouchMarks?
    /// Radius and soft edge of the next spot while none is selected.
    var nextBrush = (r: 0.01, feather: 0.5)
    /// A radius of 1 (`Spot.r`) as a fraction of the shown output's width, for the brush on screen.
    var brushUnit = 1.0
    var pickedSpot: Int?
    /// The `retouch` op when the tool opened, for Cancel.
    var retouchEntry: JSON?
    /// Goes up when the tool opens, is reset or cancelled or its photo is left: a click asked about before that adds nothing.
    var retouchVisit = 0
    var marksKey: MarksKey?
    @ObservationIgnored var marksBusy = false

    var spotDrag: SpotDrag?

    /// The Masks tool is on (rail, key M). Each stroke, drag, slider gesture or button is one commit.
    var masking = false
    var pickedMask: Int? { didSet { if pickedMask != oldValue, showMask { invalidate() } } }
    /// The selected mask is tinted on the photo. Goes on when a mask is added, off when one of its sliders moves.
    var showMask = false { didSet { if showMask != oldValue { invalidate() } } }
    /// A drag on the photo paints on the selected mask, or starts a new one.
    var brushing = false
    var erasing = false
    /// The brush: its radius as a fraction of the shown photo's width, and how much of it is soft.
    var maskBrush = (r: 0.05, soft: 0.5)
    /// The `local` op when the tool opened, for Cancel.
    var masksEntry: JSON?
    /// Where the handles are on the shown photo, from the core.
    var maskMarks: LocalMarks?
    var maskMarksKey: MaskMarksKey?
    @ObservationIgnored var maskMarksBusy = false
    /// The handle being dragged, and where the pointer has it, in fractions of the shown photo.
    var maskDrag: (mask: Int, grip: MaskLayout.Grip, at: CGPoint)?
    var laidStrokes: [LaidStroke] = []
    /// The masks of `doc`, decoded once for each `local` op.
    @ObservationIgnored var maskCache: (op: JSON?, masks: [LocalMask]) = (nil, [])
    /// Changes waiting for the one the core works on now.
    @ObservationIgnored var maskAsks: [MaskAsk] = []
    @ObservationIgnored var maskBusy = false
    /// A slider or handle is held; `maskReleased`: let go, but its last answer is still to come.
    @ObservationIgnored var maskHeld = false
    @ObservationIgnored var maskReleased = false
    /// Goes up when what was asked must not be applied any more.
    @ObservationIgnored var maskVisit = 0
    /// `RingFrame.skippedMasks` of the frame on screen.
    var skippedMasks: UInt8 = 0
    /// The people model found no one in the open photo.
    var nobodyFound = false
    /// The people model has been through the open photo.
    var peopleLooked = false
    /// People was pressed without its download.
    var peopleWanted = false

    /// Retouch or Masks is on: it has the photo's clicks and the right panel.
    var toolOpen: Bool { retouching || masking }
    var toolOnCanvas: Bool { toolOpen && !splitShown }

    /// Another tool opens, or the photo is left: the work is kept.
    func closeTool() {
        confirmRetouch()
        confirmMasks()
    }

    /// The commit still waiting goes now, with the photo and the document as they are at this moment: the photo is being
    /// left, or a tool opens.
    func commitNow() {
        if schedule.flushCommit() { sendCommit() }
    }

    func commit() async {
        sendCommit()
        await commitTask?.value
    }

    /// A commit of the open photo's document as it is now, sent once the one before it has ended: the library keeps the
    /// last one it gets. The crop tool's own work waits for the tool to close; what else changed under it is saved here.
    private func sendCommit() {
        dropUnusedHues()
        let text = savedDoc
        if cropping {
            noteCropStep()  // a slider came to rest
            guard !Self.sameEdit(text, cropEntry) else { return schedule.commitDone() }
            cropEntry = text
        }
        docStamp += 1
        // A newer or unreadable stored edit is never written over; Reset is the way out.
        guard let client, let hash, stored == .ok else { return schedule.commitDone() }
        let (req, used) = (CommitReq(docJson: text.text(), hash: hash, origin: .edit, reason: nil), touched)
        touched = []
        let before = commitTask
        commitTask = Task {
            await before?.value
            await send(req, used: used, client)
        }
    }

    /// Another command's commit, in its turn among these.
    func inTurn(_ step: @escaping () async throws -> Void) async throws {
        let before = commitTask
        let task = Task {
            await before?.value
            try await step()
        }
        commitTask = Task { _ = try? await task.value }
        try await task.value
    }

    /// Sends one commit. Its photo may be left before the answer: then nothing of the open one follows from it.
    private func send(_ req: CommitReq, used: Set<String>, _ client: ServeClient) async {
        defer { schedule.commitDone() }
        do {
            if try await client.libraryCommit(req) {
                announce("Edit saved")
                if req.origin == .edit, !used.isEmpty {
                    do { try await client.editPanelUsed(PanelUsedReq(ids: used.sorted())) } catch { failed(error) }
                }
                if req.hash == hash { await loadHistory() }
            }
            if req.hash == hash { uncommitted = false }
            succeeded()
        } catch {
            guard req.hash == hash else {
                if case ServeError.ipc(let err) = error, err.code == .eLibraryBusy { busySeen = true }
                return app.say(.error, "The last change to the photo before was not saved. \(AppModel.errorText(error))")
            }
            touched.formUnion(used)
            uncommitted = true
            failed(error)
        }
        if req.origin == .edit, req.hash == hash { refreshFine() }
    }

    /// Opens the photo and makes it the whole selection (a plain click, ← →); ⌘ and ⇧ clicks only change the selection.
    func pick(_ item: Item) {
        app.selection.selectOne(item.itemId, in: items)
        Task { await open(item) }
    }

    func step(_ by: Int) {
        guard let current, let i = items.firstIndex(where: { $0.key == current.key }) else {
            if let first = items.first { pick(first) }
            return
        }
        let j = i + by
        guard items.indices.contains(j) else { return }
        pick(items[j])
    }

    /// The photo's versions in tab order and the open one's slot; nil until read.
    var versions: PhotoVersions?
    /// Commands on the way that may put another edit in the document; the controls are off meanwhile.
    var versionSteps = 0
    @ObservationIgnored var versionTask: Task<Void, Never>?
    /// Undo, reset and preset steps on the way: a version command among them could show the wrong edit.
    @ObservationIgnored var wholeEdits = 0
    /// The version being renamed, and what is typed there.
    var renamingVersion: Int?
    var versionDraft = ""
    /// The version the delete dialog asks about.
    var deletingVersion: PhotoVersion?

    var shelves: PresetShelves?
    /// The last read of the shelves failed; `shelves` then holds the answer before it, if any.
    var shelvesFailed = false
    var shelf = "All"
    var query = ""
    /// Preset id → its card drawn on this photo; a card keeps its old image until the new one comes.
    var lookThumbs: [String: CGImage] = [:]
    var lookThumbsFailed: Set<String> = []
    /// The hovered preset or History step on the whole photo, drawn over the main frame while the pointer is on it.
    var hoverFrame: CGImage?
    /// The "Find a preset" field takes focus (key `go.preset_search`).
    var searchFocus = false
    var thumbPlan = LookThumbs()
    /// Thumbs and hover keep their own drop rules, apart from the main lane's.
    var lookLanes = LaneFilter()
    var hoverLanes = LaneFilter()
    var hovering: Hover?
    enum Hover: Equatable { case look(String), step(Int) }
    var thumbTimer: Task<Void, Never>?

    var explain: Explain?
    /// The HSL row's open tab; its "?" explains that tab.
    var hslTab: HslTab = .h
    /// The tones colour grading shows: a `group` of its sliders.
    var gradeTone = "Shadows"
    var explainAsk = ExplainAsk()
    var explainLanes = LaneFilter()
    var explainTimer: Task<Void, Never>?

    /// The open photo's notes; `focus` is nil until the photo has been checked.
    var notes: PhotoNotes?
    /// The last read of the notes failed.
    var notesFailed = false
    /// The photo whose focus check is running.
    var checking: String?
    /// Library's tile marks (`library_notes_summary`): the worst severity by photo hash.
    var noteMarks: [String: Severity] = [:]
    /// The control "Go to" asked for; the Fine-tune tab opens its section and scrolls to it, then clears this.
    var reveal: String?
    @ObservationIgnored var tried: String?
    @ObservationIgnored var notesTimer: Task<Void, Never>?

    /// The fold is open; kept in the library's local store, default open. Nothing is fetched unless it is on screen
    /// (`closeupsShown`).
    var closeupsOpen = true {
        didSet {
            guard closeupsOpen != oldValue else { return }
            let on = closeupsOpen
            if let client { Task { try? await client.localSet(LocalSetReq(key: "closeups_open", value: .bool(on))) } }
            closeupsSoon()
        }
    }
    /// The loupe follows the pointer; off by default (it renders on every hover), kept in the library's local store.
    var loupeOn = false {
        didSet {
            guard loupeOn != oldValue else { return }
            let on = loupeOn
            if let client { Task { try? await client.localSet(LocalSetReq(key: "loupe_on", value: .bool(on))) } }
            if on {
                closeupsSoon()
            } else {
                (loupe, loupePoint, loupeDirty) = (nil, nil, false)
            }
        }
    }
    /// The last loupe image stays when the pointer leaves the photo.
    var loupe: CGImage?
    var faces: [CloseFace] = []
    /// `previewFaces` has answered for this photo, so an empty list means no faces.
    var facesKnown = false
    var facesFailed = false
    var facesDoc: String?
    var loupePoint: [Double]?
    var loupeDirty = false
    var closeBusy = false
    var closeLanes = LaneFilter()
    @ObservationIgnored var closeupsTimer: Task<Void, Never>?

    func announce(_ text: String) {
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
