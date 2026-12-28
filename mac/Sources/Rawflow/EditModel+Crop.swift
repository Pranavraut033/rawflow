// SPDX-License-Identifier: GPL-3.0-or-later
// Rotate, flip and the crop & rotate tool, with its own undo.
import RawflowKit
import enum RawflowProtocol.CropHandle
import enum RawflowProtocol.JSON
import struct RawflowProtocol.CropFitReq
import struct RawflowProtocol.CropNudgeReq
import struct RawflowProtocol.CropRatio
import struct RawflowProtocol.CropSnapReq
import struct RawflowProtocol.CropSwap
import struct RawflowProtocol.CropSwapReq
import struct RawflowProtocol.FlipReq
import struct RawflowProtocol.GuideLine
import struct RawflowProtocol.LevelLinesReq
import struct RawflowProtocol.Levelled
import struct RawflowProtocol.RotateReq

/// All that Undo inside the crop tool puts back: the frame, the `geometry` op, the ratio with its lock, and the
/// lines of Guided.
struct CropState: Equatable {
    var draft: [Double] = [0, 0, 1, 1]
    var geometry: JSON?
    var ratioId = "free"
    var locked = false
    var lockFrac: Double?
    var guides: [GuideLine] = []
}

/// One step inside the crop tool: a drag, a run of nudges, a slider's move, a ratio, a swap, a turn, a flip, a reset.
struct CropStep {
    let from: CropState
    let to: CropState
}

/// How a press on the photo straightens it: one line, or two to four that also set Vertical and Horizontal.
enum LevelMode { case line, guided }

struct LevelState {
    var mode: LevelMode?
    /// Guided's lines, in fractions of the uncropped frame of the geometry `key` (`DocPath.geometryKey`).
    private(set) var lines: [GuideLine] = []
    private(set) var key: String?
    /// The end placed last: Remove line and the arrow keys act on it.
    var picked: GuideEnd?
    /// Draw a line's, until the core has answered.
    var sent: GuideLine?
    /// Why the last line changed nothing, and the geometry that was said of.
    private(set) var note: (text: String, key: String)?

    init(mode: LevelMode? = nil) { self.mode = mode }

    mutating func say(_ why: String, on doc: JSON) { note = (why, DocPath.geometryKey(doc)) }

    mutating func put(_ lines: [GuideLine], on doc: JSON) {
        (self.lines, key) = (lines, DocPath.geometryKey(doc))
        (sent, note) = (nil, nil)
        if picked.map({ $0.line >= lines.count }) ?? true { picked = lines.indices.last.map { GuideEnd(line: $0, second: true) } }
    }
}

