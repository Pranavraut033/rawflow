// SPDX-License-Identifier: GPL-3.0-or-later
// Undo, redo, reset, restore, the history list and copying edits.
import Foundation
import RawflowKit
import enum RawflowProtocol.JSON
import struct RawflowProtocol.ClipboardAddReq
import struct RawflowProtocol.HashReq
import struct RawflowProtocol.HistoryNameReq
import struct RawflowProtocol.HistoryRow
import struct RawflowProtocol.RestoreReq

extension EditModel {
    // In the crop tool all three act inside it (`undoCrop`): the photo's history has the whole session as one step.
    func undo() {
        if cropping { return undoCrop() }
        history(step: { try await $0.libraryUndo(HashReq(hash: $1)) }, said: "Undone")
    }
    func redo() {
        if cropping { return redoCrop() }
        history(step: { try await $0.libraryRedo(HashReq(hash: $1)) }, said: "Redone")
    }
    /// Reset is also the way out of an edit that cannot be read; one from a newer version is never written over.
    var canReset: Bool { hash != nil && stored != .newer && stored != .unread }
    /// Back to the original photo; one history step, so Undo brings the edit back.
    func resetAll() {
        if cropping { return resetGeometryTool() }
        history(step: { try await $0.libraryReset(HashReq(hash: $1)) }, said: "Reset to the original.", toast: true)
    }
    /// To a step of the History list, as that many undos or redos would.
    func go(to seq: Int) {
        endNaming(save: true)
        guard disabled == nil else { return }
        history(step: { try await $0.libraryHistoryGo(RestoreReq(hash: $1, seq: seq)) }, said: "Step opened")
    }

    /// `toast` shows what was done as well; the toast reads itself out.
    private func history(
        step: @escaping (ServeClient, String) async throws -> Bool, said: String, toast: Bool = false
    ) {
        guard let client, let hash, versionSteps == 0 else { return }
        wholeEdits += 1
        Task {
            defer { wholeEdits -= 1 }
            await flush()  // a change still waiting to be saved is part of what is undone or reset
            do {
                if try await step(client, hash) {
                    let state = try await client.libraryState(HashReq(hash: hash))
                    let list = await readVersions()
                    guard self.hash == hash else { return }  // another photo came meanwhile
                    take(state, list)
                    docVersion += 1
                    epoch.bump()
                    uncommitted = false
                    if toast { app.say(.success, said) } else { announce(said) }
                    invalidate()
                    await loadHistory()
                }
                succeeded()
            } catch {
                failed(error)
                // An edit saved just before took the steps after it away.
                if case ServeError.ipc(let err) = error, err.code == .eHistoryUnknown { await loadHistory() }
            }
        }
    }

    /// Copy edits (⌘C): this photo's stored document, after what waits in a control is committed, goes to the app
    /// and local clipboard history for Paste here and in Library. With `step`, that History step's document.
    func copyEdits(step: Int? = nil) {
        guard let client, let hash else { return }
        let photoName = current?.name
        // Paste waits for this task (`app.copying`), so it never reads the copy before it is made.
        app.copying = Task {
            await flush()
            do {
                let stored =
                    if let step {
                        try JSON(encoding: try await client.libraryHistoryDoc(RestoreReq(hash: hash, seq: step))) as JSON?
                    } else {
                        try await client.libraryState(HashReq(hash: hash)).document.doc
                    }
                if let stored {
                    (app.copied, app.copiedFrom) = (stored, hash)
                    app.clipboardThumbs[hash] = nil  // the photo may have been edited since its last copy
                    if let updated = try? await client.clipboardAdd(
                        ClipboardAddReq(docJson: stored.text(), label: nil, photoName: photoName, sourceHash: hash))
                    {
                        app.clipboard = updated
                    }
                    app.say(.success, "Edits copied.")
                } else {
                    app.say(.error, "This photo's edit cannot be copied.")
                }
            } catch {
                app.say(.error, "This photo's edit cannot be copied.")
            }
        }
    }

