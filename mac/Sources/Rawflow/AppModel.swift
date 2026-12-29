// SPDX-License-Identifier: GPL-3.0-or-later
// The window's state above every view: the serve client and its one event loop, the start-up states (S14 §2.14),
// the photo list, which view is open, the job tray, the toast and the footer notice, and the keys and menus. Each
// view's own state lives in its model (`EditModel`). No photo logic here either; core errors show the core's text.
import AppKit
import Foundation
import Observation
import OSLog
import RawflowKit
import RawflowProtocol
import SwiftUI

@MainActor
@Observable
final class AppModel {
    /// The S14 §2.14 states the window shows instead of a view.
    enum Phase: Equatable {
        case loading(String)
        /// What happened in plain words.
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
    private(set) var nav = Navigation(view: .library) {
        // Leaving Edit is Done for an open crop tool.
        didSet { if oldValue.view == .edit, nav.view != .edit { edit.keepCrop() } }
    }
    var items: [Item] = []
    var itemsError: String?
    /// The folder and filters a grid query is for.
    struct ItemsView: Equatable {
        let folder: Int?
        let options: GridOptions
    }
    /// What `items` answers; nil makes the empty grid wait for the next answer. Not "a query runs": every window
    /// focus reads the grid again, and an empty folder's card must stay put then.
    var answered: ItemsView?
    var itemsLoading: Bool { answered != ItemsView(folder: folder, options: options) }
    /// Queries overlap: an answer older than the one shown is dropped.
    @ObservationIgnored private var itemsAsked = 0
    @ObservationIgnored private var itemsShown = 0
    /// Goes up when a click on a filter, folder or sort changed the photos: the grid then animates to them.
    private(set) var gridMoves = 0
    @ObservationIgnored var gridByPointer = false
    /// The first tiles have come in one after another; they do so once.
    var gridSeen = false
    /// Ratings and flags shown but not saved yet, by photo and in the order pressed.
    var unsaved: [String: [(id: Int, mark: Mark)]] = [:]
    /// The same photos with the rating and flag the library has.
    @ObservationIgnored var savedItems: [String: Item] = [:]
    @ObservationIgnored var saving: Task<Void, Never>?
    @ObservationIgnored var saves = 0
    /// The ratings and flags that were saved, for Undo in Library; those of another folder's photos are gone.
    var marks = UndoStack<[MarkChange]>()
    /// The toast whose Undo is for the newest of them.
    @ObservationIgnored var marksToast: Int?
    /// The toasts with a Retry, and the marks it sets; nil when it undoes or redoes a step. `show` drops the outdated ones.
    @ObservationIgnored var retries: [(toast: Int, failed: [MarkChange]?)] = []
    var thumbs: [ItemKey: NSImage] = [:]
    /// The image before an edit's new thumbnail, shown until that arrives.
    var lastThumbs: [ItemKey: NSImage] = [:]
    var failedThumbs: Set<ItemKey> = []
    /// Library's view of the photos: chips, smart list and sort, and the folder (nil: all folders).
    var options = GridOptions.all
    var folder: Int? {
        didSet { if folder != oldValue { forgetMarks() } }
    }
    var folders: [Folder] = []
    /// Every trip with its status, as of `tripsTurn` (`FlowModel.turn`).
    private(set) var trips: [Trip] = []
    @ObservationIgnored private(set) var tripsTurn = -1
    /// Reads overlap too: an older answer is dropped.
    @ObservationIgnored private var tripsAsked = 0
    @ObservationIgnored private var tripsShown = 0
    var selection = Selection()
    /// How large Library's grid shows a photo.
    var thumbSize = ThumbSize()
    var presets: [PresetEntry] = []
    var learningMode = true
    /// "Cannot use this folder" (Tauri `Library.tsx`): the core's message.
    var folderError: String?
    /// The last batch on the selection and its report, with Undo once (Tauri `SelectionPanel.tsx`).
    var batch: BatchNote?
    /// Folders asked to scan, from the click on; `addingFolder` covers the call before that.
    var scanning: Set<Int> = []
    var addingFolder = false
    /// The hash job runs (S04 item 13); `pumpAgain` starts it once the job that refused it ends.
    var hashing = false
    @ObservationIgnored var pumpAgain = false
    @ObservationIgnored var reloadTask: Task<Void, Never>?
    @ObservationIgnored var thumbSlots = 4
    @ObservationIgnored var thumbQueue: [CheckedContinuation<Void, Never>] = []
    /// Running jobs by id, from `job_progress`; a job leaves at its end.
    var jobs: [JobId: JobProgress] = [:]
    /// The messages over the window, newest last; the shell times them.
    var toasts: [ToastItem] = []
    @ObservationIgnored private var toastId = 0
    private static let log = Logger(subsystem: "rawflow", category: "app")
    /// The edit document copied in Edit (⌘C), for Paste there and in Library (Tauri `clipboard`).
    var copied: JSON?
    /// The hash of the photo `copied` came from, for its name in History.
    @ObservationIgnored var copiedFrom: String?
    /// What "Apply to N photos" puts on them: a History step, or nil for the open photo's edit.
    @ObservationIgnored var applying: JSON?
    /// Persisted local clipboard history (pinned first, then most recent first).
    var clipboard: [ClipboardEntry] = []
    /// The history's thumbnails by photo hash (`clipboardThumbnail`).
    @ObservationIgnored var clipboardThumbs: [String: NSImage] = [:]
    /// Last clipboard action error (such as exceeding the 5-pin cap), shown in `PasteSheet`.
    var clipboardError: String?
    /// The copy in progress (Edit's ⌘C); Paste waits for it before it reads `copied`.
    @ObservationIgnored var copying: Task<Void, Never>?
    /// A batch (paste, apply, Auto) is running; another does not start meanwhile and its buttons are off.
    var batchRunning = false
    /// The photos a running Auto batch measures: the open one takes no change until its new edit is read.
    var batchKeys: Set<ItemKey> = []
    /// What the running batch does, in words.
    var batchDoing = ""
    /// Edit's own last batch line, apart from Library's `batch` (Tauri keeps it in `Edit.tsx`).
    var editBatch: BatchNote?
    /// The paste picker (`PasteSheet`) is open; `pasteGroups` is what it starts with (setting `paste_groups`).
    var pasting = false
    /// Paste was clicked and the picker's contents are being read.
    var pasteOpening = false
    /// What the picker confirms: Paste into the open photo (Edit) or the copy onto the selection ("Apply to N").
    var pasteMode = PasteMode.paste
    enum PasteMode { case paste, apply }
    var pasteGroups = RawflowProtocol.Group.defaultPaste
    var notice: Notice?
    /// Asks the window to open the keyboard shortcuts window (`help.shortcuts`).
    var shortcuts = false
    /// When this app last asked for the day's copy of the library.
    @ObservationIgnored var copyAsked: Date?
    /// The `--perf` record, nil without the flag (S14 §4).
    var perf: PerfLog? = CommandLine.arguments.contains("--perf") ? PerfLog() : nil
    private(set) var client: ServeClient?

