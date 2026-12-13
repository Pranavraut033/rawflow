// SPDX-License-Identifier: GPL-3.0-or-later
// The window's state above every view: the serve client and its one event loop, the start-up states (S14 §2.14),
// the photo list, which view is open, the job tray, the toast and the footer notice, and the keys and menus. Each
// view's own state lives in its model (`EditModel`). No photo logic here either; core errors show the core's text.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol
import SwiftUI

@MainActor
@Observable
final class AppModel {
    /// The S14 §2.14 states the window shows instead of a view.
    enum Phase: Equatable {
        case loading(String)
        case failed(String, retry: Bool)
        case engine(EngineCard)
        case ready
    }

    /// A line in the footer; an alert is read out at once and shown with a warning sign.
    struct Notice: Equatable {
        let text: String
        let alert: Bool
    }

    var phase: Phase = .loading("Starting rawflow…")
    var themeSetting = "system"
    var palette: ThemePalette?
    private(set) var router: KeyRouter?
    // ponytail: opens on Edit until the Library view is built; then Library, as Tauri's `openLibrary` does.
    private(set) var nav = Navigation(view: .edit)
    var items: [Item] = []
    var itemsError: String?
    var thumbs: [ItemKey: NSImage] = [:]
    /// Running jobs by id, from `job_progress`; a job leaves at its end.
    var jobs: [JobId: JobProgress] = [:]
    var toast: String?
    var notice: Notice?
    /// Asks the window to open the keyboard shortcuts window (`help.shortcuts`).
    var shortcuts = false
    /// The `--perf` record, nil without the flag (S14 §4).
    var perf: PerfLog? = CommandLine.arguments.contains("--perf") ? PerfLog() : nil
    private(set) var client: ServeClient?

    @ObservationIgnored private(set) lazy var edit = EditModel(app: self)

    var view: AppView { nav.view }

    // MARK: Start-up (S14 §2.9 item 1)

    func start() async {
        palette = try? ThemePalette.loadFromBundle()
        router = try? KeyRouter.loadFromBundle()
        #if DEBUG
            if palette == nil { palette = try? ThemePalette.load(Data(contentsOf: Self.repo("design/themes.json"))) }
            if router == nil { router = try? KeyRouter(Data(contentsOf: Self.repo("app/src/keys.json"))) }
        #endif
        phase = .loading("Starting rawflow…")
        let client: ServeClient
        do {
            if let old = self.client {
                self.client = nil
                client = try await ServeClient.restart(after: old) { try await ServeClient.start() }
            } else {
                client = try await ServeClient.start()
            }
        } catch ServeError.protocolMismatch {
            phase = .engine(.mismatch)
            return
        } catch {
            phase = .engine(.stopped(lastStderr: String(describing: error)))
            return
        }
        self.client = client
        jobs = [:]
        Task { [weak self] in
            for await event in client.events { self?.handle(event) }
        }
        do {
            if case .string(let theme)? = try await client.settingsGet()["theme"] { themeSetting = theme }
            phase = .loading("Preparing library…")
            // Progress arrives as `job_progress`; the call returns at the job's end.
            try await client.waitJob(try await client.libraryMigrateV1(MigrateReq(dryRun: false)))
            try await edit.load(client)
            await loadItems()
            phase = .ready
        } catch let ServeError.ipc(err) {
            phase = .failed(err.message, retry: true)  // E_LIBRARY_BUSY and a failed migration both offer Retry
        } catch {
            phase = .failed(String(describing: error), retry: true)
        }
    }

    #if DEBUG
        static func repo(_ path: String) -> URL {
            URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../\(path)")
        }
    #endif

    /// Restart and Retry (S14 §2.7 item 4): the old client is stopped first, then a new serve starts and the open
    /// photo reopens. The document is in the library, so the last commit is kept.
    func restart() async {
        let reopen = edit.detach()
        await start()
        if let reopen, phase == .ready { await edit.open(reopen) }
    }

    /// Goes through the app delegate, which waits for serve's clean exit (`shutdown`).
    func quit() {
        NSApp.terminate(nil)
    }

    /// Quit (S14 §2.9 item 2): a pending nudge commit goes first, then stdin closes and the app waits up to 12 s
    /// for serve to exit before SIGTERM. With `--perf`, one JSON summary line goes to stdout (S14 §4).
    func shutdown() async {
        await edit.flush()
        if let perf {
            let line = perf.summary(serveStartMs: await client?.startMs) + "\n"
            FileHandle.standardOutput.write(Data(line.utf8))
        }
        _ = await client?.shutdown()
        client = nil
    }

