// SPDX-License-Identifier: GPL-3.0-or-later
// The Masks tool. Every change is one `LocalOp` the core applies (`edit_local`, S05 item 19); places on the photo are the
// core's `preview_local_*`. The asks go one after the other, so none is built on a document another one is changing.
import Foundation
import RawflowKit
import enum RawflowProtocol.JSON
import enum RawflowProtocol.LocalKind
import enum RawflowProtocol.LocalOp
import enum RawflowProtocol.MaskShape
import struct RawflowProtocol.Local
import struct RawflowProtocol.LocalMarks
import struct RawflowProtocol.LocalMask
import struct RawflowProtocol.LocalNewReq
import struct RawflowProtocol.LocalPointsReq
import struct RawflowProtocol.LocalReq
import struct RawflowProtocol.MaskPart
import struct RawflowProtocol.MaskRange
import struct RawflowProtocol.RetouchMarksReq
import typealias RawflowProtocol.SessionId

/// One change of the masks, on its way to the core.
struct MaskAsk {
    /// A drag's or a key's: a newer one of the same name takes the place of one that still waits, and the commit waits
    /// for the end of the gesture. Nil is a step of its own, saved at once.
    let name: String?
    /// Run when its turn comes, with the document as it is then.
    let make: @MainActor (_ client: ServeClient, _ session: SessionId, _ doc: String) async throws -> LocalOp?
}

/// A stroke drawn by hand, shown until the frame that has it.
struct LaidStroke {
    var path: [CGPoint]  // fractions of the shown photo
    let r: Double
    let erase: Bool
}

/// What the places of the handles depend on.
struct MaskMarksKey: Equatable {
    let session: SessionId
    let parts: [[MaskPart]]
    let geometry: JSON?
    let optics: JSON?
}

extension EditModel {
    var masks: [LocalMask] {
        let op = DocPath.op(doc, "local")
        if op != maskCache.op {
            let data = op.flatMap { try? JSONEncoder().encode($0) }
            maskCache = (op, data.flatMap { try? JSONDecoder().decode(Local.self, from: $0) }?.masks ?? [])
        }
        return maskCache.masks
    }

    /// The selected mask; nil too when an undo took it away.
    var maskAt: Int? { pickedMask.flatMap { masks.indices.contains($0) ? $0 : nil } }
    var mask: LocalMask? { maskAt.map { masks[$0] } }

    /// The mask the core tints.
    var shownMask: Int? { masking && showMask ? maskAt : nil }

    var maskMap: RetouchMap? { maskMarks.map { shownMap(w: $0.ow, h: $0.oh) } }

    /// The handles of the selected mask; none while painting.
    var maskGrips: [MaskLayout.Grip] {
        guard !brushing, !showBefore, let i = maskAt, let marks = maskMarks?.masks, marks.count == masks.count else {
            return []
        }
        return MaskLayout.grips(masks[i], marks[i])
    }

    /// What a row says when its mask is not in the picture.
    func maskNote(_ i: Int) -> String? {
        MaskLayout.note(
            masks[i], skipped: skippedMasks & (1 << UInt8(i)) != 0, nobody: nobodyFound, model: subjectModelAvailable)
    }

    /// The people model runs for the first time on this photo.
    func findingPeople(_ i: Int) -> Bool {
        !peopleLooked && subjectModelAvailable && shownMask == i && MaskLayout.findsPeople(masks[i])
    }

    /// The people download is missing and asked for, or a mask of this photo needs it.
    var peopleMissing: Bool {
        !subjectModelAvailable && (peopleWanted || masks.contains(where: MaskLayout.findsPeople))
    }

    // MARK: Opening and leaving, as Retouch

    func toggleMasking() {
        if masking { return confirmMasks() }
        guard disabled == nil else { return }
        if cropping { return keepCrop { self.toggleMasking() } }
        picking = false
        split = false
        confirmRetouch()
        if showBefore {
            showBefore = false
            invalidate()
        }
        hover(nil)
        masksEntry = DocPath.op(doc, "local")
        (maskMarks, maskMarksKey) = (nil, nil)
        (brushing, erasing, showMask, peopleWanted) = (false, false, false, false)
        pickedMask = masks.isEmpty ? nil : 0
        masking = true
        fetchMaskMarks()
        Task { await app.extras.load() }
    }

