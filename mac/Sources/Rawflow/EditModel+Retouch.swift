// SPDX-License-Identifier: GPL-3.0-or-later
// The retouch tool: spots, their marks and drags.
import Foundation
import RawflowKit
import enum RawflowProtocol.JSON
import enum RawflowProtocol.SpotKind
import struct RawflowProtocol.RetouchMark
import struct RawflowProtocol.RetouchMarks
import struct RawflowProtocol.RetouchMarksReq
import struct RawflowProtocol.RetouchPoint
import struct RawflowProtocol.RetouchPointReq
import struct RawflowProtocol.RetouchSource
import struct RawflowProtocol.RetouchSourceReq
import struct RawflowProtocol.Spot
import typealias RawflowProtocol.SessionId

extension EditModel {
    // MARK: Retouch: spots in the document's `retouch` op; places on the photo are the core's `preview_retouch_*`.

    struct MarksKey: Equatable {
        let session: SessionId
        let ops: [JSON?]
    }

    /// A spot being dragged. As the curve's: one request at a time, and only the newest place waits.
    struct SpotDrag {
        let index: Int
        let part: RetouchLayout.Part
        /// The spot and its mark as the drag began; the spot as last written.
        var base: Spot
        var mark: RetouchMark
        var now: Spot
        var want: CGPoint?
        var busy = false
        var released = false
        let id = UUID()
    }

    var spots: [Spot] {
        guard let json = DocPath.get(doc, "retouch.spots"), let data = try? JSONEncoder().encode(json) else { return [] }
        return (try? JSONDecoder().decode([Spot].self, from: data)) ?? []
    }

    private static func json(_ spots: [Spot]) -> JSON? { spots.isEmpty ? nil : try? JSON(encoding: spots) }

    /// The selected spot; nil too when an undo took it away.
    var retouchAt: Int? { pickedSpot.flatMap { spots.indices.contains($0) ? $0 : nil } }

    /// What Size and Soft edge show and the pointer draws: the selected spot's, else the next one's. A click adds this.
    var retouchBrush: (r: Double, feather: Double) {
        retouchAt.map { (spots[$0].r, spots[$0].feather ?? 0.5) } ?? nextBrush
    }

    /// The canvas takes the pointer for the tool; not in the split, whose divider needs it.
    var retouchOnCanvas: Bool { retouching && !splitShown }

    var retouchMap: RetouchMap? {
        retouchMarks.map {
            RetouchMap(
                out: Out(w: Double($0.ow), h: Double($0.oh)), pos: shownPos, vw: Double(viewport.viewport[0]),
                vh: Double(viewport.viewport[1]), dpr: pointScale)
        }
    }

    /// The brush's radius on screen, in points.
    var brushRadius: CGFloat { retouchMap?.radius(retouchBrush.r * brushUnit) ?? 0 }

    /// Opens the tool; pressed again it closes and keeps the spots: each is already in the history.
    func toggleRetouching() {
        pokeActionBar()
        if retouching { return confirmRetouch() }
        guard disabled == nil else { return }
        if cropping { return keepCrop { self.toggleRetouching() } }
        picking = false
        split = false
        if showBefore {  // it has no spots, so a new one would not show
            showBefore = false
            invalidate()
        }
        hover(nil)  // the card under the pointer goes away with its panel
        retouchEntry = DocPath.op(doc, "retouch")
        retouchVisit += 1
        pickedSpot = nil
        retouchShown = true
        (retouchMarks, marksKey) = (nil, nil)
        retouching = true
        fetchMarks()
    }

    /// Return or "Done", and what leaving the photo or opening another tool does.
    func confirmRetouch() {
        guard retouching else { return }
        retouching = false
        endSpotDrag()
    }

    /// Esc or "Cancel": the spots as they were when the tool opened, as one more step; what else changed stays.
    func cancelRetouch() {
        guard retouching else { return }
        confirmRetouch()
        retouchVisit += 1
        if DocPath.op(doc, "retouch") != retouchEntry { replaced(DocPath.setOp(doc, "retouch", retouchEntry)) }
    }

    func setRetouchMode(_ mode: SpotKind) {
        selectSpot(nil)
        retouchMode = mode
    }

    func selectSpot(_ i: Int?) {
        nextBrush = retouchBrush
        pickedSpot = i
    }

    func spotHit(_ p: CGPoint) -> RetouchLayout.Hit? {
        guard retouchShown, !showBefore, let map = retouchMap, let marks = retouchMarks?.marks else { return nil }
        return RetouchLayout.hit(p, marks: marks, map: map, selected: retouchAt)
    }

