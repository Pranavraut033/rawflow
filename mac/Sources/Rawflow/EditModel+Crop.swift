// SPDX-License-Identifier: GPL-3.0-or-later
// Rotate, flip and the crop & rotate tool.
import RawflowKit
import enum RawflowProtocol.CropHandle
import enum RawflowProtocol.JSON
import struct RawflowProtocol.CropFitReq
import struct RawflowProtocol.CropNudgeReq
import struct RawflowProtocol.CropRatio
import struct RawflowProtocol.CropSnapReq
import struct RawflowProtocol.CropSwapReq
import struct RawflowProtocol.FlipReq
import struct RawflowProtocol.RotateReq

extension EditModel {
    /// The same flag, by the name the crop overlay reads.
    var straightening: Bool {
        get { geometryMoving }
        set { geometryMoving = newValue }
    }

    /// Turns the photo by `quarterTurns` × 90° (the core does the arithmetic); the pending edit commits first.
    /// `count` is the panel row's use of Rotate (the rail and the keys are not counted). One request is in flight:
    /// presses meanwhile add up and go as one, and a reply is applied only to the document it was asked of.
    func rotate(_ quarterTurns: Int, count: Bool = false) {
        guard disabled == nil else { return }
        if count { rotateCounted = true }
        rotates.add(quarterTurns)
        sendRotate()
    }

    private func sendRotate() {
        guard let client, let hash, let (turns, token) = rotates.next() else { return }
        Task {
            if !cropping, schedule.flushCommit() { await commit(.edit) }
            let (text, version) = (doc.text(), docVersion)
            let framed = framedDoc()
            var next: JSON?
            var turned: [Double]?
            do {
                next = try JSON(encoding: try await client.editRotate(RotateReq(docJson: text, quarterTurns: turns)))
                if let framed {
                    let reply = try JSON(
                        encoding: try await client.editRotate(RotateReq(docJson: framed.text, quarterTurns: turns)))
                    turned = Self.cropOf(reply)
                }
            } catch {
                failed(error)
            }
            guard rotates.done(token), hash == self.hash else { return }
            if let next {
                if version == docVersion {
                    if rotateCounted { touched.insert("geometry.rotate") }
                    rotateCounted = false
                    replaced(next)
                    followCrop(framed?.draft, turned)
                } else {
                    rotates.add(turns)  // something else changed the document: turn the current one
                }
            }
            sendRotate()
        }
    }

    /// The crop panel's Reset all: every geometry field and the frame, with the tool left open (Cancel still brings back
    /// what was there on entry).
    func resetGeometryTool() {
        guard cropping, disabled == nil else { return }
        rotates.reset()  // a turn on its way would turn the reset photo
        rotateCounted = false
        Task {
            guard await resetGroup(.geometry) else { return }
            followCrop(nil, nil)
            (ratioId, locked, lockFrac) = ("free", false, nil)
        }
    }

    /// Whether a flip (`geometry.flip_h` or `geometry.flip_v`) is on.
    func flipped(_ path: String) -> Bool { DocPath.get(doc, path) == .bool(true) }

    /// Flips the photo on one axis (the core's `edit_flip` also mirrors the crop); not counted as a use. The pending
    /// edit commits first, and a reply for a document that changed meanwhile is asked again of the current one.
    func flip(horizontal: Bool) {
        guard disabled == nil, let client, let hash else { return }
        let slot = openVersion?.slot
        Task {
            if !cropping, schedule.flushCommit() { await commit(.edit) }
            let (text, version) = (doc.text(), docVersion)
            let framed = framedDoc()
            do {
                let next = try JSON(encoding: try await client.editFlip(FlipReq(docJson: text, horizontal: horizontal)))
                var turned: [Double]?
                if let framed {
                    let reply = try JSON(
                        encoding: try await client.editFlip(FlipReq(docJson: framed.text, horizontal: horizontal)))
                    turned = Self.cropOf(reply)
                }
                guard hash == self.hash, slot == openVersion?.slot, framed == nil || cropping else { return }
                if version == docVersion {
                    replaced(next)
                    followCrop(framed?.draft, turned)
                } else {
                    flip(horizontal: horizontal)
                }
            } catch {
                failed(error)
            }
        }
    }

