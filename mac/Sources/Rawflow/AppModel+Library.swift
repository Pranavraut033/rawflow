// SPDX-License-Identifier: GPL-3.0-or-later
// Library's calls to serve (Tauri `state/app.tsx`, `views/Library.tsx` and `views/library/`): folders, the view of
// the photos, the hash job, ratings and flags, batches on the selection and trips. The query comes from the core
// (`GridOptions::query`); core errors show the core's message; status lines are the app's own (owner, 2026-12-13).
import AppKit
import Foundation
import RawflowKit
import RawflowProtocol

/// A batch's line under the selection actions, and its report for Undo and the skipped list.
struct BatchNote: Equatable {
    let text: String
    let report: BatchReport?
    var kind = NoticeKind.info
    var undone = false
}

/// A rating or flag the owner just set.
enum Mark: Equatable {
    case rating(Int)
    case flag(Flag)

    /// `item` with this mark, all else the same.
    func set(on item: Item) -> Item {
        var (rating, flag) = (item.rating, item.flag)
        switch self {
        case .rating(let n): rating = n
        case .flag(let f): flag = f
        }
        return Item(
            capturedAt: item.capturedAt, edited: item.edited, exportState: item.exportState, flag: flag, key: item.key,
            kind: item.kind, name: item.name, offline: item.offline, path: item.path, rating: rating,
            versions: item.versions)
    }

    /// What `item` has now of the kind this mark sets.
    func same(of item: Item) -> Mark {
        switch self {
        case .rating: .rating(item.rating)
        case .flag: .flag(item.flag)
        }
    }

    /// "Rating" or "Flag".
    var name: String {
        switch self {
        case .rating: "Rating"
        case .flag: "Flag"
        }
    }

    /// The toast after it was set on `photos` ("12 photos").
    func done(_ photos: String) -> String {
        switch self {
        case .rating(0): "Rating removed from \(photos)."
        case .rating(let n): "\(photos) rated \(n) star\(n == 1 ? "" : "s")."
        case .flag(.pick): "\(photos) kept."
        case .flag(.reject): "\(photos) rejected."
        case .flag(.none): "\(photos) unflagged."
        }
    }
}

/// A mark set on one photo, and the one it had.
struct MarkChange {
    let item: Item
    let old: Mark
    let new: Mark
}

extension AppModel {
    static let libraryActions: Set<String> = [
        "file.add_folder", "photo.open", "select.all", "select.none", "photo.rate", "photo.pick", "photo.reject",
        "photo.unflag", "photo.prev", "photo.next", "select.extend", "edit.undo", "edit.redo", "view.zoom_in", "view.zoom_out",
    ]

    /// Start-up (Tauri `openLibrary`): the last folder when it is still listed and online, else all folders; then
    /// the photos, the presets and the hash job.
    func openLibrary() async {
        guard let client else { return }
        if case .int(let id)? = try? await client.localGet(LocalGetReq(key: "last_folder")),
            let f = (try? await client.libraryFolders())?.first(where: { $0.id == Int(id) }), !f.offline
        {
            folder = f.id
        }
        await loadItems()
        await loadClipboard()
        presets = ((try? await client.presetList()) ?? []).filter { $0.state == .ok }
        pump()
    }

    /// A read of the library 100 ms after the last change, so a burst of events reads it once.
    func reloadSoon() {
        reloadTask?.cancel()
        reloadTask = Task {
            try? await Task.sleep(for: .milliseconds(100))
            if !Task.isCancelled { await loadItems() }
        }
    }

    /// The tiles' note marks for the photos shown (`library_notes_summary`); held by `edit` (the store is there).
    func loadNoteMarks() async {
        guard let client else { return }
        let hashes = items.compactMap(\.key.hash)
        edit.noteMarks = hashes.isEmpty ? [:] : ((try? await client.libraryNotesSummary(LibraryNotesSummaryReq(hashes: hashes))) ?? [:])
    }

    var reading: Bool { !scanning.isEmpty || jobs.values.contains { $0.kind == .scan || $0.kind == .hashPending } }

