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
        case done(ExportReport, names: [String: String])
        /// The run never got going, or ended without a report: why.
        case failed(String)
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
    /// The album's name as typed, and the folder it was typed for.
    private var typedAlbum: (folder: Int?, name: String)?
    /// Cancel was asked, maybe before the job had its id.
    private(set) var cancelling = false
    /// The kept settings are being read for the first time.
    private(set) var reading = true
    /// The kept settings could not be read: why. The form is off until they are, or it would store its defaults.
    private(set) var failed: String?
    var sheet: Lines?
    /// What the plan uses: the last form the core accepted.
    private var saved: ExportSettings?
    private var loaded = false
    private var saving = 0
    private var planning = false
    private var generation = 0
    let app: AppModel

    init(app: AppModel) { self.app = app }

    /// A change is being saved or planned, so `plan` is older than the form.
    var checking: Bool { saving > 0 || planning }

    static func base(_ path: String) -> String { URL(fileURLWithPath: path).lastPathComponent }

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
        if case .string(let d) = folder, !d.isEmpty { dest = d }
        loaded = true
        replan()
    }

    // MARK: Changing the form

    private func refuse(_ field: String, _ why: String) {
        errors[field] = why
        tries[field, default: 0] += 1
    }

    /// A control changed: the core keeps the form or refuses it (the error shows by `field`, the old form stays).
    func commit(_ field: String) {
        errors[field] = nil
        errors["resize"] = nil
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
        guard panel.runModal() == .OK, let path = panel.url?.path, let client = app.client else { return }
        errors["dest"] = nil
        Task {
            do {
                try await client.localSet(LocalSetReq(key: "export_dest", value: .string(path)))
                dest = path
                replan()
            } catch {
                refuse("dest", PresetsModel.errorText(error))
            }
        }
    }

    // MARK: The plan

    /// Asks the core what would be exported; an answer for an older form or selection is dropped. `run` starts the
    /// export once the plan is there.
    func replan(run: Bool = false) {
        generation += 1
        let mine = generation
        guard loaded else { return }
        let keys = app.exportItems.map(\.key)
        guard !keys.isEmpty, let dest, let saved, let client = app.client else {
            plan = .none
            planning = false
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
                if run { start() }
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

    /// Sends what is exported of the photos shown to the album; `ready` adds the plan's own, whose hashes are newer.
    private func toAlbum(_ ready: ExportPlan? = nil) -> ((_ cancelled: Bool) -> Void)? {
        guard format == .jpeg, let folder = ready?.settings.dest ?? dest else { return nil }
        let shown = app.exportItems.compactMap { if case .hash(let h) = $0.key { h } else { nil } }
        let photos = shown + (ready?.items.map(\.hash).filter { !shown.contains($0) } ?? [])
        let name = album
        return { cancelled in
            Task { await self.app.cloud.follow(album: name, photos: photos, folder: folder, cancelled: cancelled) }
        }
    }

    /// Nothing is left to export, but the album may miss some.
    func addExisting() { toAlbum()?(false) }

    // MARK: Running

    func start() {
        guard case .ready(let ready) = plan, !ready.items.isEmpty, !checking, case .idle = run, let client = app.client else { return }
        var names: [String: String] = [:]
        for i in ready.items { names[i.hash] = Self.base(i.sourcePath) }
        run = .running
        ranFiles = inFiles
        ranFolder = app.folder ?? app.folders.holding(ready.items.map(\.sourcePath))
        cancelling = false
        let send = toAlbum(ready)
        Task {
            defer { jobId = nil }
            do {
                let job = try await client.exportRun(ExportRunReq(plan: ready))
                jobId = job
                if cancelling { app.cancel(job) }
                guard case .exportRun(let report)? = try await client.waitJob(job) else {
                    run = .failed("rawflow did not say what was exported. Look in the folder, then try again.")
                    return
                }
                app.flow.changed()  // before the result shows: what it offers next is asked again
                run = .done(report, names: names)
                if report.stopped == nil || !report.written.isEmpty { send?(report.cancelled) }
            } catch ServeError.ipc(let err) where err.code == .eExportDest {
                run = .idle
                refuse("dest", err.message)
                plan = .none
            } catch {
                run = .failed(PresetsModel.errorText(error))
            }
        }
    }

    func cancel() {
        cancelling = true
        if let jobId { app.cancel(jobId) }
    }

    /// "Export more": back to the plan, read again.
    func again() {
        run = .idle
        replan()
    }

    /// "Try again": a new plan, then the run.
    func retry() {
        run = .idle
        replan(run: true)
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