    /// While cropping: the frame being drawn and the document with it as `geometry.crop` (the core turns or flips
    /// that copy too, so the frame follows the picture); the committed document keeps its crop.
    private func framedDoc() -> (draft: [Double], text: String)? {
        guard cropping else { return nil }
        let draft = cropDraft
        let value: JSON? = draft == [0, 0, 1, 1] ? nil : .array(draft.map(JSON.number))
        return (draft, DocPath.set(doc, "geometry.crop", value).text())
    }

    private static func cropOf(_ doc: JSON) -> [Double] { DocPath.get(doc, "geometry.crop").flatMap(rect) ?? [0, 0, 1, 1] }

    /// Rotate or flip turned the stored crop with the picture: the frame being drawn follows it (`turned`, the core's
    /// answer for `draft`; the stored crop when the frame moved meanwhile), and a locked ratio is fitted again when
    /// the new shape's frame arrives (`draw`).
    private func followCrop(_ draft: [Double]?, _ turned: [Double]?) {
        guard cropping else { return }
        crop.reset()  // a nudge on its way is of the old frame
        cropDraft = (draft == cropDraft ? turned : nil) ?? storedCrop
        matchedRatio = nil
    }

    // MARK: Crop & rotate: the frame's arithmetic is the core's `edit_crop_nudge`.

    /// The crop & rotate tool on or off (rail, key R); turning it on turns the picker off. Off is Cancel.
    func toggleCropping() {
        pokeActionBar()
        if cropping { return cancelCrop() }
        guard disabled == nil else { return }
        confirmRetouch()  // first: a spot not saved yet is a pending commit, which the crop tool keeps
        cropEntryPendingCommit = schedule.editing
        cropEntryGeometry = DocPath.op(doc, "geometry")
        viewPos = .fit
        picking = false
        cropDraft = DocPath.get(doc, "geometry.crop").flatMap(Self.rect) ?? [0, 0, 1, 1]
        crop.reset()
        (ratioId, locked, lockFrac, matchedRatio) = ("free", false, nil, nil)
        cropping = true
        invalidate()
    }

    /// The stored crop, or the whole picture.
    var storedCrop: [Double] { DocPath.get(doc, "geometry.crop").flatMap(Self.rect) ?? [0, 0, 1, 1] }

    static func rect(_ json: JSON) -> [Double]? {
        guard case .array(let a) = json else { return nil }
        let r = a.compactMap(\.number)
        return r.count == 4 ? r : nil
    }

    /// Esc or "Cancel": restores geometry and crop as they were on entry and leaves the tool.
    func cancelCrop() {
        guard cropping else { return }
        let restore = cropEntryGeometry
        let hadPending = cropEntryPendingCommit
        cropping = false
        geometryMoving = false
        cropEntryGeometry = nil
        cropEntryPendingCommit = false
        crop.reset()
        rotates.reset()
        rotateCounted = false
        if DocPath.op(doc, "geometry") != restore {
            doc = DocPath.setOp(doc, "geometry", restore)
            syncCurve()
            docStamp += 1
        }
        docVersion += 1
        epoch.bump()
        if hadPending {
            schedule.set(at: now())
            ticker.run(true)
        } else {
            invalidate()
        }
        refreshFine()
    }

    /// Return or "Done": one commit with origin edit. A nudge still on its way settles first, so the rect
    /// written is the one the frame shows after it.
    func confirmCrop() {
        guard cropping, crop.confirm() else { return }
        finishCrop()
    }

    private func finishCrop() {
        cropping = false
        geometryMoving = false
        cropEntryGeometry = nil
        cropEntryPendingCommit = false
        crop.reset()
        // A frame over the whole picture is no crop: the key goes, as the core would prune it.
        let full = cropDraft == [0, 0, 1, 1]
        replaced(DocPath.set(doc, "geometry.crop", full ? nil : .array(cropDraft.map(JSON.number))))
    }

    /// Moves `handle` by (dx, dy), fractions of the picture. At most one request is in flight, and only the newest
    /// ask waits: keys on one handle add up, a drag's latest cumulative delta replaces the one before.
    func cropNudge(_ handle: CropHandle, dx: Double, dy: Double, from start: [Double]? = nil) {
        guard cropping else { return }
        crop.add(handle, dx: dx, dy: dy, from: start)
        sendCrop()
    }

