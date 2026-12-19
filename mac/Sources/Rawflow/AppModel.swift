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
        /// The v1 migration brought something in: say what (Tauri `Start.tsx` "Done"), then Continue.
        case migrated(MigrationReport)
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
    private(set) var nav = Navigation(view: .library)
    var items: [Item] = []
    var itemsError: String?
    var thumbs: [ItemKey: NSImage] = [:]
    /// Library's view of the photos: chips, smart list and sort, and the folder (nil: all folders).
    var options = GridOptions.all
    var folder: Int?
    var folders: [Folder] = []
    var trips: [Trip] = []
    var selection = Selection()
    var presets: [PresetEntry] = []
    var learningMode = true
    /// "Cannot use this folder" (Tauri `Library.tsx`): the core's message.
    var folderError: String?
    /// The last batch on the selection and its report, with Undo once (Tauri `SelectionPanel.tsx`).
    var batch: BatchNote?
    /// The hash job runs (S04 item 13); `pumpAgain` starts it once the job that refused it ends.
    var hashing = false
    @ObservationIgnored var pumpAgain = false
    @ObservationIgnored var reloadTask: Task<Void, Never>?
    @ObservationIgnored var thumbSlots = 4
    @ObservationIgnored var thumbQueue: [CheckedContinuation<Void, Never>] = []
    /// Running jobs by id, from `job_progress`; a job leaves at its end.
    var jobs: [JobId: JobProgress] = [:]
    var toast: String? { didSet { if toast != nil { toastStamp += 1 } } }
    private(set) var toastStamp = 0
    /// The edit document copied in Edit (⌘C), for Paste there and in Library (Tauri `clipboard`).
    var copied: JSON?
    /// Persisted local clipboard history (pinned first, then most recent first).
    var clipboard: [ClipboardEntry] = []
    /// Last clipboard action error (such as exceeding the 5-pin cap), shown in `PasteSheet`.
    var clipboardError: String?
    /// The copy in progress (Edit's ⌘C); Paste waits for it before it reads `copied`.
    @ObservationIgnored var copying: Task<Void, Never>?
    /// A batch (paste, apply, Auto) is running; another does not start meanwhile and its buttons are off.
    var batchRunning = false
    /// Edit's own last batch line, apart from Library's `batch` (Tauri keeps it in `Edit.tsx`).
    var editBatch: BatchNote?
    /// The paste picker (`PasteSheet`) is open; `pasteGroups` is what it starts with (setting `paste_groups`).
    var pasting = false
    /// What the picker confirms: Paste into the open photo (Edit) or the copy onto the selection ("Apply to N").
    var pasteMode = PasteMode.paste
    enum PasteMode { case paste, apply }
    var pasteGroups = RawflowProtocol.Group.defaultPaste
    var notice: Notice?
    /// Asks the window to open the keyboard shortcuts window (`help.shortcuts`).
    var shortcuts = false
    /// The `--perf` record, nil without the flag (S14 §4).
    var perf: PerfLog? = CommandLine.arguments.contains("--perf") ? PerfLog() : nil
    private(set) var client: ServeClient?

    /// Tests: use a client that is already running, without starting serve.
    func attach(_ client: ServeClient) { self.client = client }

    @ObservationIgnored private(set) lazy var edit = EditModel(app: self)
    @ObservationIgnored private(set) lazy var card = CardModel(app: self)
    /// The Presets view's state (`presets` above is the Edit panel's list).
    @ObservationIgnored private(set) lazy var presetShelf = PresetsModel(app: self)
    @ObservationIgnored private(set) lazy var export = ExportModel(app: self)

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
            phase = .loading("Bringing in your edits from rawflow 1…")
            // Progress arrives as `job_progress`; the call returns at the job's end.
            let result = try await client.waitJob(try await client.libraryMigrateV1(MigrateReq(dryRun: false)))
            try await edit.load(client)
            if case .bool(let on)? = try await client.settingsGet()["learning_mode"] { learningMode = on }
            await openLibrary()
            // Nothing to say (no v1 data) goes straight in, as Tauri does.
            if case .migrate(let r)? = result, r.shoots > 0 || r.photos > 0 || !r.skipped.isEmpty {
                phase = .migrated(r)
            } else {
                phase = .ready
            }
        } catch let ServeError.ipc(err) {
            // Busy library and a failed migration offer Retry; a newer library only Quit (S10 §4).
            phase = .failed(err.message, retry: err.code != .eLibraryNewer)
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
        await edit.shutdownFlush()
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
            if case .loading = phase { phase = .loading("Bringing in your edits from rawflow 1… \(p.done) of \(p.total)") }
        case .serve(.jobDone(let d)):
            jobs[d.job] = nil  // the waiting call gets the job's result
            jobEnded(d)
        case .serve(.jobFailed(let f)):
            jobs[f.job] = nil
            // The other jobs report to whoever waits for them (Tauri `state/app.tsx`).
            if f.kind == .scan || f.kind == .hashPending, !f.error.silent {
                notice = Notice(text: f.error.message, alert: true)
            }
            if f.kind == .hashPending { hashing = false }
            if pumpAgain { pump() }
        case .serve(.serveReady):
            break
        case .serve(.photoHashed(let p)):
            selection.swap(path: p.path, hash: p.hash)
            if let image = thumbs.removeValue(forKey: .pending(p.path)) { thumbs[.hash(p.hash)] = image }
            reloadSoon()
        case .serve(.libraryChanged(let c)):
            for h in c.hashes { thumbs[.hash(h)] = nil }  // the tile asks for its edited thumbnail again
            reloadSoon()
            edit.libraryChanged(c)
        case .serve(.settingsChanged(let changed)):
            if changed.keys.contains(where: ["favourite_presets", "hidden_presets"].contains) { edit.requeryPresets() }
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

    /// Reads the photos of this view and the folders (Tauri `refresh`); the selection keeps the photos still here.
    func loadItems() async {
        guard let client else { return }
        do {
            let (items, folders) = (
                try await client.libraryGridQuery(GridQueryReq(folder: folder, options: options)),
                try await client.libraryFolders()
            )
            self.items = items
            selection.settle(items)
            if folders.map(\.path) != self.folders.map(\.path) {
                trips = (try? await client.libraryTrips()) ?? []
            }
            self.folders = folders
            itemsError = nil
        } catch let ServeError.ipc(err) {
            itemsError = err.message
            if err.code == .eLibraryBusy { edit.busySeen = true }
        } catch {
            itemsError = String(describing: error)
        }
    }

    /// The tile's thumbnail: the edited one for an edited photo, the base one otherwise or when that fails. Four
    /// requests at a time, newest first; a tile gone from the screen before its turn asks nothing (Tauri `thumb.ts`).
    func thumbnail(_ item: Item) async {
        guard thumbs[item.key] == nil, let client else { return }
        if thumbSlots == 0 { await withCheckedContinuation { thumbQueue.append($0) } } else { thumbSlots -= 1 }
        defer {
            if let next = thumbQueue.popLast() { next.resume() } else { thumbSlots += 1 }
        }
        guard !Task.isCancelled, thumbs[item.key] == nil else { return }
        var path: String?
        if item.edited { path = try? await client.libraryThumbnail(ThumbnailReq(key: item.key, kind: .edited)) }
        if path == nil { path = try? await client.libraryThumbnail(ThumbnailReq(key: item.key, kind: .base)) }
        if let path, let image = NSImage(contentsOfFile: path) { thumbs[item.key] = image }
    }

    /// Reads the open view again: on window focus, and after a busy command later succeeds (S14 §2.12 item 3).
    func reread() async {
        guard phase == .ready else { return }
        await loadItems()
        if view == .edit { await edit.rereadPhoto() }
    }

    // MARK: Views and jobs

    func go(_ next: AppView) {
        nav.go(next)
        if next == .edit { openCursor() }
    }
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
        switch view {
        case .edit: return EditModel.built.contains(action)
        case .library: return Self.libraryActions.contains(action)
        case .presets: return action == "go.preset_search"
        default: return false
        }
    }

    func perform(_ action: String, key: String = "") {
        if view == .edit { edit.pokeActionBar() }
        if view == .library, Self.libraryActions.contains(action) { return library(action, key: key) }
        // The selection is the library's, shared with the filmstrip; ⇧ arrows need an open photo to start from.
        if view == .edit, ["select.all", "select.none", "select.extend"].contains(action) {
            guard let open = edit.current else { return }
            if action == "select.extend", selection.cursor == nil { selection.focus(open.itemId) }
            return library(action, key: key)
        }
        if view == .edit, ["photo.pick", "photo.reject", "photo.unflag"].contains(action) {
            guard let open = edit.current else { return }
            let next: Flag =
                switch action {
                case "photo.pick": .pick
                case "photo.reject": .reject
                default: .none
                }
            return flag(next, targets: [open])
        }
        switch action {
        case "view.library": go(.library)
        case "view.edit": go(.edit)
        case "go.card": go(.card)
        case "go.export": go(.export)
        case "go.settings": go(.settings)
        case "go.presets": go(.presets)
        case "go.sync": toast = "Coming in a later version."
        case "help.shortcuts": shortcuts = true
        // The key holds Before (menu click toggles, as Tauri's `useAction` with no key); repeats set it again.
        case "go.preset_search" where view == .presets: presetShelf.searchFocus = true
        case "view.before_hold" where view == .edit: edit.holdBefore(key.isEmpty ? !edit.showBefore : true)
        default: if view == .edit { edit.perform(action) }
        }
    }

    func menu(_ action: String) {
        guard var router else { return }
        // A text field (the slider's value, the preset search, notes, a sheet's name) keeps ⌘C, ⌘V and the rest, and
        // nothing runs under a sheet (S10-A32, A48).
        let typing = edit.fieldEditing || NSApp.keyWindow?.firstResponder is NSText
        let sheet = NSApp.keyWindow?.sheetParent != nil || NSApp.modalWindow != nil
        let route = router.menu(action, focus: typing ? .textField : .canvas, modalOpen: sheet, at: .now)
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
            case .escape: "Escape"
            case .delete: "Backspace"
            default: press.characters.uppercased()
            }
        let combo = KeyCombo(
            key: name, command: press.modifiers.contains(.command), shift: press.modifiers.contains(.shift),
            option: press.modifiers.contains(.option), control: press.modifiers.contains(.control))
        let typing = edit.fieldEditing || NSApp.keyWindow?.firstResponder is NSText
        let effectiveFocus: KeyFocus = typing ? .textField : focus
        let modal = NSApp.keyWindow?.sheetParent != nil || NSApp.modalWindow != nil
        let hit = router.route(
            combo, focus: effectiveFocus, modalOpen: modal,
            cropping: view == .edit && edit.cropping, at: .now)
        self.router = router
        guard let hit, enabled(hit.action) else { return .ignored }
        perform(hit.action, key: hit.key)
        return .handled
    }
}
