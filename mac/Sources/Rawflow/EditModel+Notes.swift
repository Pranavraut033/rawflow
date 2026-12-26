// SPDX-License-Identifier: GPL-3.0-or-later
// Photo notes and focus peek.
import RawflowKit
import struct RawflowProtocol.Note
import struct RawflowProtocol.PhotoCheckReq
import struct RawflowProtocol.PhotoNotes
import struct RawflowProtocol.PhotoNotesReq
import struct RawflowProtocol.PreviewHistogramReq

extension EditModel {
    // MARK: Photo notes: what is a note, its words and its control are the core's (`photo_notes`, `photo_check`).

    var checkingFocus: Bool { checking != nil && checking == hash }

    /// The notes, warnings first.
    var notesShown: [Note] {
        let all = (notes?.exposure ?? []) + (notes?.focus ?? [])
        return all.filter { $0.severity == .warn } + all.filter { $0.severity != .warn }
    }

    /// The control a note's "Go to" opens, by its label; nil when it has none.
    func noteLabel(_ note: Note) -> String? { note.control.flatMap(controlLabel) }

    /// Reads the notes 400 ms after the last change, so a drag asks once.
    func notesSoon() {
        notesTimer?.cancel()
        notesTimer = Task {
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { await loadNotes() }
        }
    }

    private func loadNotes() async {
        guard let client, let asked = hash, let session, stored == .ok else { return }
        let text = doc
        do {
            let got = try await client.photoNotes(PhotoNotesReq(docJson: text.text(), hash: asked, session: session))
            guard asked == hash else { return }  // the latest photo wins
            notes = got
            notesFailed = false
            if got.focus == nil, tried != asked {  // one check per opening, whatever it finds
                tried = asked
                await checkFocus(asked)
            }
        } catch {
            if asked == hash { notesFailed = true }
            failed(error)
        }
    }

    /// The focus check job, awaited; its notes join the exposure ones of the photo if that is still the open one.
    private func checkFocus(_ asked: String) async {
        guard let client, checking != asked else { return }
        checking = asked
        defer { if checking == asked { checking = nil } }
        do {
            let done = try await client.waitJob(try await client.photoCheck(PhotoCheckReq(hash: asked)))
            if asked == hash, case .photoCheck(let found)? = done, let found, let now = notes {
                notes = PhotoNotes(exposure: now.exposure, focus: found)
            }
        } catch {
            failed(error)
        }
    }

    /// The panel's own label of a control, for "Go to …"; nil when the panel has no such control.
    func controlLabel(_ id: String) -> String? {
        panel?.sections.lazy.flatMap(\.controls).first { $0.id == id }?.label
    }

    /// Opens the control: a geometry one is in the crop tool, every other in the Fine-tune tab.
    func goTo(_ id: String) {
        if DocPath.isGeometry(id) {
            if !cropping { toggleCropping() }
            return
        }
        panelTab = .fineTune
        reveal = id
    }

    // MARK: Focus peek: debounced sharpness grid overlay (`previewFocusMap`).

    func toggleFocusPeek() {
        pokeActionBar()
        focusPeek.toggle()
        if focusPeek {
            focusMapSoon(immediate: true)
        } else {
            focusTimer?.cancel()
            focusTimer = nil
            focusMap = nil
        }
    }

    /// Fetches `previewFocusMap` 300 ms after the last photo or edit change (or immediately when toggled on).
    func focusMapSoon(immediate: Bool = false) {
        focusTimer?.cancel()
        guard focusPeek else { return }
        focusTimer = Task {
            if !immediate { try? await Task.sleep(for: .milliseconds(300)) }
            guard !Task.isCancelled else { return }
            await fetchFocusMap()
        }
    }

    private func fetchFocusMap() async {
        guard focusPeek, let client, let session, let asked = hash else { return }
        let text = doc.text()
        do {
            let map = try await client.previewFocusMap(PreviewHistogramReq(docJson: text, session: session))
            guard focusPeek, self.hash == asked, self.session == session else { return }
            focusMap = map
        } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
        } catch {
            failed(error)
        }
    }
}
