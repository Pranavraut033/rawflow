// SPDX-License-Identifier: GPL-3.0-or-later
// Named versions of a photo.
import RawflowKit
import struct RawflowProtocol.HashReq
import struct RawflowProtocol.PhotoState
import struct RawflowProtocol.PhotoVersion
import struct RawflowProtocol.PhotoVersions
import struct RawflowProtocol.VersionAddReq
import struct RawflowProtocol.VersionRenameReq
import struct RawflowProtocol.VersionReq
import struct RawflowProtocol.VersionsReply

extension EditModel {
    // MARK: Versions (S05 item 18): up to five named edits of the photo; every rule is the core's `library_version_*`.

    var openVersion: PhotoVersion? { versions.flatMap { v in v.versions.first { $0.slot == v.photoVersionsOpen } } }

    /// The strip shows but takes nothing: Retouch, Masks or the picker is on, a batch runs, or the photo cannot be edited. Crop
    /// closes and keeps its crop in the version being left.
    var versionsOff: Bool {
        versions == nil || controlsOff || toolOpen || picking || app.batchRunning
    }

    func readVersions() async -> PhotoVersions? {
        guard let client, let hash else { return nil }
        do { return try await client.libraryVersions(HashReq(hash: hash)) } catch {
            failed(error)
            return nil
        }
    }

    /// The photo read again. Undo and redo open the version their step belongs to: a tool still open then holds the
    /// other version's frame or spots, so it closes without writing them. A list that could not be read says nothing of it.
    func take(_ state: PhotoState, _ list: PhotoVersions?) {
        if let list {
            if let open = versions?.photoVersionsOpen, open != list.photoVersionsOpen { resetTools() }
            versions = list
        }
        take(state)
    }

    /// Opens a version; what was changed on the one open until now is saved to it first.
    func openVersion(_ slot: Int) {
        endRename(save: true)
        guard versionSteps > 0 || slot != versions?.photoVersionsOpen else { return }
        versionStep { try await $0.libraryVersionSwitch(VersionReq(hash: $1, slot: slot)) } then: { [self] _ in
            if let name = openVersion?.name { announce("\(name) opened") }
        }
    }

    /// "+": a copy of the open edit, opened, with its name ready to be typed over.
    func addVersion() {
        guard versionSteps == 0 else { return }  // a second click before the answer
        endRename(save: true)
        versionStep { try await $0.libraryVersionAdd(VersionAddReq(hash: $1, name: nil)) } then: { [self] _ in
            if let openVersion { beginRename(openVersion) }
        }
    }

    func duplicateVersion(_ slot: Int) {
        guard versionSteps == 0 else { return }
        versionStep { try await $0.libraryVersionDuplicate(VersionReq(hash: $1, slot: slot)) } then: { [self] _ in
            if let name = openVersion?.name { announce("\(name) opened") }
        }
    }

    /// The open version takes the edit of `slot`, as one step.
    func copyVersion(from slot: Int) {
        versionStep { try await $0.libraryVersionCopyFrom(VersionReq(hash: $1, slot: slot)) } then: { [self] reply in
            app.say(
                reply.state == nil ? .info : .success,
                reply.state == nil ? "The two versions already have the same edits." : "Edits copied to this version.")
        }
    }

    func deleteVersion(_ slot: Int) {
        versionStep { try await $0.libraryVersionDelete(VersionReq(hash: $1, slot: slot)) } then: { [self] _ in
            announce("Version deleted")
        }
    }

    func beginRename(_ version: PhotoVersion) {
        endRename(save: true)
        versionDraft = version.name
        renamingVersion = version.slot
    }

    /// Closes the name field. A name the core refuses is said in a toast and the old one stays.
    func endRename(save: Bool) {
        guard let slot = renamingVersion else { return }
        renamingVersion = nil
        let name = versionDraft
        guard save, name != versions?.versions.first(where: { $0.slot == slot })?.name else { return }
        versionStep(edit: false) { try await $0.libraryVersionRename(VersionRenameReq(hash: $1, name: name, slot: slot)) }
    }

    private static let versionKept = "Your last change could not be saved, so this version stays open. Try again."

    /// One version command at a time, in the order asked. With `edit` it may change the document: `library_commit` writes
    /// into whichever version is open, so nothing of the old one may still be on its way when the command goes.
    private func versionStep(
        edit: Bool = true, _ step: @escaping (ServeClient, String) async throws -> VersionsReply,
        then: @escaping (VersionsReply) -> Void = { _ in }
    ) {
        guard let client, let hash else { return }
        if edit {
            guard !versionsOff, stored == .ok, !opening, !autoBusy, autoEditing == nil, wholeEdits == 0, !schedule.inGesture
            else { return }
            if cropping { return keepCrop { self.versionStep(step, then: then) } }
            versionSteps += 1
            hover(nil)
        }
        let (visit, before) = (openings, versionTask)
        versionTask = Task {
            defer { if edit { versionSteps -= 1 } }
            await before?.value
            if edit {
                await app.copying?.value  // it reads the version being left
                let masks = await masksEnded()
                guard visit == openings else { return }
                guard masks else { return app.say(.error, Self.versionKept) }
                resetTools()
                while visit == openings, schedule.saving {
                    await flush()
                    // A commit that another command sent.
                    if schedule.saving { try? await Task.sleep(for: .milliseconds(5)) }
                }
                if uncommitted, visit == openings { await commit() }
                guard visit == openings else { return }
                guard !uncommitted else {
                    return app.say(.error, Self.versionKept)
                }
                docVersion += 1  // an answer still on its way (a turn, a flip) is of the version being left
            }
            do {
                let reply = try await step(client, hash)
                guard visit == openings else { return }
                versions = reply.list
                if let state = reply.state {
                    take(state)
                    docVersion += 1
                    epoch.bump()
                    invalidate()
                }
                if edit { Task { await loadHistory() } }  // also after deleting a closed version: its steps are gone
                then(reply)
                succeeded()
            } catch {
                if case ServeError.ipc(let err) = error, err.code == .eLibraryBusy { busySeen = true }
                app.say(.error, AppModel.errorText(error))
            }
        }
    }
}
