// SPDX-License-Identifier: GPL-3.0-or-later
// Card's calls to serve (Tauri `state/app.tsx` `CardStep`, `views/Card.tsx` and `views/card/`): the step and the
// finished steps, and for each step its plan, its job and what came out. The state lives here, not in the view, so
// a job and its result survive leaving Card (Tauri keeps the screen mounted for the same reason). Core errors show
// the core's message. Freeing the card goes only plan, then confirm, then apply with the plan's id.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

/// The four steps, in order, with the words people see.
enum CardStep: Int, CaseIterable {
    case `import`, cull, backup, free

    /// The name kept in the saved run.
    var wireName: String {
        switch self {
        case .import: "import"
        case .cull: "cull"
        case .backup: "backup"
        case .free: "free"
        }
    }

    var label: String {
        switch self {
        case .import: "Import"
        case .cull: "Cull"
        case .backup: "Back up"
        case .free: "Free card"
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

struct BackupKey: Hashable {
    let req: CardBackupReq?
    let again: Int
    let running: Bool
}

struct FreeKey: Hashable {
    let rejects: Bool
    let again: Int
    let idle: Bool
}

private struct CardFailure: Error { let text: String }
private let noResult = "The job ended without a result. Try again."

@MainActor
@Observable
final class CardModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    // MARK: Steps

    var step = CardStep.import
    var finished: Set<CardStep> = []
    /// The trips of the last import; before an import the steps act on the newest trip (empty list).
    var shoots: [String] = []
    /// The last import's trips that exist in the library (for "Export <name> →"); empty in newest-trip mode.
    var importedTrips: [TripFolder] = []

    var tripsLine: String { "Trips: \(shoots.isEmpty ? "newest trip" : shoots.joined(separator: ", "))" }

    /// The first unfinished step after the current one.
    var next: CardStep? { CardStep.allCases.first { $0.rawValue > step.rawValue && !finished.contains($0) } }

    func finish(_ s: CardStep) {
        finished.insert(s)
        restored = false
        saveRun()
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
        let trips = importedTrips.compactMap { t in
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
        shoots = folders.map(\.name)
        finished = done
        step = CardStep.allCases.first { !done.contains($0) } ?? .free
        runOwned = true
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
        restored = false
        importedTrips = []
        shoots = []
        finished = []
        cullRun = .idle
        unticked = []
        confirmed = nil
        note = nil
        details = nil
        backupRun = .idle
        backupPlan = .none
        freeRun = .idle
        freePlan = .none
        freeAgain += 1
        confirm = nil
        freeError = ""
    }

    // MARK: Import

    var src: String?
    var importPlan = CardPlan<Int>.none  // ready: files already imported
    var rows: [EditableTrip] = []
    /// From the core, one per row, for the rows as they were last sent (`refreshRows`).
    var tags: [RowTag] = []
    var problem: Problem?
    /// Why the core could not check or merge the rows.
    var rowsError: String?
    var selected: [TripSel] = []
    var root = ""
    var sent: CardImportTripsReq?
    var importRun = CardRun<TripsImportResult>.idle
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
        if let path = pickFolder(prompt: "Choose") { root = path }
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
            importPlan = .ready(p.already)
        } catch {
            if at == reads { importPlan = .failed(Self.message(error)) }
        }
    }

    func copy(_ req: CardImportTripsReq) async {
        guard !importRun.running else { return }
        sent = req
        let res = await start(\.importRun) { try await $0.cardImportTrips(req) } pick: {
            if case .cardImportTrips(let v)? = $0 { v } else { nil }
        }
        guard let res, !res.report.cancelled else { return }
        // The trips that are shoots now: a new name with nothing left to copy made no trip. None at all: the card's
        // trips stay as they were (an empty list would mean the newest, unrelated shoot).
        let made = res.trips.filter { $0.folder != nil }.map(\.name)
        guard !made.isEmpty else { return }
        newCard()
        shoots = made
        importedTrips = res.trips.filter { $0.folder != nil }
        runOwned = true
        finish(.import)
    }

    func backToTrips() { importRun = .idle }

    func openInLibrary(_ folder: Int) {
        app.choose(folder: folder)
        app.go(.library)
    }

    func exportTrip(_ folder: Int) {
        app.choose(folder: folder)
        app.go(.export)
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

    // MARK: Back up

    enum Dest { case local, remote }
    var dest = Dest.local
    var folder: String?
    var remote = ""
    private(set) var destLoaded = false
    var rejects = false
    var videos = false
    var backupPlan = CardPlan<BackupPlan>.none
    /// The plan is being read again; the last one stays in `backupPlan` meanwhile and is not to be acted on.
    private(set) var backupChecking = false
    var backupRun = CardRun<BackupReport>.idle
    var backupAgain = 0

    var backupReq: CardBackupReq? {
        let trimmed = remote.trimmingCharacters(in: .whitespaces)
        let to: CardDest
        switch dest {
        case .local: guard let folder, !folder.isEmpty else { return nil }; to = .local(value: folder)
        case .remote: guard !trimmed.isEmpty else { return nil }; to = .remote(value: trimmed)
        }
        return CardBackupReq(
            dest: to, exportsDest: nil, folder: nil, parts: nil, rejects: rejects, shoot: nil, shoots: shoots,
            videos: videos)
    }

    var backupKey: BackupKey { BackupKey(req: backupReq, again: backupAgain, running: backupRun.running) }

    func chooseBackupFolder() {
        guard let path = pickFolder(prompt: "Choose") else { return }
        dest = .local
        folder = path
        Task { await saveBackupDest() }
    }

    /// The last destination, kept per device; a failed save or read leaves things as they are and says so.
    private func saveBackupDest() async {
        guard let client = app.client, let req = backupReq else { return }
        let (kind, value) = switch req.dest {
        case .local(let v): ("local", v)
        case .remote(let v): ("remote", v)
        }
        do {
            try await client.localSet(
                LocalSetReq(key: "backup_dest", value: .object(["kind": .string(kind), "value": .string(value)])))
        } catch {
            notKept("The backup destination could not be saved. Choose it again next time.", error)
        }
    }

    private func loadBackupDest() async {
        guard !destLoaded, let client = app.client else { return }
        defer { destLoaded = true }
        let saved: JSON
        do {
            saved = try await client.localGet(LocalGetReq(key: "backup_dest"))
        } catch {
            if !Task.isCancelled { notKept("The last backup destination could not be read. Choose it again.", error) }
            return
        }
        guard case .object(let o) = saved, case .string(let kind)? = o["kind"], case .string(let v)? = o["value"] else { return }
        if kind == "local" { dest = .local; folder = v } else if kind == "remote" { dest = .remote; remote = v }
    }

    /// The plan is read whenever the choice changes (and when the step is shown or a run ended); it writes nothing.
    func readBackupPlan() async {
        await loadBackupDest()
        guard !Task.isCancelled else { return }  // a newer read has the plan and `backupChecking` now
        backupChecking = false
        guard !backupRun.running, let client = app.client else { return }
        guard let req = backupReq else { backupPlan = .none; return }
        backupChecking = true
        if backupPlan.none { backupPlan = .checking }
        let read: CardPlan<BackupPlan>
        do { read = .ready(try await client.cardBackupPlan(req)) } catch { read = .failed(Self.message(error)) }
        guard !Task.isCancelled else { return }
        backupPlan = read
        backupChecking = false
    }

    func backup() async {
        guard !backupRun.running, let req = backupReq else { return }
        let rep = await start(\.backupRun) { try await $0.cardBackupApply(req) } pick: {
            if case .cardBackup(let v)? = $0 { v } else { nil }
        }
        if let rep {
            backupAgain += 1
            if !rep.cancelled && rep.failed.isEmpty {
                finish(.backup)
                await saveBackupDest()
            }
        }
    }

    // MARK: Free the card

    var freeRejects = false
    var freePlan = CardPlan<CardFreePlan>.none
    /// The plan is being read again, as `backupChecking`.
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
        do {
            let fresh = try await client.cardFreePlan(freeReq)
            freePlan = .ready(fresh)
            if !fresh.files.isEmpty { confirm = fresh }
        } catch {
            freeError = Self.message(error)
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
            runOwned = false  // the card is done: the saved run goes, and no later `finish` saves it again
            finish(.free)
            clearSavedRun()
        }
    }

    func newFreePlan() {
        freeRun = .idle
        freePlan = .none  // the old one lists files that are gone
        freeAgain += 1
    }

    // MARK: Jobs and helpers

    func cancel(_ job: JobId?) { if let job { app.cancel(job) } }

    /// Starts a job and waits for its end; `pick` takes the step's result out of `JobResult`.
    private func start<T>(
        _ run: ReferenceWritableKeyPath<CardModel, CardRun<T>>,
        begin: (ServeClient) async throws -> JobId,
        pick: (JobResult?) -> T?
    ) async -> T? {
        guard let client = app.client else { return nil }
        self[keyPath: run] = .running(nil)
        do {
            let job = try await begin(client)
            self[keyPath: run] = .running(job)
            guard let value = pick(try await client.waitJob(job)) else { throw CardFailure(text: noResult) }
            self[keyPath: run] = .done(value)
            return value
        } catch {
            self[keyPath: run] = .failed(Self.message(error))
            return nil
        }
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

    nonisolated static func plural(_ n: Int, _ one: String, _ many: String? = nil) -> String {
        "\(n) \(n == 1 ? one : many ?? one + "s")"
    }
}