struct GuideEnd: Equatable {
    var line: Int
    /// The line's second end, else its first.
    var second: Bool
}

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
        noteCropStep()
        rotates.add(quarterTurns)
        sendRotate()
    }

    private func sendRotate() {
        guard let client, let hash, let (turns, token) = rotates.next() else { return }
        let hold = cropping ? crop.hold() : nil
        if hold == nil { turning += 1 }
        Task {
            defer { if hold == nil { turnEnded() } }
            if !cropping, schedule.flushCommit() { await commit() }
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
            let inTool = hold.map { crop.release($0) } ?? true
            guard rotates.done(token), inTool, hash == self.hash else { return }
            if let next {
                if version == docVersion {
                    if rotateCounted { touched.insert("geometry.rotate") }
                    rotateCounted = false
                    replaced(next)
                    followCrop(framed?.draft, turned)
                    if cropping, locked, !turns.isMultiple(of: 2) { cropTurned.toggle() }
                } else {
                    rotates.add(turns)  // something else changed the document: turn the current one
                }
            }
            sendRotate()
            cropSettled()
        }
    }

    /// A turn or flip asked outside the tool is done or dropped: the tool that waited for it opens.
    private func turnEnded() {
        turning -= 1
        guard turning == 0, cropWanted else { return }
        cropWanted = false
        toggleCropping()
    }

    /// The crop panel's Reset all: every geometry field and the frame, with the tool left open (Cancel still brings back
    /// what was there on entry).
    func resetGeometryTool() {
        guard cropping, disabled == nil else { return }
        noteCropStep()
        dropCropAsks()  // a turn on its way would turn the reset photo
        let hold = crop.hold()
        Task {
            let done = await resetGroup(.geometry)
            guard crop.release(hold) else { return }
            if done {
                followCrop(nil, nil)
                (ratioId, locked, lockFrac) = ("free", false, nil)
                level = LevelState(mode: level.mode)
            }
            cropSettled()
        }
    }

    /// Whether a flip (`geometry.flip_h` or `geometry.flip_v`) is on.
    func flipped(_ path: String) -> Bool { DocPath.get(doc, path) == .bool(true) }

    /// Flips the photo on one axis (the core's `edit_flip` also mirrors the crop); not counted as a use. The pending
    /// edit commits first, and a reply for a document that changed meanwhile is asked again of the current one.
    func flip(horizontal: Bool) {
        guard disabled == nil, let client, let hash else { return }
        let slot = openVersion?.slot
        noteCropStep()
        let hold = cropping ? crop.hold() : nil
        if hold == nil { turning += 1 }
        Task {
            defer { if hold == nil { turnEnded() } }
            if !cropping, schedule.flushCommit() { await commit() }
            let (text, version) = (doc.text(), docVersion)
            let framed = framedDoc()
            var next: JSON?
            var turned: [Double]?
            do {
                next = try JSON(encoding: try await client.editFlip(FlipReq(docJson: text, horizontal: horizontal)))
                if let framed {
                    let reply = try JSON(
                        encoding: try await client.editFlip(FlipReq(docJson: framed.text, horizontal: horizontal)))
                    turned = Self.cropOf(reply)
                }
            } catch {
                next = nil
                failed(error)
            }
            let inTool = hold.map { crop.release($0) } ?? true
            guard inTool, hash == self.hash, slot == openVersion?.slot, framed == nil || cropping else { return }
            if let next {
                if version == docVersion {
                    replaced(next)
                    followCrop(framed?.draft, turned)
                } else {
                    flip(horizontal: horizontal)
                }
            }
            cropSettled()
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
        crop.forget()  // a nudge on its way is of the old frame
        cropDraft = (draft == cropDraft ? turned : nil) ?? storedCrop
        matchedRatio = nil
    }

    // MARK: Crop & rotate: the frame's arithmetic is the core's `edit_crop_nudge`.

    /// The crop & rotate tool on or off (rail, key R); turning it on turns the picker off. Off is Done: only Esc and the
    /// Cancel button drop the crop.
    func toggleCropping() {
        if cropping { return keepCrop() }
        guard disabled == nil else { return }
        guard turning == 0 else { return cropWanted.toggle() }
        closeTool()
        if schedule.inGesture { gesture(false) }
        commitNow()  // what was changed before the tool is a step of its own
        viewPos = .fit
        picking = false
        startCrop()
        cropping = true
        invalidate()
    }

    /// The tool begins with the document as it is now.
    private func startCrop() {
        crop.reset()
        cropEntry = doc
        cropDraft = storedCrop
        (ratioId, locked, lockFrac, matchedRatio) = ("free", false, nil, nil)
        (cropDragging, cropTurned) = (false, false)
        level = LevelState()
        cropSteps.clear()
        cropBase = cropState
    }

    /// Asks on their way, and a Done that waits for them, are dropped.
    private func dropCropAsks() {
        crop.reset()
        rotates.reset()
        rotateCounted = false
        afterCrop = nil
    }

    /// The document of the open photo as the library has it now (Auto, or a change made elsewhere). What was done in an
    /// open crop tool stays on top of it.
    func adopt(_ next: JSON) {
        guard cropping else {
            doc = next
            return
        }
        let geometry = DocPath.op(next, "geometry")
        if geometry != DocPath.op(cropEntry, "geometry"), !canUndoCrop, !cropDragging, !schedule.inGesture {
            doc = next
            startCrop()
        } else {
            doc = DocPath.setOp(next, "geometry", DocPath.op(doc, "geometry"))
            cropEntry = next
        }
    }

    /// The document without the work of an open crop tool, which is saved when the tool closes.
    var savedDoc: JSON {
        cropping ? DocPath.setOp(doc, "geometry", DocPath.op(cropEntry, "geometry")) : doc
    }

    /// Op by op: `DocPath.setOp` may drop an empty `ops` or put the geometry in another place.
    static func sameEdit(_ a: JSON, _ b: JSON) -> Bool {
        DocPath.op(a, "geometry") == DocPath.op(b, "geometry")
            && DocPath.setOp(a, "geometry", nil) == DocPath.setOp(b, "geometry", nil)
    }

    // MARK: Undo inside the tool: its own steps, never the photo's history.

    private var cropState: CropState {
        CropState(
            draft: cropDraft, geometry: DocPath.op(doc, "geometry"), ratioId: ratioId, locked: locked, lockFrac: lockFrac,
            guides: guides)
    }

    var canUndoCrop: Bool { cropSteps.canUndo || !crop.settled || cropState != cropBase }

    /// What changed since the last step becomes one, unless a drag or an answer is still to come.
    func noteCropStep() {
        guard cropping, crop.settled, !cropDragging, !schedule.inGesture, cropState != cropBase else { return }
        cropSteps.add(CropStep(from: cropBase, to: cropState))
        cropBase = cropState
    }

    /// After an answer of the core: the change is a step, and a Done that waited goes.
    func cropSettled() {
        noteCropStep()
        if crop.takeConfirm() { finishCrop() }
    }

    /// The pointer let go of the frame or a handle.
    func endCropDrag() {
        cropDragging = false
        noteCropStep()
    }

    /// ⌘Z and Undo in the tool; not in the middle of a drag.
    func undoCrop() {
        guard cropping, !cropDragging, !schedule.inGesture else { return }
        if !crop.settled {
            restoreCrop(cropBase)  // the last press has no answer yet: it is what is undone
        } else {
            noteCropStep()
            guard let step = cropSteps.undo() else { return }
            restoreCrop(step.from)
        }
        announce("Undone")
    }

    func redoCrop() {
        guard cropping, crop.settled, !cropDragging, !schedule.inGesture else { return }
        noteCropStep()
        guard let step = cropSteps.redo() else { return }
        restoreCrop(step.to)
        announce("Redone")
    }

    private func restoreCrop(_ state: CropState) {
        dropCropAsks()
        let turned = DocPath.op(doc, "geometry") != state.geometry
        (cropDraft, ratioId, locked, lockFrac) = (state.draft, state.ratioId, state.locked, state.lockFrac)
        (matchedRatio, cropTurned) = (nil, false)
        cropBase = state
        docVersion += 1
        epoch.bump()
        let before = guides
        if turned { doc = DocPath.setOp(doc, "geometry", state.geometry) }
        level.picked = nil
        level.put(state.guides, on: doc)
        // A step that was only a line shows itself: the lines come back on screen.
        if !turned, level.lines != before { level.mode = .guided }
        guard turned else { return }
        docStamp += 1
        invalidate()
    }

    // MARK: Leaving the tool

    /// The stored crop, or the whole picture.
    var storedCrop: [Double] { DocPath.get(doc, "geometry.crop").flatMap(Self.rect) ?? [0, 0, 1, 1] }

    static func rect(_ json: JSON) -> [Double]? {
        guard case .array(let a) = json else { return nil }
        let r = a.compactMap(\.number)
        return r.count == 4 ? r : nil
    }

    /// Closes the tool and nothing else: the caller says what becomes of the document.
    func leaveCrop() {
        if schedule.inGesture { gesture(false) }  // a slider held as the tool closes
        if schedule.flushCommit() { schedule.commitDone() }  // `closeCrop` says what is saved
        cropping = false
        geometryMoving = false
        level = LevelState()
        cropEntry = .null
        afterCrop = nil
        (cropDragging, cropTurned) = (false, false)
        cropSteps.clear()
        if !crop.settled {
            rotates.reset()
            rotateCounted = false
        }
        crop.reset()
    }

    /// Esc or "Cancel", the only ways to drop the crop: restores geometry and crop as they were on entry and leaves the
    /// tool.
    func cancelCrop() {
        guard cropping else { return }
        closeCrop(savedDoc)
        dropCropAsks()
    }

    /// Closes the tool with `kept` as the photo's document: one commit when the library has another one.
    private func closeCrop(_ kept: JSON) {
        let entry = cropEntry
        leaveCrop()
        if uncommitted || !Self.sameEdit(kept, entry) { return replaced(kept) }
        if kept != doc {
            doc = kept
            docStamp += 1
            epoch.bump()
        }
        docVersion += 1  // an answer on its way was for the tool
        invalidate()
        refreshFine()
    }

    /// Return or "Done": one commit with origin edit. An answer still on its way settles first, so the rect written is the
    /// one the frame shows after it.
    func confirmCrop() {
        cropWanted = false
        guard cropping, crop.confirm() else { return }
        finishCrop()
    }

    /// Every other way out of the tool, as Done; `next` opens once the crop is in the document.
    func keepCrop(then next: (() -> Void)? = nil) {
        afterCrop = next
        confirmCrop()
    }

    /// Done with the frame as it is on screen: the photo is being left, so nothing on its way is waited for.
    func keepCropNow() {
        if cropping { finishCrop() }
    }

    private func finishCrop() {
        let next = afterCrop
        var kept = doc
        if cropDraft != storedCrop {
            // A frame over the whole picture is no crop: the key goes, as the core would prune it.
            let full = cropDraft == [0, 0, 1, 1]
            kept = DocPath.set(doc, "geometry.crop", full ? nil : .array(cropDraft.map(JSON.number)))
        }
        closeCrop(kept)
        next?()
    }

    /// What is open at the right of the photo.
    var tool: EditTool {
        cropping ? .crop : masking ? .masks : retouching ? .retouch : EditTool(panelTab)
    }

    /// Opens a tool; the one open until now closes and keeps its work.
    func openTool(_ next: EditTool) {
        switch next {
        case .crop: if !cropping { toggleCropping() }
        case .masks: if !masking { toggleMasking() }
        case .retouch: if !retouching { toggleRetouching() }
        default:
            // Set at once: a crop still being kept stays in front of it until it has closed.
            if let panel = next.panel, tool != next { panelTab = panel }
            adjust()
        }
    }

    /// No tool on the photo.
    private func adjust() {
        closeTool()
        picking = false
        keepCrop()
    }

    /// Moves `handle` by (dx, dy), fractions of the picture. At most one request is in flight, and only the newest
    /// ask waits: keys on one handle add up, a drag's latest cumulative delta replaces the one before.
    func cropNudge(_ handle: CropHandle, dx: Double, dy: Double, from start: [Double]? = nil) {
        guard cropping else { return }
        if start != nil, !cropDragging {
            noteCropStep()
            cropDragging = true
        }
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
            if ask.from == nil {
                schedule.quiet(at: now())  // keys that follow one another are one step, taken at its end
                ticker.run(true)
                if crop.takeConfirm() { finishCrop() }
            } else {
                cropSettled()
            }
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
        noteCropStep()
        ratioId = id
        matchedRatio = nil
        guard let frac = ratio.frac else {
            (locked, lockFrac) = (false, nil)
            return cropSettled()
        }
        (locked, lockFrac) = (true, frac)  // cached: still used if the crop space is gone when a nudge goes out
        guard let client else { return cropSettled() }
        crop.forget()  // a nudge on its way is of the old frame
        let (hold, rect) = (crop.hold(), cropDraft)
        Task {
            var next: [Double] = []
            do { next = try await client.editCropFit(CropFitReq(frac: frac, rect: rect)) } catch { failed(error) }
            guard crop.release(hold) else { return }
            if cropDraft == rect, ratioId == id, next.count == 4 { cropDraft = next }
            cropSettled()
        }
    }

    /// The first frame of a photo turned on its side: a locked ratio is fitted again to the new shape, a locked Free shape
    /// keeps the turned frame's. Both belong to the turn's step.
    func refitTurned() {
        cropTurned = false
        guard let frac = frac(ratioId) else {
            lockFrac = shape(cropDraft)
            return joinCropStep()
        }
        lockFrac = frac
        joinCropStep()
        guard let client else { return }
        // Not waited for by Done: the turned frame is a frame too, and an answer after a change is dropped.
        let (rect, id, version) = (cropDraft, ratioId, docVersion)
        Task {
            do {
                let next = try await client.editCropFit(CropFitReq(frac: frac, rect: rect))
                guard cropping, crop.settled, !cropDragging, cropDraft == rect, ratioId == id, locked,
                    version == docVersion, next.count == 4
                else { return }
                cropDraft = next
                joinCropStep()
            } catch {
                failed(error)
            }
        }
    }

    /// What changed belongs to the newest step.
    private func joinCropStep() {
        guard let last = cropSteps.done.last, cropState != cropBase else { return }
        cropSteps.amend(CropStep(from: last.from, to: cropState))
        cropBase = cropState
    }

    /// The Lock button: on Free it keeps the frame's current shape.
    func toggleLock() {
        guard cropping else { return }
        noteCropStep()
        locked.toggle()
        matchedRatio = nil
        if !locked { ratioId = "free" }  // a free frame never keeps a ratio's label
        lockFrac = locked ? frac(ratioId) ?? shape(cropDraft) : nil
        // Fit the frame to the ratio already selected.
        if locked, frac(ratioId) != nil { pickRatio(ratioId) } else { cropSettled() }
    }

    /// The Swap button: the other orientation of the ratio, as the largest such frame centred on the current one.
    func swap() {
        guard canSwap, let client, let aspect = shownCrop?.aspect else { return }
        noteCropStep()
        crop.forget()
        matchedRatio = nil
        let (hold, rect, id) = (crop.hold(), cropDraft, ratioId)
        Task {
            var next: CropSwap?
            do {
                next = try await client.editCropSwap(CropSwapReq(aspect: aspect, ratio: id, rect: rect))
            } catch {
                failed(error)
            }
            guard crop.release(hold) else { return }
            if let next, cropDraft == rect, ratioId == id, next.rect.count == 4 {
                (cropDraft, ratioId) = (next.rect, next.ratio)
                if locked { lockFrac = frac(next.ratio) ?? shape(next.rect) }
            }
            cropSettled()
        }
    }

    // MARK: Draw a line and Guided: the angles are the core's `preview_level_lines`.

    static let maxGuides = 4

    /// Guided's lines; none once anything else has turned or bent the photo under them.
    var guides: [GuideLine] { level.key == DocPath.geometryKey(doc) ? level.lines : [] }

    /// The panel's two buttons: on, off, or from one to the other.
    func toggleLevel(_ mode: LevelMode) {
        guard cropping, disabled == nil else { return }
        if level.mode == mode { return endLevel() }
        endLevel()
        level.mode = mode
    }

    /// The lines of Guided stay for the next time; one of Draw a line not answered yet is dropped.
    func endLevel() {
        level.put(guides, on: doc)
        level.mode = nil
    }

    /// Why the last line changed nothing; nil once the photo has been turned another way.
    var levelNote: String? { level.note.flatMap { $0.key == DocPath.geometryKey(doc) ? $0.text : nil } }

    /// The line stays out, and the mode stays on for another try.
    func refuseLine(_ why: String = "That line cannot be used. Draw a longer one on the photo.") {
        level.say(why, on: doc)
        announce(why)
    }

    /// A line was drawn. Draw a line turns the photo to it and ends; Guided corrects from the second one on.
    func drawLine(_ line: GuideLine) {
        guard cropping, disabled == nil, let mode = level.mode else { return }
        if mode == .guided {
            let lines = guides
            guard lines.count < Self.maxGuides else { return }
            return setGuides(lines + [line], picked: GuideEnd(line: lines.count, second: true))
        }
        noteCropStep()
        level.put(guides, on: doc)
        level.sent = line
        askLevel([line], before: nil)
    }

    func moveGuide(_ end: GuideEnd, to line: GuideLine) {
        var lines = guides
        guard cropping, disabled == nil, lines.indices.contains(end.line) else { return }
        lines[end.line] = line
        setGuides(lines, picked: end)
    }

    /// Takes the picked line away. The photo follows the lines that are left; with fewer than two it stays as it is.
    func removeGuide() {
        var lines = guides
        guard cropping, disabled == nil, let at = level.picked?.line, lines.indices.contains(at) else { return }
        lines.remove(at: at)
        setGuides(lines, picked: nil)
    }

    private func setGuides(_ lines: [GuideLine], picked: GuideEnd?) {
        noteCropStep()
        let before = guides
        level.picked = picked
        level.put(lines, on: doc)
        if lines.count > 1 { askLevel(lines, before: before) } else { noteCropStep() }
    }

    /// `before`: Guided's lines without the newest change; nil for Draw a line.
    private func askLevel(_ lines: [GuideLine], before: [GuideLine]?) {
        guard let client, let session else {
            level.sent = nil
            return noteCropStep()
        }
        let (text, key, hold) = (doc.text(), DocPath.geometryKey(doc), crop.hold())
        Task {
            var reply: Levelled?
            var unusable = false
            do {
                reply = try await client.previewLevelLines(
                    LevelLinesReq(docJson: text, lines: lines, session: session, uncropped: true))
            } catch ServeError.ipc(let err) where err.code == .eArg {
                unusable = true
            } catch {
                failed(error)
            }
            guard crop.release(hold) else { return }
            levelled(reply, unusable: unusable, lines: lines, before: before, key: key)
            cropSettled()
        }
    }

    /// The answer counts only for the geometry and the lines it was asked of.
    private func levelled(_ reply: Levelled?, unusable: Bool, lines: [GuideLine], before: [GuideLine]?, key: String) {
        guard before == nil ? level.sent == lines.first : guides == lines else { return }
        level.sent = nil
        guard key == DocPath.geometryKey(doc) else { return }
        if unusable, let before { level.put(before, on: doc) }
        if unusable { return refuseLine() }
        if let why = reply?.refused { return refuseLine(why) }
        guard let reply, let next = try? JSON(encoding: reply.doc) else { return }
        let geometry = DocPath.op(next, "geometry")
        if geometry != DocPath.op(doc, "geometry") { replaced(DocPath.setOp(doc, "geometry", geometry)) }
        if before == nil { level.mode = nil } else { level.put(reply.lines, on: doc) }
    }
}
