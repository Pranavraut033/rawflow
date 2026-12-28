// SPDX-License-Identifier: GPL-3.0-or-later
// Export's state and calls to serve (Tauri `views/Export.tsx`): the form, the plan the core makes from it, the job
// and its report. Settings are the core's: `export_settings` in `settings` (without `dest`), `export_dest` local.
// The form is checked by the core (`E_EXPORT_*` errors show by their field); nothing here decides what is valid.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

extension AppModel {
    /// PLAN entry 99: the selection when there is one, else the photos shown. Rejects among them only when the Rejected
    /// chip asks for them: a trip counts as exported without them (S13 §3.8).
    var exportItems: [Item] {
        let picked = items.filter { selection.contains($0.key) }
        return picked.isEmpty ? items.filter { $0.flag != .reject || options.rejected } : picked
    }
}

@MainActor
@Observable
final class ExportModel {
    enum PlanState {
        case none, checking
        case ready(ExportPlan)
        case error(String)
    }

    enum RunState {
        case idle, running
        case done(ExportReport)
        /// The run never got going, or ended without a report: why.
        case failed(String)
    }

    /// One file of the run as the tray and the line show it. Its number is its place in the run, from 1.
    struct TrayPhoto: Identifiable {
        let id: String
        let hash: String
        let name: String
        /// Another version than the open one: the engine has no small picture of its edit.
        let version: Int?
        let editHash: String

        init(_ item: PlanItem) {
            id = "\(item.hash)#\(item.version ?? 0)"
            (hash, version, editHash) = (item.hash, item.version, item.editHash)
            name = ExportModel.base(item.sourcePath)
        }
    }

    /// A name for one set of choices ("Export presets"; "preset" alone is a look).
    struct NamedChoices: Identifiable {
        let name: String
        let format: ExportFormat
        let quality: Int
        /// nil: the full size.
        let longEdge: Int?
        /// The person's own: only these can be removed.
        var own = false
        var id: String { name }

        static let builtIn = [
            NamedChoices(name: "Full size", format: .jpeg, quality: 90, longEdge: nil),
            NamedChoices(name: "Messages", format: .jpeg, quality: 80, longEdge: 2048),
            NamedChoices(name: "Print", format: .jpeg, quality: 100, longEdge: nil),
        ]
    }

    /// The sample photo at the chosen size and quality, and what the files weigh.
    struct SampleFile {
        let image: NSImage
        let bytes: Int
        /// An estimate for the whole run.
        let allBytes: Int
    }

    /// A list shown in a sheet: the photos skipped or not exported.
    struct Lines: Identifiable {
        let id = UUID()
        let title: String
        let lines: [String]
    }

    // The form: S08 §3.1 defaults, for a library whose settings are not read yet.
    var format = ExportFormat.jpeg
    var quality = 90
    var useEdge = false
    var edgeDraft = "2048"
    var name = "{name}"
    var metadata = MetadataMode.all
    var scope = Scope.pending
    var everyVersion = false
    var jobs = 2
    /// nil: no folder chosen yet.
    var dest: String?
    var errors: [String: String] = [:]
    /// Failed tries by field: the view shakes the field when its count goes up.
    private(set) var tries: [String: Int] = [:]
    /// The last plan stays while a newer one is read (`checking`); `start` waits for the newer one.
    var plan = PlanState.none
    var run = RunState.idle
    var jobId: JobId?
    /// The folder the last run's photos are in; nil when they are in several.
    private(set) var ranFolder: Int?
    /// The settings of the run shown; its folder is where those files went, whatever is chosen since.
    private(set) var ran: ExportSettings?
    /// How many that run's plan could not take.
    private(set) var ranSkipped = 0
    /// The photos of the plan, or of the run once there is one, and where each stands.
    private(set) var photos: [TrayPhoto] = []
    var tray = ExportTray()
    private(set) var startedAt = 0.0
    private(set) var negatives: [String: NSImage] = [:]
    /// By edit, so an edit made since asks for its own picture.
    private(set) var prints: [String: NSImage] = [:]
    /// The folders chosen since the app opened, newest first.
    private(set) var recent: [String] = []

