// SPDX-License-Identifier: GPL-3.0-or-later
// Card's calls to serve (Tauri `state/app.tsx` `CardStep`, `views/Card.tsx` and `views/card/`): the trip and the open
// step, and for each step its plan, its job and what came out. Which step is next is the core's word (`FlowModel`). The state lives here, not in the view, so
// a job and its result survive leaving Card (Tauri keeps the screen mounted for the same reason). Core errors show
// the core's message. Freeing the card goes only plan, then confirm, then apply with the plan's id.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

/// The steps Card shows; Edit, Export and Back up have their own views.
enum CardStep: Int, CaseIterable {
    case `import`, cull, free

    /// The name kept in the saved run.
    var wireName: String {
        switch self {
        case .import: "import"
        case .cull: "cull"
        case .free: "free"
        }
    }
}

/// One job's life cycle (Tauri `Run<T>`).
enum CardRun<T> {
    case idle
    case running(JobId?)
    case done(T)
    case failed(String)

    var value: T? { if case .done(let v) = self { v } else { nil } }
    var job: JobId? { if case .running(let j) = self { j } else { nil } }
    var running: Bool { if case .running = self { true } else { false } }
    var idle: Bool { if case .idle = self { true } else { false } }
    var error: String? { if case .failed(let t) = self { t } else { nil } }

    /// Which of the four it is, for the view's transitions.
    var phase: Int {
        switch self {
        case .idle: 0
        case .running: 1
        case .done: 2
        case .failed: 3
        }
    }
}

/// A read-only plan on its way.
enum CardPlan<T> {
    case none
    case checking
    case ready(T)
    case failed(String)

    var value: T? { if case .ready(let v) = self { v } else { nil } }
    var none: Bool { if case .none = self { true } else { false } }
    var checking: Bool { if case .checking = self { true } else { false } }
}

/// A planned trip as the person edits it (the core's `TripRow`): `include` is its checkbox.
struct EditableTrip: Identifiable, Equatable {
    var id: String { start }
    var name: String
    let start: String
    var end: String
    let joins: String?
    var photos: Int
    var videos: Int
    var bytes: Int
    var already: Int
    var include = true

    init(_ t: PlannedTrip) {
        name = t.name
        start = t.start
        end = t.end
        joins = t.joins
        photos = t.photos
        videos = t.videos
        bytes = t.bytes
        already = t.already
    }

    /// A row as the core returns it (tags, merging and the selection are the core's).
    init(_ r: RawflowProtocol.TripRow) {
        name = r.name
        start = r.start
        end = r.end
        joins = r.joins
        photos = r.photos
        videos = r.videos
        bytes = r.bytes
        already = r.already
        include = r.include
    }

    var wire: RawflowProtocol.TripRow {
        RawflowProtocol.TripRow(
            already: already, bytes: bytes, end: end, include: include, joins: joins, name: name, photos: photos,
            start: start, videos: videos)
    }

    /// "2026-12-09" for one day, "2026-12-09 to 2026-12-12" for several.
    var when: String { start == end ? start : "\(start) to \(end)" }
}

/// A photo the cull suggests rejecting.
struct Suggested: Identifiable, Equatable {
    var id: String { hash }
    let name: String
    let hash: String
    let path: String
    let reason: String

    init(_ s: CullSuggested) {
        name = s.name
        hash = s.hash
        path = s.path
        reason = s.reason
    }
}

struct FreeKey: Hashable {
    let rejects: Bool
    let again: Int
    let idle: Bool
}

struct CardFailure: Error { let text: String }
let noResult = "The job ended without a result. Try again."