    /// "Apply to the selected photos": a History step through the picker, as "Apply this edit…".
    func applyStep(_ seq: Int) {
        guard let client, let hash, disabled == nil else { return }
        Task {
            do {
                let step = try JSON(encoding: try await client.libraryHistoryDoc(RestoreReq(hash: hash, seq: seq)))
                guard hash == self.hash else { return }  // the selection is another one by now
                app.applyPicker(step)
            } catch {
                app.say(.error, AppModel.errorText(error))
            }
        }
    }

    // MARK: The History list

    /// Read again after each edit, undo, redo, step and name. Only the newest ask counts.
    func loadHistory() async {
        guard let client, let hash else { return }
        historyAsks += 1
        let ask = historyAsks
        do {
            let rows = try await client.libraryHistoryRows(HashReq(hash: hash))
            guard hash == self.hash, ask == historyAsks else { return }
            (history, historyError) = (rows, nil)
        } catch {
            guard hash == self.hash, ask == historyAsks else { return }
            historyError = AppModel.errorText(error)
            if case ServeError.ipc(let err) = error, err.code == .eLibraryBusy { busySeen = true }
        }
    }

    /// The rows under "Named". One named just now joins them once its field closes, so nothing moves under the pointer.
    var namedSteps: [HistoryRow] {
        (history ?? []).filter { $0.name != nil && !(naming?.fresh == true && naming?.seq == $0.seq) }
    }

    /// Opens a step's name for typing. A step without one first gets its own title as its name.
    func beginNaming(_ seq: Int, name: String?, title: String, in section: String) {
        if naming?.seq == seq, naming?.section == section { return }  // it is open, with what was typed
        endNaming(save: true)
        if let name {
            naming = StepNaming(seq: seq, section: section, first: name, text: name, fresh: false)
            return
        }
        let (visit, first) = (openings, String(title.prefix(80)))  // the core's limit; a title can hold a file name
        setName(seq, first) { [self] in
            guard visit == openings, panelTab == .history, naming == nil else { return }
            naming = StepNaming(seq: seq, section: section, first: first, text: first, fresh: true)
        }
    }

    /// Closes the name field. Without `save`, or with nothing typed, the name before it stays.
    func endNaming(save: Bool) {
        guard let done = naming else { return }
        naming = nil
        let text = done.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard save, !text.isEmpty, text != done.first else { return }
        let visit = openings
        setName(done.seq, text) { [self] in
            announce("Name saved")
        } refused: { [self] in
            if visit == openings, panelTab == .history, naming == nil { naming = done }  // what was typed is not lost
        }
    }

    /// Takes a step's name away; the step stays.
    func removeName(_ seq: Int, _ name: String) {
        if naming?.seq == seq { naming = nil }
        guard let hash else { return }
        setName(seq, nil) { [self] in
            app.say(.success, "Name removed: \(name)", action: KitAction("Undo") { self.setName(seq, name, of: hash) })
        }
    }

    /// One name at a time, in the order asked.
    private func setName(
        _ seq: Int, _ name: String?, of photo: String? = nil, then: @escaping () -> Void = {},
        refused: @escaping () -> Void = {}
    ) {
        guard let client, let hash = photo ?? hash else { return }
        let before = namingTask
        namingTask = Task {
            await before?.value
            do {
                try await client.libraryHistoryName(HistoryNameReq(hash: hash, name: name, seq: seq))
                if hash == self.hash { await loadHistory() }
                then()
                succeeded()
            } catch {
                app.say(.error, AppModel.errorText(error))
                if case ServeError.ipc(let err) = error, err.code == .eHistoryUnknown {
                    if hash == self.hash { await loadHistory() }
                } else {
                    refused()
                }
            }
        }
    }
}

/// A History step's name while it is typed.
struct StepNaming {
    let seq: Int
    /// The part of the list the field is in.
    let section: String
    /// The name it has.
    let first: String
    var text: String
    /// It got its first name with the click that opened the field.
    let fresh: Bool
}
