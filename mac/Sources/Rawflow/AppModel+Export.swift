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
    /// PLAN entry 99: the selection when there is one, else the photos shown.
    var exportItems: [Item] {
        let picked = items.filter { selection.contains($0.key) }
        return picked.isEmpty ? items : picked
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
    }

    /// A list shown in a sheet: "Export stopped", the photos skipped or not exported.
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
    var jobs = 2
    /// nil: no folder chosen yet.
    var dest: String?
    var errors: [String: String] = [:]
    var plan = PlanState.none
    var run = RunState.idle
    var jobId: JobId?
    var sheet: Lines?
    /// What the plan uses: the last form the core accepted.
    private var saved: ExportSettings?
    private var loaded = false
    private var generation = 0
    let app: AppModel

    init(app: AppModel) { self.app = app }

    static func base(_ path: String) -> String { URL(fileURLWithPath: path).lastPathComponent }

    /// nil while the long edge is on and its field is not a whole number of pixels.
    private func form(dest: String?) -> ExportSettings? {
        var resize = Resize.original
        if useEdge {
            guard let edge = Int(edgeDraft.trimmingCharacters(in: .whitespaces)), edge > 0 else { return nil }
            resize = .longEdge(edge)
        }
        return ExportSettings(
            dest: dest, enlarge: Enlarge.none, format: format, jobs: jobs, metadata: metadata, name: name,
            quality: quality, resize: resize, scope: scope)
    }

    // MARK: Reading what was kept

    func load() async {
        if loaded { return replan() }  // back in the view: the selection may have changed; a running job is untouched
        guard let client = app.client else { return }
        if let stored = try? await client.settingsGet()["export_settings"],
            let data = try? JSONEncoder().encode(stored),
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
            jobs = s.jobs ?? jobs
        }
        saved = form(dest: nil)
        if case .string(let d)? = try? await client.localGet(LocalGetReq(key: "export_dest")), !d.isEmpty { dest = d }
        loaded = true
        replan()
    }

    // MARK: Changing the form

    /// A control changed: the core keeps the form or refuses it (the error shows by `field`, the old form stays).
    func commit(_ field: String) {
        errors[field] = nil
        errors["resize"] = nil
        guard let next = form(dest: nil) else {
            errors["resize"] = "Enter a whole number of pixels."
            return
        }
        guard let client = app.client else { return }
        Task {
            do {
                let data = try JSONEncoder().encode(next)
                try await client.settingsSet(SettingsSetReq(key: "export_settings", value: try JSONDecoder().decode(JSON.self, from: data)))
                saved = next
                replan()
            } catch ServeError.ipc(let err) {
                errors[field] = err.message
            } catch {
                errors[field] = String(describing: error)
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
            } catch ServeError.ipc(let err) {
                errors["dest"] = err.message
            } catch {
                errors["dest"] = String(describing: error)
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
            return
        }
        plan = .checking
        let settings = ExportSettings(
            dest: dest, enlarge: saved.enlarge, format: saved.format, jobs: saved.jobs, metadata: saved.metadata,
            name: saved.name, quality: saved.quality, resize: saved.resize, scope: saved.scope)
        Task {
            do {
                let p = try await client.exportPlan(ExportPlanReq(keys: keys, settings: settings))
                guard mine == generation else { return }
                errors["dest"] = nil
                plan = .ready(p)
            } catch ServeError.ipc(let err) {
                guard mine == generation else { return }
                switch err.code {
                case .eExportDest:
                    errors["dest"] = err.message
                    plan = .none
                case .eExportName:
                    errors["name"] = err.message
                    plan = .none
                default:
                    plan = .error(err.message)
                }
            } catch {
                guard mine == generation else { return }
                plan = .error(String(describing: error))
            }
        }
    }

    // MARK: Running

    func start() {
        guard case .ready(let ready) = plan, case .idle = run, let client = app.client else { return }
        var names: [String: String] = [:]
        for i in ready.items { names[i.hash] = Self.base(i.sourcePath) }
        run = .running
        Task {
            defer { jobId = nil }
            do {
                let job = try await client.exportRun(ExportRunReq(plan: ready))
                jobId = job
                guard case .exportRun(let report)? = try await client.waitJob(job) else {
                    run = .idle
                    sheet = Lines(title: "Export stopped", lines: ["Unexpected job result."])
                    return
                }
                run = .done(report, names: names)
            } catch ServeError.ipc(let err) {
                run = .idle
                if err.code == .eExportDest {
                    errors["dest"] = err.message
                } else {
                    sheet = Lines(title: "Export stopped", lines: [err.message])
                }
            } catch {
                run = .idle
                sheet = Lines(title: "Export stopped", lines: [String(describing: error)])
            }
        }
    }

    func cancel() {
        if let jobId { app.cancel(jobId) }
    }

    /// "Export more": back to the plan, read again.
    func again() {
        run = .idle
        replan()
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