    /// Tests: use a client that is already running, without starting serve.
    func attach(_ client: ServeClient) { self.client = client }

    @ObservationIgnored private(set) lazy var edit = EditModel(app: self)
    @ObservationIgnored private(set) lazy var quick = QuickEditModel(app: self)
    @ObservationIgnored private(set) lazy var card = CardModel(app: self)
    /// The Presets view's state (`presets` above is the Edit panel's list).
    @ObservationIgnored private(set) lazy var presetShelf = PresetsModel(app: self)
    @ObservationIgnored private(set) lazy var export = ExportModel(app: self)
    @ObservationIgnored private(set) lazy var flow = FlowModel(app: self)
    @ObservationIgnored private(set) lazy var cloud = CloudModel(app: self)
    @ObservationIgnored private(set) lazy var extras = ExtrasModel(app: self)
    @ObservationIgnored private(set) lazy var backUp = BackUpModel(app: self)
    @ObservationIgnored private(set) lazy var backups = BackupsModel(app: self)

    // Settings: its open tab, the row a link leads to, and two stored choices.
    var settingsTab = SettingsTab.general
    var settingsRow: SettingsRow?
    var importStyle = ImportPageStyle.cupboard
    var showsBackingUp = false

    var view: AppView { nav.view }
    /// A click opened this view, not a key: only then does it fade in.
    private(set) var viewByPointer = false