    func setOptions(_ next: GridOptions) {
        options = next
        gridByPointer = startedByPointer
        Task { await loadItems() }
    }

    func choose(folder id: Int?) {
        folder = id
        gridByPointer = startedByPointer
        Task {
            await loadItems()
            // A card or drive that is back, or another card in its place: the scan sorts out which photos these are.
            if let id, folder == id, !reading, folders.first(where: { $0.id == id })?.offline == false,
                items.contains(where: { $0.offline || $0.key.hash == nil })
            {
                scan(id)
            }
        }
    }

    // MARK: Folders

    /// ⌘O and "Add folder…": the native folder chooser, then the core adds, stores and scans the folder.
    func addFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Add"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        addFolder(url)
    }

    /// A folder from the chooser or dropped on the window.
    /// `orEnclosing`: a folder inside one already added opens that one, instead of a refusal.
    func addFolder(_ url: URL, orEnclosing: Bool = false) {
        guard let client else { return }
        addingFolder = true
        Task {
            defer { addingFolder = false }
            do {
                let id: Int
                do {
                    id = try await client.libraryAddFolder(AddFolderReq(path: url.path))
                } catch ServeError.ipc(let err) where orEnclosing && err.code == .eFolderNested {
                    let around = try await client.libraryFolders().first { url.path.hasPrefix($0.path + "/") }
                    guard let around else { throw ServeError.ipc(err) }
                    id = around.id
                }
                try await client.localSet(LocalSetReq(key: "last_folder", value: .int(Int64(id))))
                choose(folder: id)
                scan(id)
            } catch ServeError.ipc(let err) {
                let refused: Set<ErrorCode> = [.eFolderMissing, .eFolderDenied, .eFolderNested, .eLibraryBusy]
                if refused.contains(err.code) { folderError = err.message } else { report(ServeError.ipc(err)) }
            } catch {
                report(error)
            }
        }
    }

    func scan(_ id: Int) {
        guard let client, scanning.insert(id).inserted else { return }
        Task {
            defer { scanning.remove(id) }
            do {
                // The Settings toggle (S10 Settings › Photos), read as stored.
                var paired = false
                if case .bool(let on)? = (try? await client.settingsGet())?["show_paired_jpegs"] { paired = on }
                try await client.waitJob(try await client.libraryScan(ScanReq(folder: id, showPairedJpegs: paired)))
            } catch {
                report(error)
            }
        }
    }

    /// Removes the folder from the library (never the files). The error, if any, is for the dialog to show.
    func removeFolder(_ id: Int) async -> String? {
        guard let client else { return nil }
        do {
            try await client.libraryRemoveFolder(id)
            if folder == id { folder = nil }
            forgetMarks()  // its photos are gone from All folders too
            await loadItems()
            return nil
        } catch {
            return Self.errorText(error)
        }
    }

    // MARK: Reading new photos (S04 item 13)

    /// One hash job for every pending photo; each one hashed arrives as `photo_hashed`. A job already running
    /// (`E_JOB_BUSY`) moves it to that job's end. ponytail: no on-screen-first order (`visible` is empty); the
    /// Tauri app hashes 200 at a time with the shown tiles first, add that if a large folder feels slow.
    func pump() {
        guard !hashing, let client,
            items.contains(where: { $0.key.hash == nil }) || folders.contains(where: { $0.pending > 0 })
        else { return }
        hashing = true
        pumpAgain = false
        Task {
            do {
                try await client.waitJob(try await client.libraryHashPending(HashPendingReq(maxFiles: 1_000_000, visible: [])))
            } catch ServeError.ipc(let err) where err.code == .eJobBusy {
                pumpAgain = true
            } catch {
                report(error)
            }
            hashing = false
        }
    }

    /// A job's end as an event: the notices of the scan and the hash job (Tauri `state/app.tsx`).
    func jobEnded(_ d: JobDone) {
        switch d.result {
        case .scan(let r):
            notice = Notice(
                text: "\(r.cancelled ? "Stopped" : "Done"): \(r.pending) new photos to read, \(r.unreadable) unreadable.",
                alert: false)
            if items.isEmpty { answered = nil }  // no "No photos here" before the new photos are read
            Task {
                await loadItems()
                pump()
            }
        case .hashPending(let r):
            hashing = false
            if !r.failed.isEmpty {
                notice = Notice(text: "\(Self.photos(r.failed.count)) could not be read.", alert: true)
            } else if r.hashed > 0 {
                notice = Notice(text: "Read \(Self.photos(r.hashed)).", alert: false)
            }
        default:
            break
        }
        if pumpAgain { pump() }
    }

    static func photos(_ n: Int) -> String { "\(n) photo\(n == 1 ? "" : "s")" }

    // MARK: The selection and the grid's keys

    /// The photos an action is for: the selection, or the focused photo when nothing is selected.
    var targets: [Item] {
        let picked = items.filter { selection.contains($0.key) }
        if !picked.isEmpty { return picked }
        return items.first { $0.itemId == selection.cursor }.map { [$0] } ?? []
    }

    var cursorItem: Item? { items.first { $0.itemId == selection.cursor } }

    func openEdit(_ item: Item) {
        selection.selectOne(item.itemId, in: items)
        go(.edit)
    }

    /// Edit shows the focused photo (or the first one).
    func openCursor() {
        guard let item = cursorItem ?? items.first, edit.current?.key != item.key else { return }
        Task { await edit.open(item) }
    }

    func library(_ action: String, key: String) {
        switch action {
        case "file.add_folder": addFolder()
        case "photo.open": if let item = cursorItem ?? items.first { openEdit(item) }
        case "select.all": selection.all(items)
        case "select.none": selection.none()
        case "photo.rate": if let n = Int(key) { rate(n) }
        case "photo.pick": flag(.pick)
        case "photo.reject": flag(.reject)
        case "photo.unflag": flag(.none)
        case "edit.undo": undoMarks()
        case "edit.redo": redoMarks()
        // Four of the slider's steps: fewer often leave as many photos in a row as before.
        case "view.zoom_in": thumbSize.set(thumbSize.points + 4 * ThumbSize.step, glides: false)
        case "view.zoom_out": thumbSize.set(thumbSize.points - 4 * ThumbSize.step, glides: false)
        case "photo.prev": moveCursor(-1)
        case "photo.next": moveCursor(1)
        case "select.extend": selection.extend(by: key.hasSuffix("Left") ? -1 : 1, in: items)
        default: break
        }
    }

    /// ← → and ↑ ↓ (by `by` tiles): the focus moves; it does not select.
    func moveCursor(_ by: Int) {
        guard !items.isEmpty else { return }
        let i = items.firstIndex { $0.itemId == selection.cursor } ?? (by > 0 ? -1 : items.count)
        selection.focus(items[min(items.count - 1, max(0, i + by))].itemId)
    }

    // MARK: Ratings and flags

    func rate(_ n: Int, targets override: [Item]? = nil) { save(.rating(n), on: override ?? targets) }
    func flag(_ f: Flag, targets override: [Item]? = nil) { save(.flag(f), on: override ?? targets) }

    /// The item with its unsaved rating and flag.
    func marked(_ item: Item) -> Item {
        (unsaved[item.itemId] ?? []).reduce(item) { $1.mark.set(on: $0) }
    }

    /// Shows the mark at once, then saves it on each target in turn (a pending photo is hashed first), after the
    /// marks pressed before it. What failed goes back to its saved state, with Retry; what changed can be undone, and on
    /// more than one photo a toast offers it.
    private func save(_ mark: Mark, on targets: [Item]) {
        guard client != nil, !targets.isEmpty else { return }
        let folder = folder
        dropMarksToast()
        let id = show(targets.map { MarkChange(item: $0, old: mark, new: mark) })
        afterSaves { [self] client in
            // Only now is it known what each photo had: a mark before this one may have failed, or been undone.
            let changes = targets.map { MarkChange(item: $0, old: mark.same(of: savedItems[$0.itemId] ?? $0), new: mark) }
            let saved = await store(changes, id, client) { self.save(mark, on: $0.map(\.item)) }
            let changed = saved.filter { $0.old != $0.new }
            guard !changed.isEmpty, folder == self.folder else { return }
            marks.add(changed)
            dropMarksToast()  // the save before may have shown one, and its Undo would now undo this
            guard changed.count > 1 else { return }
            say(.success, mark.done(Self.photos(changed.count)), action: KitAction("Undo") { self.undoMarks() })
            marksToast = toasts.last?.id
        }
    }

    /// ⌘Z and ⇧⌘Z in Library: the last rating or flag goes back on each of its photos, or comes again. A mark still being
    /// saved is waited for: it is the last one.
    func undoMarks() {
        stepMarks(undo: true)
    }
    func redoMarks() { stepMarks(undo: false) }

    /// A toast says what changed: the photos may be out of sight.
    private func stepMarks(undo: Bool) {
        afterSaves { [self] client in
            guard var changes = undo ? marks.done.last : marks.undone.last else { return }
            if undo { changes = changes.map { MarkChange(item: $0.item, old: $0.new, new: $0.old) } }
            dropMarksToast()
            let saved = await store(changes, show(changes), client, step: true) { _ in self.stepMarks(undo: undo) }
            // One that was not saved everywhere stays the next to undo or redo: again, it sets every photo right.
            guard saved.count == changes.count, let kind = changes.first?.new.name else { return }
            _ = undo ? marks.undo() : marks.redo()
            say(.info, "\(kind) \(undo ? "undone" : "redone") on \(Self.photos(changes.count)).")
            marksToast = toasts.last?.id
        }
    }

    /// Runs `work` once the marks pressed before are saved.
    private func afterSaves(_ work: @escaping (ServeClient) async -> Void) {
        guard let client else { return }
        let before = saving
        saving = Task {
            await before?.value
            await work(client)
        }
    }

    /// The marks of photos no longer shown cannot be undone.
    func forgetMarks() {
        marks.clear()
        dropMarksToast()
    }

    private func dropMarksToast() {
        toasts.removeAll { $0.id == marksToast }
        marksToast = nil
    }

    /// The marks show before they are saved; returns their number in `unsaved`.
    private func show(_ changes: [MarkChange]) -> Int {
        saves += 1
        let rows = Dictionary(items.map { ($0.itemId, $0) }, uniquingKeysWith: { first, _ in first })
        for c in changes {
            let id = c.item.itemId
            if unsaved[id] == nil { savedItems[id] = rows[id] ?? c.item }
            unsaved[id, default: []].append((saves, c.new))
        }
        // A Retry that would now write over a newer mark, or step back over it, goes.
        let old = retries.filter { $0.failed.map { hasNewer($0, than: 0) } ?? true }.map(\.toast)
        toasts.removeAll { old.contains($0.id) }
        retries.removeAll { r in !toasts.contains { $0.id == r.toast } }
        items = items.map(marked)
        return saves
    }

    /// Whether a mark of the same kind, set after `id`, is on its way for one of the photos.
    private func hasNewer(_ changes: [MarkChange], than id: Int) -> Bool {
        changes.contains { c in unsaved[c.item.itemId]?.contains { $0.id > id && $0.mark.name == c.new.name } == true }
    }

    /// Saves each new mark in turn, and returns those that were saved. The others get a toast with Retry, unless a newer mark
    /// (for an undo or redo, a `step`: any mark) has made that outdated.
    private func store(
        _ changes: [MarkChange], _ id: Int, _ client: ServeClient, step: Bool = false,
        retry: @escaping ([MarkChange]) -> Void
    ) async -> [MarkChange] {
        func forget(_ done: [MarkChange]) {
            for c in done {
                unsaved[c.item.itemId]?.removeAll { $0.id == id }
                if unsaved[c.item.itemId]?.isEmpty == true { (unsaved[c.item.itemId], savedItems[c.item.itemId]) = (nil, nil) }
            }
        }
        var (saved, failed): ([MarkChange], [MarkChange]) = ([], [])
        var reason = ""
        for change in changes {
            let item = change.item
            do {
                var hash = item.key.hash
                if hash == nil, let path = item.path,
                    case .ensureHashed(let h)? = try await client.waitJob(
                        try await client.libraryEnsureHashed(EnsureHashedReq(path: path)))
                {
                    hash = h
                }
                guard let hash else {
                    failed.append(change)
                    reason = "The photo could not be read."
                    continue
                }
                switch change.new {
                case .rating(let n): try await client.librarySetRating(SetRatingReq(hash: hash, rating: n))
                case .flag(let f): try await client.librarySetFlag(SetFlagReq(flag: f, hash: hash))
                }
                saved.append(change)
                savedItems[item.itemId] = savedItems[item.itemId].map(change.new.set)
                // The open photo keeps its mark when the grid's filter drops it.
                if let open = edit.current, open.itemId == item.itemId { edit.current = change.new.set(on: open) }
            } catch {
                failed.append(change)
                reason = Self.errorText(error)
            }
        }
        if !failed.isEmpty {
            // Their rows show what the library has, also when it cannot be read just now.
            let was = Dictionary(failed.compactMap { c in savedItems[c.item.itemId].map { (c.item.itemId, c.new.same(of: $0)) } }) { a, _ in a }
            forget(failed)
            items = items.map { row in was[row.itemId].map { marked($0.set(on: row)) } ?? row }
            let outdated = step ? saves > id : hasNewer(failed, than: id)
            say(
                .error, "\(Self.photos(failed.count)) not saved. \(reason)",
                action: outdated ? nil : KitAction("Retry") { [failed] in retry(failed) })
            if !outdated, let toast = toasts.last?.id { retries.append((toast, step ? nil : failed)) }
        }
        await loadItems()
        forget(changes)  // only now: a read from before the save would have shown the old value again
        return saved
    }

    // MARK: Batches on the selection (Tauri `SelectionPanel.tsx`)

    func applyPreset(_ id: String) {
        let keys = targets.map(\.key)
        runBatch("Applying the preset…", lead: "Applied to") { try await $0.workflowApplyPresetBatch(ApplyPresetBatchReq(presetId: id, targets: keys)) }
    }

    func autoLook() {
        let keys = targets.map(\.key)
        runBatch("Setting the auto look…", lead: "Auto applied to") {
            self.batchKeys = Set(keys)
            return try await $0.workflowAutoBatch(AutoBatchReq(targets: keys))
        }
    }

    private static let nothingCopied = "Nothing copied yet. Copy edits in Edit first."

    /// Reads the persisted local clipboard history and keeps `copied` synced to the top entry when unset.
    func loadClipboard() async {
        guard let client else { return }
        if let entries = try? await client.clipboardList() {
            clipboard = entries
            if copied == nil, let top = entries.first {
                (copied, copiedFrom) = (try? JSON(encoding: top.doc), top.source)
            }
        }
    }

    /// Toggles the pin state of the clipboard history entry at `index`.
    func toggleClipboardPin(at index: Int) {
        guard let client, clipboard.indices.contains(index) else { return }
        let isPinned = clipboard[index].pinned == true
        clipboardError = nil
        Task {
            do {
                let req = ClipboardIndexReq(index: index)
                clipboard = isPinned ? try await client.clipboardUnpin(req) : try await client.clipboardPin(req)
            } catch {
                clipboardError = Self.errorText(error)
            }
        }
    }

    /// Removes the clipboard history entry at `index`.
    func removeClipboardEntry(at index: Int) {
        guard let client, clipboard.indices.contains(index) else { return }
        clipboardError = nil
        Task {
            do {
                clipboard = try await client.clipboardRemove(ClipboardIndexReq(index: index))
                if clipboard.isEmpty {
                    (copied, copiedFrom) = (nil, nil)
                } else if let top = clipboard.first, copied == nil {
                    (copied, copiedFrom) = (try? JSON(encoding: top.doc), top.source)
                }
            } catch {
                clipboardError = Self.errorText(error)
            }
        }
    }

    /// "Paste edits…" (Library: onto the selection) and ⇧⌘V (Edit: into the open photo): the group picker over what
    /// Edit copied, or the empty case when nothing is.
    func paste() {
        pasteMode = .paste
        clipboardError = nil
        pasteOpening = true
        Task {
            defer { pasteOpening = false }
            await copying?.value
            await loadClipboard()
            guard copied != nil || !clipboard.isEmpty else { return say(.info, Self.nothingCopied) }
            await readPasteGroups()
            pasting = true
        }
    }

    /// "Apply to N selected" in Edit: the open photo's document, or that of a History step, onto the selection, through
    /// the picker.
    func applyPicker(_ step: JSON? = nil) {
        pasteMode = .apply
        applying = step
        clipboardError = nil
        Task {
            await readPasteGroups()
            pasting = true
        }
    }

    /// ⌘V in Edit: paste into the open photo with the groups last chosen (single-entry behaviour: top of the list).
    func pasteNow() {
        let target = edit.current?.key
        pasteMode = .paste
        Task {
            await copying?.value
            if copied == nil { await loadClipboard() }
            guard copied != nil else { return say(.info, Self.nothingCopied) }
            await readPasteGroups()
            pasteInto(pasteGroups, into: target)
        }
    }

    /// The photo before the open one in the filmstrip: the source of "Apply previous".
    var previousPhoto: Item? {
        guard let open = edit.current?.key, let i = items.firstIndex(where: { $0.key == open }), i > 0 else { return nil }
        return items[i - 1]
    }

    /// "Apply previous" (⌥⌘V) in Edit: the previous photo's stored edit goes into the open photo with the groups
    /// last chosen, as ⌘V does, without touching what was copied or the clipboard history.
    func applyPrevious() {
        guard let client, let previous = previousPhoto else { return say(.info, "There is no photo before this one.") }
        guard let hash = previous.key.hash else { return say(.info, "The previous photo has no edit yet.") }
        let target = edit.current?.key
        pasteMode = .paste
        Task {
            guard let doc = try? await client.libraryState(HashReq(hash: hash)).document.doc else {
                return say(.info, "The previous photo has no edit yet.")
            }
            await readPasteGroups()
            pasteInto(pasteGroups, doc: doc, from: hash, into: target)
        }
    }

    /// A click on a "Copied edits" tile in Edit: that entry goes into the open photo with the groups last chosen.
    func pasteEntry(_ entry: ClipboardEntry) {
        guard let doc = try? JSON(encoding: entry.doc) else { return }
        let target = edit.current?.key
        pasteMode = .paste
        Task {
            await readPasteGroups()
            pasteInto(pasteGroups, doc: doc, from: entry.source, into: target)
        }
    }

    private func readPasteGroups() async {
        if case .array(let stored)? = try? await client?.settingsGet()["paste_groups"] {
            pasteGroups = stored.compactMap { $0.string.flatMap(RawflowProtocol.Group.init(rawValue:)) }
        }
    }

    /// The picker's Paste: the choice is kept (`paste_groups`) and the chosen copy goes to the photos.
    /// In Edit, Paste goes to the open photo and Apply sends the open photo's own document to the selection (Tauri
    /// `session.ts` `paste`, `Edit.tsx` `runBatch`); in Library the copy goes to the selection.
    /// `source` is the photo `selectedDoc` was copied from; `target` the photo that was open when Edit's paste was asked.
    func pasteInto(
        _ groups: [RawflowProtocol.Group], doc selectedDoc: JSON? = nil, from source: String? = nil, into target: ItemKey? = nil
    ) {
        pasting = false
        pasteGroups = groups
        let (mode, inEdit) = (pasteMode, target != nil || view == .edit)
        // Read now: another photo may be open once what waits is saved.
        let (open, hash, chosen, picked, step) = (target ?? edit.current?.key, edit.hash, editTargets, targets.map(\.key), applying)
        runBatch("Pasting edits…", lead: "Pasted to") { client in
            do {
                try await client.settingsSet(
                    SettingsSetReq(key: "paste_groups", value: .array(groups.map { .string($0.rawValue) })))
            } catch ServeError.ipc(let err) {
                self.say(.error, err.message)
            }
            await self.edit.flush()
            let (doc, from, keys): (JSON?, String?, [ItemKey])
            if inEdit, mode == .apply {
                (from, keys) = (hash, chosen)
                doc =
                    if let step { step } else if let hash, hash != self.edit.hash {
                        try await client.libraryState(HashReq(hash: hash)).document.doc
                    } else {
                        self.edit.doc
                    }
            } else {
                await self.copying?.value
                (doc, from) =
                    if let selectedDoc { (selectedDoc, source) } else if let copied = self.copied {
                        (copied, self.copiedFrom)
                    } else {
                        (self.clipboard.first.flatMap { try? JSON(encoding: $0.doc) }, self.clipboard.first?.source)
                    }
                keys = inEdit ? open.map { [$0] } ?? [] : picked
            }
            guard let doc else {
                self.say(.info, Self.nothingCopied)
                return nil
            }
            return try await client.workflowPasteBatch(PasteBatchReq(docJson: doc.text(), groups: groups, source: from, targets: keys))
        }
    }

    /// The photos Paste and Auto go to in Edit: the filmstrip's selection and the open photo.
    var editTargets: [ItemKey] {
        var keys = items.map(\.key).filter { selection.contains($0) }
        if let open = edit.current?.key, !keys.contains(open) { keys.append(open) }
        return keys
    }

    /// Auto on these photos: each is measured on its own (S15 §4).
    func autoFix(_ keys: [ItemKey]) {
        runBatch("Correcting the photos…", lead: "Auto done on") {
            self.batchKeys = Set(keys)
            return try await $0.editAutoBatch(EditAutoBatchReq(scope: .all, targets: keys))
        }
    }

    /// The values set by hand in these photos that Auto would replace, for its badge; nil when it could not be asked.
    func autoReplaces(_ keys: [ItemKey]) async -> AutoReplaces? {
        let hashes = keys.compactMap(\.hash)
        guard let client, !hashes.isEmpty else { return nil }
        return try? await client.editAutoReplaces(EditAutoReplacesReq(hashes: hashes, scope: .all))
    }

    /// "Suggest looks" in Edit.
    func autoEdit() {
        let keys = editTargets
        runBatch("Setting the auto look…", lead: "Auto applied to") {
            self.batchKeys = Set(keys)
            return try await $0.workflowAutoBatch(AutoBatchReq(targets: keys))
        }
    }

    /// One batch job on the selection: awaited to its report (the note under the photos: Edit's own `editBatch`
    /// when Edit is open, else Library's `batch`), cancellable by its job id (`cancel`). `doing` names it while it
    /// runs. A pending commit in Edit goes first, and only one batch runs at a time. `start` returns nil when there is nothing to run.
    private func runBatch(_ doing: String, lead: String, _ start: @escaping (ServeClient) async throws -> JobId?) {
        guard let client, !batchRunning else { return }
        batchRunning = true
        batchDoing = doing
        let inEdit = view == .edit
        func show(_ note: BatchNote?) { if inEdit { editBatch = note } else { batch = note } }
        show(BatchNote(text: doing, report: nil))
        func run() async {
            await quick.settle()
            await edit.flush()
            do {
                guard let job = try await start(client) else { return show(nil) }
                switch try await client.waitJob(job) {
                case .pasteBatch(let r)?, .applyPresetBatch(let r)?, .autoBatch(let r)?:
                    let text =
                        r.cancelled
                        ? "Cancelled. No photo was changed."
                        : "\(lead) \(Self.photos(r.changed.count + r.unchanged.count))."
                            + (r.skipped.isEmpty ? "" : " \(r.skipped.count) skipped")
                    let note = BatchNote(text: text, report: r, kind: r.cancelled ? .info : r.skipped.isEmpty ? .success : .warning)
                    show(note)
                    // In Edit a batch with nothing skipped is said as a toast like every other result, with its Undo;
                    // `BatchLine` keeps only what needs "Show details".
                    if inEdit, r.skipped.isEmpty {
                        let undo = r.changed.isEmpty ? nil : KitAction("Undo") { self.undoBatch(inEdit: true) }
                        say(note.kind, text, action: undo)
                    }
                default:
                    show(nil)
                }
            } catch {
                show(BatchNote(text: Self.errorText(error), report: nil, kind: .error))
            }
        }
        Task {
            await run()
            if !batchKeys.isEmpty {
                await edit.rereadPhoto()  // before its controls come back, or the next change would go over Auto's
                batchKeys = []
            }
            batchRunning = false
        }
    }

    /// Undo of the last batch, once: Library's, or Edit's own with `inEdit`.
    func undoBatch(inEdit: Bool = false) {
        guard let client, let note = inEdit ? editBatch : batch, let report = note.report, !note.undone else { return }
        func show(_ note: BatchNote) { if inEdit { editBatch = note } else { batch = note } }
        show(BatchNote(text: "Undoing…", report: report, undone: true))
        Task {
            do {
                _ = try await client.libraryUndoBatch(UndoBatchReq(done: report.changed))
                show(BatchNote(text: "Undone.", report: nil, kind: .success, undone: true))
                if inEdit { say(.success, "Undone.") }
            } catch {
                show(note)  // Undo is there again
                self.report(error)
            }
        }
    }

    // MARK: Trips (Tauri `TripActions.tsx`)

    func renameTrip(_ from: String, to: String) async -> String? {
        guard let client else { return nil }
        do {
            _ = try await client.libraryTripRename(TripRenameReq(from: from, to: to))
            await loadItems()
            await loadTrips()
            return nil
        } catch {
            return Self.errorText(error)
        }
    }

    func mergePlan(_ from: String, into: String) async -> Result<MergePlan, IPCError> {
        guard let client else { return .failure(IPCError(code: .eInternal, detail: nil, message: "")) }
        do {
            return .success(try await client.libraryTripMergePlan(TripMergeReq(from: from, into: into)))
        } catch ServeError.ipc(let err) {
            return .failure(err)
        } catch {
            return .failure(IPCError(code: .eInternal, detail: nil, message: Self.errorText(error)))
        }
    }

    func merge(_ from: String, into: String) async -> String? {
        guard let client else { return nil }
        do {
            if case .tripMerge(let r)? = try await client.waitJob(
                try await client.libraryTripMergeApply(TripMergeReq(from: from, into: into)))
            {
                var text = "Merged \(r.from) into \(r.into): \(r.moved) files moved"
                if !r.leftBehind.isEmpty { text += "; \(r.leftBehind.count) left behind" }
                say(r.leftBehind.isEmpty ? .success : .warning, text)
            }
            await loadItems()
            await loadTrips()
            return nil
        } catch {
            return Self.errorText(error)
        }
    }

    // MARK: Info card and the welcome screen

    /// The focused photo's metadata and look ("preset, 80 %" or "own edits"); both quiet on failure.
    func info(_ item: Item) async -> (meta: Meta?, look: String?) {
        guard let client else { return (nil, nil) }
        let meta = try? await client.libraryMetadata(MetadataReq(path: item.path ?? ""))
        var look: String?
        if item.edited, let hash = item.key.hash,
            case .current(let d)? = try? await client.libraryState(HashReq(hash: hash)).document
        {
            look = d.preset.map { p in d.strength.map { "\(p), \(Int(($0 * 100).rounded())) %" } ?? p } ?? "own edits"
        }
        return (meta, look)
    }

    func setLearningMode(_ on: Bool) async -> String? {
        guard let client else { return nil }
        let before = learningMode
        learningMode = on
        do {
            try await client.settingsSet(SettingsSetReq(key: "learning_mode", value: .bool(on)))
            return nil
        } catch {
            learningMode = before
            return Self.errorText(error)
        }
    }
}