    /// The export presets, and what the engine does with them; without a closure its button is not shown.
    var presets = NamedChoices.builtIn
    var savePreset: ((NamedChoices) async throws -> Void)?
    var removePreset: ((String) async throws -> Void)?
    /// The preset the choices came from; they may have been changed since.
    private(set) var presetName: String?
    /// Makes one photo's file with these settings; nil while the engine cannot.
    var makeSample: ((ExportSettings, String) async -> SampleFile?)?

    /// The album's name as typed, and the folder it was typed for.
    private var typedAlbum: (folder: Int?, name: String)?
    /// The album of the run shown; nil when it goes to none.
    @ObservationIgnored private var ranAlbum: String?
    /// Cancel was asked, maybe before the job had its id.
    private(set) var cancelling = false
    /// The kept settings are being read for the first time.
    private(set) var reading = true
    /// The kept settings could not be read: why. The form is off until they are, or it would store its defaults.
    private(set) var failed: String?
    var sheet: Lines?
    /// What the plan uses: the last form the core accepted.
    private(set) var saved: ExportSettings?
    private var loaded = false
    private var saving = 0
    private var planning = false
    private var generation = 0
    let app: AppModel

    init(app: AppModel) { self.app = app }

    /// A change is being saved or planned, so `plan` is older than the form.
    var checking: Bool { saving > 0 || planning }

    nonisolated static func base(_ path: String) -> String { URL(fileURLWithPath: path).lastPathComponent }

    /// nil while the long edge is on and its field is not a whole number of pixels.
    private func form(dest: String?) -> ExportSettings? {
        var resize = Resize.original
        if useEdge {
            guard let edge = Int(edgeDraft.trimmingCharacters(in: .whitespaces)), edge > 0 else { return nil }
            resize = .longEdge(edge)
        }
        return ExportSettings(
            dest: dest, enlarge: Enlarge.none, everyVersion: everyVersion, format: format, jobs: jobs, metadata: metadata,
            name: name, quality: quality, resize: resize, scope: scope)
    }

    // MARK: Reading what was kept

    func load() async {
        defer { reading = false }
        if loaded { return replan() }  // back in the view: the selection may have changed; a running job is untouched
        guard let client = app.client else { return }
        failed = nil
        let stored: JSON?
        let folder: JSON
        do {
            stored = try await client.settingsGet()["export_settings"]
            folder = try await client.localGet(LocalGetReq(key: "export_dest"))
        } catch {
            failed = PresetsModel.errorText(error)
            return
        }
        if let stored, let data = try? JSONEncoder().encode(stored),
            let s = try? JSONDecoder().decode(ExportSettings.self, from: data)
        {
            format = s.format ?? format
            quality = s.quality ?? quality
            if case .longEdge(let n)? = s.resize {
                useEdge = true
                edgeDraft = String(n)
            }
            name = s.name ?? name
            metadata = s.metadata ?? metadata
            scope = s.scope ?? scope
            everyVersion = s.everyVersion ?? everyVersion
            jobs = s.jobs ?? jobs
        }
        saved = form(dest: nil)
        notePreset()
        if case .string(let d) = folder, !d.isEmpty { (dest, recent) = (d, [d]) }
        loaded = true
        replan()
    }

    // MARK: Changing the form

    private func refuse(_ field: String, _ why: String) {
        errors[field] = why
        tries[field, default: 0] += 1
    }

    private var longEdge: Int? { useEdge ? Int(edgeDraft.trimmingCharacters(in: .whitespaces)) ?? 0 : nil }

    /// The choices are the preset's; quality counts for JPEG only.
    func matches(_ p: NamedChoices) -> Bool {
        p.format == format && p.longEdge == longEdge && (format != .jpeg || p.quality == quality)
    }