    /// Return or "Done", and what leaving the photo or opening another tool does.
    func confirmMasks() {
        guard masking else { return }
        if maskHeld { maskGesture(false) }
        (masking, brushing, showMask) = (false, false, false)
    }

    /// Esc or "Cancel": the masks as they were when the tool opened, as one more step; what else changed stays.
    func cancelMasks() {
        guard masking else { return }
        confirmMasks()
        dropMaskWork()
        guard DocPath.op(doc, "local") != masksEntry else { return }
        // Masks need version 3; the document may have gone back to 2 when it was read again without any.
        let base = masksEntry != nil && doc["v"]?.number ?? 0 < 3 ? DocPath.set(doc, "v", .int(3)) : doc
        replaced(DocPath.setOp(base, "local", masksEntry))
    }

    /// Asks on their way are for a document or photo that is gone.
    func dropMaskWork() {
        maskVisit += 1
        maskBusy = false  // its answer changes nothing any more, so nothing waits for it
        maskAsks = []
        laidStrokes = []
        maskReleased = false
        endMaskGesture()
    }

    // MARK: The list

    func selectMask(_ i: Int?) {
        pickedMask = i
        (brushing, erasing) = (false, false)
    }

    /// An Add button. A brush starts with its first stroke, and People without its download only asks for that: a mask
    /// that cannot be drawn would keep the photo from being exported.
    func addMask(_ kind: MaskLayout.Kind) {
        guard masking, disabled == nil, masks.count < MaskLayout.most else { return }
        let new: LocalKind
        switch kind {
        case .brush:
            selectMask(nil)
            brushing = true
            return
        case .people where !subjectModelAvailable:
            peopleWanted = true
            return
        case .lasso: return
        case .people: new = .people
        case .linear: new = .linear
        case .radial: new = .radial
        case .sky: new = .sky
        }
        (brushing, erasing, showMask) = (false, false, true)
        askMask { client, session, doc in
            .addMask(new: try await client.previewLocalNew(LocalNewReq(docJson: doc, session: session, shape: new)))
        }
    }

    func duplicateMask(_ i: Int) {
        (brushing, erasing) = (false, false)
        askMask { _, _, _ in .duplicateMask(mask: i) }
    }

    func resetMask(_ i: Int) { askMask { _, _, _ in .resetSliders(mask: i) } }
    func setMaskOff(_ i: Int, _ off: Bool) { askMask { _, _, _ in .setOff(mask: i, off: off) } }

    func clearMasks() {
        (brushing, erasing) = (false, false)
        askMask { _, _, _ in .clear }
    }

    func removeMask(_ i: Int? = nil) {
        guard let i = i ?? maskAt else { return }
        (brushing, erasing) = (false, false)
        askMask { _, _, _ in .removeMask(mask: i) }
    }

    func setMaskInvert(_ on: Bool) {
        guard let i = maskAt else { return }
        askMask { _, _, _ in .setInvert(invert: on, mask: i) }
    }

    // MARK: Sliders. The tint goes, or it would hide what they do.

    func setMask(_ slider: MaskLayout.Slider, _ value: Double) {
        guard let i = maskAt else { return }
        let v = Self.snap(value, lo: slider.range.lowerBound, hi: slider.range.upperBound, step: slider.step)
        guard v != slider.value(masks[i]) || !maskAsks.isEmpty || maskBusy else { return }
        showMask = false
        askMask("\(i) \(slider.id)") { _, _, _ in .setSlider(mask: i, slider: slider.id, value: v) }
    }

    func setMaskAmount(_ value: Double) {
        guard let i = maskAt else { return }
        showMask = false
        askMask("\(i) amount") { _, _, _ in .setAmount(amount: min(1, max(0, value)), mask: i) }
    }

    func setMaskBrightness(from: Double? = nil, to: Double? = nil) {
        guard let i = maskAt else { return }
        let old = masks[i].range
        let range = MaskRange(colour: old?.colour, luma: MaskLayout.luma(old?.luma, from: from, to: to))
        askMask("\(i) brightness") { _, _, _ in .setRange(mask: i, range: range) }
    }

