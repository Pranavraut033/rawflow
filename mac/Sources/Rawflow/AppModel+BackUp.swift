// SPDX-License-Identifier: GPL-3.0-or-later
// Backing up one trip (S13 §3.9): where its RAW files with their edits go and where its exports go, the core's plan, the
// job and what came of it. The state lives here, not in the view, so a backup and its result survive leaving the view.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class BackUpModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    /// The two choices of a place, each remembered under its own local setting.
    enum Place: String {
        case raws = "backup_dest"
        case exports = "backup_dest_exports"
    }

    struct Key: Hashable {
        let req: CardBackupReq?
        let again: Int
        let running: Bool
    }

    /// The trip or added folder being backed up.
    private(set) var trip: TripStatusReq?
    var status: TripStatus? { trip.flatMap(app.flow.status) }

    private var dests: [Place: CardDest] = [:]
    private(set) var destsLoaded = false
    var withExports = true
    var rejects = false
    /// nil until switched: on for a trip that has only videos to keep.
    var videosChoice: Bool?
    var videos: Bool { videosChoice ?? (status?.kept == 0) }
    var plan = CardPlan<BackupPlan>.none
    /// The place the plan was read for: it says nothing about the copies at another one.
    private var planned: CardDest?
    /// The run's report as the plan was read: only together do they say which copies are checked.
    private var reported: BackupReport?
    /// The plan is being read again; the last one stays in `plan` meanwhile and is not to be acted on.
    private(set) var checking = false
    private(set) var run = CardRun<BackupReport>.idle
    private(set) var again = 0

    /// The last run left something to do or to read.
    private var unresolved: Bool {
        switch run {
        case .failed: true
        case .done(let report): report.cancelled || !report.failed.isEmpty
        default: false
        }
    }

    /// Shows `next`, unless a backup still runs: then that one stays on screen until it is done. A run that did not
    /// end well also stays, until its own buttons leave it.
    func open(_ next: TripStatusReq) {
        if run.running {
            if next != trip {
                app.say(.info, "\(status?.name ?? "Another trip") is still being backed up. Try again when it is done.")
            }
            return
        }
        if next == trip, unresolved { return }
        run = .idle
        if next != trip {
            trip = next
            plan = .none
            (photos, photosError, reported, kept) = (nil, nil, nil, nil)
            rejects = false
            videosChoice = nil
        }
        withExports = true  // asked each time
    }

    // MARK: Places

    /// A chosen place is being remembered.
    private(set) var saving = false

    /// Until one is chosen, the exports go where the RAW files go.
    func dest(_ place: Place) -> CardDest? { dests[place] ?? (place == .exports ? dests[.raws] : nil) }

    func choose(_ dest: CardDest, for place: Place) {
        dests[place] = dest
        saving = true
        Task {
            await save(place)
            saving = false
        }
    }

    func chooseFolder(for place: Place) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Choose"
        if case .local(let path)? = dest(place) { panel.directoryURL = URL(fileURLWithPath: path) }
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        choose(.local(value: path), for: place)
    }

    private func save(_ place: Place) async {
        guard let client = app.client, let dest = dests[place], let value = try? JSON(encoding: dest) else { return }
        do {
            try await client.localSet(LocalSetReq(key: place.rawValue, value: value))
        } catch {
            app.say(.error, "The backup destination could not be saved. Choose it again next time.")
        }
    }

    private func loadDests() async {
        guard !destsLoaded, let client = app.client else { return }
        for place in [Place.raws, .exports] where dests[place] == nil {
            do {
                let saved = try await client.localGet(LocalGetReq(key: place.rawValue))
                guard case .object = saved, let data = try? JSONEncoder().encode(saved) else { continue }
                if dests[place] == nil { dests[place] = try? JSONDecoder().decode(CardDest.self, from: data) }
            } catch {
                guard !Task.isCancelled else { return }
                app.say(.error, "The last backup destination could not be read. Choose it again.")
            }
        }
        destsLoaded = true
    }

    // MARK: Plan and run

    /// nil until the status is known and every place it needs is chosen.
    var req: CardBackupReq? {
        guard let status else { return nil }
        let exports = withExports && status.backup.exports.files > 0
        // An added folder came from no card: only its exports can be backed up.
        guard let name = status.trip else {
            guard exports, let folder = status.folder, let to = dest(.exports) else { return nil }
            return CardBackupReq(
                dest: to, exportsDest: to, folder: folder, parts: BackupParts(edits: false, exports: true, raws: false),
                rejects: false, shoot: nil, shoots: nil, videos: false)
        }
        guard let to = dest(.raws) else { return nil }
        return CardBackupReq(
            dest: to, exportsDest: exports ? dest(.exports) : nil, folder: nil,
            parts: BackupParts(edits: true, exports: exports, raws: true), rejects: rejects, shoot: nil, shoots: [name],
            videos: videos)
    }

    var key: Key { Key(req: req, again: again, running: run.running) }

    /// Nothing the plan covers: the button has nothing to do.
    var empty: Bool { plan.value.map { $0.selected + ($0.edits ?? 0) + ($0.exports ?? 0) == 0 } ?? true }

    /// The plan is read whenever a choice changes; it writes nothing.
    func readPlan() async {
        await loadDests()
        guard !Task.isCancelled else { return }  // a newer read has the plan and `checking` now
        checking = false
        guard !run.running, let client = app.client else { return }
        guard let req else { plan = .none; return }
        checking = true
        if plan.value == nil { plan = .checking }
        let read: CardPlan<BackupPlan>
        do { read = .ready(try await client.cardBackupPlan(req)) } catch { read = .failed(CardModel.message(error)) }
        guard !Task.isCancelled else { return }
        plan = read
        (planned, reported) = (req.dest, run.value)
        checking = false
    }

    func planAgain() { again += 1 }

    func start() async {
        guard !run.running, let req, let ran = trip else { return }
        // The place used is the last choice, also when it only followed the RAW files.
        if req.parts?.exports == true, dests[.exports] == nil, let to = dest(.exports) { choose(to, for: .exports) }
        let name = status?.name ?? "The trip"
        let report = await app.runJob(self, \.run) { try await $0.cardBackupApply(req) } pick: {
            if case .cardBackup(let v)? = $0 { v } else { nil }
        }
        // In Back up the result shows in its place.
        guard app.view != .backUp else { return }
        let show = KitAction("Show") {
            self.open(ran)
            self.app.go(.backUp)
        }
        guard let report else { return app.say(.error, "\(name) was not backed up. \(run.error ?? "")", action: show) }
        if !report.failed.isEmpty {
            app.say(.error, "\(name): \(CardModel.plural(report.failed.count, "file")) could not be backed up.", action: show)
        } else if report.cancelled {
            app.say(.info, "The backup of \(name) was stopped. What was copied stays.", action: show)
        } else {
            app.say(.success, "\(name) is backed up and checked.")
        }
    }

    func cancel() { if let job = run.job { app.cancel(job) } }

    // MARK: The photos and their copies

    /// The trip's photos, all of them, whatever Library shows; nil until read.
    private(set) var photos: [Item]?
    private(set) var photosError: String?
    /// A photo is shown large: Esc closes it before it goes back.
    var showsPhoto = false
    /// The photos whose bad copies are being made again, until what the backup holds was read after it.
    private var redoing: Set<String> = []

    /// The plan, while it is for the place chosen now.
    var placePlan: BackupPlan? { planned == dest(.raws) ? plan.value : nil }

    /// The last backup at the place it was read for, as it or the last check of it left the copies.
    private var kept: (trip: String, dest: CardDest, copies: RunCopies?)?
    var lastRun: RunCopies? { kept.flatMap { $0.dest == dest(.raws) && $0.trip == status?.trip ? $0.copies : nil } }

    /// What is known of each photo's copy, in the order of `photos`.
    var copies: [PairState] {
        PhotoCopies.states(photos ?? [], run: lastRun, plan: placePlan, report: reported, again: redoing)
    }

    struct CopiesKey: Hashable {
        let trip: String?
        let dest: CardDest?
        let running: Bool
        let turn: Int
    }

    /// Changes with the place, and after a backup or a check.
    var copiesKey: CopiesKey { CopiesKey(trip: status?.trip, dest: dest(.raws), running: run.running, turn: app.flow.turn) }

    /// Reads how the copies were when they were last looked at; it reads no copy, so the drive may be away.
    func readCopies() async {
        guard !run.running, let client = app.client else { return }
        guard let trip = status?.trip, let dest = dest(.raws) else { return redoing = [] }
        do {
            var copies: RunCopies?
            if let last = RunCopies.newest(try await client.backupRuns(), trip: trip, dest: dest) {
                copies = RunCopies(run: last, photos: try await client.backupPhotos(BackupPhotosReq(run: last.id)))
            }
            guard !Task.isCancelled else { return }
            kept = (trip, dest, copies)
        } catch {
            // What an older read said may no longer be true.
            guard !Task.isCancelled else { return }
            kept = nil
        }
        redoing = []
    }

    func readPhotos() async {
        guard let client = app.client, let status, status.trip != nil, let folder = status.folder else { return }
        do {
            let read = try await client.libraryGridQuery(GridQueryReq(folder: folder, options: .all))
            guard !Task.isCancelled else { return }
            (photos, photosError) = (read, nil)
        } catch {
            if !Task.isCancelled { photosError = CardModel.message(error) }
        }
    }

    /// Copies every file that has no good copy yet again: the core takes no single photo.
    func copyAgain() async {
        guard !run.running, req != nil else { return }
        redoing = Set(zip(photos ?? [], copies).filter { $1.bad }.map(\.0.name))
        await start()
    }

    /// Back to the choices.
    func change() { run = .idle }
}