    /// The choices may be a preset's now; a changed one keeps its name.
    private func notePreset() {
        if let now = presets.first(where: { $0.name == presetName }), matches(now) { return }
        if let match = presets.first(where: matches) { presetName = match.name }
    }

    func use(_ p: NamedChoices) {
        (errors["format"], errors["quality"]) = (nil, nil)
        (presetName, format, quality) = (p.name, p.format, p.quality)
        setEdge(p.longEdge)
    }

    func setEdge(_ edge: Int?) {
        useEdge = edge != nil
        if let edge { edgeDraft = String(edge) }
        commit("resize")
    }

    /// Keeps the choices under a new name; false when the name was refused.
    func keepPreset(_ typed: String) async -> Bool {
        let name = typed.trimmingCharacters(in: .whitespaces)
        guard let savePreset, errors["resize"] == nil else { return false }
        errors["preset"] = nil
        if name.isEmpty {
            refuse("preset", "Give it a name.")
            return false
        }
        if presets.contains(where: { $0.name.compare(name, options: .caseInsensitive) == .orderedSame }) {
            refuse("preset", "There is already an export preset with this name.")
            return false
        }
        do {
            try await savePreset(NamedChoices(name: name, format: format, quality: quality, longEdge: longEdge, own: true))
            presetName = name
            return true
        } catch {
            refuse("preset", PresetsModel.errorText(error))
            return false
        }
    }

    func dropPreset(_ name: String) async {
        do {
            try await removePreset?(name)
            presetName = nil
            notePreset()
        } catch {
            refuse("preset", PresetsModel.errorText(error))
        }
    }

    /// A control changed: the core keeps the form or refuses it (the error shows by `field`, the old form stays).
    func commit(_ field: String) {
        errors[field] = nil
        errors["resize"] = nil
        notePreset()
        guard let next = form(dest: nil) else {
            refuse("resize", "Enter a whole number of pixels.")
            return
        }
        guard let client = app.client else { return }
        saving += 1
        Task {
            defer { saving -= 1 }
            do {
                let data = try JSONEncoder().encode(next)
                try await client.settingsSet(SettingsSetReq(key: "export_settings", value: try JSONDecoder().decode(JSON.self, from: data)))
                saved = next
                replan()
            } catch {
                refuse(field, PresetsModel.errorText(error))
            }
        }
    }