    /// Shows a toast, at most `ToastPile.most`. The same words again replace the old toast, unless one of the two has an
    /// action: each Retry is for its own photos.
    func say(_ kind: NoticeKind, _ text: String, action: KitAction? = nil) {
        toastId += 1
        toasts = toasts.filter { $0.text != text || $0.action != nil || action != nil }.suffix(ToastPile.most - 1)
            + [ToastItem(id: toastId, kind: kind, text: text, action: action)]
    }

    /// An error in words: the core's own message, or a plain sentence when the call itself broke.
    static func errorText(_ error: Error) -> String {
        if case ServeError.ipc(let err) = error { err.message } else { "rawflow did not answer. Try again." }
    }

    /// Shows a failed call in the footer; the core's silent errors stay quiet.
    func report(_ error: Error) {
        if case ServeError.ipc(let err) = error, err.silent { return }
        notice = Notice(text: Self.errorText(error), alert: true)
    }

    // MARK: Start-up (S14 §2.9 item 1)

    func start() async {
        palette = Self.bundledPalette
        router = try? KeyRouter.loadFromBundle()
        #if DEBUG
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
            Self.log.error("serve did not start: \(String(describing: error), privacy: .public)")
            phase = .engine(.stopped(lastStderr: "The rawflow engine could not be started."))
            return
        }
        self.client = client
        jobs = [:]
        flow.changed()
        Task { [weak self] in
            for await event in client.events { self?.handle(event) }
        }
        await openUp(client)
    }

    /// The library over a running serve: at the start, and again after a restore.
    func openUp(_ client: ServeClient) async {
        do {
            let settings = try await client.settingsGet()
            if case .string(let theme)? = settings["theme"] { themeSetting = theme }
            if case .string(let id)? = settings["import_style"], let style = ImportPageStyle(rawValue: id) { importStyle = style }
            if case .bool(let on)? = settings["show_backup"] { showsBackingUp = on }
            phase = .loading("Bringing in your edits from rawflow 1…")
            // Progress arrives as `job_progress`; the call returns at the job's end.
            let result = try await client.waitJob(try await client.libraryMigrateV1(MigrateReq(dryRun: false)))
            try await edit.load(client)
            if case .bool(let on)? = try await client.settingsGet()["learning_mode"] { learningMode = on }
            await presetShelf.readLists()
            await openLibrary()
            // Nothing to say goes straight in: no v1 data, or only the trips this library imported itself, which v1's
            // index also lists.
            if case .migrate(let r)? = result, !r.skipped.isEmpty || (r.shoots > 0 && folders.isEmpty) {
                phase = .migrated(r)
            } else {
                phase = .ready
            }
            copyLibrary()
        } catch let ServeError.ipc(err) {
            // Busy library and a failed migration offer Retry; a newer library only Quit (S10 §4).
            phase = .failed(err.message, retry: err.code != .eLibraryNewer)
        } catch {
            Self.log.error("library did not open: \(String(describing: error), privacy: .public)")
            phase = .failed("Your library could not be opened.", retry: true)
        }
    }

    static let bundledPalette: ThemePalette? = {
        if let palette = try? ThemePalette.loadFromBundle() { return palette }
        #if DEBUG
            return try? ThemePalette.load(Data(contentsOf: repo("design/themes.json")))
        #else
            return nil
        #endif
    }()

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

    /// After a restore nothing shown, copied or waiting to be undone here is of the library there is now. The models start
    /// anew, so nothing of the last library can be saved into this one.
    func forgetLibrary() {
        edit.stopped()
        if let session = edit.session, let client {
            Task { try? await client.previewClose(PreviewCloseReq(session: session)) }
        }
        edit = EditModel(app: self)
        quick = QuickEditModel(app: self)
        card = CardModel(app: self)
        presetShelf = PresetsModel(app: self)
        export = ExportModel(app: self)
        flow = FlowModel(app: self)
        backUp = BackUpModel(app: self)
        backups = BackupsModel(app: self)
        reloadTask?.cancel()
        (itemsShown, tripsShown) = (itemsAsked, tripsAsked)  // an answer still on its way is dropped
        (items, itemsError, answered) = ([], nil, nil)
        (folder, folders, trips, tripsTurn) = (nil, [], [], -1)
        forgetMarks()
        (unsaved, savedItems, retries) = ([:], [:], [])
        (thumbs, lastThumbs, failedThumbs) = ([:], [:], [])
        selection = Selection()
        (batch, editBatch, notice, toasts) = (nil, nil, nil, [])
        (copied, copiedFrom, applying) = (nil, nil, nil)
        (clipboard, clipboardThumbs, clipboardError) = ([], [:], nil)
    }

