// SPDX-License-Identifier: GPL-3.0-or-later
// Export's state and calls to serve (Tauri `views/Export.tsx`): the form, the presets, the sample, the plan the core makes
// from the form, the job and its report. Settings are the core's: `export_settings` in `settings` (without `dest`),
// `export_dest` local.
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
            id = Self.id(item.hash, item.version)
            (hash, version, editHash) = (item.hash, item.version, item.editHash)
            name = ExportModel.base(item.sourcePath)
        }

        /// As the plan and the news of a run both name a file: a slot only for a version that is not the open one.
        static func id(_ hash: String, _ version: Int?) -> String { hash + (version.map { "#\($0)" } ?? "") }
    }

    /// What a sample is asked for: the photo, the ones the estimate is for, and the choices that change its file.
    struct SampleAsk: Equatable {
        let key: ItemKey
        let all: [ItemKey]
        let settings: ExportSettings
        /// The photo's edit, as far as the plan names it.
        let edit: String?
    }

    /// One photo as an export would write it.
    struct Sample {
        let ask: SampleAsk
        /// nil when it could not be made; `words` say why.
        let image: NSImage?
        let words: String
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
    var metadata = MetadataMode.noGps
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
    /// How many files this run was started for; fewer than the tray holds when it is only the missing ones.
    private var toDo = 0
    /// Each file's place in the tray, by `TrayPhoto.id`.
    @ObservationIgnored private var places: [String: Int] = [:]
    /// What became of files since the tray was last told.
    @ObservationIgnored private var news: [Int: ExportTray.Outcome] = [:]
    @ObservationIgnored private var telling: Task<Void, Never>?
    /// The last job started, and the one before this run, whose late news is not this run's.
    @ObservationIgnored private var lastJob: JobId?
    @ObservationIgnored private var pastJob: JobId?
    private(set) var negatives: [String: NSImage] = [:]
    /// By edit, so an edit made since asks for its own picture.
    private(set) var prints: [String: NSImage] = [:]

    /// The export presets, which of them the kept choices are, and the folders exported to; nil until read.
    private(set) var known: ExportPresets?
    var presets: [ExportPreset] { known?.presets ?? [] }
    /// The preset the kept choices came from; they may have been changed since (`changed`).
    var presetName: String? { known?.current ?? known?.changedFrom }
    var changed: Bool { known?.current == nil }
    /// The chosen folder is one of them, also before the first export to it.
    var recent: [String] {
        let known = known?.recentDests ?? []
        guard let dest, !known.contains(dest) else { return known }
        return [dest] + known
    }
    /// The name typed for a new preset; kept while "Change" is closed.
    var presetDraft = ""
    @ObservationIgnored private var asked = 0
    @ObservationIgnored private var shown = 0
    /// The last change on its way to the core.
    @ObservationIgnored private var lastChange: Task<Void, Never>?

    /// The last sample made; an older one stays while a new one is measured.
    private(set) var sample: Sample?
    @ObservationIgnored private var wantedSample: SampleAsk?
    @ObservationIgnored private var measuring = false

    /// The album's name as typed, and the folder it was typed for.
    private var typedAlbum: (folder: Int?, name: String)?
    /// The album of the run shown; nil when it goes to none.
    @ObservationIgnored private var ranAlbum: String?
    /// All the photos for it, also those exported before the run.
    @ObservationIgnored private var ranAlbumPhotos: [String] = []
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
        if loaded {  // back in the view: the selection may have changed; a running job is untouched
            readPresets()
            return replan()
        }
        guard let client = app.client else { return }
        failed = nil
        let read: ExportPresets
        do {
            read = try await client.exportPresets()
        } catch {
            failed = PresetsModel.errorText(error)
            return
        }
        guard !loaded else { return }  // the view was left and opened again meanwhile
        let s = read.settings
        set(s.format, s.quality, s.resize, s.metadata)
        name = s.name ?? name
        scope = s.scope ?? scope
        everyVersion = s.everyVersion ?? everyVersion
        jobs = s.jobs ?? jobs
        if let d = s.dest, !d.isEmpty { dest = d }
        saved = form(dest: nil)
        known = read
        loaded = true
        replan()
    }

    private func set(_ format: ExportFormat?, _ quality: Int?, _ resize: Resize?, _ metadata: MetadataMode?) {
        self.format = format ?? self.format
        self.quality = quality ?? self.quality
        self.metadata = metadata ?? self.metadata
        switch resize {
        case .longEdge(let edge)?: (useEdge, edgeDraft) = (true, String(edge))
        case .original?: useEdge = false
        case nil: break
        }
    }

    // MARK: Changing the form

    private func refuse(_ field: String, _ why: String) {
        errors[field] = why
        tries[field, default: 0] += 1
    }

    /// Changes go to the core one at a time, in the order they were made.
    @discardableResult
    private func inTurn(_ change: @escaping (ServeClient) async -> Void) -> Task<Void, Never>? {
        guard let client = app.client else { return nil }
        saving += 1
        let before = lastChange
        let task = Task {
            await before?.value
            await change(client)
            saving -= 1
        }
        lastChange = task
        return task
    }

    func setEdge(_ edge: Int?) {
        useEdge = edge != nil
        if let edge { edgeDraft = String(edge) }
        commit("resize")
    }

    /// A control changed: the core keeps the form or refuses it (the error shows by `field`, the old form stays).
    func commit(_ field: String) {
        errors[field] = nil
        errors["resize"] = nil
        guard form(dest: nil) != nil else { return refuse("resize", "Enter a whole number of pixels.") }
        inTurn { client in
            do { try await self.keep(client) } catch { self.refuse(field, PresetsModel.errorText(error)) }
        }
    }

    /// Keeps the form as it is now, also with what changed while this waited its turn.
    private func keep(_ client: ServeClient) async throws {
        guard let next = form(dest: nil) else { return }
        if next != saved {
            let data = try JSONEncoder().encode(next)
            try await client.settingsSet(
                SettingsSetReq(key: "export_settings", value: try JSONDecoder().decode(JSON.self, from: data)))
            saved = next
        }
        replan()
        readPresets()
    }

    // MARK: Presets

    /// Reads the presets and the recent folders again. Not waited for: a drive that is away can make it slow.
    private func readPresets() {
        guard let client = app.client else { return }
        asked += 1
        let at = asked
        Task {
            do { take(try await client.exportPresets(), at) } catch { app.report(error) }
        }
    }

    /// An answer older than the one shown is dropped.
    private func take(_ answer: ExportPresets, _ at: Int) {
        guard at > shown else { return }
        (known, shown) = (answer, at)
    }

    private func ask(_ call: () async throws -> ExportPresets) async throws -> ExportPresets {
        asked += 1
        let at = asked
        let answer = try await call()
        take(answer, at)
        return answer
    }

    func use(_ p: ExportPreset) {
        for field in ["format", "quality", "resize", "metadata", "dest"] { errors[field] = nil }
        let (whereabouts, folder) = (metadata, dest)
        // At once, so a change made while the core answers is made to the preset's choices.
        set(p.format, p.quality, p.resize, p.metadata)
        inTurn { client in
            do {
                let s = try await self.ask { try await client.exportPresetUse(ExportPresetReq(name: p.name)) }.settings
                self.saved = ExportSettings(
                    dest: nil, enlarge: Enlarge.none, everyVersion: s.everyVersion, format: s.format, jobs: s.jobs,
                    metadata: s.metadata, name: s.name, quality: s.quality, resize: s.resize, scope: s.scope)
                if let d = p.dest { self.dest = d }
                self.replan()
                // Neither may change unseen.
                var also: [String] = []
                if let m = p.metadata, m != whereabouts {
                    also.append(m == .all ? "keeps the location" : m == .noGps ? "leaves the location out" : "leaves camera info and location out")
                }
                if let d = p.dest, d != folder { also.append("exports to \(BackupWords.place(d))") }
                if !also.isEmpty { self.app.say(.info, "\"\(p.name)\" also \(also.joined(separator: " and ")).") }
            } catch {
                if let old = self.saved { self.set(old.format, old.quality, old.resize, old.metadata) }
                self.app.say(.error, Self.presetError(error))
                self.readPresets()
            }
        }
    }

    /// Keeps the choices, with location and folder, under the typed name; the name stays typed when it is refused.
    func keepPreset() async {
        errors["preset"] = nil
        guard form(dest: nil) != nil else { return refuse("resize", "Enter a whole number of pixels.") }
        let typed = presetDraft
        await inTurn { client in
            do {
                // A length that was typed and not kept yet is part of the preset.
                if self.form(dest: nil) != self.saved { try await self.keep(client) }
                guard let now = self.form(dest: self.dest ?? "") else { return }
                _ = try await self.ask { try await client.exportPresetSave(ExportPresetSaveReq(name: typed, settings: now)) }
                if self.presetDraft == typed { self.presetDraft = "" }
            } catch {
                self.refuse("preset", Self.presetError(error))
            }
        }?.value
    }

    /// Removes one of the person's own; Undo saves it again.
    func dropPreset(_ p: ExportPreset) {
        inTurn { client in
            do {
                _ = try await self.ask { try await client.exportPresetRemove(ExportPresetReq(name: p.name)) }
                self.app.say(.success, "The preset \"\(p.name)\" is removed.", action: KitAction("Undo") { self.restore(p) })
            } catch {
                self.app.say(.error, Self.presetError(error))
            }
        }
    }

    private func restore(_ p: ExportPreset) {
        let settings = ExportSettings(
            dest: p.dest ?? "", enlarge: nil, everyVersion: nil, format: p.format, jobs: nil, metadata: p.metadata, name: nil,
            quality: p.quality, resize: p.resize, scope: nil)
        inTurn { client in
            do {
                _ = try await self.ask { try await client.exportPresetSave(ExportPresetSaveReq(name: p.name, settings: settings)) }
            } catch {
                self.app.say(.error, "The preset \"\(p.name)\" could not be put back. \(Self.presetError(error))")
            }
        }
    }

    /// The core's words, without the name of the setting they begin with.
    static func presetError(_ error: Error) -> String {
        let text = PresetsModel.errorText(error)
        guard text.hasPrefix("preset: ") else { return text }
        let why = text.dropFirst("preset: ".count)
        return why.prefix(1).uppercased() + why.dropFirst()
    }

    // MARK: The sample

    /// The choices that change what a file holds.
    private static func picture(_ s: ExportSettings) -> ExportSettings {
        ExportSettings(
            dest: nil, enlarge: s.enlarge, everyVersion: s.everyVersion, format: s.format, jobs: nil, metadata: s.metadata,
            name: nil, quality: s.quality, resize: s.resize, scope: nil)
    }

    /// The sample for the choices as they are kept and planned; nil while they are being changed.
    var sampleAsk: SampleAsk? {
        guard !checking, let saved, let now = form(dest: nil), let key = app.exportItems.first?.key else { return nil }
        let settings = Self.picture(saved)
        guard settings == Self.picture(now) else { return nil }
        var (all, edit): ([ItemKey], String?) = (app.exportItems.map(\.key), nil)
        if case .ready(let plan) = plan {
            var seen = Set<String>()
            all = plan.items.filter { seen.insert($0.hash).inserted }.map { .hash($0.hash) }
            edit = plan.items.first { .hash($0.hash) == key && $0.version == nil }?.editHash
        }
        return SampleAsk(key: key, all: all, settings: settings, edit: edit)
    }

    /// The line under the sample. Nothing while a choice is being made or is refused.
    func sampleWords(_ ask: SampleAsk?) -> String {
        guard let ask else { return checking ? "Measuring…" : " " }
        if let sample, sample.ask == ask { return sample.words }
        return "Measuring…"
    }

    /// Asks for one sample at a time; of those wanted meanwhile only the newest is made. nil: none is wanted any more.
    func measure(_ ask: SampleAsk?) {
        wantedSample = ask
        guard ask != nil, !measuring, let client = app.client else { return }
        measuring = true
        Task {
            while let ask = wantedSample {
                let made = await make(ask, client)
                if wantedSample == ask { (sample, wantedSample) = (made, nil) }
            }
            measuring = false
        }
    }

    private func make(_ ask: SampleAsk, _ client: ServeClient) async -> Sample {
        do {
            let made = try await client.exportSample(ExportSampleReq(all: ask.all, key: ask.key, settings: ask.settings))
            guard let picture = made.picture else {
                return Sample(ask: ask, image: nil, words: "This photo cannot be exported: \(Self.reason(made.problem ?? "")).")
            }
            var words = "\(CardModel.bytes(picture.bytes)) for this photo"
            if made.files > 1 {
                words += ", about \(CardModel.bytes(picture.estimatedBytes)) for all \(made.files)" + (ask.settings.everyVersion == true ? " files" : "")
            }
            return Sample(ask: ask, image: await Self.small(picture.path), words: words)
        } catch {
            return Sample(ask: ask, image: nil, words: "The file size could not be measured. \(AppModel.errorText(error))")
        }
    }

    /// The file at the size of the page: a full-size one would hold up drawing.
    private static func small(_ path: String) async -> NSImage? {
        let image = await Task.detached { () -> CGImage? in
            let options = [
                kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 1600,
            ] as [CFString: Any]
            return CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil)
                .flatMap { CGImageSourceCreateThumbnailAtIndex($0, 0, options as CFDictionary) }
        }.value
        return image.map { NSImage(cgImage: $0, size: .zero) }
    }

    // MARK: The folder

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
        errors["dest"] = nil
        inTurn { client in
            do {
                try await client.localSet(LocalSetReq(key: "export_dest", value: .string(path)))
                self.dest = path
                self.replan()
                self.readPresets()
            } catch {
                self.refuse("dest", PresetsModel.errorText(error))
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
        ranAlbumPhotos = shown + ready.items.map(\.hash).filter { !shown.contains($0) }
        begin()
        Task {
            do {
                try await work(ready, client)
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
        if case .failed = run, tray.missing.isEmpty {  // it broke after its last file
            run = .done(ExportReport(cancelled: false, failed: [], stopped: nil, written: []))
            return
        }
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
                var found: [Int: TrayPhoto] = [:]
                for item in fresh.items {
                    let photo = TrayPhoto(item)
                    guard let i = wanted[photo.id] else { continue }
                    found[i] = photo
                    items.append(item)
                }
                let planned = Set(items.map { TrayPhoto($0).id })
                var refused: [String: String] = [:]
                for pair in fresh.skipped {
                    guard pair.count == 2, case .itemKey(.hash(let hash)) = pair[0], case .string(let code) = pair[1] else { continue }
                    refused[hash] = code
                }
                // The open version has no number, so after another one is opened the ids stand for other files.
                let lost = Set(missing.map { photos[$0] }.filter { !planned.contains($0.id) && refused[$0.hash] == nil }.map(\.hash))
                let changed = fresh.items.contains { item in
                    let id = TrayPhoto(item).id
                    return places[id] == nil || (wanted[id] == nil && lost.contains(item.hash))
                }
                if changed {
                    again()
                    return app.say(.info, "A photo's versions changed, so the photos were checked again.")
                }
                for (i, photo) in found { photos[i] = photo }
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
                    try await work(ExportPlan(items: items, settings: fresh.settings, skipped: []), client)
                }
            } catch {
                failRun(error)
            }
        }
    }

    private func begin() {
        (run, cancelling, startedAt) = (.running, false, Self.now)
        telling?.cancel()
        (news, telling, pastJob) = ([:], nil, lastJob)
        places = Dictionary(photos.enumerated().map { ($1.id, $0) }, uniquingKeysWith: { first, _ in first })
        tray.begin(at: startedAt)
        toDo = tray.waiting
    }

    /// The engine's news of the files. It may come before the job's id is known, and after its result.
    func progress(_ p: JobProgress) {
        if case .idle = run { return }
        // A restarted engine counts its jobs from the start again.
        guard p.job == jobId || p.job != pastJob, let steps = p.files, !steps.isEmpty else { return }
        for step in steps {
            guard let hash = step.hash, let i = places[TrayPhoto.id(hash, step.version)] else { continue }
            switch step.state {
            case .written, .unchanged: news[i] = .saved
            case .failed: news[i] = .failed(step.reason ?? "")
            case .copied, .checked, .already: break
            }
        }
        // A sleeping tray is told twice a second, so it hardly draws; a failure wakes it at once.
        guard tray.asleep, !steps.contains(where: { $0.state == .failed }) else { return tell() }
        guard telling == nil else { return }
        telling = Task {
            try? await Task.sleep(for: .milliseconds(500))
            if !Task.isCancelled { tell() }
        }
    }

    private func tell() {
        telling?.cancel()
        telling = nil
        guard !news.isEmpty else { return }
        tray.report(news, at: Self.now)
        news = [:]
    }

    /// ", about 30 seconds left".
    var timeLeft: String {
        ExportTray.timeLeft(elapsed: Self.now - startedAt, done: toDo - tray.waiting, total: toDo)
    }

    private func stopTray() {
        tell()
        tray.finish(at: Self.now)
    }

    private func failRun(_ error: Error) {
        stopTray()
        run = .failed(PresetsModel.errorText(error))
    }

    private func work(_ plan: ExportPlan, _ client: ServeClient) async throws {
        defer { jobId = nil }
        let job = try await client.exportRun(ExportRunReq(plan: plan))
        (jobId, lastJob) = (job, job)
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
            // All of them: this offer replaces the one a stopped run left.
            send(ranAlbumPhotos, to: ranAlbum, from: folder, cancelled: report.cancelled)
        }
    }

    /// The photos no news came of, from the report. It names photos and not their versions, so what is known already stands.
    private func settle(_ items: [PlanItem], _ report: ExportReport) {
        tell()
        let at = items.map { places[TrayPhoto($0).id] }
        var told: [String: Int] = [:]
        for (item, i) in zip(items, at) {
            if let i, case .failed = tray.outcomes[i] { told[item.hash, default: 0] += 1 }
        }
        let failed = report.failed.compactMap { pair -> (hash: String, code: String)? in
            guard pair.count == 2 else { return nil }
            if let n = told[pair[0]], n > 0 {
                told[pair[0]] = n - 1
                return nil
            }
            return (pair[0], pair[1])
        }
        let outcomes = ExportTray.outcomes(
            items.map(\.hash), written: report.written, failed: failed, whole: !report.cancelled && report.stopped == nil)
        var known: [Int: ExportTray.Outcome] = [:]
        for (i, outcome) in zip(at, outcomes) {
            if let i, tray.outcomes[i] == .waiting { known[i] = outcome }
        }
        tray.report(known, at: Self.now)
        stopTray()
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
        if loaded { readPresets() }  // the folder exported to is a recent one now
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
        .eDecodeUnsupported: "rawflow cannot read this kind of RAW file yet",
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