    func choose() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Choose"
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        use(folder: path)
    }

    func use(folder path: String) {
        guard let client = app.client else { return }
        errors["dest"] = nil
        Task {
            do {
                try await client.localSet(LocalSetReq(key: "export_dest", value: .string(path)))
                dest = path
                recent = Array(([path] + recent.filter { $0 != path }).prefix(5))
                replan()
            } catch {
                refuse("dest", PresetsModel.errorText(error))
            }
        }
    }

    // MARK: The plan

    /// Asks the core what would be exported; an answer for an older form or selection is dropped.
    func replan() {
        generation += 1
        let mine = generation
        guard loaded else { return }
        let keys = app.exportItems.map(\.key)
        guard !keys.isEmpty, let dest, let saved, let client = app.client else {
            plan = .none
            planning = false
            lay([])
            return
        }
        planning = true
        if case .ready = plan {} else { plan = .checking }
        let settings = ExportSettings(
            dest: dest, enlarge: saved.enlarge, everyVersion: saved.everyVersion, format: saved.format,
            jobs: saved.jobs, metadata: saved.metadata, name: saved.name, quality: saved.quality, resize: saved.resize, scope: saved.scope)
        Task {
            do {
                let p = try await client.exportPlan(ExportPlanReq(keys: keys, settings: settings))
                guard mine == generation else { return }
                planning = false
                errors["dest"] = nil
                plan = .ready(p)
                lay(p.items)
            } catch ServeError.ipc(let err) {
                guard mine == generation else { return }
                planning = false
                switch err.code {
                case .eExportDest:
                    refuse("dest", err.message)
                    plan = .none
                case .eExportName:
                    refuse("name", err.message)
                    plan = .none
                default:
                    plan = .error(err.message)
                }
            } catch {
                guard mine == generation else { return }
                planning = false
                plan = .error(PresetsModel.errorText(error))
            }
        }
    }

    // MARK: Google Photos

    private var albumFolder: Int? {
        if let open = app.folder { return open }
        return app.folders.holding(app.exportItems.compactMap(\.path))
    }

    /// The album the JPEGs go to: the trip's folder name until another is typed for it.
    var album: String {
        get {
            let folder = albumFolder
            if let typed = typedAlbum, typed.folder == folder { return typed.name }
            return app.folders.first { $0.id == folder }.map { Self.base($0.path) } ?? "rawflow"
        }
        set { typedAlbum = (albumFolder, newValue) }
    }

    /// Nothing is left to export, but the album may miss some.
    func addExisting() {
        guard format == .jpeg, let dest else { return }
        send(app.exportItems.compactMap { if case .hash(let h) = $0.key { h } else { nil } }, to: album, from: dest)
    }

    private func send(_ photos: [String], to album: String, from folder: String, cancelled: Bool = false) {
        Task { await app.cloud.follow(album: album, photos: photos, folder: folder, cancelled: cancelled) }
    }

    // MARK: The tray

    static var now: Double { ProcessInfo.processInfo.systemUptime }

    /// The negatives of what would be exported. A run's own stay until "Export more".
    private func lay(_ items: [PlanItem]) {
        guard case .idle = run else { return }
        let next = items.map(TrayPhoto.init)
        if next.map(\.id) != photos.map(\.id) { tray = ExportTray(count: next.count) }
        photos = next
    }

    func negative(_ i: Int) -> NSImage? { photos.indices.contains(i) ? negatives[photos[i].hash] : nil }
    func edited(_ i: Int) -> NSImage? {
        guard photos.indices.contains(i), photos[i].version == nil else { return nil }
        return prints[photos[i].editHash + photos[i].hash]
    }

    /// Reads the small pictures of these photos, one request at a time so an export is not held up.
    func readPictures(_ wanted: [Int]) async {
        guard let client = app.client else { return }
        for i in wanted where photos.indices.contains(i) {
            let photo = photos[i]
            func read(_ kind: ThumbKind) async -> NSImage? {
                let path = try? await client.libraryThumbnail(ThumbnailReq(key: .hash(photo.hash), kind: kind))
                return path.flatMap(NSImage.init(contentsOfFile:))
            }
            if negatives[photo.hash] == nil, let image = await read(.base) { negatives[photo.hash] = image }
            if Task.isCancelled { return }
            let key = photo.editHash + photo.hash
            if photo.version == nil, prints[key] == nil, let image = await read(.edited) { prints[key] = image }
            if Task.isCancelled { return }
        }
    }

    // MARK: Running

    func start() {
        guard case .ready(let ready) = plan, !ready.items.isEmpty, !checking, case .idle = run, let client = app.client else { return }
        // A typed length or name is kept on Return or on leaving its field; a click here does neither.
        if form(dest: nil) != saved { return commit(name == saved?.name ? "resize" : "name") }
        lay(ready.items)
        ranSkipped = ready.skipped.count
        ranFiles = inFiles
        ranFolder = app.folder ?? app.folders.holding(ready.items.map(\.sourcePath))
        ran = ready.settings
        ranAlbum = (ready.settings.format ?? format) == .jpeg ? album : nil
        // The photos shown that are exported already may be missing in the album too.
        let shown = app.exportItems.compactMap { if case .hash(let h) = $0.key { h } else { nil } }
        begin()
        Task {
            do {
                try await work(ready, client, album: shown + ready.items.map(\.hash).filter { !shown.contains($0) })
            } catch ServeError.ipc(let err) where err.code == .eExportDest {
                stopTray()
                run = .idle
                refuse("dest", err.message)
                plan = .none
            } catch {
                failRun(error)
            }
        }
    }

    /// "Try photo 8 again", "Export the rest": plans only the files of the last run that are not there, with its settings.
    func exportMissing() {
        guard let settings = ran, let client = app.client, !tray.missing.isEmpty else { return }
        if case .running = run { return }
        let missing = tray.missing
        begin()
        Task {
            do {
                var hashes: [String] = []
                for i in missing where hashes.last != photos[i].hash { hashes.append(photos[i].hash) }
                let fresh = try await client.exportPlan(ExportPlanReq(keys: hashes.map(ItemKey.hash), settings: settings))
                let wanted = Dictionary(missing.map { (photos[$0].id, $0) }, uniquingKeysWith: { first, _ in first })
                var items: [PlanItem] = []
                for item in fresh.items {
                    let photo = TrayPhoto(item)
                    guard let i = wanted[photo.id] else { continue }
                    photos[i] = photo
                    items.append(item)
                }
                let planned = Set(items.map { TrayPhoto($0).id })
                var refused: [String: String] = [:]
                for pair in fresh.skipped {
                    guard pair.count == 2, case .itemKey(.hash(let hash)) = pair[0], case .string(let code) = pair[1] else { continue }
                    refused[hash] = code
                }
                // A file that is neither planned nor refused is there already.
                var known: [Int: ExportTray.Outcome] = [:]
                for i in missing where !planned.contains(photos[i].id) {
                    known[i] = refused[photos[i].hash].map(ExportTray.Outcome.failed) ?? .saved
                }
                tray.report(known, at: Self.now)
                if items.isEmpty || cancelling {
                    stopTray()
                    run = .done(ExportReport(cancelled: cancelling, failed: [], stopped: nil, written: []))
                } else {
                    try await work(
                        ExportPlan(items: items, settings: fresh.settings, skipped: []), client,
                        // All of the run: this offer replaces the one the stopped run left.
                        album: Array(Set(photos.map(\.hash))))
                }
            } catch {
                failRun(error)
            }
        }
    }

    private func begin() {
        (run, cancelling, startedAt) = (.running, false, Self.now)
        tray.begin(at: startedAt)
    }

    private func stopTray() { tray.finish(at: Self.now) }

    private func failRun(_ error: Error) {
        stopTray()
        run = .failed(PresetsModel.errorText(error))
    }

    private func work(_ plan: ExportPlan, _ client: ServeClient, album photos: [String]) async throws {
        defer { jobId = nil }
        let job = try await client.exportRun(ExportRunReq(plan: plan))
        jobId = job
        if cancelling { app.cancel(job) }
        guard case .exportRun(let report)? = try await client.waitJob(job) else {
            stopTray()
            run = .failed("rawflow did not say what was exported. Look in the folder, then try again.")
            return
        }
        app.flow.changed()  // before the result shows: what it offers next is asked again
        settle(plan.items, report)
        run = .done(report)
        if let ranAlbum, let folder = plan.settings.dest, report.stopped == nil || !report.written.isEmpty {
            send(photos, to: ranAlbum, from: folder, cancelled: report.cancelled)
        }
    }

    /// Sets each photo from the report, which comes at the end; the engine does not name the files as they are written.
    private func settle(_ items: [PlanItem], _ report: ExportReport) {
        let places = Dictionary(photos.enumerated().map { ($1.id, $0) }, uniquingKeysWith: { first, _ in first })
        let outcomes = ExportTray.outcomes(
            items.map(\.hash), written: report.written,
            failed: report.failed.compactMap { $0.count == 2 ? (hash: $0[0], code: $0[1]) : nil },
            whole: !report.cancelled && report.stopped == nil)
        var known: [Int: ExportTray.Outcome] = [:]
        for (item, outcome) in zip(items, outcomes) {
            if let i = places[TrayPhoto(item).id] { known[i] = outcome }
        }
        let now = Self.now
        tray.report(known, at: now)
        tray.finish(at: now)
    }

    func cancel() {
        cancelling = true
        if let jobId { app.cancel(jobId) }
    }

    /// "Export more": back to the plan, read again.
    func again() {
        run = .idle
        plan = .none
        lay([])
        replan()
    }

    // MARK: Words

    /// The plan is about files, not photos: it exports every version, and a photo has more than one.
    var inFiles: Bool {
        guard case .ready(let p) = plan else { return false }
        return p.settings.everyVersion == true && app.exportItems.contains { $0.versions ?? 0 > 1 }
    }
    /// `inFiles` of the run whose result is shown; the plan may have been read again since.
    private(set) var ranFiles = false

    /// "3 photos" or "3 files".
    static func counted(_ n: Int, files: Bool) -> String { files ? "\(n) file\(n == 1 ? "" : "s")" : AppModel.photos(n) }

    /// How many of `n` photos the plan leaves alone: those with no file to write and none refused.
    static func unchanged(_ p: ExportPlan, of n: Int) -> Int {
        var touched = Set(p.items.map(\.hash))
        for pair in p.skipped {
            guard case .itemKey(let key)? = pair.first else { continue }
            switch key {
            case .hash(let id), .pending(let id): touched.insert(id)
            }
        }
        return max(0, n - touched.count)
    }

    private static let reasons: [ErrorCode: String] = [
        .eExportDest: "rawflow cannot write to this folder",
        .eExportDiskFull: "the disk is full",
        .eExportWouldOverwrite: "it would replace an original; choose another folder or name",
        .eExportOffline: "the original is not on disk; reconnect it",
        .eExportPlan: "it was edited after the export began",
        .eFormatUnsupported: "this kind of file cannot be exported",
        .eDecodeUnsupported: "this camera's files cannot be read",
        .eDecodeCorrupt: "the file is damaged",
        .eFileUnreadable: "the file cannot be read",
        .eDocNewer: "its edit is from a newer version",
        .eDocParse: "its edit cannot be read",
        .eLutMissing: "its preset's LUT is missing",
        .ePresetMissing: "its preset is missing",
        .eModelMissing:
            "its Subject light or mask needs the \"Finding people\" download; get it in Settings, or reset it in Edit",
        .eRenderIo: "the file could not be written",
    ]

    /// "Photos 8 and 500 were not saved: the disk is full." Up to ten are named, and the reason when they share one.
    func failedText() -> String? {
        let failed = tray.failed
        guard let first = failed.first else { return nil }
        let codes = Set(failed.compactMap { if case .failed(let code) = tray.outcomes[$0] { code } else { nil } })
        let why = codes.count == 1 ? codes.first.map { ": \(Self.reason($0))" } ?? "" : ""
        if failed.count == 1 { return "Photo \(first + 1), \(photos[first].name), was not saved\(why)." }
        var named = failed.prefix(10).map { String($0 + 1) }
        if failed.count > 10 { named.append("\(failed.count - 10) more") }
        return "Photos \(named.dropLast().joined(separator: ", ")) and \(named.last ?? "") were not saved\(why)."
    }

    func failedLines() -> [String] {
        tray.failed.map { i in
            guard case .failed(let code) = tray.outcomes[i] else { return "" }
            return "Photo \(i + 1), \(photos[i].name): \(Self.reason(code))"
        }
    }

    /// The core reports a photo it could not export by code; this is the code in words.
    static func reason(_ code: String) -> String {
        ErrorCode(rawValue: code).flatMap { reasons[$0] } ?? "it could not be exported"
    }

    /// The name of the photo a plan line is about.
    func nameOf(_ key: Skipped) -> String {
        guard case .itemKey(let k) = key else { return "" }
        if let item = app.items.first(where: { $0.key == k }) { return item.name }
        switch k {
        case .hash(let h): return h
        case .pending(let p): return p
        }
    }
}