@MainActor
@Observable
final class CardModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    // MARK: Steps

    var step = CardStep.import
    /// Steps finished for `trip`, kept with the saved run.
    var finished: Set<CardStep> = []
    /// The trip the steps act on; before an import or a choice they act on the newest one.
    private(set) var trip: TripFolder?
    /// The last import's trips that exist in the library.
    private(set) var importedTrips: [TripFolder] = []

    /// By folder when it has one: that survives a rename.
    var tripRef: TripStatusReq? {
        trip.map { TripStatusReq(folder: $0.folder, trip: $0.folder == nil ? $0.name : nil) }
    }
    /// The trip under the name it has now.
    var shoots: [String] { trip.map { t in [tripRef.flatMap(app.flow.status)?.trip ?? t.name] } ?? [] }

    /// Makes `t` the trip the steps act on. False while a job still works on another.
    func choose(_ t: TripFolder) -> Bool {
        if let trip, t.folder == trip.folder, t.folder != nil || t.name == trip.name { return true }
        guard !cullRun.running, !busy, !freeRun.running, !importRun.running else {
            app.say(.info, "The card is still busy with \(trip?.name ?? "another trip"). Try again when it is done.")
            return false
        }
        newTrip()
        trip = t
        if importedTrips.contains(t) { finished = [.import] }  // the other trip's steps are not this one's
        return true
    }

    func finish(_ s: CardStep) {
        finished.insert(s)
        restored = false
        if let trip, importedTrips.contains(trip) { saveRun() }
    }

    /// The card run, kept per device so it survives a quit; `restored` is true until the person acts after a launch.
    var restored = false
    /// True once a `copy` succeeded for the current `src` (or the run was restored): only then is the run saved.
    @ObservationIgnored private var runOwned = false
    @ObservationIgnored private var runLoaded = false
    @ObservationIgnored private var runLoading = false
    /// True until the first look for a saved run has ended, well or not.
    private(set) var restoring = true
    /// Saves and clears go through one chain, so the last call is the last write. A failed write says so.
    @ObservationIgnored private var runWrite: Task<Void, Never>?

    private func writeRun(_ value: JSON) {
        guard let client = app.client else { return }
        let before = runWrite
        runWrite = Task {
            await before?.value
            do {
                try await client.localSet(LocalSetReq(key: "card_run", value: value))
            } catch {
                notKept("The card's progress could not be saved, so it may be wrong after a restart.", error)
            }
        }
    }

    /// Something Card remembers could not be saved or read.
    private func notKept(_ text: String, _ error: Error) {
        if case ServeError.ipc(let err) = error, err.silent { return }
        app.say(.error, text)
    }

    private func saveRun() {
        guard runOwned, let src, !importedTrips.isEmpty else { return }
        // `finished` is the open trip's, and a relaunch opens the first one.
        let ordered = importedTrips.filter { $0 == trip } + importedTrips.filter { $0 != trip }
        let trips = ordered.compactMap { t in
            t.folder.map { JSON.object(["name": .string(t.name), "folder": .int(Int64($0))]) }
        }
        let steps = CardStep.allCases.filter { finished.contains($0) }.map { JSON.string($0.wireName) }
        writeRun(.object(["src": .string(src), "trips": .array(trips), "finished": .array(steps)]))
    }

    private func clearSavedRun() { writeRun(.null) }

    /// Once, when Card is first shown: continue the card of the last launch, unless a card was already chosen.
    /// Only saved trips that are still in the library (same folder and name) come back.
    func loadRun() async {
        guard !runLoaded, !runLoading else { return }
        guard let client = app.client else { restoring = false; return }
        runLoading = true
        defer {
            runLoading = false
            restoring = false
        }
        let (saved, library): (JSON, [Trip])
        do {
            saved = try await client.localGet(LocalGetReq(key: "card_run"))
            guard !Task.isCancelled else { return }
            guard case .object = saved else { runLoaded = true; return }
            library = try await client.libraryTrips()
        } catch {
            if !Task.isCancelled { notKept("The last card could not be read. Open Card again to retry.", error) }
            return
        }
        guard !Task.isCancelled, case .object(let o) = saved else { return }
        runLoaded = true
        guard src == nil, case .string(let from)? = o["src"], case .array(let trips)? = o["trips"],
            case .array(let steps)? = o["finished"]
        else { return }
        let folders: [TripFolder] = trips.compactMap {
            guard case .object(let t) = $0, case .string(let name)? = t["name"], case .int(let id)? = t["folder"],
                library.contains(where: { $0.folder == Int(id) && $0.name == name })
            else { return nil }
            return TripFolder(folder: Int(id), name: name)
        }
        guard !folders.isEmpty else { clearSavedRun(); return }
        let done = Set(steps.compactMap { s -> CardStep? in
            guard case .string(let n) = s else { return nil }
            return CardStep.allCases.first { $0.wireName == n }
        })
        src = from
        importedTrips = folders
        runOwned = true
        if let trip {  // Card was opened for a trip: that one stays
            if folders.contains(trip) { finished.insert(.import) }
            return
        }
        trip = folders.first
        finished = done
        step = CardStep.allCases.first { !done.contains($0) } ?? .free
        restored = true
    }

    /// "Start a new card": forget the restored run and go back to the first step.
    func startNew() {
        src = nil
        importPlan = .none
        rows = []
        importRun = .idle
        newCard()
        step = .import
        clearSavedRun()
    }

    /// A new import: the other steps start from scratch, not from the last card's results.
    private func newCard() {
        runOwned = false
        importedTrips = []
        trip = nil
        newTrip()
    }

    /// Another trip: nothing of the last one's steps stays.
    private func newTrip() {
        restored = false
        finished = []
        cullRun = .idle
        unticked = []
        confirmed = nil
        note = nil
        details = nil
        freeRun = .idle
        freeRejects = false  // asked for each trip: it deletes files that have no backup
        freePlan = .none
        freeAgain += 1
        confirm = nil
        freeError = ""
        why = false
    }

    // MARK: Import

    var src: String?
    var importPlan = CardPlan<Int>.none  // ready: files already imported
    /// Files on the card the import cannot take, by extension.
    var leftOut: [String: Int] = [:]
    var rows: [EditableTrip] = []
    /// From the core, one per row, for the rows as they were last sent (`refreshRows`).
    var tags: [RowTag] = []
    var problem: Problem?
    /// Why the core could not check or merge the rows.
    var rowsError: String?
    var selected: [TripSel] = []
    var root = ""
    /// Off: the photos are opened where they are, on the card.
    var copies = true
    var sent: CardImportTripsReq?
    var importRun = CardRun<TripsImportResult>.idle
    /// The photos of the last import, as the page draws them.
    private(set) var film: ImportFilm?
    @ObservationIgnored private var reads = 0
    @ObservationIgnored private var rowReads = 0
    /// The row whose merge is on its way.
    private(set) var merging: EditableTrip.ID?
    /// From the click on "Import N trips" to the end of its copy.
    private(set) var importing = false

    func chooseCard() {
        if let path = pickFolder(prompt: "Choose", start: "/Volumes") { Task { await read(path) } }
    }

    func changeRoot() {
        if let path = pickFolder(prompt: "Choose") { setRoot(path) }
    }

    /// Kept for the next card too: `card_trips_plan` offers it again.
    func setRoot(_ path: String) {
        root = path
        guard let client = app.client else { return }
        Task { try? await client.localSet(LocalSetReq(key: "import_root", value: .string(path))) }
    }

    /// Without a copy: the card's folder joins the library, where edits are kept by each photo's content. Nothing on
    /// the card changes. Opening the same card again scans it again.
    func openFromCard() {
        guard let src else { return }
        app.go(.library)
        app.addFolder(URL(fileURLWithPath: src), orEnclosing: true)
    }

    /// The plan is read-only: nothing is written until "Import N trips".
    func read(_ from: String) async {
        guard let client = app.client else { return }
        reads += 1
        let at = reads
        if from != src {  // another card: its run is no longer this one's
            newCard()
            clearSavedRun()
        }
        restored = false
        src = from
        importRun = .idle
        importPlan = .checking
        do {
            let p = try await client.cardTripsPlan(CardTripsPlanReq(src: from))
            let checked = try await client.cardTripsRows(CardTripsRowsReq(rows: p.trips.map { EditableTrip($0).wire }))
            guard at == reads else { return }  // a later read (two folders chosen in a row) wins
            show(checked)
            root = p.defaultRoot
            leftOut = p.leftOut
            importPlan = .ready(p.already)
        } catch {
            if at == reads { importPlan = .failed(Self.message(error)) }
        }
    }

    func copy(_ req: CardImportTripsReq) async {
        guard !importRun.running else { return }
        sent = req
        film = ImportFilm(app: app, reel: ImportReel(card: req.src, planned: planned(req.trips)))
        let res = await start(\.importRun) { try await $0.cardImportTrips(req) } pick: {
            if case .cardImportTrips(let v)? = $0 { v } else { nil }
        }
        if let res { film?.reel.finish(res.report) }
        guard let res, !res.report.cancelled else { return }
        // The trips that are shoots now: a new name with nothing left to copy made no trip. None at all: the card's
        // trips stay as they were (an empty list would mean the newest, unrelated shoot).
        let made = res.trips.filter { $0.folder != nil }
        guard !made.isEmpty else { return }
        newCard()
        importedTrips = made
        trip = made.first
        runOwned = true
        finish(.import)
    }

    /// How many photos each trip should bring; none when some are in already, because the plan counts those with the videos.
    private func planned(_ trips: [TripSel]) -> [ImportReel.Planned] {
        var out: [ImportReel.Planned] = []
        for sel in trips {
            guard let row = rows.first(where: { $0.start == sel.start }), row.already == 0 else { return [] }
            if let i = out.firstIndex(where: { $0.title == sel.name }) {
                out[i] = ImportReel.Planned(title: sel.name, when: out[i].when, photos: out[i].photos + row.photos)
            } else {
                out.append(ImportReel.Planned(title: sel.name, when: row.when, photos: row.photos))
            }
        }
        return out
    }

    func backToTrips() { importRun = .idle }

    func openInLibrary(_ folder: Int) {
        app.choose(folder: folder)
        app.go(.library)
    }

    private func show(_ r: CardTripsRows) {
        rowReads += 1
        rowsError = nil
        rows = r.rows.map(EditableTrip.init)
        tags = r.tags
        problem = r.problem
        selected = r.selected
    }

    /// Row `i` and the next become one (the core's `card_trips_merge`). An answer for rows that have been
    /// edited since is dropped. `apply` wraps the change, so the view can animate it.
    func mergeNext(_ i: Int, apply: (() -> Void) -> Void) async {
        guard merging == nil, rows.indices.contains(i), let client = app.client else { return }
        merging = rows[i].id
        defer { merging = nil }
        rowReads += 1
        let at = rowReads
        let sent = rows
        do {
            let merged = try await client.cardTripsMerge(CardTripsMergeReq(index: i, rows: sent.map(\.wire)))
            guard at == rowReads, sent == rows else { return }
            apply { show(merged) }
        } catch {
            if at == rowReads { rowsError = Self.message(error) }
        }
    }

    /// Asks the core for the tags, problem and selection of the rows as they are now; called when they change.
    func refreshRows() async {
        guard let client = app.client, !rows.isEmpty else { return }
        rowReads += 1
        let at = rowReads
        do {
            let r = try await client.cardTripsRows(CardTripsRowsReq(rows: rows.map(\.wire)))
            guard at == rowReads else { return }
            rowsError = nil
            tags = r.tags
            problem = r.problem
            selected = r.selected
        } catch {
            if at == rowReads { rowsError = Self.message(error) }
        }
    }

    /// "Import N trips": the core checks the rows as they are now, then their selection is what is copied.
    func importSelected() async {
        guard !importing, let client = app.client, let src else { return }
        importing = true
        defer { importing = false }
        do {
            let r = try await client.cardTripsRows(CardTripsRowsReq(rows: rows.map(\.wire)))
            rowsError = nil
            tags = r.tags
            problem = r.problem
            selected = r.selected
            guard r.problem == nil else { return }
            await copy(CardImportTripsReq(auto: true, root: root, src: src, trips: r.selected))
        } catch {
            rowsError = Self.message(error)
        }
    }

    // MARK: Cull

    var cullRun = CardRun<CullReport>.idle
    var unticked: Set<String> = []
    var confirmed: (n: Int, bad: [String])?
    /// What P, X or U did last; `retry` is set when it could not be saved.
    var note: (text: String, retry: (photo: Suggested, flag: Flag)?)?
    var busy = false
    var details: [String]?
    var thumbs: [String: NSImage] = [:]
    var thumbsFailed: Set<String> = []

    var report: CullReport? { cullRun.value }
    var list: [Suggested] { (report?.suggested ?? []).map(Suggested.init) }
    var ticked: [Suggested] { list.filter { !unticked.contains($0.hash) } }
    var reviewing: Bool { !list.isEmpty && confirmed == nil }

    func suggest() async {
        guard !cullRun.running else { return }
        unticked = []
        confirmed = nil
        note = nil
        let res = shoots
        let rep = await start(\.cullRun) { try await $0.cardCull(CardCullReq(shoot: nil, shoots: res)) } pick: {
            if case .cardCull(let v)? = $0 { v } else { nil }
        }
        if let rep, !rep.cancelled, rep.failed.isEmpty, (rep.suggested ?? []).isEmpty { finish(.cull) }
    }

    func toggle(_ hash: String) {
        if unticked.contains(hash) { unticked.remove(hash) } else { unticked.insert(hash) }
    }

    /// The tile's thumbnail. A just-imported photo may not be in the library yet: then the tile shows a symbol, and
    /// the thumbnail is asked for again when the tile next appears.
    func thumb(_ hash: String) async {
        guard thumbs[hash] == nil, let client = app.client else { return }
        guard let path = try? await client.libraryThumbnail(ThumbnailReq(key: .hash(hash), kind: .base)),
            let image = NSImage(contentsOfFile: path)
        else {
            if !Task.isCancelled { thumbsFailed.insert(hash) }
            return
        }
        thumbsFailed.remove(hash)
        thumbs[hash] = image
    }

    /// The core's `library_set_flags`: by hash, a photo still pending in the library is hashed from its path first.
    private func setFlags(_ photos: [Suggested], _ f: Flag, _ client: ServeClient) async throws -> SetFlagsResult {
        let job = try await client.librarySetFlags(
            SetFlagsReq(flag: f, photos: photos.map { FlagPhoto(hash: $0.hash, path: $0.path) }))
        guard case .setFlags(let r)? = try await client.waitJob(job) else { throw CardFailure(text: noResult) }
        return r
    }

    /// P keep, X reject, U clear on one tile. The note and the tick change at once and the flag is saved after. A keep
    /// that could not be saved stays unticked, so Confirm still leaves that photo alone.
    func flag(_ s: Suggested, _ f: Flag) async {
        guard let client = app.client else { return }
        if f == .pick { unticked.insert(s.hash) }  // a kept photo must not be rejected by Confirm
        note = ("\(s.name): \(f == .pick ? "kept" : f == .reject ? "rejected" : "cleared")", nil)
        do {
            do {
                try await client.librarySetFlag(SetFlagReq(flag: f, hash: s.hash))
            } catch ServeError.ipc(let err) where err.code == .ePhotoUnknown {
                // Just imported, not in the library yet: the core hashes it from its path first.
                if let bad = try await setFlags([s], f, client).failed.first { throw CardFailure(text: bad.error) }
            }
            await app.loadItems()
        } catch {
            note = ("\(s.name) could not be saved: \(Self.message(error))", (s, f))
        }
    }

    func confirmRejects() async {
        guard !busy, let client = app.client else { return }
        busy = true
        do {
            let r = try await setFlags(ticked, .reject, client)
            let bad = r.failed.map { "\($0.name): \($0.error)" }
            confirmed = (r.done, bad)
            if bad.isEmpty { finish(.cull) }
        } catch {
            confirmed = (0, [Self.message(error)])
        }
        busy = false
        await app.loadItems()
    }

    // MARK: Free the card

    var freeRejects = false
    var freePlan = CardPlan<CardFreePlan>.none
    /// The plan is being read again, the last one stays in `freePlan` meanwhile.
    private(set) var freeChecking = false
    /// "Free card…" is fetching the plan its dialog will show.
    private(set) var opening = false
    var freeRun = CardRun<FreeResult>.idle
    var freeAgain = 0
    var why = false
    var confirm: CardFreePlan?
    var freeError = ""

    var freeKey: FreeKey { FreeKey(rejects: freeRejects, again: freeAgain, idle: freeRun.idle) }

    private var freeReq: CardFreePlanReq {
        CardFreePlanReq(rejectsWithoutBackup: freeRejects, shoot: nil, shoots: shoots)
    }

    func readFreePlan() async {
        freeChecking = false
        guard freeRun.idle, let client = app.client else { return }
        freeChecking = true
        if freePlan.none { freePlan = .checking }
        let read: CardPlan<CardFreePlan>
        do { read = .ready(try await client.cardFreePlan(freeReq)) } catch { read = .failed(Self.message(error)) }
        guard !Task.isCancelled else { return }
        freePlan = read
        freeChecking = false
    }

    /// The dialog shows a plan fetched now, not the one on screen: the card may have changed since.
    func openConfirm() async {
        guard !opening, let client = app.client else { return }
        opening = true
        defer { opening = false }
        freeError = ""
        let asked = freeKey
        do {
            let fresh = try await client.cardFreePlan(freeReq)
            guard asked == freeKey else { return }  // another trip or choice meanwhile: not the plan that was asked for
            freePlan = .ready(fresh)
            if !fresh.files.isEmpty { confirm = fresh }
        } catch {
            if asked == freeKey { freeError = Self.message(error) }
        }
    }

    /// The only way to delete: the plan the person just confirmed, by its id.
    func free(_ p: CardFreePlan) async {
        guard !freeRun.running, let plan = confirm else { return }
        confirm = nil
        let res = await start(\.freeRun) { try await $0.cardFreeApply(CardFreeApplyReq(planId: plan.planId)) } pick: {
            if case .cardFree(let v)? = $0 { v } else { nil }
        }
        if let res, res.refused.isEmpty, !res.deleted.isEmpty {
            finish(.free)
            // The card's other trips stay in the saved run; after the last one it goes, and no later `finish` saves it again.
            guard trip == nil || importedTrips.contains(where: { $0 == trip }) else { return }
            importedTrips.removeAll { $0 == trip }
            if importedTrips.isEmpty {
                runOwned = false
                clearSavedRun()
            } else {
                finished = [.import]
                saveRun()
            }
        }
    }

    func newFreePlan() {
        freeRun = .idle
        freePlan = .none  // the old one lists files that are gone
        freeAgain += 1
    }

    // MARK: Jobs and helpers

    func cancel(_ job: JobId?) { if let job { app.cancel(job) } }

    private func start<T>(
        _ run: ReferenceWritableKeyPath<CardModel, CardRun<T>>,
        begin: (ServeClient) async throws -> JobId,
        pick: (JobResult?) -> T?
    ) async -> T? {
        await app.runJob(self, run, begin: begin, pick: pick)
    }

    private func pickFolder(prompt: String, start: String? = nil) -> String? {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = prompt
        if let start { panel.directoryURL = URL(fileURLWithPath: start) }
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    nonisolated static func message(_ error: Error) -> String {
        if case ServeError.ipc(let err) = error { return err.message }
        if let f = error as? CardFailure { return f.text }
        if case ServeError.stopped = error { return "The rawflow engine stopped before it answered. Try again." }
        return "The rawflow engine could not answer. Try again."
    }

    /// A row the core keeps as JSON (a failed photo, a failed file): text as it is, a pair joined, else its JSON.
    nonisolated static func rowText(_ j: JSON) -> String {
        switch j {
        case .string(let s): s
        case .array(let a): a.map(rowText).joined(separator: " — ")
        default: (try? JSONEncoder().encode(j)).map { String(decoding: $0, as: UTF8.self) } ?? ""
        }
    }

    /// Decimal units, as the wireframe shows them ("5.1 GB").
    nonisolated static func bytes(_ n: Int) -> String {
        if n >= 1_000_000_000 { return String(format: "%.1f GB", Double(n) / 1e9) }
        if n >= 1_000_000 { return String(format: "%.1f MB", Double(n) / 1e6) }
        return "\(max(1, Int((Double(n) / 1e3).rounded()))) KB"
    }

    /// "3 files rawflow cannot import stay on the card: 2 HIF, 1 MXF."; nil when nothing was left out.
    nonisolated static func leftOutText(_ files: [String: Int]) -> String? {
        let n = files.values.reduce(0, +)
        guard n > 0 else { return nil }
        let kinds = files.sorted { ($1.value, $0.key) < ($0.value, $1.key) }
            .map { "\($0.value) \($0.key == "no extension" ? "without an extension" : $0.key.uppercased())" }
        return "\(plural(n, "file")) rawflow cannot import \(n == 1 ? "stays" : "stay") on the card: \(kinds.joined(separator: ", "))."
    }

    nonisolated static func plural(_ n: Int, _ one: String, _ many: String? = nil) -> String {
        "\(n) \(n == 1 ? one : many ?? one + "s")"
    }
}
