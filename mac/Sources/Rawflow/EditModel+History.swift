// SPDX-License-Identifier: GPL-3.0-or-later
// Undo, redo, reset, restore, the history list and copying edits.
import RawflowKit
import struct RawflowProtocol.ClipboardAddReq
import struct RawflowProtocol.HashReq
import struct RawflowProtocol.HistoryEntry
import struct RawflowProtocol.OriginLabelReq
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
    func restore(_ seq: Int) {
        history(step: { try await $0.libraryRestore(RestoreReq(hash: $1, seq: seq)) }, said: "Restored")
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
            }
        }
    }

    /// Copy edits (⌘C): this photo's stored document, after what waits in a control is committed, goes to the app
    /// and local clipboard history for Paste here and in Library.
    func copyEdits() {
        guard let client, let hash else { return }
        let photoName = current?.name
        // Paste waits for this task (`app.copying`), so it never reads the copy before it is made.
        app.copying = Task {
            await flush()
            do {
                if let stored = try await client.libraryState(HashReq(hash: hash)).document.doc {
                    app.copied = stored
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

    func loadHistory() async {
        guard let client, let hash else { return }
        do {
            let entries = try await client.libraryHistory(HashReq(hash: hash))
            var rows: [(HistoryEntry, String)] = []
            for e in entries {
                guard hash == self.hash else { return }  // the next photo's opening may wait for this
                let req = OriginLabelReq(deviceName: nil, label: e.label, origin: e.origin, presetName: nil)
                rows.append((e, (try? await client.editOriginLabel(req)) ?? e.origin))
            }
            guard hash == self.hash else { return }
            history = rows.map { (entry: $0.0, label: $0.1) }
            historyError = nil
        } catch let ServeError.ipc(err) {
            historyError = err.message
            if err.code == .eLibraryBusy { busySeen = true }
        } catch {}
    }
}