    /// The soft edge of an ellipse.
    func setMaskFeather(_ part: Int, _ value: Double) {
        guard let i = maskAt, case .radial(let angle, _, let rx, let ry, let x, let y)? = maskShape(i, part) else { return }
        let shape = MaskShape.radial(angle: angle, feather: min(1, max(0, value)), rx: rx, ry: ry, x: x, y: y)
        askMask("\(i) feather") { _, _, _ in .setShape(mask: i, part: part, shape: shape) }
    }

    private func maskShape(_ i: Int, _ part: Int) -> MaskShape? {
        masks.indices.contains(i) && masks[i].parts.indices.contains(part) ? masks[i].parts[part].shape : nil
    }

    /// A slider or a handle is taken hold of, or let go: what happens in between is one commit, which waits for the last
    /// answer.
    func maskGesture(_ on: Bool) {
        if on {
            maskReleased = false
            endMaskGesture()  // the one before, if its last answer is still to come
            maskHeld = true
            gesture(true)
        } else if maskHeld {
            maskReleased = true
            pumpMasks()
        }
    }

    private func endMaskGesture() {
        maskDrag = nil
        guard maskHeld else { return }
        maskHeld = false
        gesture(false)
    }

    // MARK: On the photo

    /// A mask with every slider at 0 changes nothing yet: its tint shows where it is.
    private func revealMask() { if mask?.adjust == nil { showMask = true } }

    func maskHit(_ p: CGPoint) -> MaskLayout.Grip? { maskMap.flatMap { MaskLayout.hit(p, maskGrips, map: $0) } }

    func beginMaskDrag(_ grip: MaskLayout.Grip) {
        guard masking, disabled == nil, let i = maskAt else { return }
        revealMask()
        maskGesture(true)
        maskDrag = (i, grip, CGPoint(x: grip.u, y: grip.v))
    }

    /// The whole drag so far, in points. The handle follows at once, the shape as the core answers.
    func moveMaskDrag(_ by: CGSize) {
        guard let (i, grip, _) = maskDrag, !maskReleased, let map = maskMap else { return }
        let from = map.point(u: grip.u, v: grip.v)
        let to = map.fraction(CGPoint(x: from.x + by.width, y: from.y + by.height))
        maskDrag?.at = to
        askMask("shape") { [self] client, session, doc in
            let got = try await client.previewLocalPoints(
                LocalPointsReq(at: [[to.x, to.y]], docJson: doc, r: nil, session: session, uncropped: false))
            guard let place = got.points.first, let shape = maskShape(i, grip.part) else { return nil }
            return .setShape(
                mask: i, part: grip.part, shape: MaskLayout.moved(shape, grip.handle, to: place, aspect: got.aspect))
        }
    }

    /// "Add with brush" and "Erase with brush"; the one that is on goes off.
    func toggleBrush(erase: Bool) {
        let on = brushing && erasing == erase
        (brushing, erasing) = (!on, erase && !on)
    }

    /// A stroke is done: `path` in fractions of the shown photo. The first one of a new brush makes the mask.
    func paintMask(_ path: [CGPoint]) {
        guard masking, brushing, disabled == nil, path.contains(where: { (0...1).contains($0.x) && (0...1).contains($0.y) })
        else { return }
        let (brush, erase, at) = (maskBrush, erasing, maskAt)
        if at == nil { showMask = true } else { revealMask() }
        laidStrokes.append(LaidStroke(path: path, r: brush.r, erase: erase))
        askMask { [self] client, session, doc in
            let got = try await client.previewLocalPoints(
                LocalPointsReq(at: path.map { [$0.x, $0.y] }, docJson: doc, r: brush.r, session: session, uncropped: false))
            // With none selected when it was drawn, the one a stroke before it may just have made.
            return .addStroke(
                aspect: got.aspect, erase: erase, mask: at ?? maskAt, pts: got.points.map { [$0.x, $0.y] }, r: got.r,
                soft: brush.soft)
        }
    }

