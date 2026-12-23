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
    private(set) var curveDoc: JSON?
    /// Counts committed document changes (a commit, history, Auto), not drag ticks: the Explain popover refreshes on it.
    private(set) var docStamp = 0 {
        didSet {
            notesSoon()
            closeupsSoon()
            focusMapSoon()
            fetchMarks()
        }
    }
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
    /// The histogram's clipping switches: the render marks the highlights or shadows that clip (`PreviewRenderReq`).
    var clipHighlights = false { didSet { if clipHighlights != oldValue { invalidate() } } }
    var clipShadows = false { didSet { if clipShadows != oldValue { invalidate() } } }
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
    /// The right column's tab; kept across photos. Fine-tune shows each field's total over the preset.
    var panelTab: PanelTab = .look {
        didSet {
            guard panelTab != oldValue, panelTab == .fineTune else { return }
            hover(nil)  // a card's preview is not shown over the fine-tune values
            refreshFine()
            refreshSuggested()
        }
    }
    /// The core's fine-tune values by path (`edit_fine_tune`), read when the tab opens and after each commit; a
    /// drag reads the live document instead (`value`).
    private(set) var fine: [String: FineField] = [:]
    private(set) var fineMeta: FineTune?
    private(set) var fineBusy = false
    /// Why Auto chose this look, when the look is Auto's (`PhotoState.reason`).
    var autoReason: String?
    /// The adaptive panel's front and More lists from the core's run (S10 §2.4).
    var layout: PanelState?
    /// Top 4 suggested control ids for the current trip folder (or device-wide fallback).
    private(set) var suggestedIds: [String] = []
    /// The panel's notice (promotion, Show everything, Reset layout) until Undo or Close.
    var panelNotice: String?
    /// Whether the subject segmentation model is installed and available for Subject light.
    var subjectModelAvailable = false
    /// Fine-tune slider descriptor for `normalize.subject_lift` (-1.0..+1.5 EV).
    static let subjectLightControl = PanelControl(
        fields: ["normalize.subject_lift"], front: true, group: nil, id: "normalize.subject_lift",
        kind: .slider(default: 0, hi: 1.5, lo: -1, step: 0.05), label: "Subject light", short: nil)
    /// Sections whose "More" is open: kept for the app run, never stored (S10-A21).
    var moreOpen: Set<String> = []
    /// The open sections, kept for the app run. Light and Colour start open (Tauri `Panel.tsx` OPEN); "look" is the Look
    /// tab's Strength, and the Details groups are always open: neither has a header to close.
    var openSections: Set<String> = [
        "look", "suggested", "light", "colour", DetailsPanel.description, DetailsPanel.important, DetailsPanel.all,
    ]
    /// The white balance picker is on: a click on the photo picks (S10 §2.5).
    var picking = false {
        didSet { if picking != oldValue, viewPos != .fit { invalidate() } }  // Fit while it is on, the view after
    }
    /// How much the picker's loupe enlarges the photo under the pointer; scroll changes it.
    var pickZoom = 6.0
    func pickZoom(by factor: Double) { pickZoom = min(16, max(2, pickZoom * factor)) }
    /// The crop & rotate tool is on (rail, key R): the photo shows whole under it and `cropDraft` is the frame.
    private(set) var cropping = false
    /// The frame being drawn, as fractions of the whole picture (x, y, w, h).
    private(set) var cropDraft: [Double] = [0, 0, 1, 1]
    /// True while a straighten or transform control is moved (its `onEditingChanged` sets it): the finer alignment grid
    /// shows over the crop frame.
    var geometryMoving = false
    /// The same flag, by the name the crop overlay reads.
    var straightening: Bool {
        get { geometryMoving }
        set { geometryMoving = newValue }
    }
    /// The photo's `geometry` op on entering Crop & rotate, restored on Cancel (Esc).
    private var cropEntryGeometry: JSON?
    /// True if a pre-crop edit was pending commit on entry and must still commit if Crop & rotate is cancelled.
    private var cropEntryPendingCommit = false
    /// Focus peek overlay toggle (rail `scope` button): off by default.
    var focusPeek = false
    /// Sharpness grid for the open photo while Focus peek is on; nil when off or before the reply arrives.
    private(set) var focusMap: FocusMap?
    @ObservationIgnored private var focusTimer: Task<Void, Never>?
    /// The core's crop space (`preview_crop_frame`) of the frame on screen when it shows the whole turned picture,
    /// set with that frame; nil for a kept frame. Its `inscribed` is where the photo sits in the fitted frame.
    private(set) var shownCrop: CropFrame?
    /// The ratio menu's pick (`CropRatio.id`; "free" is no ratio) and Lock: nudges send the ratio while locked.
    private(set) var ratioId = "free"
    private(set) var locked = false
    /// The menu ratio the free frame has or snapped to (`CropNudge.ratio`); nil is "Free".
    private(set) var matchedRatio: String?
    /// Lock on Free keeps the shape the frame had when Lock went on.
    private var lockFrac: Double?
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
    /// Device pixels per point of the canvas (the viewport is capped at 2560), for pointer maths and the stand-in.
    private var pointScale = 1.0
    /// The zoom and centre asked of the core (nil zoom = Fit); `shownPos` is what a render asks for.
    private(set) var viewPos = ViewPos.fit
    /// The view the frame on screen was rendered for; the stand-in transform runs from it to `shownPos`.
    private(set) var drawnPos = ViewPos.fit
    /// The open photo's size and orientation, for the zoom arithmetic (`library_metadata`).
    private(set) var meta: Meta?
    private var schedule = RenderSchedule(gpu: false)
    private var lanes = LaneFilter()
    /// Before frames keep their own drop rule, so a newer after frame on the same lane never drops one.
    private var beforeLanes = LaneFilter()
    private var before = BeforeTracker<BeforeKey>()
    /// Counts document changes made here (edits, undo, redo, restore); a re-read that started before one is
    /// dropped, so it never puts back a document older than one already shown.
    private var docVersion = 0
    /// Bumped by every document change that is not the curve's own (open, history, Auto, a slider); a curve reply
    /// asked of an older epoch, or of another photo, is dropped.
    private var epoch = EditEpoch()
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

    /// Why the edit controls are off, or nil when they are on (Tauri `session.ts` disabled reasons).
    var disabled: String? {
        if current == nil { return Self.chooseText }
        if reading { return "Reading this photo…" }
        if hash == nil { return "This photo's file is not available." }
        switch stored {
        case .newer: return "This photo's edits are from a newer version, so the controls are off."
        case .unreadable:
            return "This photo's edits cannot be read, so the controls are off. Reset starts again from the original."
        case .ok: return opening ? "Loading this photo…" : versionSteps > 0 ? "Opening this version…" : nil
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
    private(set) var autoEditing: AutoEdit?
    enum AutoEdit { case light, noise }
    /// The photo Auto is picking a look for; the next photo's Auto may start meanwhile.
    private var autoHash: String?
    var autoBusy: Bool { autoHash != nil && autoHash == hash }

    /// The stored document, its status and Auto's reason from a photo state.
    private func take(_ state: PhotoState) {
        switch state.document {
        case .current: stored = .ok
        case .newer: stored = .newer
        case .unreadable: stored = .unreadable
        }
        let older = doc
        doc = state.document.doc ?? .object(["v": .int(2)])
        syncCurve()
        if doc != older {
            epoch.bump()
            docStamp += 1
        }
        offline = state.offline
        autoReason = state.lookSource == "auto" ? state.reason : nil
        requeryPresets()
        refreshFine()
    }

    /// The Details tab's rows (`library_details`) of the photo shown; nil until read, and cleared on a photo switch.
    private(set) var details: Details?
    private(set) var detailsFailed = false

    /// Reads the details of the open photo; the Details tab asks when it shows or the photo (or its hash) changes. An
    /// answer for another photo is dropped, and a read cut off by the tab leaving is not a failure.
    func loadDetails() async {
        guard let client, let item = current, let path = item.path else { return }
        detailsFailed = false
        let asked = hash
        do {
            let read = try await client.libraryDetails(DetailsReq(hash: asked, path: path))
            if !Task.isCancelled, current?.itemId == item.itemId, hash == asked { details = read }
        } catch {
            if !Task.isCancelled, current?.itemId == item.itemId, hash == asked { detailsFailed = true }
        }
    }

    /// The Details filter's text; here because the arrows skip the rows it hides.
    var detailsFilter = ""
    /// The "All" rows the filter leaves.
    var detailsShown: [Detail2] {
        (details?.all ?? []).filter {
            detailsFilter.isEmpty || $0.label.localizedCaseInsensitiveContains(detailsFilter)
                || $0.value.localizedCaseInsensitiveContains(detailsFilter)
        }
    }

    /// The open photo's description as the core last gave it, and the fields still being saved, oldest first.
    private var storedInfo: PhotoInfo?
    private var unsavedInfo: [(id: Int, field: InfoField, text: String)] = []
    private var infoSaves = 0
    private var infoSaving: Task<String?, Never>?
    /// Why the description could not be read.
    private(set) var infoError: String?
    /// Fields of the open photo the core refused to save: its reason, and the text, which the next edit starts with.
    /// Kept here because a row goes away with its tab.
    private(set) var refusedInfo: [InfoField: (reason: String, text: String)] = [:]
    /// The description's rows are on screen, so a refusal shows there.
    var infoShown: Bool { app.view == .edit && panelTab == .details && !cropping && !retouching }
    func dropRefused(_ field: InfoField) { refusedInfo[field] = nil }
    /// Goes up with every `open`: the Details tab reads again even when the same photo was opened again.
    private var openings = 0
    var detailsKey: String { "\(openings) \(hash ?? current?.path ?? "")" }
    /// The description shown, with what is not saved yet; nil until read, and nothing can be edited before that.
    var info: PhotoInfo? { storedInfo.map { unsavedInfo.reduce($0) { $1.field.set($1.text, in: $0) } } }

    /// Reads the open photo's description; an answer for another photo is dropped, as in `loadDetails`.
    func loadInfo() async {
        guard let client, let asked = hash else { return }
        infoError = nil
        do {
            let read = try await client.libraryInfoGet(HashReq(hash: asked))
            if !Task.isCancelled, hash == asked { storedInfo = read }
        } catch {
            if !Task.isCancelled, hash == asked { infoError = AppModel.errorText(error) }
        }
    }

    /// Shows one field of the photo `asked` at once and saves it after the saves before it, on a record read just then:
    /// the core replaces the whole record. Returns why it failed; that is a toast too when its row is not on screen, and
    /// only a toast for a photo no longer open.
    func saveInfo(_ field: InfoField, _ text: String, of asked: String) async -> String? {
        guard let client else { return refuse(field, text, of: asked, "rawflow is not running. Restart it and try again.") }
        infoSaves += 1
        let id = infoSaves
        if hash == asked { unsavedInfo.append((id, field, text)) }
        let before = infoSaving
        let save = Task { () -> String? in
            _ = await before?.value
            defer { unsavedInfo.removeAll { $0.id == id } }
            do {
                let next = field.set(text, in: try await client.libraryInfoGet(HashReq(hash: asked)))
                try await client.libraryInfoSet(InfoSetReq(hash: asked, info: next))
                let read = (try? await client.libraryInfoGet(HashReq(hash: asked))) ?? next  // the core tidies the text
                if hash == asked { (storedInfo, refusedInfo[field]) = (read, nil) }
                return nil
            } catch {
                return refuse(field, text, of: asked, AppModel.errorText(error))
            }
        }
        infoSaving = save
        return await save.value
    }

    private func refuse(_ field: InfoField, _ text: String, of asked: String, _ reason: String) -> String? {
        guard hash == asked else {
            app.say(.error, "The \(field.label.lowercased()) of the photo before was not saved. \(reason)")
            return nil
        }
        refusedInfo[field] = (reason, text)
        if !infoShown { app.say(.error, "The \(field.label.lowercased()) was not saved. \(reason)") }
        return reason
    }

    /// Asks the core for the fine-tune values of the document shown. One request at a time; a reply is applied
    /// only to the document it was asked of, else the document is asked again, except mid-drag (the commit at the
    /// release asks). Only while the Fine-tune tab is open, and never from a drag tick.
    private func refreshFine() {
        guard panelTab == .fineTune, !fineBusy, let client, let asked = hash else { return }
        fineBusy = true
        let text = doc
        Task {
            var reply: FineTune?
            do { reply = try await client.editFineTune(FineTuneReq(docJson: text.text())) } catch { failed(error) }
            fineBusy = false
            if doc == text, hash == asked {
                if let reply {
                    fineMeta = reply
                    fine = Dictionary(reply.fields.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
                }
            } else if !schedule.dragging {
                refreshFine()
            }
        }
    }

    /// The panel's suggested controls, resolved against the panel table and excluding Crop-tool controls.
    var suggestedControls: [PanelControl] {
        guard let all = panel?.sections.flatMap(\.controls) else { return [] }
        return suggestedIds.compactMap { id in
            all.first { $0.id == id && !SectionView.isHiddenInPanel($0) }
        }
    }

    /// A section's controls in the core's layout order; unknown ids and the controls shown elsewhere are left out.
    func controls(_ section: PanelSection, _ list: KeyPath<SectionLayout, [String]>) -> [PanelControl] {
        let items: [PanelControl]
        if let layout = layout?.sections.first(where: { $0.id == section.id }) {
            items = layout[keyPath: list].compactMap { id in section.controls.first { $0.id == id } }
        } else {
            items = section.controls.filter { list == \.front ? $0.front : !$0.front }
        }
        return items.filter { !SectionView.isHiddenInPanel($0) }
    }

    /// Where ↑ and ↓ can go in the open tab, in the order `PanelView` draws it. Asked at the press, so it is never stale.
    var panelStops: [PanelStops] {
        if panelTab == .details { return detailsStops }
        guard let panel, !controlsOff else { return [] }
        switch panelTab {
        case .details: return []
        case .history: return [PanelStops(id: "history", controls: history.map { String($0.entry.seq) })]
        case .look:
            let off = DocPath.get(doc, "preset") == nil
            return [PanelStops(id: "look", controls: off ? [] : [panel.strength.id])]
        case .fineTune: break
        }
        var all = panel.sections.filter { SectionView.hasVisibleControls($0) }.map { section in
            var ids = controls(section, \.front).flatMap(stops)
            if section.id == "light", subjectModelAvailable { ids.append(Self.subjectLightControl.id) }
            let more = controls(section, \.more)
            if !more.isEmpty { ids.append(SectionView.more) }
            if moreOpen.contains(section.id) { ids += more.flatMap(stops) }
            return PanelStops(id: section.id, controls: ids)
        }
        let suggested = suggestedControls
        if !suggested.isEmpty { all.insert(PanelStops(id: "suggested", controls: suggested.flatMap(stops)), at: 0) }
        return all
    }

    /// The Details rows; reading and copying work also while the controls are off.
    private var detailsStops: [PanelStops] {
        guard current != nil else { return [] }
        let fields = info == nil ? [] : InfoField.allCases.map(\.rawValue)
        let about = PanelStops(
            id: DetailsPanel.description, controls: fields + [DetailsPanel.rating, DetailsPanel.flag])
        guard let details else { return [about] }
        return [
            about,
            PanelStops(id: DetailsPanel.important, controls: [DetailsPanel.copyAll] + details.important.map(\.label)),
            PanelStops(id: DetailsPanel.all, controls: detailsShown.map(\.label)),
        ]
    }

    /// A row's stops: its own, and its sliders'. A control the preset holds takes no focus.
    private func stops(_ control: PanelControl) -> [String] {
        func free(_ sliders: [PanelControl]) -> [String] { sliders.filter { !locked($0) }.map(\.id) }
        return switch control.kind {
        case .hsl(let tabs): [control.id] + free(tabs.first { $0.id == hslTabId }?.controls ?? [])
        case .splitTone(let sliders): free(sliders)
        default: free([control])
        }
    }

    /// Trip folder id of the open photo: the active folder filter, or the library folder containing its path.
    private var currentFolderId: Int? {
        if let f = app.folder { return f }
        guard let path = current?.path else { return nil }
        return app.folders.first { folder in
            let prefix = folder.path.hasSuffix("/") ? folder.path : folder.path + "/"
            return path.hasPrefix(prefix)
        }?.id
    }

    /// Asks the core for the top 4 suggested controls for this trip folder (with device-wide fallback).
    func refreshSuggested() {
        guard let client else { return }
        let fid = currentFolderId
        Task {
            if let ids = try? await client.editPanelSuggested(PanelSuggestedReq(folder: fid)),
                fid == currentFolderId
            {
                suggestedIds = ids
            }
        }
    }

    // MARK: Start-up and stop (S14 §2.9)

    /// The panel and the preview backend, once serve is up.
    func load(_ client: ServeClient) async throws {
        let panel = try await client.editPanel()
        self.panel = panel
        subjectModelAvailable = (try? await client.subjectModelAvailable()) ?? false
        // The panel works without its layout (the table's own front flags), so a failure here is shown, not fatal.
        do { show(try await client.editPanelState()) } catch { failed(error) }
        refreshSuggested()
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
        suggestedIds = []
        focusTimer?.cancel()
        focusTimer = nil
        focusMap = nil
        return current
    }

    /// A commit the tick started and that has not ended; `flush` waits for it.
    @ObservationIgnored private var commitTask: Task<Void, Never>?

    /// What waits in a control is committed: the commit already under way ends first, then a pending one goes. The
    /// render ticker keeps running, so an edit made meanwhile still draws.
    func flush() async {
        await commitTask?.value
        if schedule.flushCommit() { await commit(.edit) }
    }

    /// Before quit: the commit as `flush`, and the ticker stops.
    func shutdownFlush() async {
        ticker.run(false)
        await flush()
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

    /// Reads the open view again: on window focus, after a busy command later succeeds, and when another front
    /// end changed this photo (S14 §2.12 item 3). An edit not yet committed keeps its document.
    func reread() async {
        guard phase == .ready else { return }
        await loadItems()
        await rereadPhoto()
    }

    /// The open photo's document, offline state and history.
    func rereadPhoto() async {
        guard phase == .ready, let client, let hash, !schedule.editing, !uncommitted, !cropping else { return }
        let version = docVersion
        do {
            let state = try await client.libraryState(HashReq(hash: hash))
            let list = await readVersions()
            // The user may have started an edit, or undone one, while the state was on its way.
            guard !schedule.editing, !uncommitted, !cropping, hash == self.hash, version == docVersion else { return }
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
        let retouched = retouching
        endRename(save: true)
        resetTools()  // first, so a gesture ends (and its commit goes) while the old photo is still the open one
        if retouched { commitLeaving() }
        if let session { try? await client.previewClose(PreviewCloseReq(session: session)) }
        current = item
        hash = item.key.hash
        showBefore = false  // a held `\` ends with the photo it was held on
        touched = []
        stored = .ok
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
        frame = nil
        histogram = nil
        focusTimer?.cancel()
        focusTimer = nil
        focusMap = nil
        notes = nil
        notesFailed = false
        tried = nil
        resetCloseups()
        history = []
        versions = nil
        deletingVersion = nil
        banner = nil
        openFailure = nil
        opening = true
        offline = item.offline
        baseThumb = thumbs[item.key]
        refreshSuggested()
        defer { opening = false }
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
                take(try await client.libraryState(HashReq(hash: hash)))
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
            focusMapSoon()
            fetchMarks()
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
        pointScale = scale * k
        let next = Self.view(width: max(1, Int(Double(w) * k)), height: max(1, Int(Double(h) * k)))
        guard next != viewport else { return }
        viewport = next
        hoverFrame = nil  // rendered for the old viewport
        invalidate()
        if let id = hovering { hover(id) }
    }

    /// The `preview::View` of a render: fit to `width × height` device pixels.
    private static func view(width: Int, height: Int) -> RawflowProtocol.View {
        RawflowProtocol.View(center: [0.5, 0.5], viewport: [width, height], zoom: .fit)
    }

    // MARK: Zoom and pan (Tauri `session.ts`): the arithmetic is `ViewMath.swift`.

    /// What a render asks for: Fit while the crop tool or the picker is on (they sit on the whole picture).
    var shownPos: ViewPos { cropping || picking ? .fit : viewPos }
    /// Bumped on any key or tool change so the Edit action bar wakes immediately.
    private(set) var barPoke = 0
    func pokeActionBar() { barPoke += 1 }
    /// Space is held on the canvas: shows the hand tool and drags pan even when another tool is active.
    var spaceHeld = false
    /// The keyboard is in the crop or retouch panel, where Space presses the focused button.
    @ObservationIgnored var toolPanelFocused = false
    /// Zoom and pan are free: a photo is open and no tool is using the whole picture.
    var canZoom: Bool { disabled == nil && !cropping && !picking }
    /// Whether zooming out further is allowed (down to 0.25× Fit).
    var canZoomOut: Bool {
        guard canZoom else { return false }
        guard let g = geo() else { return true }
        let fit = fitScale(g.o, g.vw, g.vh)
        let r = shownPos.zoom ?? fit
        return r > ViewMath.minZoomRatio(fit: fit) * 1.001
    }
    /// Whether the currently shown zoom is larger than Fit (draggable to pan).
    var isZoomedIn: Bool {
        guard let z = shownPos.zoom, let g = geo() else { return false }
        return z > fitScale(g.o, g.vw, g.vh) * 1.001
    }
    /// "Fit" or "NN%" for the action bar.
    var zoomLabel: String { shownPos.zoom.map { "\(Int(($0 * 100).rounded()))%" } ?? "Fit" }

    private func wire(_ v: ViewPos) -> RawflowProtocol.View {
        RawflowProtocol.View(center: v.center, viewport: viewport.viewport, zoom: v.zoom.map { .ratio($0) } ?? .fit)
    }

    /// The output size and the viewport in device pixels; nil before the photo's size is known.
    private func geo() -> (o: Out, vw: Double, vh: Double)? {
        let g = Geometry(
            crop: DocPath.get(doc, "geometry.crop").flatMap(Self.rect), flipH: nil, flipV: nil,
            horizontal: DocPath.get(doc, "geometry.horizontal")?.number,
            rotate: DocPath.get(doc, "geometry.rotate")?.number.map { Int($0) },
            straighten: DocPath.get(doc, "geometry.straighten")?.number,
            vertical: DocPath.get(doc, "geometry.vertical")?.number)
        guard let o = outSize(meta, g) else { return nil }
        return (o, Double(viewport.viewport[0]), Double(viewport.viewport[1]))
    }

    /// The stand-in for the frame on screen until the one for `shownPos` arrives (scale about its centre, then
    /// shift, in points). Reads the document only while a render is pending, so a drag does not redraw the canvas.
    var standIn: (scale: Double, dx: Double, dy: Double)? {
        guard drawnPos != shownPos, let g = geo() else { return nil }
        return viewTransform(drawnPos, shownPos, g.o, g.vw, g.vh, dpr: pointScale)
    }

    private func setPos(_ v: ViewPos) {
        guard v != viewPos else { return }
        viewPos = v
        hoverFrame = nil  // rendered for the old view
        invalidate()
        if let id = hovering { hover(id) }
    }

    /// Z: Fit ↔ 100 %, centred.
    func zoomToggle() {
        guard canZoom else { return }
        pokeActionBar()
        setPos(ViewPos(zoom: viewPos.zoom == nil ? 1 : nil))
    }
    /// ⌘+: Fit → 100 %, else twice as much (snapping to Fit if crossing near it), up to the largest zoom.
    func zoomIn() {
        guard canZoom else { return }
        pokeActionBar()
        guard let z = viewPos.zoom else { return setPos(ViewPos(zoom: 1, center: viewPos.center)) }
        let next = min(ViewMath.maxZoom, z * 2)
        if let g = geo() {
            let fit = fitScale(g.o, g.vw, g.vh)
            if abs(next - fit) <= fit * 0.001 { return setPos(.fit) }
            setPos(ViewPos(zoom: next, center: clampCenter(viewPos.center, g.o, next, g.vw, g.vh)))
        } else {
            setPos(ViewPos(zoom: next, center: viewPos.center))
        }
    }
    /// ⌘−: half as much, down to `ViewMath.minFitFraction` × Fit (centred with margin below Fit).
    func zoomOut() {
        guard canZoom else { return }
        pokeActionBar()
        guard let g = geo() else {
            let next = max(ViewMath.minZoom, (viewPos.zoom ?? 1) / 2)
            return setPos(ViewPos(zoom: next, center: viewPos.center))
        }
        let fit = fitScale(g.o, g.vw, g.vh)
        let r = viewPos.zoom ?? fit
        let next = max(ViewMath.minZoomRatio(fit: fit), r / 2)
        if abs(next - fit) <= fit * 0.001 { return setPos(.fit) }
        setPos(ViewPos(zoom: next, center: clampCenter(viewPos.center, g.o, next, g.vw, g.vh)))
    }

    /// ⌘-scroll or pinch: zoom by `factor` about (px, py), points from the canvas centre.
    func zoomAt(factor: Double, px: Double, py: Double) {
        guard canZoom, let g = geo() else { return }
        pokeActionBar()
        setPos(RawflowKit.zoomAt(viewPos, g.o, g.vw, g.vh, factor: factor, px: px * pointScale, py: py * pointScale))
    }

    /// Scroll or drag: moves the view by (dx, dy) points; nothing at or below Fit.
    /// `force` allows panning while Space is held even if another tool is active.
    func panBy(dx: Double, dy: Double, force: Bool = false) {
        guard (force ? disabled == nil : canZoom), let g = geo() else { return }
        pokeActionBar()
        setPos(RawflowKit.panBy(viewPos, g.o, g.vw, g.vh, dx: dx * pointScale, dy: dy * pointScale))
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
        case .commit:
            if cropping {
                schedule.commitDone()
                return
            }
            pumpThumbs()
            commitTask = Task { await commit(.edit) }
        }
    }

    private func sendRender(dragging: Bool) {
        guard let client, let session else { return schedule.renderDone() }
        let input = inputAt
        inputAt = nil
        // While the crop frame or Level is on, the core renders the whole turned picture (`uncropped`).
        let (text, shown, before, uncropped) = (doc.text(), shownPos, showBefore, self.uncropped)
        let (clipH, clipS) = (clipHighlights, clipShadows)
        let view = wire(shown)
        let geometry = uncropped ? DocPath.geometryKey(doc) : nil
        afterInFlight += 1
        Task {
            defer {
                afterInFlight -= 1
                schedule.renderDone()  // a newer document waiting in `dirty` goes at the next tick
            }
            do {
                // The frame's crop space is asked beside the render and shown with it, so the two always match.
                async let space = cropSpace(client, session, text, geometry)
                let result = try await client.previewRender { id in
                    PreviewRenderReq(
                        before: before, clipHighlights: clipH, clipShadows: clipS, docJson: text, dragging: dragging,
                        requestId: id, session: session, uncropped: uncropped, view: view)
                }
                draw(result, dragging: dragging, input: input, shown: shown, space: await space)
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
                if self.session == session { await reopenSession() }
            } catch {
                failed(error)
            }
        }
    }

    /// Whether a render shows the whole turned picture: the crop & rotate tool is on.
    private var uncropped: Bool { cropping }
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

    private func draw(_ result: FrameResult, dragging: Bool, input: Double?, shown: ViewPos, space: CropFrame?) {
        guard let copied = result.frames, let f = copied.frames.first,
            lanes.admit(session: f.session, kind: f.kind, requestId: f.requestId),
            let image = Self.image(copied, f)
        else { return }
        frame = image
        let turned = cropping && locked && space != nil && shownCrop != nil && space?.aspect != shownCrop?.aspect
        shownCrop = space
        if turned {
            // rotate or flip changed the picture's shape: refit a locked ratio; a locked Free shape keeps the turned frame's
            if frac(ratioId) != nil { pickRatio(ratioId) } else { lockFrac = shape(cropDraft) }
        }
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
                        requestId: id, session: session, uncropped: uncropped, view: view)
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
    nonisolated private static func image(_ copied: CopiedFrames, _ f: RingFrame) -> CGImage? {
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

    // MARK: Editing

    /// The photo's own value of a fine-tune field, read from the live document (a switch is 0/1).
    private func currentOwn(_ f: FineField) -> Double? {
        if case .bool(let on)? = DocPath.get(doc, f.path) { return on ? 1 : 0 }
        return DocPath.get(doc, f.path)?.number
    }

    /// The knob position: with a fine-tune field the total over the preset, pinned to the track; else the document's
    /// value.
    func value(_ control: PanelControl) -> Double {
        if let f = fine[control.id], case .slider(_, let hi, let lo, _) = control.kind {
            return min(hi, max(lo, f.shown(own: currentOwn(f), lo: lo)))
        }
        if let v = DocPath.get(doc, control.id)?.number { return v }
        if case .slider(let d, _, _, _) = control.kind { return d ?? 0 }
        return 0
    }

    static func format(_ v: Double, step: Double) -> String { SliderText.format(v, step: step) }

    /// What a fine-tune slider shows besides its knob: the true total (it may pass the track), the tick, the
    /// spoken value and whether the preset holds it. Nil for a control without a field.
    /// The open photo as the library list has it, or with its own marks when a filter left it out. Found by its id: the
    /// key of a photo opened before it was hashed is out of date.
    private var listed: Item? {
        current.map { open in
            app.items.first { $0.itemId == open.itemId || $0.key == open.key } ?? app.marked(open)
        }
    }
    /// The open photo's current cull flag, kept in sync with the library list.
    var currentFlag: Flag { listed?.flag ?? .none }
    /// Its stars, likewise.
    var currentRating: Int { listed?.rating ?? 0 }

    struct FineRead: Equatable {
        let total: Double
        let text: String
        let tick: Double?
        let a11y: String
        let locked: Bool
        let own: Double?
    }

    private var hasPreset: Bool { fineMeta.map { $0.preset != nil && !$0.presetMissing } ?? false }

    func fineRead(_ control: PanelControl) -> FineRead? {
        guard let f = fine[control.id], case .slider(_, let hi, let lo, let step) = control.kind else { return nil }
        let own = currentOwn(f)
        let shown = f.shown(own: own, lo: lo)
        let total = Self.format(shown, step: step)
        let tick = hasPreset ? f.tick(lo: lo, hi: hi) : nil
        let signed: String? = own.flatMap { $0 == 0 ? nil : (($0 < 0 ? "-" : "+") + Self.format(abs($0), step: step)) }
        return FineRead(
            total: shown, text: total, tick: tick,
            a11y: tick == nil ? total : f.a11y(total: total, tick: Self.format(f.base, step: step), own: signed),
            locked: !f.live, own: own)
    }

    /// A switch's state with a fine-tune field: the total over the preset is on.
    func switchShown(_ control: PanelControl) -> Bool? {
        fine[control.id].map { $0.shown(own: currentOwn($0), lo: -.infinity) > 0 }
    }

    /// The preset holds this switch or slider ("From the preset"): changing own would change nothing.
    func switchLocked(_ control: PanelControl) -> Bool { fine[control.id]?.live == false }
    func locked(_ control: PanelControl) -> Bool { fine[control.id]?.live == false }

    private func now() -> Double { CACurrentMediaTime() }

    /// Input stamps the slider→pixels clock once per render (`--perf`).
    private func stampInput() {
        if perf != nil, inputAt == nil { inputAt = now() }
    }

    private func syncCurve() {
        let curve = DocPath.op(doc, "curve")
        if curve != curveDoc { curveDoc = curve }
    }

    private func put(_ control: PanelControl, _ value: JSON?) { put(control, [(path: control.id, value: value)]) }

    /// One change, written to every path it owns (a fine-tune field's own and its seed) as one document change.
    private func put(_ control: PanelControl, _ writes: [(path: String, value: JSON?)]) {
        touched.insert(control.id)
        for w in writes { doc = DocPath.set(doc, w.path, w.value) }
        syncCurve()
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        epoch.bump()
        stampInput()
        if !schedule.dragging { pumpThumbs() }  // while a slider is dragged it waits for the release
    }

    /// A slider gesture starts or ends (S14 §2.6 items 2 and 5).
    func gesture(_ active: Bool) {
        if active {
            schedule.begin()
        } else {
            schedule.release(at: now())
            pumpThumbs()
        }
        ticker.run(true)
    }

    /// A slider value from its control: `dragging: true` while the gesture runs, false 150 ms after the last change or at
    /// release. A change outside a gesture (VoiceOver increment) counts as a nudge. The knob glides, the document keeps
    /// stepped values: tenths of a step with `fine` (an Option-drag).
    func change(_ control: PanelControl, to value: Double, fine isFine: Bool = false) {
        guard case .slider(_, let hi, let lo, let full) = control.kind else { return }
        let step = isFine ? full / 10 : full
        if let f = fine[control.id] {
            let own = f.own(forPosition: value, lo: lo, hi: hi, step: step)
            guard own != currentOwn(f) else { return }  // a move inside one step: nothing changed
            putOwn(control, f, own)
        } else {
            let v = Self.snap(value, lo: lo, hi: hi, step: step)
            guard v != self.value(control) else { return }
            put(control, .number(v))
        }
        schedule.change(at: now())
        ticker.run(true)
    }

    /// A fine-tune field's own value, with its seed, in one document change.
    private func putOwn(_ control: PanelControl, _ f: FineField, _ own: Double) {
        put(control, f.writes(own: own).map { (path: $0.path, value: JSON?.some(.number($0.value))) })
    }

    /// Arrow keys on a focused slider: `steps` panel steps, a tenth with ⌘ (`PanelKey.step`). Added to the value as it is,
    /// so what was typed between two steps stays; commits after 600 ms of quiet.
    func nudge(_ control: PanelControl, steps: Double) {
        guard case .slider(_, let hi, let lo, let step) = control.kind else { return }
        if let f = fine[control.id] {
            putOwn(control, f, f.nudged(own: currentOwn(f), steps: 1, step: steps * step))
        } else {
            put(control, .number(Self.snap(value(control) + steps * step, lo: lo, hi: hi, step: 0)))
        }
        schedule.nudge(at: now())
        ticker.run(true)
    }

    /// A typed value (Return in the value field), a fine-tune field's total: kept as typed within the range, and committed
    /// at once.
    func enter(_ control: PanelControl, _ typed: Double) {
        guard case .slider(_, let hi, let lo, _) = control.kind else { return }
        if let f = fine[control.id] {
            putOwn(control, f, f.own(forPosition: typed, lo: lo, hi: hi, step: 0))
        } else {
            put(control, .number(Self.snap(typed, lo: lo, hi: hi, step: 0)))
        }
        schedule.set(at: now())
        ticker.run(true)
    }

    static func snap(_ v: Double, lo: Double, hi: Double, step: Double) -> Double {
        FineInput.snap(v, lo: lo, hi: hi, step: step)
    }

    /// Backspace, double-click or the context menu: every path the control owns (`fields`) is removed; commits at once.
    func reset(_ control: PanelControl) {
        touched.insert(control.id)
        for path in control.fields { doc = DocPath.set(doc, path, nil) }
        syncCurve()
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        epoch.bump()
        stampInput()
        pumpThumbs()
        schedule.set(at: now())
        ticker.run(true)
    }

    /// Reads a numeric geometry field (`geometry.straighten`, `geometry.vertical`, `geometry.horizontal`), default 0.
    func geometryValue(_ path: String) -> Double {
        DocPath.get(doc, path)?.number ?? 0
    }

    /// One value outside the panel's controls: a geometry field, or the retouch spots.
    private func putPath(_ path: String, _ value: JSON?) {
        doc = DocPath.set(doc, path, value)
        syncCurve()
        docVersion += 1
        docStamp += 1
        epoch.bump()
        stampInput()
        if !schedule.dragging { pumpThumbs() }
    }

    /// Writes a numeric geometry path (straighten, vertical, horizontal) through the throttled drag/nudge schedule.
    func setGeometry(_ path: String, to value: Double, lo: Double, hi: Double, step: Double) {
        let v = Self.snap(value, lo: lo, hi: hi, step: step)
        guard v != geometryValue(path) else { return }
        putPath(path, abs(v) < 1e-9 ? nil : .number(v))
        schedule.change(at: now())
        ticker.run(true)
    }

    /// Arrow keys on a geometry control, as `nudge`.
    func nudgeGeometry(_ path: String, steps: Double, lo: Double, hi: Double, step: Double) {
        let v = Self.snap(geometryValue(path) + steps * step, lo: lo, hi: hi, step: 0)
        guard v != geometryValue(path) else { return }
        putPath(path, abs(v) < 1e-9 ? nil : .number(v))
        schedule.nudge(at: now())
        ticker.run(true)
    }

    func nudgeGeometry(_ path: String, steps: Int, lo: Double, hi: Double, step: Double) {
        nudgeGeometry(path, steps: Double(steps), lo: lo, hi: hi, step: step)
    }

    /// A typed geometry value, as `enter`: `step` does not round it.
    func typeGeometry(_ path: String, _ text: String, lo: Double, hi: Double, step: Double) {
        guard let typed = SliderText.number(text) else { return }
        let v = Self.snap(typed, lo: lo, hi: hi, step: 0)
        putPath(path, abs(v) < 1e-9 ? nil : .number(v))
        schedule.set(at: now())
        ticker.run(true)
    }

    func resetGeometry(_ path: String) {
        guard DocPath.get(doc, path) != nil else { return }
        putPath(path, nil)
        schedule.set(at: now())
        ticker.run(true)
    }

    /// A whole-document change made here (rotate, flip, white balance pick): one commit with origin edit.
    private func replaced(_ next: JSON) {
        doc = next
        syncCurve()
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        epoch.bump()
        stampInput()
        pumpThumbs()
        schedule.set(at: now())
        ticker.run(true)
        refreshFine()
    }

    private var rotates = RotateQueue()
    /// A press of the panel row's Rotate is among the turns not applied yet.
    private var rotateCounted = false

    /// Turns the photo by `quarterTurns` × 90° (the core does the arithmetic); the pending edit commits first.
    /// `count` is the panel row's use of Rotate (the rail and the keys are not counted). One request is in flight:
    /// presses meanwhile add up and go as one, and a reply is applied only to the document it was asked of.
    func rotate(_ quarterTurns: Int, count: Bool = false) {
        guard disabled == nil else { return }
        if count { rotateCounted = true }
        rotates.add(quarterTurns)
        sendRotate()
    }

    private func sendRotate() {
        guard let client, let hash, let (turns, token) = rotates.next() else { return }
        Task {
            if !cropping, schedule.flushCommit() { await commit(.edit) }
            let (text, version) = (doc.text(), docVersion)
            let framed = framedDoc()
            var next: JSON?
            var turned: [Double]?
            do {
                next = try JSON(encoding: try await client.editRotate(RotateReq(docJson: text, quarterTurns: turns)))
                if let framed {
                    let reply = try JSON(
                        encoding: try await client.editRotate(RotateReq(docJson: framed.text, quarterTurns: turns)))
                    turned = Self.cropOf(reply)
                }
            } catch {
                failed(error)
            }
            guard rotates.done(token), hash == self.hash else { return }
            if let next {
                if version == docVersion {
                    if rotateCounted { touched.insert("geometry.rotate") }
                    rotateCounted = false
                    replaced(next)
                    followCrop(framed?.draft, turned)
                } else {
                    rotates.add(turns)  // something else changed the document: turn the current one
                }
            }
            sendRotate()
        }
    }

    /// A section header's Reset: the core's `edit_reset_group` drops that group's fields (Colour takes white balance
    /// with it); the pending edit commits first, and a reply for a document that changed meanwhile is dropped.
    func resetSection(_ id: String) {
        guard disabled == nil, let group = Group(rawValue: id) else { return }
        if cropping { cancelCrop() }
        Task {
            if schedule.flushCommit() { await commit(.edit) }
            _ = await resetGroup(group)
        }
    }

    /// The crop panel's Reset all: every geometry field and the frame, with the tool left open (Cancel still brings back
    /// what was there on entry).
    func resetGeometryTool() {
        guard cropping, disabled == nil else { return }
        rotates.reset()  // a turn on its way would turn the reset photo
        rotateCounted = false
        Task {
            guard await resetGroup(.geometry) else { return }
            followCrop(nil, nil)
            (ratioId, locked, lockFrac) = ("free", false, nil)
        }
    }

    /// False when it failed or the document changed meanwhile.
    private func resetGroup(_ group: RawflowProtocol.Group) async -> Bool {
        guard let client, let hash else { return false }
        let (text, version) = (doc.text(), docVersion)
        do {
            let next = try JSON(encoding: try await client.editResetGroup(ResetGroupReq(docJson: text, group: group)))
            guard hash == self.hash, version == docVersion else { return false }
            replaced(next)
            return true
        } catch {
            failed(error)
            return false
        }
    }

    /// Whether a flip (`geometry.flip_h` or `geometry.flip_v`) is on.
    func flipped(_ path: String) -> Bool { DocPath.get(doc, path) == .bool(true) }

    /// Flips the photo on one axis (the core's `edit_flip` also mirrors the crop); not counted as a use. The pending
    /// edit commits first, and a reply for a document that changed meanwhile is asked again of the current one.
    func flip(horizontal: Bool) {
        guard disabled == nil, let client, let hash else { return }
        let slot = openVersion?.slot
        Task {
            if !cropping, schedule.flushCommit() { await commit(.edit) }
            let (text, version) = (doc.text(), docVersion)
            let framed = framedDoc()
            do {
                let next = try JSON(encoding: try await client.editFlip(FlipReq(docJson: text, horizontal: horizontal)))
                var turned: [Double]?
                if let framed {
                    let reply = try JSON(
                        encoding: try await client.editFlip(FlipReq(docJson: framed.text, horizontal: horizontal)))
                    turned = Self.cropOf(reply)
                }
                guard hash == self.hash, slot == openVersion?.slot, framed == nil || cropping else { return }
                if version == docVersion {
                    replaced(next)
                    followCrop(framed?.draft, turned)
                } else {
                    flip(horizontal: horizontal)
                }
            } catch {
                failed(error)
            }
        }
    }

    /// While cropping: the frame being drawn and the document with it as `geometry.crop` (the core turns or flips
    /// that copy too, so the frame follows the picture); the committed document keeps its crop.
    private func framedDoc() -> (draft: [Double], text: String)? {
        guard cropping else { return nil }
        let draft = cropDraft
        let value: JSON? = draft == [0, 0, 1, 1] ? nil : .array(draft.map(JSON.number))
        return (draft, DocPath.set(doc, "geometry.crop", value).text())
    }

    private static func cropOf(_ doc: JSON) -> [Double] { DocPath.get(doc, "geometry.crop").flatMap(rect) ?? [0, 0, 1, 1] }

    /// Rotate or flip turned the stored crop with the picture: the frame being drawn follows it (`turned`, the core's
    /// answer for `draft`; the stored crop when the frame moved meanwhile), and a locked ratio is fitted again when
    /// the new shape's frame arrives (`draw`).
    private func followCrop(_ draft: [Double]?, _ turned: [Double]?) {
        guard cropping else { return }
        crop.reset()  // a nudge on its way is of the old frame
        cropDraft = (draft == cropDraft ? turned : nil) ?? storedCrop
        matchedRatio = nil
    }

    /// The white balance picker on or off (the panel button, the rail, key W; Esc cancels).
    func togglePicking() {
        pokeActionBar()
        if picking {
            picking = false
        } else if disabled == nil {
            picking = true
            if cropping { cancelCrop() }
            confirmRetouch()
        }
    }

    // MARK: Crop & rotate: the frame's arithmetic is the core's `edit_crop_nudge`.

    /// The crop & rotate tool on or off (rail, key R); turning it on turns the picker off. Off is Cancel.
    func toggleCropping() {
        pokeActionBar()
        if cropping { return cancelCrop() }
        guard disabled == nil else { return }
        confirmRetouch()  // first: a spot not saved yet is a pending commit, which the crop tool keeps
        cropEntryPendingCommit = schedule.editing
        cropEntryGeometry = DocPath.op(doc, "geometry")
        viewPos = .fit
        picking = false
        cropDraft = DocPath.get(doc, "geometry.crop").flatMap(Self.rect) ?? [0, 0, 1, 1]
        crop.reset()
        (ratioId, locked, lockFrac, matchedRatio) = ("free", false, nil, nil)
        cropping = true
        invalidate()
    }

    /// The stored crop, or the whole picture.
    var storedCrop: [Double] { DocPath.get(doc, "geometry.crop").flatMap(Self.rect) ?? [0, 0, 1, 1] }

    private static func rect(_ json: JSON) -> [Double]? {
        guard case .array(let a) = json else { return nil }
        let r = a.compactMap(\.number)
        return r.count == 4 ? r : nil
    }

    /// Esc or "Cancel": restores geometry and crop as they were on entry and leaves the tool.
    func cancelCrop() {
        guard cropping else { return }
        let restore = cropEntryGeometry
        let hadPending = cropEntryPendingCommit
        cropping = false
        geometryMoving = false
        cropEntryGeometry = nil
        cropEntryPendingCommit = false
        crop.reset()
        rotates.reset()
        rotateCounted = false
        if DocPath.op(doc, "geometry") != restore {
            doc = DocPath.setOp(doc, "geometry", restore)
            syncCurve()
            docStamp += 1
        }
        docVersion += 1
        epoch.bump()
        if hadPending {
            schedule.set(at: now())
            ticker.run(true)
        } else {
            invalidate()
        }
        refreshFine()
    }

    /// Return or "Done": one commit with origin edit. A nudge still on its way settles first, so the rect
    /// written is the one the frame shows after it.
    func confirmCrop() {
        guard cropping, crop.confirm() else { return }
        finishCrop()
    }

    private func finishCrop() {
        cropping = false
        geometryMoving = false
        cropEntryGeometry = nil
        cropEntryPendingCommit = false
        crop.reset()
        // A frame over the whole picture is no crop: the key goes, as the core would prune it.
        let full = cropDraft == [0, 0, 1, 1]
        replaced(DocPath.set(doc, "geometry.crop", full ? nil : .array(cropDraft.map(JSON.number))))
    }

    private var crop = NudgeQueue<CropHandle>()

    /// Moves `handle` by (dx, dy), fractions of the picture. At most one request is in flight, and only the newest
    /// ask waits: keys on one handle add up, a drag's latest cumulative delta replaces the one before.
    func cropNudge(_ handle: CropHandle, dx: Double, dy: Double, from start: [Double]? = nil) {
        guard cropping else { return }
        crop.add(handle, dx: dx, dy: dy, from: start)
        sendCrop()
    }

    private func sendCrop() {
        guard cropping, let client, let (ask, token) = crop.next() else { return }
        let (rect, ratio) = (ask.from ?? cropDraft, lockedFrac)
        // Free: the core snaps a pointer drag (it has `from`) to a near menu ratio and names the ratio the frame has.
        let aspect = locked ? nil : shownCrop?.aspect
        Task {
            var next: [Double] = []
            var matched: String?
            do {
                if let aspect {
                    let reply = try await client.editCropSnap(
                        CropSnapReq(
                            aspect: aspect, dx: ask.dx, dy: ask.dy, handle: ask.handle, rect: rect,
                            snap: ask.from != nil))
                    (next, matched) = (reply.rect, reply.ratio)
                } else {
                    next = try await client.editCropNudge(
                        CropNudgeReq(dx: ask.dx, dy: ask.dy, handle: ask.handle, ratio: ratio, rect: rect))
                }
            } catch {
                failed(error)
            }
            guard crop.done(token) else { return }  // the frame ended or the photo changed meanwhile
            if cropping, next.count == 4 {
                cropDraft = next
                if aspect != nil { matchedRatio = matched }
            }
            sendCrop()
            if crop.takeConfirm() { finishCrop() }
        }
    }

    // The ratio menu, Lock and Swap: the arithmetic is the core's `edit_crop_fit` and `edit_crop_swap`.

    /// The menu's ratios from the core's crop space of the frame on screen (empty until it arrives).
    var ratios: [CropRatio] { shownCrop?.ratios ?? [] }
    /// The ratio's w/h in crop fractions; nil for Free.
    private func frac(_ id: String) -> Double? { ratios.first { $0.id == id }?.frac }
    /// What nudges send while Lock is on: the picked ratio's w/h, or the shape Lock caught on Free.
    private var lockedFrac: Double? { locked ? frac(ratioId) ?? lockFrac : nil }
    /// Swap has no other orientation for Original and 1:1 (they keep their id), so the button is off.
    var canSwap: Bool { cropping && ratioId != "original" && ratioId != "1:1" }

    private func shape(_ r: [Double]) -> Double? { r.count == 4 && r[3] > 0 ? r[2] / r[3] : nil }

    /// A menu pick: Free turns Lock off; any other ratio fits the largest frame of it, centred in the current one,
    /// and turns Lock on.
    func pickRatio(_ id: String) {
        guard cropping, let ratio = ratios.first(where: { $0.id == id }) else { return }
        ratioId = id
        matchedRatio = nil
        guard let frac = ratio.frac else {
            (locked, lockFrac) = (false, nil)
            return
        }
        (locked, lockFrac) = (true, frac)  // cached: still used if the crop space is gone when a nudge goes out
        guard let client else { return }
        crop.reset()  // a nudge on its way is of the old frame
        let rect = cropDraft
        Task {
            do {
                let next = try await client.editCropFit(CropFitReq(frac: frac, rect: rect))
                if cropping, cropDraft == rect, ratioId == id, next.count == 4 { cropDraft = next }
            } catch {
                failed(error)
            }
        }
    }

    /// The Lock button: on Free it keeps the frame's current shape.
    func toggleLock() {
        guard cropping else { return }
        locked.toggle()
        matchedRatio = nil
        if !locked { ratioId = "free" }  // a free frame never keeps a ratio's label
        lockFrac = locked ? frac(ratioId) ?? shape(cropDraft) : nil
        if locked, frac(ratioId) != nil { pickRatio(ratioId) }  // fit the frame to the ratio already selected
    }

    /// The Swap button: the other orientation of the ratio, as the largest such frame centred on the current one.
    func swap() {
        guard canSwap, let client, let aspect = shownCrop?.aspect else { return }
        crop.reset()
        matchedRatio = nil
        let (rect, id) = (cropDraft, ratioId)
        Task {
            do {
                let next = try await client.editCropSwap(CropSwapReq(aspect: aspect, ratio: id, rect: rect))
                guard cropping, cropDraft == rect, ratioId == id, next.rect.count == 4 else { return }
                (cropDraft, ratioId) = (next.rect, next.ratio)
                if locked { lockFrac = frac(next.ratio) ?? shape(next.rect) }
            } catch {
                failed(error)
            }
        }
    }

    // MARK: Tone curve (Tauri `Composites.tsx` Curve): every point rule is the core's `edit_curve`.

    var curveChannel: CurveChannel = .luma
    /// The open channel's points (x, y in 0...1) and drawn line, as the core last answered.
    private(set) var curvePoints: [[Double]] = [[0, 0], [1, 1]]
    private(set) var curveSamples: [Double] = []
    private(set) var curveCanAdd = true
    /// The point the readout shows: the one pressed, dragged or focused.
    var curveActive: Int?
    /// The panel section whose curve has a point with the keyboard focus (Suggested may show a second curve). `curveActive`
    /// can outlive that focus.
    var curveFocus: String?
    var curveDragging: Bool { curveDrag != nil }

    private struct CurveDrag {
        /// The document the gesture started from: every move is asked of it, so the same pointer gives the same point.
        var base: JSON
        var index: Int?
        var channel: CurveChannel
        /// Keys, not a pointer: no schedule gesture, the commit comes 600 ms after the last key.
        var keys = false
        var released = false
    }
    private var curveDrag: CurveDrag?
    /// The newest place asked for and not sent yet; one `move` is in flight at most.
    private var curveWant: CGPoint?
    /// Where the keys have taken the point, while their replies are on the way.
    private var curveTarget: CGPoint?
    private var curveBusy = false
    /// A read was asked for while a request was in flight; it goes when that one is done.
    private var curveReadWanted = false

    /// A request is done: the next move goes, then a read that had to wait.
    private func curveFree() {
        curveBusy = false
        curvePump()
        if curveReadWanted, curveDrag == nil, !curveBusy {
            curveReadWanted = false
            curveRead()
        }
    }

    /// The pointer or key gesture on the curve ends without a reply (stale reply, another photo): the schedule's
    /// gesture is released, and nothing waits to be sent.
    private func endCurve() {
        if let drag = curveDrag, !drag.keys { gesture(false) }
        curveDrag = nil
        curveWant = nil
        curveTarget = nil
    }

    /// Ends every tool of the photo being left: crop & rotate, retouch, the picker, the curve gesture and Rotate presses.
    /// Replies still on their way find the epoch changed or their queue reset, and are dropped.
    private func resetTools() {
        endCurve()
        confirmRetouch()
        retouchVisit += 1  // a spot still on its way belongs to the photo being left
        curveActive = nil
        if cropping {
            let restore = cropEntryGeometry
            cropping = false
            geometryMoving = false
            cropEntryGeometry = nil
            cropEntryPendingCommit = false
            if DocPath.op(doc, "geometry") != restore {
                doc = DocPath.setOp(doc, "geometry", restore)
            }
        }
        crop.reset()
        rotates.reset()
        rotateCounted = false
        picking = false
        geometryMoving = false
        explainClose()
        epoch.bump()
    }

    /// Asks the core for the open channel's points and line (on show, channel change, a document change from outside).
    func curveRead() {
        guard let client, curveDrag == nil else { return }
        guard !curveBusy else {
            curveReadWanted = true
            return
        }
        let (text, channel, version, stamp) = (doc.text(), curveChannel, docVersion, epoch.stamp(hash: hash))
        Task {
            do {
                let r = try await client.editCurve(CurveReq(channel: channel, docJson: text, op: .read))
                guard version == docVersion, epoch.accepts(stamp, hash: hash), channel == curveChannel,
                    curveDrag == nil, !curveBusy
                else { return }
                curveShow(r)
            } catch {
                failed(error)
            }
        }
    }

    private func curveShow(_ r: CurveEdit) {
        curvePoints = r.points
        curveSamples = r.samples
        curveCanAdd = r.canAdd
    }

    func setCurveChannel(_ channel: CurveChannel) {
        guard curveDrag == nil else { return }
        curveChannel = channel
        curveActive = nil
        curveRead()
    }

    /// The reply's document becomes the photo's: drag and keys schedule like a slider, `now` commits at once.
    private func curveApply(_ r: CurveEdit, now commitNow: Bool) {
        curveShow(r)
        guard let next = try? JSON(encoding: r.doc), next != doc else { return }
        doc = next
        syncCurve()
        touched.insert("curve")
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        stampInput()
        pumpThumbs()
        if commitNow { schedule.set(at: now()) } else { schedule.change(at: now()) }
        ticker.run(true)
    }

    /// A press on the graph: on a point (`hit`) it is dragged; on empty graph the core inserts one at `u` first.
    func curveBegin(hit: Int?, at u: CGPoint) {
        guard let client, let hash, disabled == nil, curveDrag == nil, !curveBusy else { return }
        curveDrag = CurveDrag(base: doc, index: hit, channel: curveChannel)
        curveActive = hit
        gesture(true)
        guard hit == nil else { return }
        let (text, channel, stamp) = (doc.text(), curveChannel, epoch.stamp(hash: hash))
        curveBusy = true
        Task {
            do {
                let r = try await client.editCurve(CurveReq(channel: channel, docJson: text, op: .insert(x: u.x, y: u.y)))
                if epoch.accepts(stamp, hash: self.hash), let i = r.index {
                    curveApply(r, now: false)
                    curveDrag?.index = i
                    curveDrag?.base = doc
                    curveActive = i
                } else {
                    curveDrag?.released = true  // refused: nothing to drag
                    curveDrag?.index = nil
                    curveWant = nil
                }
            } catch {
                curveDrag?.released = true
                curveWant = nil
                failed(error)
            }
            curveFree()
        }
    }

    /// The pointer moved while pressed.
    func curveMove(to u: CGPoint) {
        guard curveDrag != nil else { return }
        curveWant = u
        curvePump()
    }

    /// The pointer was released.
    func curveEnd() {
        curveDrag?.released = true
        curvePump()
    }

    /// An arrow key on a focused point: 1/255 (10/255 with ⇧) through `move`; commits 600 ms after the last key.
    func curveKey(_ i: Int, dx: Double, dy: Double) {
        guard disabled == nil, curvePoints.indices.contains(i), curveDrag == nil || curveDrag?.keys == true else {
            return
        }
        if curveDrag == nil { curveDrag = CurveDrag(base: doc, index: i, channel: curveChannel, keys: true) }
        // Keys sent but not answered add up from where they were taking the point; once answered, the point is
        // wherever the core put it (it may have stopped short), so a key starts from there.
        let from = curveTarget ?? CGPoint(x: curvePoints[i][0], y: curvePoints[i][1])
        curveTarget = CGPoint(x: min(1, max(0, from.x + dx)), y: min(1, max(0, from.y + dy)))
        curveWant = curveTarget
        curveActive = i
        curvePump()
    }

    private func curvePump() {
        guard !curveBusy, let client, let drag = curveDrag else { return }
        guard let i = drag.index, let want = curveWant else {
            if drag.released || drag.keys {
                curveDrag = nil
                curveTarget = nil
                if !drag.keys { gesture(false) }
            }
            return
        }
        curveWant = nil
        curveBusy = true
        let (text, stamp) = (drag.base.text(), epoch.stamp(hash: hash))
        Task {
            do {
                let r = try await client.editCurve(
                    CurveReq(channel: drag.channel, docJson: text, op: .move(index: i, x: want.x, y: want.y)))
                if curveDrag != nil, drag.channel == curveChannel {
                    if epoch.accepts(stamp, hash: hash) {
                        curveApply(r, now: false)
                        if curveWant == nil { curveTarget = nil }  // the next key starts from the answered point
                    } else {
                        endCurve()  // the document under the gesture changed
                    }
                }
            } catch {
                failed(error)
            }
            curveFree()
        }
    }

    /// A double press or Delete on an interior point; the core refuses an end point. One commit at once.
    func curveRemove(_ i: Int) {
        curveOp(.remove(index: i))
    }

    /// "Add point" and "Reset" (and remove): the op on the current document, committed at once.
    func curveOp(_ op: CurveOp) {
        guard let client, let hash, disabled == nil, curveDrag == nil, !curveBusy else { return }
        let (text, channel, stamp) = (doc.text(), curveChannel, epoch.stamp(hash: hash))
        curveBusy = true
        Task {
            do {
                let r = try await client.editCurve(CurveReq(channel: channel, docJson: text, op: op))
                if epoch.accepts(stamp, hash: self.hash), channel == curveChannel {
                    curveApply(r, now: true)
                    curveActive = r.index
                }
            } catch {
                failed(error)
            }
            curveFree()
        }
    }

    /// A click (or Enter) on the photo while picking: the core finds the neutral, `basic.wb_pick` takes it.
    func pickWhite(_ u: Double, _ v: Double) {
        picking = false
        guard let client, let session, disabled == nil else { return }
        let (text, version, slot) = (doc.text(), docVersion, openVersion?.slot)
        Task {
            do {
                let xy = try await client.previewPickWhite(PickWhiteReq(docJson: text, session: session, u: u, v: v))
                guard self.session == session, slot == openVersion?.slot else { return }
                guard version == docVersion else { return pickWhite(u, v) }  // the document changed: pick on the new one
                replaced(DocPath.set(doc, "basic.wb_pick", .array(xy.map(JSON.number))))
            } catch {
                failed(error)
            }
        }
    }

    // MARK: Retouch: spots in the document's `retouch` op; places on the photo are the core's `preview_retouch_*`.

    /// The retouch tool is on (rail, key B). Each click, drag or slider gesture is one commit, as a slider's.
    private(set) var retouching = false
    /// What a click adds.
    private(set) var retouchMode = SpotKind.heal
    /// The spots' rings are drawn, and take the pointer.
    var retouchShown = true
    /// Where the spots lie on the shown output, from the core; moved here during a drag and asked again after it.
    private(set) var retouchMarks: RetouchMarks?
    /// Radius and soft edge of the next spot while none is selected.
    private var nextBrush = (r: 0.01, feather: 0.5)
    /// A radius of 1 (`Spot.r`) as a fraction of the shown output's width, for the brush on screen.
    private var brushUnit = 1.0
    private var pickedSpot: Int?
    /// The `retouch` op when the tool opened, for Cancel.
    private var retouchEntry: JSON?
    /// Goes up when the tool opens, is reset or cancelled or its photo is left: a click asked about before that adds nothing.
    private var retouchVisit = 0
    private var marksKey: MarksKey?
    @ObservationIgnored private var marksBusy = false

    private struct MarksKey: Equatable {
        let session: SessionId
        let ops: [JSON?]
    }

    /// A spot being dragged. As the curve's: one request at a time, and only the newest place waits.
    private struct SpotDrag {
        let index: Int
        let part: RetouchLayout.Part
        /// The spot and its mark as the drag began; the spot as last written.
        var base: Spot
        var mark: RetouchMark
        var now: Spot
        var want: CGPoint?
        var busy = false
        var released = false
        let id = UUID()
    }
    private var spotDrag: SpotDrag?

    var spots: [Spot] {
        guard let json = DocPath.get(doc, "retouch.spots"), let data = try? JSONEncoder().encode(json) else { return [] }
        return (try? JSONDecoder().decode([Spot].self, from: data)) ?? []
    }

    private static func json(_ spots: [Spot]) -> JSON? { spots.isEmpty ? nil : try? JSON(encoding: spots) }

    /// The selected spot; nil too when an undo took it away.
    var retouchAt: Int? { pickedSpot.flatMap { spots.indices.contains($0) ? $0 : nil } }

    /// What Size and Soft edge show and the pointer draws: the selected spot's, else the next one's. A click adds this.
    var retouchBrush: (r: Double, feather: Double) {
        retouchAt.map { (spots[$0].r, spots[$0].feather ?? 0.5) } ?? nextBrush
    }

    /// The canvas takes the pointer for the tool; not in the split, whose divider needs it.
    var retouchOnCanvas: Bool { retouching && !splitShown }

    var retouchMap: RetouchMap? {
        retouchMarks.map {
            RetouchMap(
                out: Out(w: Double($0.ow), h: Double($0.oh)), pos: shownPos, vw: Double(viewport.viewport[0]),
                vh: Double(viewport.viewport[1]), dpr: pointScale)
        }
    }

    /// The brush's radius on screen, in points.
    var brushRadius: CGFloat { retouchMap?.radius(retouchBrush.r * brushUnit) ?? 0 }

    /// Opens the tool; pressed again it closes and, unlike Crop, keeps the spots: each is already in the history.
    func toggleRetouching() {
        pokeActionBar()
        if retouching { return confirmRetouch() }
        guard disabled == nil else { return }
        if cropping { cancelCrop() }
        picking = false
        split = false
        if showBefore {  // it has no spots, so a new one would not show
            showBefore = false
            invalidate()
        }
        hover(nil)  // the card under the pointer goes away with its panel
        retouchEntry = DocPath.op(doc, "retouch")
        retouchVisit += 1
        pickedSpot = nil
        retouchShown = true
        (retouchMarks, marksKey) = (nil, nil)
        retouching = true
        fetchMarks()
    }

    /// Return or "Done", and what leaving the photo or opening another tool does.
    func confirmRetouch() {
        guard retouching else { return }
        retouching = false
        endSpotDrag()
    }

    /// Esc or "Cancel": the spots as they were when the tool opened, as one more step; what else changed stays.
    func cancelRetouch() {
        guard retouching else { return }
        confirmRetouch()
        retouchVisit += 1
        if DocPath.op(doc, "retouch") != retouchEntry { replaced(DocPath.setOp(doc, "retouch", retouchEntry)) }
    }

    /// The commit waiting for the photo being left, sent with that photo's own document.
    private func commitLeaving() {
        guard schedule.flushCommit() else { return }
        guard let client, let hash, stored == .ok else { return schedule.commitDone() }
        let req = CommitReq(docJson: doc.text(), hash: hash, origin: .edit, reason: nil)
        Task {
            defer { schedule.commitDone() }
            do { _ = try await client.libraryCommit(req) } catch { failed(error) }
        }
    }

    func setRetouchMode(_ mode: SpotKind) {
        selectSpot(nil)
        retouchMode = mode
    }

    func selectSpot(_ i: Int?) {
        nextBrush = retouchBrush
        pickedSpot = i
    }

    func spotHit(_ p: CGPoint) -> RetouchLayout.Hit? {
        guard retouchShown, !showBefore, let map = retouchMap, let marks = retouchMarks?.marks else { return nil }
        return RetouchLayout.hit(p, marks: marks, map: map, selected: retouchAt)
    }

    /// A click on the photo at `p` (points of the canvas) adds a spot there; off the photo it only deselects.
    func addSpot(_ p: CGPoint) {
        guard retouching, !showBefore, disabled == nil, let client, let session, let at = retouchMap?.fraction(p)
        else { return }
        guard (0...1).contains(at.x), (0...1).contains(at.y) else { return selectSpot(nil) }
        guard spots.count < RetouchLayout.most else { return }
        let (kind, brush, text, visit) = (retouchMode, retouchBrush, doc.text(), retouchVisit)
        let place = [DocPath.op(doc, "geometry"), DocPath.op(doc, "optics")]
        Task {
            do {
                let xy = try await client.previewRetouchPoint(
                    RetouchPointReq(docJson: text, session: session, u: at.x, uncropped: false, v: at.y))
                var source: RetouchSource?
                if kind == .heal {
                    source = try await client.previewRetouchSource(
                        RetouchSourceReq(docJson: text, r: brush.r, session: session, x: xy.x, y: xy.y))
                }
                // Another click may have added its spot meanwhile; only a turned photo makes the place wrong.
                var list = spots
                guard visit == retouchVisit, !cropping, self.session == session, list.count < RetouchLayout.most,
                    place == [DocPath.op(doc, "geometry"), DocPath.op(doc, "optics")]
                else { return }
                list.append(
                    Spot(feather: brush.feather, kind: kind, r: brush.r, sx: source?.sx, sy: source?.sy, x: xy.x, y: xy.y))
                replaced(DocPath.set(doc, "retouch.spots", Self.json(list)))
                selectSpot(list.count - 1)
            } catch {
                failed(error)
            }
        }
    }

    /// Size (1 to 100) or Soft edge (0 to 1), of the selected spot and of the next one. A gesture round it is one commit.
    func setBrush(size: Double? = nil, feather: Double? = nil) {
        // A spot larger than the slider shows as 100, and 100 again leaves it as it is.
        let r = size.map { RetouchLayout.radius(size: $0.rounded()) }
        let same = r.map(RetouchLayout.size(radius:)) == RetouchLayout.size(radius: retouchBrush.r)
        setBrush(r: same ? nil : r, feather: feather)
    }

    private func setBrush(r: Double?, feather: Double?) {
        var brush = retouchBrush
        if let r { brush.r = r }
        if let feather { brush.feather = min(1, max(0, feather)) }
        guard brush != retouchBrush else { return }
        nextBrush = brush
        guard let i = retouchAt, disabled == nil else { return }
        var list = spots
        let s = list[i]
        list[i] = Spot(feather: brush.feather, kind: s.kind, r: brush.r, sx: s.sx, sy: s.sy, x: s.x, y: s.y)
        // The ring follows at once; the core's own answer comes with the commit.
        let grow = brush.r / s.r
        if let shown = retouchMarks, shown.marks.indices.contains(i) {
            var marks = shown.marks
            marks[i] = RetouchLayout.resized(marks[i], by: grow)
            retouchMarks = RetouchMarks(marks: marks, oh: shown.oh, ow: shown.ow)
        }
        if let drag = spotDrag, drag.index == i {  // the keys during a drag of this spot, which goes on
            let b = drag.base
            spotDrag?.base = Spot(feather: brush.feather, kind: b.kind, r: brush.r, sx: b.sx, sy: b.sy, x: b.x, y: b.y)
            spotDrag?.mark = RetouchLayout.resized(drag.mark, by: grow)
            spotDrag?.now = list[i]
        }
        putPath("retouch.spots", Self.json(list))
        schedule.change(at: now())
        ticker.run(true)
    }

    /// Removes the spot at `i`, or the selected one.
    func removeSpot(_ i: Int? = nil) {
        endSpotDrag()
        var list = spots
        guard retouching, disabled == nil, let i = i ?? retouchAt, list.indices.contains(i) else { return }
        let picked = retouchAt
        selectSpot(nil)
        list.remove(at: i)
        // The other rings keep their spots until the core answers.
        if let shown = retouchMarks, shown.marks.indices.contains(i) {
            var marks = shown.marks
            marks.remove(at: i)
            retouchMarks = RetouchMarks(marks: marks, oh: shown.oh, ow: shown.ow)
        }
        replaced(DocPath.set(doc, "retouch.spots", Self.json(list)))
        if let picked, picked != i { pickedSpot = picked > i ? picked - 1 : picked }
    }

    func clearSpots() {
        endSpotDrag()
        guard retouching, disabled == nil, !spots.isEmpty else { return }
        retouchVisit += 1  // a click the core has not answered yet is reset too
        selectSpot(nil)
        retouchMarks = retouchMarks.map { RetouchMarks(marks: [], oh: $0.oh, ow: $0.ow) }
        replaced(DocPath.setOp(doc, "retouch", nil))
    }

    /// A drag begins on a ring.
    func beginSpotDrag(_ hit: RetouchLayout.Hit) {
        let list = spots
        guard retouching, disabled == nil, spotDrag == nil, let marks = retouchMarks?.marks, marks.count == list.count,
            list.indices.contains(hit.index)
        else { return }
        spotDrag = SpotDrag(
            index: hit.index, part: hit.part, base: list[hit.index], mark: marks[hit.index], now: list[hit.index])
        gesture(true)
    }

    /// The whole drag so far, in points. The rings follow at once, the document as the core answers.
    func moveSpotDrag(_ by: CGSize) {
        guard let drag = spotDrag, let map = retouchMap, let shown = retouchMarks, shown.marks.indices.contains(drag.index)
        else { return }
        let source = drag.part == .source
        let (u, v) = (source ? drag.mark.su ?? 0 : drag.mark.u, source ? drag.mark.sv ?? 0 : drag.mark.v)
        let from = map.point(u: u, v: v)
        let to = map.fraction(CGPoint(x: from.x + by.width, y: from.y + by.height))
        let want = CGPoint(x: min(1, max(0, to.x)), y: min(1, max(0, to.y)))
        var marks = shown.marks
        marks[drag.index] = RetouchLayout.moved(drag.mark, drag.part, du: want.x - u, dv: want.y - v)
        retouchMarks = RetouchMarks(marks: marks, oh: shown.oh, ow: shown.ow)
        spotDrag?.want = want
        pumpSpotDrag()
    }

    /// The pointer was released: the commit waits for the last place.
    func releaseSpotDrag() {
        spotDrag?.released = true
        pumpSpotDrag()
    }

    private func endSpotDrag() {
        guard spotDrag != nil else { return }
        spotDrag = nil
        gesture(false)
        marksKey = nil  // the rings moved by hand; asked again also when the document stayed as it was
        fetchMarks()
    }

    private func pumpSpotDrag() {
        guard let drag = spotDrag, !drag.busy else { return }
        guard let want = drag.want, let client, let session else {
            if drag.released { endSpotDrag() }
            return
        }
        spotDrag?.want = nil
        spotDrag?.busy = true
        let (id, text) = (drag.id, doc.text())
        Task {
            var place: RetouchPoint?
            do {
                place = try await client.previewRetouchPoint(
                    RetouchPointReq(docJson: text, session: session, u: want.x, uncropped: false, v: want.y))
            } catch {
                failed(error)
            }
            // Read again: it may have ended, or its spot been resized, meanwhile.
            guard let drag = spotDrag, drag.id == id else { return }
            spotDrag?.busy = false
            if let place {
                var list = spots
                // An undo took the spot away under the pointer.
                guard list.indices.contains(drag.index), list[drag.index] == drag.now else { return endSpotDrag() }
                let next = RetouchLayout.moved(drag.base, drag.part, to: place)
                spotDrag?.now = next
                list[drag.index] = next
                putPath("retouch.spots", Self.json(list))
                schedule.change(at: now())
                ticker.run(true)
            }
            pumpSpotDrag()
        }
    }

    private func marksKey(_ session: SessionId) -> MarksKey {
        MarksKey(session: session, ops: ["retouch", "geometry", "optics"].map { DocPath.op(doc, $0) })
    }

    /// Asks where the spots lie when they or the photo's shape changed; one request at a time, not during a drag.
    private func fetchMarks() {
        guard retouching, spotDrag == nil, !marksBusy, let client, let session else { return }
        let key = marksKey(session)
        guard key != marksKey else { return }
        marksBusy = true
        // One more spot, in the middle and not kept, tells how large a radius is on the shown photo.
        // ponytail: one scale for the whole photo; under strong perspective the brush is a little off near the edges.
        let list = spots
        let probe = Spot(feather: 0, kind: .redEye, r: 0.1, sx: nil, sy: nil, x: 0.5, y: 0.5)
        let asked = list.count < RetouchLayout.most ? list + [probe] : list
        let text = DocPath.set(doc, "retouch.spots", Self.json(asked)).text()
        Task {
            do {
                let got = try await client.previewRetouchMarks(
                    RetouchMarksReq(docJson: text, session: session, uncropped: false))
                // An answer about an older list would put rings on the wrong spots; it is asked again below.
                if self.session == session, spotDrag == nil, marksKey(session) == key {
                    marksKey = key
                    if let last = got.marks.last, let spot = asked.last { brushUnit = last.r / spot.r }
                    retouchMarks = RetouchMarks(marks: Array(got.marks.prefix(list.count)), oh: got.oh, ow: got.ow)
                }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
                marksKey = key  // the render's own catch reopens the session, which asks again
            } catch {
                marksKey = key  // not asked again until something changes
                failed(error)
            }
            marksBusy = false
            fetchMarks()  // the document may have changed meanwhile
        }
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
        docStamp += 1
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
        if origin == .edit {
            refreshFine()
            refreshSuggested()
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
    /// Reset is also the way out of an edit that cannot be read; one from a newer version is never written over.
    var canReset: Bool { hash != nil && stored != .newer }
    /// Back to the original photo; one history step, so Undo brings the edit back.
    func resetAll() { history(step: { try await $0.libraryReset(HashReq(hash: $1)) }, said: "Reset to the original.", toast: true) }
    func restore(_ seq: Int) {
        history(step: { try await $0.libraryRestore(RestoreReq(hash: $1, seq: seq)) }, said: "Restored")
    }

    /// `toast` shows what was done as well; the toast reads itself out.
    private func history(
        step: @escaping (ServeClient, String) async throws -> Bool, said: String, toast: Bool = false
    ) {
        guard let client, let hash, versionSteps == 0 else { return }
        wholeEdits += 1
        Task {
            defer { wholeEdits -= 1 }
            await flush()  // a change still waiting to be saved is part of what is undone or reset
            do {
                if try await step(client, hash) {
                    let state = try await client.libraryState(HashReq(hash: hash))
                    let list = await readVersions()
                    guard self.hash == hash else { return }  // another photo came meanwhile
                    take(state, list)
                    docVersion += 1
                    epoch.bump()
                    uncommitted = false
                    if toast { app.say(.success, said) } else { announce(said) }
                    invalidate()
                    await loadHistory()
                }
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    /// Copy edits (⌘C): this photo's stored document, after what waits in a control is committed, goes to the app
    /// and local clipboard history for Paste here and in Library.
    func copyEdits() {
        guard let client, let hash else { return }
        let photoName = current?.name
        // Paste waits for this task (`app.copying`), so it never reads the copy before it is made.
        app.copying = Task {
            await flush()
            do {
                if let stored = try await client.libraryState(HashReq(hash: hash)).document.doc {
                    app.copied = stored
                    app.clipboardThumbs[hash] = nil  // the photo may have been edited since its last copy
                    if let updated = try? await client.clipboardAdd(
                        ClipboardAddReq(docJson: stored.text(), label: nil, photoName: photoName, sourceHash: hash))
                    {
                        app.clipboard = updated
                    }
                    app.say(.success, "Edits copied.")
                } else {
                    app.say(.error, "This photo's edit cannot be copied.")
                }
            } catch {
                app.say(.error, "This photo's edit cannot be copied.")
            }
        }
    }

    /// Auto picks a look for this photo and says why (key A, the Auto card); one commit with origin auto.
    func auto() {
        guard let client, let hash, disabled == nil, autoHash != hash else { return }
        autoHash = hash
        Task {
            defer { if autoHash == hash { autoHash = nil } }
            if schedule.flushCommit() { await commit(.edit) }
            do {
                let a = try await client.workflowAuto(HashReq(hash: hash))
                let next = try JSON(encoding: a.doc)
                _ = try await client.libraryCommit(
                    CommitReq(docJson: next.text(), hash: hash, origin: .auto, reason: a.reason))
                guard hash == self.hash else { return }
                doc = next
                syncCurve()
                docStamp += 1
                docVersion += 1
                epoch.bump()
                uncommitted = false
                autoReason = a.reason
                refreshFine()
                app.say(.success, a.reason)
                invalidate()
                await loadHistory()
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    /// Auto light (the Light section's Auto row): sets the Light sliders in one commit with origin auto.
    func autoLight() {
        autoEdit(.light, said: "Auto light applied") { try await $0.editAutoLight(HashReq(hash: $1)) }
    }

    /// Auto noise (the Detail section header's Auto button): sets the noise reduction sliders with origin auto.
    func autoNoise() {
        autoEdit(.noise, said: "Auto noise applied") { try await $0.editAutoNoise(HashReq(hash: $1)) }
    }

    private func autoEdit(
        _ which: AutoEdit, said: String,
        step: @escaping (ServeClient, String) async throws -> EditDoc
    ) {
        guard let client, let hash, disabled == nil, autoEditing == nil else { return }
        autoEditing = which
        Task {
            defer { autoEditing = nil }
            await flush()
            do {
                let next = try JSON(encoding: try await step(client, hash))
                guard hash == self.hash else { return }
                doc = next
                syncCurve()
                docStamp += 1
                docVersion += 1
                epoch.bump()
                uncommitted = false
                refreshFine()
                announce(said)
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
            guard hash == self.hash else { return }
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

    /// `\` held: the before frame shows from key down to key up (repeats change nothing).
    func holdBefore(_ on: Bool) {
        guard showBefore != on else { return }
        pokeActionBar()
        showBefore = on  // the split, if on, stays on and shows again at key up (`splitShown`)
        invalidate()
    }

    /// The split is drawn unless `\` is held, which shows the before frame whole.
    var splitShown: Bool { split && !showBefore }

    /// The split mode on or off. Turning it on renders a settled after frame, after which the before frame goes.
    func toggleSplit() {
        pokeActionBar()
        split.toggle()
        if split { showBefore = false }
        invalidate()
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

    // MARK: Versions (S05 item 18): up to five named edits of the photo; every rule is the core's `library_version_*`.

    /// The photo's versions in tab order and the open one's slot; nil until read.
    var versions: PhotoVersions?
    /// Commands on the way that may put another edit in the document; the controls are off meanwhile.
    private var versionSteps = 0
    @ObservationIgnored private var versionTask: Task<Void, Never>?
    /// Undo, reset and preset steps on the way: a version command among them could show the wrong edit.
    @ObservationIgnored private var wholeEdits = 0
    /// The version whose chip is a text field, and what is typed there.
    private(set) var renamingVersion: Int?
    var versionDraft = ""
    /// The version the delete dialog asks about.
    var deletingVersion: PhotoVersion?

    var openVersion: PhotoVersion? { versions.flatMap { v in v.versions.first { $0.slot == v.photoVersionsOpen } } }

    /// The strip shows but takes nothing: a tool is open, a batch runs, or the photo cannot be edited.
    var versionsOff: Bool {
        versions == nil || controlsOff || cropping || retouching || picking || app.batchRunning
    }

    private func readVersions() async -> PhotoVersions? {
        guard let client, let hash else { return nil }
        do { return try await client.libraryVersions(HashReq(hash: hash)) } catch {
            failed(error)
            return nil
        }
    }

    /// The photo read again. Undo and redo open the version their step belongs to: a tool still open then holds the
    /// other version's frame or spots, so it closes without writing them.
    private func take(_ state: PhotoState, _ list: PhotoVersions?) {
        if list?.photoVersionsOpen != versions?.photoVersionsOpen { resetTools() }
        if let list { versions = list }
        take(state)
    }

    /// Opens a version; what was changed on the one open until now is saved to it first.
    func openVersion(_ slot: Int) {
        endRename(save: true)
        guard versionSteps > 0 || slot != versions?.photoVersionsOpen else { return }
        versionStep { try await $0.libraryVersionSwitch(VersionReq(hash: $1, slot: slot)) } then: { [self] _ in
            if let name = openVersion?.name { announce("\(name) opened") }
        }
    }

    /// "+": a copy of the open edit, opened, with its name ready to be typed over.
    func addVersion() {
        guard versionSteps == 0 else { return }  // a second click before the answer
        endRename(save: true)
        versionStep { try await $0.libraryVersionAdd(VersionAddReq(hash: $1, name: nil)) } then: { [self] _ in
            if let openVersion { beginRename(openVersion) }
        }
    }

    func duplicateVersion(_ slot: Int) {
        guard versionSteps == 0 else { return }
        versionStep { try await $0.libraryVersionDuplicate(VersionReq(hash: $1, slot: slot)) } then: { [self] _ in
            if let name = openVersion?.name { announce("\(name) opened") }
        }
    }

    /// The open version takes the edit of `slot`, as one step.
    func copyVersion(from slot: Int) {
        versionStep { try await $0.libraryVersionCopyFrom(VersionReq(hash: $1, slot: slot)) } then: { [self] reply in
            app.say(
                reply.state == nil ? .info : .success,
                reply.state == nil ? "The two versions already have the same edits." : "Edits copied to this version.")
        }
    }

    func deleteVersion(_ slot: Int) {
        versionStep { try await $0.libraryVersionDelete(VersionReq(hash: $1, slot: slot)) } then: { [self] _ in
            announce("Version deleted")
        }
    }

    func beginRename(_ version: PhotoVersion) {
        endRename(save: true)
        versionDraft = version.name
        renamingVersion = version.slot
    }

    /// Closes the name field. A name the core refuses is said in a toast and the old one stays.
    func endRename(save: Bool) {
        guard let slot = renamingVersion else { return }
        renamingVersion = nil
        let name = versionDraft
        guard save, name != versions?.versions.first(where: { $0.slot == slot })?.name else { return }
        versionStep(edit: false) { try await $0.libraryVersionRename(VersionRenameReq(hash: $1, name: name, slot: slot)) }
    }

    /// One version command at a time, in the order asked. With `edit` it may change the document: `library_commit` writes
    /// into whichever version is open, so nothing of the old one may still be on its way when the command goes.
    private func versionStep(
        edit: Bool = true, _ step: @escaping (ServeClient, String) async throws -> VersionsReply,
        then: @escaping (VersionsReply) -> Void = { _ in }
    ) {
        guard let client, let hash else { return }
        if edit {
            guard !versionsOff, stored == .ok, !opening, !autoBusy, autoEditing == nil, wholeEdits == 0, !schedule.inGesture
            else { return }
            versionSteps += 1
            resetTools()
            hover(nil)
        }
        let (visit, before) = (openings, versionTask)
        versionTask = Task {
            defer { if edit { versionSteps -= 1 } }
            await before?.value
            if edit {
                await app.copying?.value  // it reads the version being left
                while visit == openings, schedule.saving {
                    await flush()
                    // A commit that another command sent.
                    if schedule.saving { try? await Task.sleep(for: .milliseconds(5)) }
                }
                if uncommitted, visit == openings { await commit(.edit) }
                guard visit == openings else { return }
                guard !uncommitted else {
                    return app.say(.error, "Your last change could not be saved, so this version stays open. Try again.")
                }
                docVersion += 1  // an answer still on its way (a turn, a flip) is of the version being left
            }
            do {
                let reply = try await step(client, hash)
                guard visit == openings else { return }
                versions = reply.list
                if let state = reply.state {
                    take(state)
                    docVersion += 1
                    epoch.bump()
                    invalidate()
                }
                if edit { Task { await loadHistory() } }  // also after deleting a closed version: its steps are gone
                then(reply)
                succeeded()
            } catch {
                if case ServeError.ipc(let err) = error, err.code == .eLibraryBusy { busySeen = true }
                app.say(.error, AppModel.errorText(error))
            }
        }
    }

    // MARK: Look panel (Tauri `LookPanel.tsx`): the shelves, search and which presets are shown are the core's.

    var shelves: PresetShelves?
    /// The last read of the shelves failed; `shelves` then holds the answer before it, if any.
    private(set) var shelvesFailed = false
    var shelf = "All"
    var query = ""
    /// Preset id → its card drawn on this photo; a card keeps its old image until the new one comes.
    var lookThumbs: [String: CGImage] = [:]
    private var lookThumbsFailed: Set<String> = []
    /// No picture of this preset is coming: it could not be drawn, or the photo could not be opened.
    func lookThumbFailed(_ id: String) -> Bool {
        lookThumbs[id] == nil && (openFailure != nil || lookThumbsFailed.contains(id))
    }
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
        shelvesFailed = false
        let req = ShelfQueryReq(docPreset: DocPath.get(doc, "preset")?.string, query: query, shelf: shelf)
        Task {
            do {
                let found = try await client.presetShelfQuery(req)
                guard req.query == query, req.shelf == shelf else { return }  // a newer query is on its way
                shelves = found
                shelvesFailed = false
                pumpThumbs()
            } catch {
                if req.query == query, req.shelf == shelf { shelvesFailed = true }
                failed(error)
            }
        }
    }

    /// The core ignores preset and strength in the thumbs document, so they are not part of the key either.
    private var thumbKey: String { DocPath.set(DocPath.set(doc, "preset", nil), "strength", nil).text() }

    /// Asks for the next batch of card thumbs when `LookThumbs` allows; while it settles, looks again afterwards.
    private func pumpThumbs() {
        guard let client, let session, let shown = shelves?.shown else { return }
        let key = thumbKey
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
        lookThumbsFailed.subtract(batch)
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
            // `LookThumbs` asks again only for another document: until then a card without a picture has failed.
            if key == thumbKey { lookThumbsFailed.formUnion(batch.filter { lookThumbs[$0] == nil }) }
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
        let view = wire(shownPos)  // the main frame's view, so the hover lines up with it when zoomed
        Task {
            do {
                let result = try await client.previewHover { rid in
                    PreviewHoverReq(docJson: text, presetId: id, requestId: rid, session: session, view: view)
                }
                guard hovering == id, self.session == session, wire(shownPos) == view, let copied = result.frames,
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
        wholeEdits += 1
        Task {
            defer { wholeEdits -= 1 }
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

    // MARK: "?" explain (Tauri `ExplainPopover.tsx`): the help line, the two documents and the "no change" call are the core's.

    struct Explain {
        let control: PanelControl
        var plan: ExplainPlan?
        /// Two panes, or none (no visible change, or not answered yet).
        var images: [CGImage] = []
        var same = false
        var failure: String?
        /// An ask is waiting, in flight or to be repeated: the captions say "updating".
        var busy = true
    }
    private(set) var explain: Explain?
    /// The HSL row's open tab; its "?" explains that tab.
    var hslTab: HslTab = .h
    var hslTabId: String {
        get { hslTab.rawValue }
        set { hslTab = HslTab(rawValue: newValue) ?? .h }
    }
    private var explainAsk = ExplainAsk()
    private var explainLanes = LaneFilter()
    private var explainTimer: Task<Void, Never>?

    var learningMode: Bool { app.learningMode }

    /// The panel menu's "Learning mode": the setting is written as the Library view writes it.
    func setLearningMode(_ on: Bool) {
        Task {
            if let message = await app.setLearningMode(on) {
                banner = message
                announce(message)
            } else if !on {
                explainClose()
            }
        }
    }

    private func explainTab(_ control: PanelControl) -> HslTab { control.id == "basic.hsl" ? hslTab : .h }

    /// The popover opens (or the HSL tab changed under it): the plan's text first, then the first ask at once.
    func explainOpen(_ control: PanelControl) {
        guard disabled == nil, let client else { return }
        let token = explainAsk.open(control.id)
        explain = Explain(control: control)
        let req = ExplainPlanReq(control: control.id, docJson: doc.text(), tab: explainTab(control))
        Task {
            do {
                let plan = try await client.editExplainPlan(req)
                guard explainAsk.isCurrent(token) else { return }
                explain?.plan = plan
                explainPump()
            } catch {
                guard explainAsk.isCurrent(token) else { return }
                explainAsk.close()
                explain?.failure = AppModel.errorText(error)
                explain?.busy = false
            }
        }
    }

    /// The popover closes; with `id`, only when it is that control's (a closing popover must not close the next one).
    func explainClose(_ id: String? = nil) {
        if let id, explain?.control.id != id { return }
        explainAsk.close()
        explainTimer?.cancel()
        explain = nil
    }

    /// The document changed while the popover is open: the renders are asked for again after 250 ms of quiet.
    func explainDocChanged() {
        explainAsk.changed(at: now())
        explainPump()
    }

    private func explainPump() {
        explainTimer?.cancel()
        guard let explain, explain.plan != nil else { return }
        if let token = explainAsk.next(at: now()) {
            explainSend(token, explain.control)
        } else if let wait = explainAsk.remaining(at: now()) {
            explainTimer = Task {
                try? await Task.sleep(for: .seconds(wait + 0.01))
                if !Task.isCancelled { explainPump() }
            }
        }
        self.explain?.busy = explainAsk.busy
    }

    private func explainSend(_ token: Int, _ control: PanelControl) {
        guard let client, let session else { return explainAsk.close() }
        let (text, tab) = (doc.text(), explainTab(control))
        Task {
            do {
                let result = try await client.previewExplainPair { id in
                    PreviewExplainPairReq(
                        control: control.id, docJson: text, requestId: id, session: session, tab: tab)
                }
                // One admit for the reply, on its first frame: the frames of a reply share a request id.
                if explainAsk.done(token), self.session == session, let copied = result.frames,
                    let first = copied.frames.first,
                    explainLanes.admit(session: first.session, kind: first.kind, requestId: first.requestId)
                {
                    let images = copied.frames.compactMap { Self.image(copied, $0) }
                    if images.count == copied.frames.count, images.count <= 2 {
                        explain?.images = images.count == 2 ? images : []
                        explain?.same = images.count == 1  // one frame: no visible change
                        explain?.failure = nil
                    }
                }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSuperseded {
                _ = explainAsk.superseded(token, at: now())  // still updating: asked again after the quiet
            } catch {
                if explainAsk.done(token) { explain?.failure = AppModel.errorText(error) }
            }
            explainPump()
        }
    }

    // MARK: Photo notes: what is a note, its words and its control are the core's (`photo_notes`, `photo_check`).

    /// The open photo's notes; `focus` is nil until the photo has been checked.
    private(set) var notes: PhotoNotes?
    /// The last read of the notes failed.
    private(set) var notesFailed = false
    /// The photo whose focus check is running.
    private var checking: String?
    var checkingFocus: Bool { checking != nil && checking == hash }
    /// Library's tile marks (`library_notes_summary`): the worst severity by photo hash.
    var noteMarks: [String: Severity] = [:]
    /// The control "Go to" asked for; the Fine-tune tab opens its section and scrolls to it, then clears this.
    var reveal: String?
    @ObservationIgnored private var tried: String?
    @ObservationIgnored private var notesTimer: Task<Void, Never>?

    /// Reads the notes 400 ms after the last change, so a drag asks once.
    private func notesSoon() {
        notesTimer?.cancel()
        notesTimer = Task {
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { await loadNotes() }
        }
    }

    private func loadNotes() async {
        guard let client, let asked = hash, let session, stored == .ok else { return }
        let text = doc
        do {
            let got = try await client.photoNotes(PhotoNotesReq(docJson: text.text(), hash: asked, session: session))
            guard asked == hash else { return }  // the latest photo wins
            notes = got
            notesFailed = false
            if got.focus == nil, tried != asked {  // one check per opening, whatever it finds
                tried = asked
                await checkFocus(asked)
            }
        } catch {
            if asked == hash { notesFailed = true }
            failed(error)
        }
    }

    /// The focus check job, awaited; its notes join the exposure ones of the photo if that is still the open one.
    private func checkFocus(_ asked: String) async {
        guard let client, checking != asked else { return }
        checking = asked
        defer { if checking == asked { checking = nil } }
        do {
            let done = try await client.waitJob(try await client.photoCheck(PhotoCheckReq(hash: asked)))
            if asked == hash, case .photoCheck(let found)? = done, let found, let now = notes {
                notes = PhotoNotes(exposure: now.exposure, focus: found)
            }
        } catch {
            failed(error)
        }
    }

    /// The panel's own label of a control, for "Go to …"; nil when the panel has no such control.
    func controlLabel(_ id: String) -> String? {
        panel?.sections.lazy.flatMap(\.controls).first { $0.id == id }?.label
    }

    func goTo(_ id: String) {
        if ["geometry.rotate", "geometry.crop", "geometry.straighten"].contains(id) {
            if !cropping { toggleCropping() }
            return
        }
        panelTab = .fineTune
        reveal = id
    }

    // MARK: Focus peek: debounced sharpness grid overlay (`previewFocusMap`).

    func toggleFocusPeek() {
        pokeActionBar()
        focusPeek.toggle()
        if focusPeek {
            focusMapSoon(immediate: true)
        } else {
            focusTimer?.cancel()
            focusTimer = nil
            focusMap = nil
        }
    }

    /// Fetches `previewFocusMap` 300 ms after the last photo or edit change (or immediately when toggled on).
    private func focusMapSoon(immediate: Bool = false) {
        focusTimer?.cancel()
        guard focusPeek else { return }
        focusTimer = Task {
            if !immediate { try? await Task.sleep(for: .milliseconds(300)) }
            guard !Task.isCancelled else { return }
            await fetchFocusMap()
        }
    }

    private func fetchFocusMap() async {
        guard focusPeek, let client, let session, let asked = hash else { return }
        let text = doc.text()
        do {
            let map = try await client.previewFocusMap(PreviewHistogramReq(docJson: text, session: session))
            guard focusPeek, self.hash == asked, self.session == session else { return }
            focusMap = map
        } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
        } catch {
            failed(error)
        }
    }

    // MARK: Close-ups: a 1:1 loupe under the pointer and a crop of each face the core finds (`preview_faces`).
    // ponytail: both render on the core's main lane (no view-taking command has its own), so they go only while no
    // main render is in flight or an edit is running, one at a time; a superseded one waits for the next change.

    struct CloseFace: Identifiable {
        let id: Int
        /// x0, y0, x1, y1 as fractions of the rendered photo.
        let box: [Double]
        var image: CGImage?
        /// The document the image was rendered for (or tried for).
        var key: String?
    }

    /// The fold is open; kept in the library's local store, default open. Nothing is fetched while it is closed.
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
    static let loupeSize = CGSize(width: 256, height: 160)
    static let faceSide: CGFloat = 40
    static let mostFaces = 6
    /// The last loupe image stays when the pointer leaves the photo.
    private(set) var loupe: CGImage?
    private(set) var faces: [CloseFace] = []
    /// `previewFaces` has answered for this photo, so an empty list means no faces.
    private(set) var facesKnown = false
    private(set) var facesFailed = false
    private var facesDoc: String?
    private var loupePoint: [Double]?
    private var loupeDirty = false
    private var closeBusy = false
    private var closeLanes = LaneFilter()
    @ObservationIgnored private var closeupsTimer: Task<Void, Never>?

    private func resetCloseups() {
        loupe = nil
        faces = []
        facesKnown = false
        facesFailed = false
        facesDoc = nil
        loupePoint = nil
        loupeDirty = false
    }

    /// Looks again 400 ms after the last change (a drag asks once), and when the fold opens.
    private func closeupsSoon() {
        closeupsTimer?.cancel()
        guard closeupsOpen else { return }
        closeupsTimer = Task {
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { await refreshCloseups() }
        }
    }

    private func refreshCloseups() async {
        guard closeupsOpen, let client, let session, let asked = hash, stored == .ok, !schedule.editing else { return }
        loupeDirty = loupeOn && loupePoint != nil  // the edit changed what is under the pointer
        let text = doc.text()
        if text != facesDoc {
            do {
                let boxes = try await client.previewFaces(PreviewHistogramReq(docJson: text, session: session))
                guard asked == hash, self.session == session else { return }  // the latest photo wins
                // An old crop stays on its tile until the new one is drawn, so tiles do not blink.
                faces = boxes.filter { $0.count == 4 }.prefix(Self.mostFaces).enumerated().map { i, box in
                    CloseFace(id: i, box: box, image: faces.indices.contains(i) ? faces[i].image : nil, key: nil)
                }
                facesDoc = text
                facesKnown = true
                facesFailed = false
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
            } catch {
                if asked == hash { facesFailed = true }
                failed(error)
            }
        }
        closePump()
    }

    /// The pointer over the photo, in points from the canvas centre: the loupe follows it. Off the picture or at
    /// nil the last loupe stays.
    func loupeMove(_ p: CGPoint?) {
        guard closeupsOpen, loupeOn, let p, !uncropped, let g = geo() else { return }
        let (r, c) = resolve(shownPos, g.o, g.vw, g.vh)
        let u = c[0] + p.x * pointScale / (g.o.w * r)
        let v = c[1] + p.y * pointScale / (g.o.h * r)
        guard (0...1).contains(u), (0...1).contains(v) else { return }
        loupePoint = [u, v]
        loupeDirty = true
        closePump()
    }

    /// The next close-up render: the loupe first, then the faces without a crop of the current document.
    private func closePump() {
        guard closeupsOpen, !closeBusy, afterInFlight == 0, !schedule.editing, !uncropped, let session, let g = geo()
        else { return }
        if loupeOn, loupeDirty, let at = loupePoint {
            loupeDirty = false
            let size = Self.loupeSize
            let view = RawflowProtocol.View(
                center: at, viewport: [Int(size.width * pointScale), Int(size.height * pointScale)], zoom: .ratio(1))
            closeRender(session, doc.text(), view) { [self] in if let image = $0 { loupe = image } }
            return
        }
        guard let text = facesDoc, let i = faces.firstIndex(where: { $0.key != text }) else { return }
        let b = faces[i].box
        let side = Int(Self.faceSide * pointScale)
        // The face box fills about two thirds of the tile.
        let ratio = Double(side) * 0.66 / max(1, (b[2] - b[0]) * g.o.w, (b[3] - b[1]) * g.o.h)
        let view = RawflowProtocol.View(
            center: [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2], viewport: [side, side],
            zoom: .ratio(min(ViewMath.maxZoom, max(ViewMath.minZoom, ratio))))
        closeRender(session, text, view) { [self] image in
            guard faces.indices.contains(i), faces[i].box == b else { return }
            if let image { faces[i].image = image }
            faces[i].key = text  // tried: a failure waits for the next document change
        }
    }

    private func closeRender(
        _ session: SessionId, _ text: String, _ view: RawflowProtocol.View, done: @escaping (CGImage?) -> Void
    ) {
        guard let client else { return }
        closeBusy = true
        Task {
            var image: CGImage?
            do {
                let result = try await client.previewRender { id in
                    PreviewRenderReq(
                        before: false, clipHighlights: false, clipShadows: false, docJson: text, dragging: false,
                        requestId: id, session: session, uncropped: false, view: view)
                }
                if self.session == session, let copied = result.frames, let f = copied.frames.first,
                    closeLanes.admit(session: f.session, kind: f.kind, requestId: f.requestId)
                {
                    image = Self.image(copied, f)
                }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSuperseded || err.code == .ePreviewSession {
            } catch {
                failed(error)
            }
            closeBusy = false
            if self.session == session { done(image) }
            closePump()
        }
    }

    /// A face tile was clicked: the main view centres on it with the face filling about 60 % of the view.
    func zoomToFace(_ i: Int) {
        guard canZoom, faces.indices.contains(i), let g = geo() else { return }
        let b = faces[i].box
        let z = 0.6 * min(g.vw / max(1, (b[2] - b[0]) * g.o.w), g.vh / max(1, (b[3] - b[1]) * g.o.h))
        setPos(
            z <= fitScale(g.o, g.vw, g.vh) * 1.001
                ? .fit
                : ViewPos(zoom: min(ViewMath.maxZoom, z), center: [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2]))
    }

    // MARK: Keys and menus (S14 §2.13 item 5)

    /// The actions this slice runs; every other `keys.json` row keeps its menu item, disabled.
    static let built = Set(VersionTabs.actions).union([
        "edit.undo", "edit.redo", "photo.prev", "photo.next", "view.before_hold", "view.split", "edit.reset_all",
        "edit.auto", "go.preset_search", "photo.rotate_left", "photo.rotate_right", "tool.wb_picker",
        "tool.crop", KeyRouter.cropConfirm, KeyRouter.cropCancel, "view.zoom_toggle", "view.zoom_in", "view.zoom_out",
        "edit.copy", "edit.paste", "edit.paste_picker", "edit.apply_previous", "select.all", "select.none", "select.extend",
        "tool.retouch", "retouch.size_down", "retouch.size_up", "retouch.show_spots", KeyRouter.retouchDone,
        KeyRouter.retouchCancel, KeyRouter.retouchRemove, "view.clipping", "photo.pick", "photo.reject", "photo.unflag",
    ])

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
        case "edit.copy": copyEdits()
        case "edit.paste": if disabled == nil { app.pasteNow() }
        case "edit.paste_picker": if disabled == nil { app.paste() }
        case "edit.apply_previous": if disabled == nil { app.applyPrevious() }
        case "view.clipping":
            let on = !(clipHighlights || clipShadows)
            (clipHighlights, clipShadows) = (on, on)
        case "go.preset_search":
            panelTab = .look
            searchFocus = true
        case "photo.rotate_left": rotate(-1)
        case "photo.rotate_right": rotate(1)
        case "tool.wb_picker": togglePicking()
        case "tool.crop": toggleCropping()
        case KeyRouter.cropConfirm: confirmCrop()
        case KeyRouter.cropCancel: cancelCrop()
        case "tool.retouch": toggleRetouching()
        case "retouch.size_down", "retouch.size_up":
            guard retouching else { return }
            let up = action == "retouch.size_up"
            setBrush(r: RetouchLayout.step(radius: retouchBrush.r, by: up ? 1 : -1), feather: nil)
        case "retouch.show_spots": if retouching { retouchShown.toggle() }
        case KeyRouter.retouchDone: confirmRetouch()
        case KeyRouter.retouchCancel: cancelRetouch()
        case KeyRouter.retouchRemove: removeSpot()
        case "view.zoom_toggle": zoomToggle()
        case "view.zoom_in": zoomIn()
        case "view.zoom_out": zoomOut()
        default:
            if let slot = VersionTabs.slot(action, in: versions?.versions.map(\.slot) ?? []) { openVersion(slot) }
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
