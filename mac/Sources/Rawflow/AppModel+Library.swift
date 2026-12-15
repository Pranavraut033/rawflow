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
    var undone = false
}

extension AppModel {
    static let libraryActions: Set<String> = [
        "file.add_folder", "photo.open", "select.all", "select.none", "photo.rate", "photo.pick", "photo.reject",
        "photo.unflag", "photo.prev", "photo.next", "select.extend",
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

    var reading: Bool { jobs.values.contains { $0.kind == .scan || $0.kind == .hashPending } }

    func setOptions(_ next: GridOptions) {
        options = next
        Task { await loadItems() }
    }

    func choose(folder id: Int?) {
        folder = id
        Task { await loadItems() }
    }

    // MARK: Folders

    /// ⌘O and "Add folder…": the native folder chooser, then the core adds, stores and scans the folder.
    func addFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Add"
        guard panel.runModal() == .OK, let url = panel.url, let client else { return }
        Task {
            do {
                let id = try await client.libraryAddFolder(AddFolderReq(path: url.path))
                try await client.localSet(LocalSetReq(key: "last_folder", value: .int(Int64(id))))
                choose(folder: id)
                scan(id)
            } catch ServeError.ipc(let err) {
                let refused: Set<ErrorCode> = [.eFolderMissing, .eFolderDenied, .eFolderNested, .eLibraryBusy]
                if refused.contains(err.code) {
                    folderError = err.message
                } else {
                    notice = Notice(text: err.message, alert: true)
                }
            } catch {}
        }
    }

    func scan(_ id: Int) {
        guard let client else { return }
        Task {
            do {
                // The Settings toggle (S10 Settings › Photos), read as stored.
                var paired = false
                if case .bool(let on)? = (try? await client.settingsGet())?["show_paired_jpegs"] { paired = on }
                try await client.waitJob(try await client.libraryScan(ScanReq(folder: id, showPairedJpegs: paired)))
            } catch ServeError.ipc(let err) where !err.silent {
                notice = Notice(text: err.message, alert: true)
            } catch {}
        }
    }

    /// Removes the folder from the library (never the files). The error, if any, is for the dialog to show.
    func removeFolder(_ id: Int) async -> String? {
        guard let client else { return nil }
        do {
            try await client.libraryRemoveFolder(id)
            if folder == id { folder = nil }
            await loadItems()
            return nil
        } catch ServeError.ipc(let err) {
            return err.message
        } catch {
            return String(describing: error)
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
            } catch {}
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

    func rate(_ n: Int) { each { try await $0.librarySetRating(SetRatingReq(hash: $1, rating: n)) } }
    func flag(_ f: Flag) { each { try await $0.librarySetFlag(SetFlagReq(flag: f, hash: $1)) } }

    /// One action on each target in turn; a pending photo is hashed first. ponytail: no per-photo queue or 200 ms
    /// spinner (Tauri `photoOp`); actions on one photo run in the order they were pressed only within one press.
    private func each(_ act: @escaping (ServeClient, String) async throws -> Void) {
        guard let client else { return }
        let targets = targets
        Task {
            var unreadable = 0
            for item in targets {
                do {
                    var hash = item.key.hash
                    if hash == nil, let path = item.path,
                        case .ensureHashed(let h)? = try await client.waitJob(
                            try await client.libraryEnsureHashed(EnsureHashedReq(path: path)))
                    {
                        hash = h
                    }
                    if let hash { try await act(client, hash) }
                } catch ServeError.ipc(let err) where err.code == .eFileUnreadable {
                    unreadable += 1
                } catch ServeError.ipc(let err) where !err.silent {
                    notice = Notice(text: err.message, alert: true)
                } catch {}
            }
            if unreadable > 0 { toast = "Could not read \(Self.photos(unreadable)); the changes were dropped." }
            await loadItems()
        }
    }

    // MARK: Batches on the selection (Tauri `SelectionPanel.tsx`)

    func applyPreset(_ id: String) {
        let keys = targets.map(\.key)
        runBatch { try await $0.workflowApplyPresetBatch(ApplyPresetBatchReq(presetId: id, targets: keys)) }
    }

    func autoLook() {
        let keys = targets.map(\.key)
        runBatch { try await $0.workflowAutoBatch(AutoBatchReq(targets: keys)) }
    }

    /// Paste needs edits copied in Edit; the native Edit view cannot copy yet, so this says so (Tauri's empty case).
    func paste() {
        toast = "Nothing copied yet. Copy edits in Edit first."
    }

    private func runBatch(_ start: @escaping (ServeClient) async throws -> JobId) {
        guard let client else { return }
        batch = BatchNote(text: "Working…", report: nil)
        Task {
            do {
                let result = try await client.waitJob(try await start(client))
                switch result {
                case .pasteBatch(let r)?, .applyPresetBatch(let r)?, .autoBatch(let r)?:
                    let text =
                        r.cancelled
                        ? "Cancelled. No photo was changed."
                        : "Applied to \(Self.photos(r.changed.count))."
                            + (r.skipped.isEmpty ? "" : " \(r.skipped.count) skipped")
                    batch = BatchNote(text: text, report: r)
                default:
                    batch = nil
                }
            } catch ServeError.ipc(let err) {
                batch = BatchNote(text: err.message, report: nil)
            } catch {
                batch = nil
            }
        }
    }

    func undoBatch() {
        guard let client, let report = batch?.report, batch?.undone == false else { return }
        batch?.undone = true
        Task {
            do {
                _ = try await client.libraryUndoBatch(UndoBatchReq(done: report.changed))
                batch = BatchNote(text: "Undone.", report: nil, undone: true)
            } catch ServeError.ipc(let err) {
                notice = Notice(text: err.message, alert: true)
            } catch {}
        }
    }

    // MARK: Trips (Tauri `TripActions.tsx`)

    func renameTrip(_ from: String, to: String) async -> String? {
        guard let client else { return nil }
        do {
            _ = try await client.libraryTripRename(TripRenameReq(from: from, to: to))
            await loadItems()
            trips = (try? await client.libraryTrips()) ?? trips
            return nil
        } catch ServeError.ipc(let err) {
            return err.message
        } catch {
            return String(describing: error)
        }
    }

    func mergePlan(_ from: String, into: String) async -> Result<MergePlan, IPCError> {
        guard let client else { return .failure(IPCError(code: .eInternal, detail: nil, message: "")) }
        do {
            return .success(try await client.libraryTripMergePlan(TripMergeReq(from: from, into: into)))
        } catch ServeError.ipc(let err) {
            return .failure(err)
        } catch {
            return .failure(IPCError(code: .eInternal, detail: nil, message: String(describing: error)))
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
                toast = text
            }
            await loadItems()
            trips = (try? await client.libraryTrips()) ?? trips
            return nil
        } catch ServeError.ipc(let err) {
            return err.message
        } catch {
            return String(describing: error)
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
        do {
            try await client.settingsSet(SettingsSetReq(key: "learning_mode", value: .bool(on)))
            learningMode = on
            return nil
        } catch ServeError.ipc(let err) {
            return err.message
        } catch {
            return String(describing: error)
        }
    }
}