    private func sendCrop() {
        guard cropping, let client, let (ask, token) = crop.next() else { return }
        let (rect, ratio) = (ask.from ?? cropDraft, lockedFrac)
        // Free: the core snaps a pointer drag (it has `from`) to a near menu ratio and names the ratio the frame has.
        let aspect = locked ? nil : shownCrop?.aspect
        Task {
            var next: [Double] = []
            var matched: String?
            do {
                if let aspect {
                    let reply = try await client.editCropSnap(
                        CropSnapReq(
                            aspect: aspect, dx: ask.dx, dy: ask.dy, handle: ask.handle, rect: rect,
                            snap: ask.from != nil))
                    (next, matched) = (reply.rect, reply.ratio)
                } else {
                    next = try await client.editCropNudge(
                        CropNudgeReq(dx: ask.dx, dy: ask.dy, handle: ask.handle, ratio: ratio, rect: rect))
                }
            } catch {
                failed(error)
            }
            guard crop.done(token) else { return }  // the frame ended or the photo changed meanwhile
            if cropping, next.count == 4 {
                cropDraft = next
                if aspect != nil { matchedRatio = matched }
            }
            sendCrop()
            if crop.takeConfirm() { finishCrop() }
        }
    }

    // The ratio menu, Lock and Swap: the arithmetic is the core's `edit_crop_fit` and `edit_crop_swap`.

    /// The menu's ratios from the core's crop space of the frame on screen (empty until it arrives).
    var ratios: [CropRatio] { shownCrop?.ratios ?? [] }
    /// The ratio's w/h in crop fractions; nil for Free.
    func frac(_ id: String) -> Double? { ratios.first { $0.id == id }?.frac }
    /// What nudges send while Lock is on: the picked ratio's w/h, or the shape Lock caught on Free.
    private var lockedFrac: Double? { locked ? frac(ratioId) ?? lockFrac : nil }
    /// Swap has no other orientation for Original and 1:1 (they keep their id), so the button is off.
    var canSwap: Bool { cropping && ratioId != "original" && ratioId != "1:1" }

    func shape(_ r: [Double]) -> Double? { r.count == 4 && r[3] > 0 ? r[2] / r[3] : nil }

    /// A menu pick: Free turns Lock off; any other ratio fits the largest frame of it, centred in the current one,
    /// and turns Lock on.
    func pickRatio(_ id: String) {
        guard cropping, let ratio = ratios.first(where: { $0.id == id }) else { return }
        ratioId = id
        matchedRatio = nil
        guard let frac = ratio.frac else {
            (locked, lockFrac) = (false, nil)
            return
        }
        (locked, lockFrac) = (true, frac)  // cached: still used if the crop space is gone when a nudge goes out
        guard let client else { return }
        crop.reset()  // a nudge on its way is of the old frame
        let rect = cropDraft
        Task {
            do {
                let next = try await client.editCropFit(CropFitReq(frac: frac, rect: rect))
                if cropping, cropDraft == rect, ratioId == id, next.count == 4 { cropDraft = next }
            } catch {
                failed(error)
            }
        }
    }

    /// The Lock button: on Free it keeps the frame's current shape.
    func toggleLock() {
        guard cropping else { return }
        locked.toggle()
        matchedRatio = nil
        if !locked { ratioId = "free" }  // a free frame never keeps a ratio's label
        lockFrac = locked ? frac(ratioId) ?? shape(cropDraft) : nil
        if locked, frac(ratioId) != nil { pickRatio(ratioId) }  // fit the frame to the ratio already selected
    }

    /// The Swap button: the other orientation of the ratio, as the largest such frame centred on the current one.
    func swap() {
        guard canSwap, let client, let aspect = shownCrop?.aspect else { return }
        crop.reset()
        matchedRatio = nil
        let (rect, id) = (cropDraft, ratioId)
        Task {
            do {
                let next = try await client.editCropSwap(CropSwapReq(aspect: aspect, ratio: id, rect: rect))
                guard cropping, cropDraft == rect, ratioId == id, next.rect.count == 4 else { return }
                (cropDraft, ratioId) = (next.rect, next.ratio)
                if locked { lockFrac = frac(next.ratio) ?? shape(next.rect) }
            } catch {
                failed(error)
            }
        }
    }
}
