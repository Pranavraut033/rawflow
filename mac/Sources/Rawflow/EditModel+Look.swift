// SPDX-License-Identifier: GPL-3.0-or-later
// The Look tab: preset shelves, card thumbs, hover, applying a preset, and the Auto buttons.
import RawflowKit
import enum RawflowProtocol.JSON
import struct RawflowProtocol.ApplyPresetReq
import struct RawflowProtocol.AutoDoc
import struct RawflowProtocol.CommitReq
import struct RawflowProtocol.EditDoc
import struct RawflowProtocol.HashReq
import struct RawflowProtocol.PresetEntry
import struct RawflowProtocol.PreviewHoverReq
import struct RawflowProtocol.PreviewLookThumbsReq
import struct RawflowProtocol.RestoreReq
import struct RawflowProtocol.ShelfQueryReq

extension EditModel {
    var autoBusy: Bool { autoHash != nil && autoHash == hash }

    /// Auto picks a look for this photo and says why (key A, the Auto card); one commit with origin auto.
    func auto() {
        guard let client, let hash, disabled == nil, autoHash != hash else { return }
        autoHash = hash
        autosRunning += 1
        Task {
            defer {
                autosRunning -= 1
                if autoHash == hash { autoHash = nil }
            }
            await flush()
            do {
                // Auto builds on the stored edit. When the photo was changed or left meanwhile (a crop, say), that is saved
                // and Auto looks again, so neither overwrites the other.
                var a: AutoDoc
                var next: JSON
                while true {
                    guard await allSaved(of: hash) else { return }
                    let asked = edit(of: hash)
                    a = try await client.workflowAuto(HashReq(hash: hash))
                    next = try JSON(encoding: a.doc)
                    if asked == edit(of: hash) {
                        let req = CommitReq(docJson: next.text(), hash: hash, origin: .auto, reason: a.reason)
                        try await inTurn { _ = try await client.libraryCommit(req) }
                        if asked == edit(of: hash) { break }
                    }
                    await settle()
                }
                guard hash == self.hash else { return }
                adopt(next)
                syncCurve()
                docStamp += 1
                docVersion += 1
                epoch.bump()
                uncommitted = false
                autoReason = a.reason
                refreshFine()
                app.say(.success, a.reason)
                invalidate()
                await loadHistory()
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    /// The photo's edit as it is to be saved; nil once the photo was left.
    private func edit(of hash: String) -> JSON? { hash == self.hash ? savedDoc : nil }

    /// Saves what was changed on the photo, once no slider is held. False when it could not be saved: the banner says so.
    private func allSaved(of hash: String) async -> Bool {
        while hash == self.hash, schedule.editing {
            await settle()
            if schedule.editing { try? await Task.sleep(for: .milliseconds(5)) }  // a slider is held
        }
        if hash == self.hash, uncommitted { await commit() }
        return hash != self.hash || !uncommitted
    }

    /// Auto light (the Light section's Auto row): sets the Light sliders in one commit with origin auto.
    func autoLight() {
        autoEdit(.light, said: "Auto light applied") { try await $0.editAutoLight(HashReq(hash: $1)) }
    }

    /// Auto noise (the Detail section header's Auto button): sets the noise reduction sliders with origin auto.
    func autoNoise() {
        autoEdit(.noise, said: "Auto noise applied") { try await $0.editAutoNoise(HashReq(hash: $1)) }
    }

    private func autoEdit(
        _ which: AutoEdit, said: String,
        step: @escaping (ServeClient, String) async throws -> EditDoc
    ) {
        guard let client, let hash, disabled == nil, autoEditing == nil else { return }
        autoEditing = which
        autosRunning += 1
        Task {
            defer {
                autosRunning -= 1
                autoEditing = nil
            }
            await flush()
            do {
                // The core sets the sliders on the stored edit and saves it. What was changed meanwhile (a crop, say) is
                // saved over that, and Auto then sets them again on top, so neither is lost.
                var next = JSON.null
                while true {
                    guard await allSaved(of: hash) else { return }
                    let asked = edit(of: hash)
                    try await inTurn { next = try JSON(encoding: try await step(client, hash)) }
                    if asked == edit(of: hash) { break }
                    await settle()
                }
                guard hash == self.hash else { return }
                adopt(next)
                syncCurve()
                docStamp += 1
                docVersion += 1
                epoch.bump()
                uncommitted = false
                refreshFine()
                announce(said)
                invalidate()
                await loadHistory()
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    // MARK: Look panel (Tauri `LookPanel.tsx`): the shelves, search and which presets are shown are the core's.

    /// No picture of this preset is coming: it could not be drawn, or the photo could not be opened.
    func lookThumbFailed(_ id: String) -> Bool {
        lookThumbs[id] == nil && (openFailure != nil || lookThumbsFailed.contains(id))
    }

    /// The shown presets for the current shelf and search; also after a photo state, a favourite or hidden change.
    func requeryPresets() {
        guard let client else { return }
        shelvesFailed = false
        let req = ShelfQueryReq(docPreset: DocPath.get(doc, "preset")?.string, query: query, shelf: shelf)
        Task {
            do {
                let found = try await client.presetShelfQuery(req)
                guard req.query == query, req.shelf == shelf else { return }  // a newer query is on its way
                shelves = found
                shelvesFailed = false
                pumpThumbs()
            } catch {
                if req.query == query, req.shelf == shelf { shelvesFailed = true }
                failed(error)
            }
        }
    }

    /// The core ignores preset and strength in the thumbs document, so they are not part of the key either.
    private var thumbKey: String { DocPath.set(DocPath.set(doc, "preset", nil), "strength", nil).text() }

    /// Asks for the next batch of card thumbs when `LookThumbs` allows; while it settles, looks again afterwards.
    func pumpThumbs() {
        guard let client, let session, let shown = shelves?.shown else { return }
        let key = thumbKey
        let ids = shown.filter { $0.state == .ok }.map(\.id)
        let batch = thumbPlan.next(key: key, ids: ids, now: now())
        guard !batch.isEmpty else {
            let wait = thumbPlan.remaining(at: now())
            guard wait > 0 else { return }
            thumbTimer?.cancel()
            thumbTimer = Task {
                try? await Task.sleep(for: .seconds(wait + 0.02))
                if !Task.isCancelled { pumpThumbs() }
            }
            return
        }
        lookThumbsFailed.subtract(batch)
        let text = doc.text()
        Task {
            do {
                let result = try await client.previewLookThumbs { id in
                    PreviewLookThumbsReq(docJson: text, longEdge: 160, presetIds: batch, requestId: id, session: session)
                }
                // One admit for the reply, on its first frame: the frames of a reply share a request id.
                if self.session == session, let copied = result.frames, let first = copied.frames.first,
                    lookLanes.admit(session: first.session, kind: first.kind, requestId: first.requestId)
                {
                    for (id, f) in zip(batch, copied.frames) {
                        if let image = Self.image(copied, f) { lookThumbs[id] = image }
                    }
                }
            } catch {
                failed(error)
            }
            guard self.session == session else { return }  // a new session started its own plan
            thumbPlan.done(batch, key: key)
            // `LookThumbs` asks again only for another document: until then a card without a picture has failed.
            if key == thumbKey { lookThumbsFailed.formUnion(batch.filter { lookThumbs[$0] == nil }) }
            pumpThumbs()
        }
    }

    /// The pointer is on a card or a History step (or left it): that edit on the whole photo, over the main frame.
    func hover(_ what: Hover?) {
        // A click has just gone to a step, or the photo shows it already: there is nothing to preview.
        if case .step(let seq) = what, wholeEdits > 0 || history?.contains(where: { $0.isCurrent && $0.seq == seq }) == true {
            return
        }
        hovering = what
        guard let what else {
            hoverFrame = nil
            return
        }
        guard let client, let session, let hash, disabled == nil, !cropping, !picking, !toolOpen else { return }
        let shown = doc
        let view = wire(shownPos)  // the main frame's view, so the hover lines up with it when zoomed
        Task {
            do {
                let (text, preset): (String, String?)
                switch what {
                case .look(let id): (text, preset) = (shown.text(), id)
                case .step(let seq):
                    let step = try await client.libraryHistoryDoc(RestoreReq(hash: hash, seq: seq))
                    guard hovering == what, self.session == session else { return }
                    (text, preset) = (try JSON(encoding: step).text(), nil)
                }
                let result = try await client.previewHover { rid in
                    PreviewHoverReq(docJson: text, presetId: preset, requestId: rid, session: session, view: view)
                }
                guard hovering == what, self.session == session, wire(shownPos) == view, let copied = result.frames,
                    let f = copied.frames.first,
                    hoverLanes.admit(session: f.session, kind: f.kind, requestId: f.requestId),
                    let image = Self.image(copied, f)
                else { return }
                hoverFrame = image
            } catch {
                failed(error)
            }
        }
    }

    /// A card was clicked: the preset is applied (one commit in the core), the pending edit going first.
    func applyPreset(_ entry: PresetEntry) {
        guard let client, let hash, disabled == nil, entry.state == .ok else { return }
        hovering = nil
        hoverFrame = nil
        wholeEdits += 1
        Task {
            defer { wholeEdits -= 1 }
            await flush()
            do {
                let state = try await client.libraryApplyPreset(ApplyPresetReq(hash: hash, presetId: entry.id))
                guard hash == self.hash else { return }
                take(state)  // also asks the shelves again: the active card moves
                docVersion += 1
                uncommitted = false
                invalidate()
                await loadHistory()
                announce("\(entry.name) applied")
                succeeded()
            } catch {
                failed(error)
            }
        }
    }
}