    /// Goes through the app delegate, which waits for serve's clean exit (`shutdown`).
    func quit() {
        NSApp.terminate(nil)
    }

    /// Quit (S14 §2.9 item 2): a pending nudge commit goes first, then stdin closes and the app waits up to 12 s
    /// for serve to exit before SIGTERM. With `--perf`, one JSON summary line goes to stdout (S14 §4).
    func shutdown() async {
        await quick.settle()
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
            if p.kind == .cardImportTrips { card.film?.reel.apply(p.files ?? []) }
            if p.kind == .exportRun { export.progress(p) }
        case .serve(.jobDone(let d)):
            jobs[d.job] = nil  // the waiting call gets the job's result
            flow.changed()
            jobEnded(d)
        case .serve(.jobFailed(let f)):
            jobs[f.job] = nil
            flow.changed()  // it may have done a part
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
            failedThumbs.remove(.pending(p.path))
            reloadSoon()
            flow.changedSoon()
        case .serve(.libraryChanged(let c)):
            for key in c.hashes.map(ItemKey.hash) {
                failedThumbs.remove(key)
                // The tile asks for its edited thumbnail again and shows the old one meanwhile.
                if let old = thumbs.removeValue(forKey: key) { lastThumbs[key] = old }
            }
            reloadSoon()
            flow.changedSoon()
            edit.libraryChanged(c)
            quick.libraryChanged(c)
        case .serve(.settingsChanged(let changed)):
            if changed.keys.contains(where: ["favourite_presets", "hidden_presets"].contains) {
                edit.requeryPresets()
                Task { await presetShelf.readLists() }
            }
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
        let asked = ItemsView(folder: folder, options: options)
        itemsAsked += 1
        let query = itemsAsked
        do {
            let (items, folders) = (
                try await client.libraryGridQuery(GridQueryReq(folder: folder, options: options)),
                try await client.libraryFolders()
            )
            guard query > itemsShown else { return }
            itemsShown = query
            answered = asked
            // `library_changed` had the tile ask for its thumbnail before this row said whether the photo is edited (a switch
            // between an edited and an untouched version), so it may have got the wrong one.
            let old = Dictionary(self.items.map { ($0.key, $0.edited) }, uniquingKeysWith: { first, _ in first })
            for row in items where old[row.key] == !row.edited {
                if let image = thumbs.removeValue(forKey: row.key) { lastThumbs[row.key] = image }
            }
            if gridByPointer { gridMoves += 1 }
            gridByPointer = false
            self.items = unsaved.isEmpty ? items : items.map(marked)
            selection.settle(items)
            // The open photo follows its row: once it is hashed its key changes (`Pending` to `Hash`), and the
            // filmstrip, the arrow keys and "Apply previous" all find it by that key.
            if let open = edit.current, let row = self.items.first(where: { $0.itemId == open.itemId }), row != open {
                edit.current = row
            }
            if folders.map(\.path) != self.folders.map(\.path) {
                await loadTrips()
            }
            self.folders = folders
            itemsError = nil
        } catch {
            guard query > itemsShown else { return }
            itemsShown = query
            answered = asked
            gridByPointer = false
            itemsError = Self.errorText(error)
            if case ServeError.ipc(let err) = error, err.code == .eLibraryBusy { edit.busySeen = true }
        }
    }

    /// The last list stays when it cannot be read.
    func loadTrips() async {
        guard let client else { return }
        tripsAsked += 1
        let (asked, turn) = (tripsAsked, flow.turn)
        guard let read = try? await client.libraryTrips(), asked > tripsShown else { return }
        (trips, tripsShown, tripsTurn) = (read, asked, turn)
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
        var (path, edited): (String?, Bool)
        repeat {
            edited = isEdited(item)
            path = nil
            if edited { path = try? await client.libraryThumbnail(ThumbnailReq(key: item.key, kind: .edited)) }
            if path == nil { path = try? await client.libraryThumbnail(ThumbnailReq(key: item.key, kind: .base)) }
        } while edited != isEdited(item)  // another version was opened meanwhile
        if let path, let image = NSImage(contentsOfFile: path) {
            thumbs[item.key] = image
            lastThumbs[item.key] = nil
            failedThumbs.remove(item.key)
        } else if !Task.isCancelled {
            failedThumbs.insert(item.key)
        }
    }