    /// A click on the photo at `p` (points of the canvas) adds a spot there; off the photo it only deselects.
    func addSpot(_ p: CGPoint) {
        guard retouching, !showBefore, disabled == nil, let client, let session, let at = retouchMap?.fraction(p)
        else { return }
        guard (0...1).contains(at.x), (0...1).contains(at.y) else { return selectSpot(nil) }
        guard spots.count < RetouchLayout.most else { return }
        let (kind, brush, text, visit) = (retouchMode, retouchBrush, doc.text(), retouchVisit)
        let place = [DocPath.op(doc, "geometry"), DocPath.op(doc, "optics")]
        Task {
            do {
                let xy = try await client.previewRetouchPoint(
                    RetouchPointReq(docJson: text, session: session, u: at.x, uncropped: false, v: at.y))
                var source: RetouchSource?
                if kind != .redEye {
                    source = try await client.previewRetouchSource(
                        RetouchSourceReq(docJson: text, r: brush.r, session: session, x: xy.x, y: xy.y))
                }
                // Another click may have added its spot meanwhile; only a turned photo makes the place wrong.
                var list = spots
                guard visit == retouchVisit, !cropping, self.session == session, list.count < RetouchLayout.most,
                    place == [DocPath.op(doc, "geometry"), DocPath.op(doc, "optics")]
                else { return }
                list.append(
                    Spot(feather: brush.feather, kind: kind, r: brush.r, sx: source?.sx, sy: source?.sy, x: xy.x, y: xy.y))
                replaced(DocPath.set(doc, "retouch.spots", Self.json(list)))
                selectSpot(list.count - 1)
            } catch {
                failed(error)
            }
        }
    }

    /// Size (1 to 100) or Soft edge (0 to 1), of the selected spot and of the next one. A gesture round it is one commit.
    func setBrush(size: Double? = nil, feather: Double? = nil) {
        // A spot larger than the slider shows as 100, and 100 again leaves it as it is.
        let r = size.map { RetouchLayout.radius(size: $0.rounded()) }
        let same = r.map(RetouchLayout.size(radius:)) == RetouchLayout.size(radius: retouchBrush.r)
        setBrush(r: same ? nil : r, feather: feather)
    }

    func setBrush(r: Double?, feather: Double?) {
        var brush = retouchBrush
        if let r { brush.r = r }
        if let feather { brush.feather = min(1, max(0, feather)) }
        guard brush != retouchBrush else { return }
        nextBrush = brush
        guard let i = retouchAt, disabled == nil else { return }
        var list = spots
        let s = list[i]
        list[i] = Spot(feather: brush.feather, kind: s.kind, r: brush.r, sx: s.sx, sy: s.sy, x: s.x, y: s.y)
        // The ring follows at once; the core's own answer comes with the commit.
        let grow = brush.r / s.r
        if let shown = retouchMarks, shown.marks.indices.contains(i) {
            var marks = shown.marks
            marks[i] = RetouchLayout.resized(marks[i], by: grow)
            retouchMarks = RetouchMarks(marks: marks, oh: shown.oh, ow: shown.ow)
        }
        if let drag = spotDrag, drag.index == i {  // the keys during a drag of this spot, which goes on
            let b = drag.base
            spotDrag?.base = Spot(feather: brush.feather, kind: b.kind, r: brush.r, sx: b.sx, sy: b.sy, x: b.x, y: b.y)
            spotDrag?.mark = RetouchLayout.resized(drag.mark, by: grow)
            spotDrag?.now = list[i]
        }
        putPath("retouch.spots", Self.json(list))
        schedule.change(at: now())
        ticker.run(true)
    }

    /// Removes the spot at `i`, or the selected one.
    func removeSpot(_ i: Int? = nil) {
        endSpotDrag()
        var list = spots
        guard retouching, disabled == nil, let i = i ?? retouchAt, list.indices.contains(i) else { return }
        let picked = retouchAt
        selectSpot(nil)
        list.remove(at: i)
        // The other rings keep their spots until the core answers.
        if let shown = retouchMarks, shown.marks.indices.contains(i) {
            var marks = shown.marks
            marks.remove(at: i)
            retouchMarks = RetouchMarks(marks: marks, oh: shown.oh, ow: shown.ow)
        }
        replaced(DocPath.set(doc, "retouch.spots", Self.json(list)))
        if let picked, picked != i { pickedSpot = picked > i ? picked - 1 : picked }
    }

    func clearSpots() {
        endSpotDrag()
        guard retouching, disabled == nil, !spots.isEmpty else { return }
        retouchVisit += 1  // a click the core has not answered yet is reset too
        selectSpot(nil)
        retouchMarks = retouchMarks.map { RetouchMarks(marks: [], oh: $0.oh, ow: $0.ow) }
        replaced(DocPath.setOp(doc, "retouch", nil))
    }