    private func handle(_ event: ClientEvent) {
        switch event {
        case .serve(.jobProgress(let p)):
            jobs[p.job] = p
            if case .loading = phase { phase = .loading("Preparing library… \(p.done) of \(p.total)") }
        case .serve(.jobDone(let d)):
            jobs[d.job] = nil  // the waiting call gets the job's result
        case .serve(.jobFailed(let f)):
            jobs[f.job] = nil
            // The other jobs report to whoever waits for them (Tauri `state/app.tsx`).
            if f.kind == .scan || f.kind == .hashPending, !f.error.silent {
                notice = Notice(text: f.error.message, alert: true)
            }
        case .serve(.serveReady), .serve(.photoHashed):
            break
        case .serve(.libraryChanged(let c)):
            if c.folders { Task { await loadItems() } }
            edit.libraryChanged(c)
        case .serve(.settingsChanged(let changed)):
            if changed.keys.contains("theme"), let client {
                Task {
                    if case .string(let t)? = try? await client.settingsGet()["theme"] { themeSetting = t }
                }
            }
        case .serve(.previewNotice(let n)):
            edit.banner = n.text
        case .stopped(let last):
            edit.stopped()
            jobs = [:]
            phase = .engine(.stopped(lastStderr: last))
        }
    }

    // MARK: Photos

    func loadItems() async {
        guard let client else { return }
        do {
            let folder = try await client.localGet(LocalGetReq(key: "last_folder"))
            // `Query` has no serde defaults, so every field is sent.
            let filter = Filter(edited: nil, export: nil, flags: nil, kinds: nil, minRating: 0, offline: nil)
            items = try await client.libraryQuery(
                Query(
                    descending: false, filter: filter, folder: { if case .int(let i) = folder { Int(i) } else { nil } }(),
                    showPairedJpegs: false, sort: .captureTime))
            itemsError = nil
        } catch let ServeError.ipc(err) {
            itemsError = err.message
            if err.code == .eLibraryBusy { edit.busySeen = true }
        } catch {
            itemsError = String(describing: error)
        }
    }

    func thumbnail(_ item: Item) async {
        guard thumbs[item.key] == nil, let client else { return }
        if let path = try? await client.libraryThumbnail(ThumbnailReq(key: item.key, kind: .base)),
            let image = NSImage(contentsOfFile: path)
        {
            thumbs[item.key] = image
        }
    }

    /// Reads the open view again: on window focus, and after a busy command later succeeds (S14 §2.12 item 3).
    func reread() async {
        guard phase == .ready else { return }
        await loadItems()
        if view == .edit { await edit.rereadPhoto() }
    }

    // MARK: Views and jobs

    func go(_ next: AppView) { nav.go(next) }
    func back() { nav.back() }

    func cancel(_ job: JobId) {
        guard let client else { return }
        Task { _ = try? await client.jobCancel(JobCancelReq(job: job)) }
    }

    // MARK: Keys and menus (S14 §2.13 item 5)

    /// The window's own actions (Tauri `App.tsx`); a view's actions are its model's.
    static let shellActions: Set<String> = [
        "view.library", "view.edit", "go.card", "go.export", "go.settings", "go.presets", "go.sync", "help.shortcuts",
    ]

    /// Whether a menu item runs now; every other `keys.json` row keeps its item, disabled.
    func enabled(_ action: String) -> Bool {
        guard phase == .ready else { return false }
        if Self.shellActions.contains(action) { return true }
        return view == .edit && EditModel.built.contains(action)
    }

    func perform(_ action: String) {
        switch action {
        case "view.library": go(.library)
        case "view.edit": go(.edit)
        case "go.card": go(.card)
        case "go.export": go(.export)
        case "go.settings": go(.settings)
        case "go.presets": go(.presets)
        case "go.sync": toast = "Coming in a later version."
        case "help.shortcuts": shortcuts = true
        default: if view == .edit { edit.perform(action) }
        }
    }

    func menu(_ action: String) {
        guard var router else { return }
        let focus: KeyFocus = edit.fieldEditing ? .textField : .canvas
        let route = router.menu(action, focus: focus, modalOpen: false, at: .now)
        self.router = router
        switch route {
        case .run: perform(action)
        case .toField(let edit): NSApp.sendAction(Self.selector(edit), to: nil, from: nil)
        case .ignore: break
        }
    }

    /// The responder action of a text field's standard edit.
    private static func selector(_ edit: FieldEdit) -> Selector {
        switch edit {
        case .undo: Selector(("undo:"))
        case .redo: Selector(("redo:"))
        case .selectAll: #selector(NSText.selectAll(_:))
        case .copy: #selector(NSText.copy(_:))
        case .paste: #selector(NSText.paste(_:))
        case .cut: #selector(NSText.cut(_:))
        }
    }

    func key(_ press: KeyPress, focus: KeyFocus) -> KeyPress.Result {
        guard var router else { return .ignored }
        let name: String =
            switch press.key {
            case .leftArrow: "ArrowLeft"
            case .rightArrow: "ArrowRight"
            case .upArrow: "ArrowUp"
            case .downArrow: "ArrowDown"
            case .return: "Enter"
            case .delete: "Backspace"
            default: press.characters.uppercased()
            }
        let combo = KeyCombo(
            key: name, command: press.modifiers.contains(.command), shift: press.modifiers.contains(.shift),
            option: press.modifiers.contains(.option), control: press.modifiers.contains(.control))
        let hit = router.route(combo, focus: focus, modalOpen: false, at: .now)
        self.router = router
        guard let hit, enabled(hit.action) else { return .ignored }
        perform(hit.action)
        return .handled
    }
}