    private func isEdited(_ item: Item) -> Bool { (items.first { $0.key == item.key } ?? item).edited }

    /// The thumbnail of the photo a clipboard entry was copied from, nil when the photo is gone.
    func clipboardThumbnail(_ hash: String) async -> NSImage? {
        if let image = clipboardThumbs[hash] { return image }
        guard let client else { return nil }
        var path = try? await client.libraryThumbnail(ThumbnailReq(key: .hash(hash), kind: .edited))
        if path == nil { path = try? await client.libraryThumbnail(ThumbnailReq(key: .hash(hash), kind: .base)) }
        guard let path, let image = NSImage(contentsOfFile: path) else { return nil }
        clipboardThumbs[hash] = image
        return image
    }

    /// Reads the open view again: on window focus, and after a busy command later succeeds (S14 §2.12 item 3).
    func reread() async {
        guard phase == .ready else { return }
        copyLibrary()
        flow.changed()  // a card or a drive may have come or gone
        await loadItems()
        if view == .edit { await edit.rereadPhoto() }
    }

    // MARK: Views and jobs

    func go(_ next: AppView) {
        viewByPointer = startedByPointer
        nav.go(next)
        forgetBackingUp()
        if next == .edit { openCursor() }
    }
    func back() {
        viewByPointer = startedByPointer
        nav.back()
        guard view == .edit else { return }
        // Library may show another folder now, and Edit goes with it.
        Task {
            if itemsLoading { await loadItems() }
            if view == .edit { openCursor() }
        }
    }

    /// Back does not lead to a page that is hidden now.
    func forgetBackingUp() {
        if !backingUpShown { nav.forget([.backUp, .backups]) }
    }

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
        case .edit:
            switch action {
            // In the crop tool Undo is the tool's. A value being typed keeps its own ⌘Z, which comes through the menu.
            case "edit.undo" where edit.cropping: return edit.canUndoCrop || edit.fieldEditing
            case "edit.redo" where edit.cropping: return edit.cropSteps.canRedo || edit.fieldEditing
            case "view.split": return !edit.toolOpen
            default: return EditModel.built.contains(action)
            }
        case .library: return Self.libraryActions.contains(action)
        case .presets: return action == "go.preset_search"
        default: return false
        }
    }

    func perform(_ action: String, key: String = "") {
        if view == .library, Self.libraryActions.contains(action) { return library(action, key: key) }
        // The selection is the library's, shared with the filmstrip; ⇧ arrows need an open photo to start from.
        if view == .edit, ["select.all", "select.none", "select.extend"].contains(action) {
            guard let open = edit.current else { return }
            if action == "select.extend", selection.cursor == nil { selection.focus(open.itemId) }
            return library(action, key: key)
        }
        if view == .edit, ["photo.rate", "photo.pick", "photo.reject", "photo.unflag"].contains(action) {
            guard let open = edit.current else { return }
            if action == "photo.rate" {
                if let n = Int(key) { rate(n, targets: [open]) }
                return
            }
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
        case "go.sync": say(.info, "rawflow cannot sync yet.")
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
            case .delete, .deleteForward: "Backspace"
            // ⌃ changes the characters of some digits, not the key's own.
            default: (press.modifiers.contains(.control) ? String(press.key.character) : press.characters).uppercased()
            }
        let combo = KeyCombo(
            key: name, command: press.modifiers.contains(.command), shift: press.modifiers.contains(.shift),
            option: press.modifiers.contains(.option), control: press.modifiers.contains(.control))
        let typing = edit.fieldEditing || NSApp.keyWindow?.firstResponder is NSText
        let effectiveFocus: KeyFocus = typing ? .textField : focus
        let modal = NSApp.keyWindow?.sheetParent != nil || NSApp.modalWindow != nil
        let hit = router.route(
            combo, focus: effectiveFocus, modalOpen: modal,
            cropping: view == .edit && edit.cropping,
            retouching: view == .edit && edit.retouching,
            masking: view == .edit && edit.masking, at: .now)
        self.router = router
        guard let hit, enabled(hit.action) else { return .ignored }
        perform(hit.action, key: hit.key)
        return .handled
    }
}
