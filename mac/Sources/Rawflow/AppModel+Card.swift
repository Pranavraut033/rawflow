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
}

/// A read-only plan on its way.
enum CardPlan<T> {
    case none
    case checking
    case ready(T)
    case failed(String)

    var value: T? { if case .ready(let v) = self { v } else { nil } }
}

/// A planned trip as the person edits it (Tauri `TripRow`): `include` is its checkbox.
struct TripRow: Identifiable, Equatable {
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

    func finish(_ s: CardStep) { finished.insert(s) }

    /// A new import: the other steps start from scratch, not from the last card's results.
    private func newCard() {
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
    var rows: [TripRow] = []
    var root = ""
    var existing: Set<String> = []
    var sent: CardImportTripsReq?
    var importRun = CardRun<TripsImportResult>.idle
    @ObservationIgnored private var reads = 0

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
        src = from
        importRun = .idle
        importPlan = .checking
        do {
            let p = try await client.cardTripsPlan(CardTripsPlanReq(src: from))
            let trips = (try? await client.libraryTrips()) ?? []
            guard at == reads else { return }  // a later read (two folders chosen in a row) wins
            rows = p.trips.map(TripRow.init)
            root = p.defaultRoot
            existing = Set(trips.map(\.name))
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
        shoots = made
        importedTrips = res.trips.filter { $0.folder != nil }
        newCard()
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

    /// "adds to existing trip", "already imported" or "new trip".
    func tag(_ r: TripRow) -> String {
        let files = r.photos + r.videos
        if files > 0 && r.already >= files { return "already imported" }
        let name = r.name.trimmingCharacters(in: .whitespaces)
        return name == r.joins || existing.contains(name) ? "adds to existing trip" : "new trip"
    }

    /// Row `i` and the next become one: this row's start and name, the next row's end, the counts summed.
    func mergeNext(_ i: Int) {
        guard i + 1 < rows.count else { return }
        let b = rows[i + 1]
        rows[i].end = b.end
        rows[i].photos += b.photos
        rows[i].videos += b.videos
        rows[i].bytes += b.bytes
        rows[i].already += b.already
        rows[i].include = rows[i].include || b.include
        rows.remove(at: i + 1)
    }

    /// Why the selection cannot be imported, or nil. `alert`: an error to fix, not just nothing chosen.
    var problem: (text: String, alert: Bool)? {
        let names = rows.filter(\.include).map { $0.name.trimmingCharacters(in: .whitespaces) }
        if names.isEmpty { return ("Tick at least one trip to import.", false) }
        if names.contains("") { return ("Every trip to import needs a name.", true) }
        if let twice = names.enumerated().first(where: { names.firstIndex(of: $0.element) != $0.offset })?.element {
            return ("Two trips to import are named \"\(twice)\". Give one another name, or merge them.", true)
        }
        return nil
    }

    var selected: [TripSel] {
        rows.filter(\.include).map { TripSel(end: $0.end, name: $0.name.trimmingCharacters(in: .whitespaces), start: $0.start) }
    }

    // MARK: Cull

    var cullRun = CardRun<CullReport>.idle
    var unticked: Set<String> = []
    var confirmed: (n: Int, bad: [String])?
    var note: (text: String, alert: Bool)?
    var busy = false
    var details: [String]?
    var thumbs: [String: NSImage] = [:]

    var report: CullReport? { cullRun.value }
    var list: [Suggested] { report.map(Self.suggested) ?? [] }
    var ticked: [Suggested] { list.filter { !unticked.contains($0.hash) } }
    var reviewing: Bool { !list.isEmpty && confirmed == nil }

    /// The photos whose tag is not `ok` or `best_of_burst`, with the sentence for people (S10 §2.7.8).
    nonisolated static func suggested(_ r: CullReport) -> [Suggested] {
        r.photos.compactMap { p in
            guard case .object(let o) = p.suggestion, case .string(let tag)? = o["tag"], tag != "ok", tag != "best_of_burst"
            else { return nil }
            var reason = tag
            if case .string(let s)? = o["reason"] { reason = s }
            return Suggested(name: p.id, hash: p.blake3, path: p.path, reason: reason)
        }
    }

    func suggest() async {
        unticked = []
        confirmed = nil
        note = nil
        let res = shoots
        let rep = await start(\.cullRun) { try await $0.cardCull(CardCullReq(shoot: nil, shoots: res)) } pick: {
            if case .cardCull(let v)? = $0 { v } else { nil }
        }
        if let rep, !rep.cancelled, rep.failed.isEmpty, Self.suggested(rep).isEmpty { finish(.cull) }
    }

    func toggle(_ hash: String) {
        if unticked.contains(hash) { unticked.remove(hash) } else { unticked.insert(hash) }
    }

    /// The tile's thumbnail; a just-imported photo may not be in the library yet, then the tile stays text only.
    func thumb(_ hash: String) async {
        guard thumbs[hash] == nil, let client = app.client,
            let path = try? await client.libraryThumbnail(ThumbnailReq(key: .hash(hash), kind: .base)),
            let image = NSImage(contentsOfFile: path)
        else { return }
        thumbs[hash] = image
    }

    /// By its hash; a photo still pending in the library (just imported) is hashed from its working copy first.
    private func setFlag(_ s: Suggested, _ f: Flag, _ client: ServeClient) async throws {
        do {
            try await client.librarySetFlag(SetFlagReq(flag: f, hash: s.hash))
        } catch ServeError.ipc(let err) where err.code == .ePhotoUnknown {
            guard case .ensureHashed(let h)? = try await client.waitJob(
                try await client.libraryEnsureHashed(EnsureHashedReq(path: s.path)))
            else { throw CardFailure(text: "unexpected job result") }
            try await client.librarySetFlag(SetFlagReq(flag: f, hash: h))
        }
    }

    /// P keep, X reject, U clear on one tile.
    func flag(_ s: Suggested, _ f: Flag) async {
        guard let client = app.client else { return }
        if f == .pick { unticked.insert(s.hash) }  // a kept photo must not be rejected by Confirm
        do {
            try await setFlag(s, f, client)
            note = ("\(s.name): \(f == .pick ? "kept" : f == .reject ? "rejected" : "cleared")", false)
            await app.loadItems()
        } catch {
            note = (Self.message(error), true)
        }
    }

    func confirmRejects() async {
        guard let client = app.client else { return }
        busy = true
        let todo = ticked
        var bad: [String] = []
        // One at a time: a pending working copy is hashed into the library first.
        for s in todo {
            do { try await setFlag(s, .reject, client) } catch { bad.append("\(s.name): \(Self.message(error))") }
        }
        confirmed = (todo.count - bad.count, bad)
        if bad.isEmpty { finish(.cull) }
        busy = false
        await app.loadItems()
    }

    // MARK: Back up

    enum Dest { case local, remote }
    var dest = Dest.local
    var folder: String?
    var remote = ""
    @ObservationIgnored private var destLoaded = false
    var rejects = false
    var videos = false
    var backupPlan = CardPlan<BackupPlan>.none
    var backupRun = CardRun<BackupReport>.idle
    var backupAgain = 0

    var backupReq: CardBackupReq? {
        let trimmed = remote.trimmingCharacters(in: .whitespaces)
        let to: CardDest
        switch dest {
        case .local: guard let folder, !folder.isEmpty else { return nil }; to = .local(value: folder)
        case .remote: guard !trimmed.isEmpty else { return nil }; to = .remote(value: trimmed)
        }
        return CardBackupReq(dest: to, rejects: rejects, shoot: nil, shoots: shoots, videos: videos)
    }

    var backupKey: BackupKey { BackupKey(req: backupReq, again: backupAgain, running: backupRun.running) }

    func chooseBackupFolder() {
        guard let path = pickFolder(prompt: "Choose") else { return }
        dest = .local
        folder = path
        Task { await saveBackupDest() }
    }

    /// The last destination, kept per device; a failed save or read leaves things as they are.
    private func saveBackupDest() async {
        guard let client = app.client, let req = backupReq else { return }
        let (kind, value) = switch req.dest {
        case .local(let v): ("local", v)
        case .remote(let v): ("remote", v)
        }
        _ = try? await client.localSet(LocalSetReq(key: "backup_dest", value: .object(["kind": .string(kind), "value": .string(value)])))
    }

    private func loadBackupDest() async {
        guard !destLoaded, let client = app.client else { return }
        let saved = try? await client.localGet(LocalGetReq(key: "backup_dest"))
        destLoaded = true
        guard case .object(let o)? = saved, case .string(let kind)? = o["kind"], case .string(let v)? = o["value"] else { return }
        if kind == "local" { dest = .local; folder = v } else if kind == "remote" { dest = .remote; remote = v }
    }

    /// The plan is read whenever the choice changes (and when the step is shown or a run ended); it writes nothing.
    func readBackupPlan() async {
        await loadBackupDest()
        guard !backupRun.running, let client = app.client else { return }
        guard let req = backupReq else { backupPlan = .none; return }
        backupPlan = .checking
        do {
            let p = try await client.cardBackupPlan(req)
            if !Task.isCancelled { backupPlan = .ready(p) }
        } catch {
            if !Task.isCancelled { backupPlan = .failed(Self.message(error)) }
        }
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
        guard freeRun.idle, let client = app.client else { return }
        freePlan = .checking
        do {
            let p = try await client.cardFreePlan(freeReq)
            if !Task.isCancelled { freePlan = .ready(p) }
        } catch {
            if !Task.isCancelled { freePlan = .failed(Self.message(error)) }
        }
    }

    /// The dialog shows a plan fetched now, not the one on screen: the card may have changed since.
    func openConfirm() async {
        guard let client = app.client else { return }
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
        if let res, res.refused.isEmpty, !res.deleted.isEmpty { finish(.free) }
    }

    func newFreePlan() {
        freeRun = .idle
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
            guard let value = pick(try await client.waitJob(job)) else { throw CardFailure(text: "unexpected job result") }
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
        return String(describing: error)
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