    /// A drag begins on a ring.
    func beginSpotDrag(_ hit: RetouchLayout.Hit) {
        let list = spots
        guard retouching, disabled == nil, spotDrag == nil, let marks = retouchMarks?.marks, marks.count == list.count,
            list.indices.contains(hit.index)
        else { return }
        spotDrag = SpotDrag(
            index: hit.index, part: hit.part, base: list[hit.index], mark: marks[hit.index], now: list[hit.index])
        gesture(true)
    }

    /// The whole drag so far, in points. The rings follow at once, the document as the core answers.
    func moveSpotDrag(_ by: CGSize) {
        guard let drag = spotDrag, let map = retouchMap, let shown = retouchMarks, shown.marks.indices.contains(drag.index)
        else { return }
        let source = drag.part == .source
        let (u, v) = (source ? drag.mark.su ?? 0 : drag.mark.u, source ? drag.mark.sv ?? 0 : drag.mark.v)
        let from = map.point(u: u, v: v)
        let to = map.fraction(CGPoint(x: from.x + by.width, y: from.y + by.height))
        let want = CGPoint(x: min(1, max(0, to.x)), y: min(1, max(0, to.y)))
        var marks = shown.marks
        marks[drag.index] = RetouchLayout.moved(drag.mark, drag.part, du: want.x - u, dv: want.y - v)
        retouchMarks = RetouchMarks(marks: marks, oh: shown.oh, ow: shown.ow)
        spotDrag?.want = want
        pumpSpotDrag()
    }

    /// The pointer was released: the commit waits for the last place.
    func releaseSpotDrag() {
        spotDrag?.released = true
        pumpSpotDrag()
    }

    private func endSpotDrag() {
        guard spotDrag != nil else { return }
        spotDrag = nil
        gesture(false)
        marksKey = nil  // the rings moved by hand; asked again also when the document stayed as it was
        fetchMarks()
    }

    private func pumpSpotDrag() {
        guard let drag = spotDrag, !drag.busy else { return }
        guard let want = drag.want, let client, let session else {
            if drag.released { endSpotDrag() }
            return
        }
        spotDrag?.want = nil
        spotDrag?.busy = true
        let (id, text) = (drag.id, doc.text())
        Task {
            var place: RetouchPoint?
            do {
                place = try await client.previewRetouchPoint(
                    RetouchPointReq(docJson: text, session: session, u: want.x, uncropped: false, v: want.y))
            } catch {
                failed(error)
            }
            // Read again: it may have ended, or its spot been resized, meanwhile.
            guard let drag = spotDrag, drag.id == id else { return }
            spotDrag?.busy = false
            if let place {
                var list = spots
                // An undo took the spot away under the pointer.
                guard list.indices.contains(drag.index), list[drag.index] == drag.now else { return endSpotDrag() }
                let next = RetouchLayout.moved(drag.base, drag.part, to: place)
                spotDrag?.now = next
                list[drag.index] = next
                putPath("retouch.spots", Self.json(list))
                schedule.change(at: now())
                ticker.run(true)
            }
            pumpSpotDrag()
        }
    }

    private func marksKey(_ session: SessionId) -> MarksKey {
        MarksKey(session: session, ops: ["retouch", "geometry", "optics"].map { DocPath.op(doc, $0) })
    }

    /// Asks where the spots lie when they or the photo's shape changed; one request at a time, not during a drag.
    func fetchMarks() {
        guard retouching, spotDrag == nil, !marksBusy, let client, let session else { return }
        let key = marksKey(session)
        guard key != marksKey else { return }
        marksBusy = true
        // One more spot, in the middle and not kept, tells how large a radius is on the shown photo.
        // ponytail: one scale for the whole photo; under strong perspective or manual distortion the brush is a little off near the edges.
        let list = spots
        let probe = Spot(feather: 0, kind: .redEye, r: 0.1, sx: nil, sy: nil, x: 0.5, y: 0.5)
        let asked = list.count < RetouchLayout.most ? list + [probe] : list
        let text = DocPath.set(doc, "retouch.spots", Self.json(asked)).text()
        Task {
            do {
                let got = try await client.previewRetouchMarks(
                    RetouchMarksReq(docJson: text, session: session, uncropped: false))
                // An answer about an older list would put rings on the wrong spots; it is asked again below.
                if self.session == session, spotDrag == nil, marksKey(session) == key {
                    marksKey = key
                    if let last = got.marks.last, let spot = asked.last { brushUnit = last.r / spot.r }
                    retouchMarks = RetouchMarks(marks: Array(got.marks.prefix(list.count)), oh: got.oh, ow: got.ow)
                }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
                marksKey = key  // the render's own catch reopens the session, which asks again
            } catch {
                marksKey = key  // not asked again until something changes
                failed(error)
            }
            marksBusy = false
            fetchMarks()  // the document may have changed meanwhile
        }
    }
}