    // MARK: Asking the core

    /// Something is still to come from the core.
    var masksPending: Bool { maskBusy || !maskAsks.isEmpty }

    /// Waits until every change asked for is in the document; false when the core has not answered for about 10 s.
    func masksEnded() async -> Bool {
        for _ in 0..<2000 where masksPending { try? await Task.sleep(for: .milliseconds(5)) }
        return !masksPending
    }

    private func askMask(
        _ name: String? = nil,
        _ make: @escaping @MainActor (ServeClient, SessionId, String) async throws -> LocalOp?
    ) {
        guard disabled == nil else { return }
        let ask = MaskAsk(name: name, make: make)
        if let name, maskAsks.last?.name == name { maskAsks[maskAsks.count - 1] = ask } else { maskAsks.append(ask) }
        pumpMasks()
    }

    private func pumpMasks() {
        guard !maskBusy else { return }
        if client == nil || session == nil { maskAsks = [] }
        guard let client, let session, !maskAsks.isEmpty else {
            if maskReleased {
                maskReleased = false
                endMaskGesture()
            }
            return
        }
        let ask = maskAsks.removeFirst()
        maskBusy = true
        let (text, before, visit) = (doc.text(), DocPath.op(doc, "local"), maskVisit)
        Task {
            var next: (doc: JSON, mask: Int?)?
            do {
                if let op = try await ask.make(client, session, text) {
                    let edit = try await client.editLocal(LocalReq(docJson: text, op: op))
                    next = (try JSON(encoding: edit.doc), edit.mask)
                    // The row's eye and its Reset leave the selection, and so the brush, where it is.
                    switch op {
                    case .setOff, .resetSliders: next?.mask = pickedMask
                    default: break
                    }
                }
            } catch ServeError.ipc(let err) where ask.name == "shape" && err.code == .eDocInvalid {
                // Both ends of a gradient on one place: the shape before it stays.
            } catch {
                if visit == maskVisit { failed(error) }
            }
            guard visit == maskVisit else { return }
            maskBusy = false
            if let next {
                if before == DocPath.op(doc, "local") {
                    take(next.doc, mask: next.mask, step: ask.name == nil)
                } else {
                    maskAsks.insert(ask, at: 0)  // the masks changed meanwhile: asked again of these
                }
            } else if maskAsks.isEmpty {
                laidStrokes = []
            }
            pumpMasks()
        }
    }

    /// The masks as the core answered; the rest of the document stays as it is here. Its version only goes up: the core
    /// takes less text from a lower one, and Cancel may put back more masks than there are now.
    private func take(_ next: JSON, mask: Int?, step: Bool) {
        let local = DocPath.op(next, "local")
        if step { commitNow() }  // what the keys changed before is a step of its own
        if let v = next["v"], v.number ?? 0 > doc["v"]?.number ?? 0 { doc = DocPath.set(doc, "v", v) }
        if step {
            pickedMask = mask
            replaced(DocPath.setOp(doc, "local", local))
        } else {
            putPath("local.masks", local?["masks"])
            schedule.change(at: now())
            ticker.run(true)
        }
    }

    /// Asks where the handles are when a shape or the photo's own changed; one request at a time.
    func fetchMaskMarks() {
        guard masking, !maskMarksBusy, let client, let session else { return }
        func key() -> MaskMarksKey {
            MaskMarksKey(
                session: session, parts: masks.map(\.parts), geometry: DocPath.op(doc, "geometry"),
                optics: DocPath.op(doc, "optics"))
        }
        let asked = key()
        guard asked != maskMarksKey else { return }
        maskMarksBusy = true
        let text = doc.text()
        Task {
            do {
                let got = try await client.previewLocalMarks(
                    RetouchMarksReq(docJson: text, session: session, uncropped: false))
                if self.session == session { (maskMarks, maskMarksKey) = (got, asked) }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
                maskMarksKey = asked  // the render's own catch reopens the session, which asks again
            } catch {
                maskMarksKey = asked  // not asked again until something changes
                failed(error)
            }
            maskMarksBusy = false
            fetchMaskMarks()  // the document may have changed meanwhile
        }
    }
}
