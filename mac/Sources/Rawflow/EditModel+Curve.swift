// SPDX-License-Identifier: GPL-3.0-or-later
// The tone curve's gestures and its calls to the core.
import Foundation
import RawflowKit
import enum RawflowProtocol.CurveChannel
import enum RawflowProtocol.CurveOp
import enum RawflowProtocol.JSON
import struct RawflowProtocol.CurveEdit
import struct RawflowProtocol.CurveReq

extension EditModel {
    // MARK: Tone curve (Tauri `Composites.tsx` Curve): every point rule is the core's `edit_curve`.

    var curveDragging: Bool { curveDrag != nil }

    struct CurveDrag {
        /// The document the gesture started from: every move is asked of it, so the same pointer gives the same point.
        var base: JSON
        var index: Int?
        var channel: CurveChannel
        /// Keys, not a pointer: no schedule gesture, the commit comes 600 ms after the last key.
        var keys = false
        var released = false
    }

    /// A request is done: the next move goes, then a read that had to wait.
    private func curveFree() {
        curveBusy = false
        curvePump()
        if curveReadWanted, curveDrag == nil, !curveBusy {
            curveReadWanted = false
            curveRead()
        }
    }

    /// The pointer or key gesture on the curve ends without a reply (stale reply, another photo): the schedule's
    /// gesture is released, and nothing waits to be sent.
    func endCurve() {
        if let drag = curveDrag, !drag.keys { gesture(false) }
        curveDrag = nil
        curveWant = nil
        curveTarget = nil
    }

    /// Asks the core for the open channel's points and line (on show, channel change, a document change from outside).
    func curveRead() {
        guard let client, curveDrag == nil else { return }
        guard !curveBusy else {
            curveReadWanted = true
            return
        }
        let (text, channel, version, stamp) = (doc.text(), curveChannel, docVersion, epoch.stamp(hash: hash))
        Task {
            do {
                let r = try await client.editCurve(CurveReq(channel: channel, docJson: text, op: .read))
                guard version == docVersion, epoch.accepts(stamp, hash: hash), channel == curveChannel,
                    curveDrag == nil, !curveBusy
                else { return }
                curveShow(r)
            } catch {
                failed(error)
            }
        }
    }

    private func curveShow(_ r: CurveEdit) {
        curvePoints = r.points
        curveSamples = r.samples
        curveCanAdd = r.canAdd
    }

    func setCurveChannel(_ channel: CurveChannel) {
        guard curveDrag == nil else { return }
        curveChannel = channel
        curveActive = nil
        curveRead()
    }

    /// The reply's document becomes the photo's: drag and keys schedule like a slider, `now` commits at once.
    private func curveApply(_ r: CurveEdit, now commitNow: Bool) {
        curveShow(r)
        guard let next = try? JSON(encoding: r.doc), next != doc else { return }
        doc = next
        syncCurve()
        touched.insert("curve")
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        stampInput()
        pumpThumbs()
        if commitNow { schedule.set(at: now()) } else { schedule.change(at: now()) }
        ticker.run(true)
    }

    /// A press on the graph: on a point (`hit`) it is dragged; on empty graph the core inserts one at `u` first.
    func curveBegin(hit: Int?, at u: CGPoint) {
        guard let client, let hash, disabled == nil, curveDrag == nil, !curveBusy else { return }
        curveDrag = CurveDrag(base: doc, index: hit, channel: curveChannel)
        curveActive = hit
        gesture(true)
        guard hit == nil else { return }
        let (text, channel, stamp) = (doc.text(), curveChannel, epoch.stamp(hash: hash))
        curveBusy = true
        Task {
            do {
                let r = try await client.editCurve(CurveReq(channel: channel, docJson: text, op: .insert(x: u.x, y: u.y)))
                if epoch.accepts(stamp, hash: self.hash), let i = r.index {
                    curveApply(r, now: false)
                    curveDrag?.index = i
                    curveDrag?.base = doc
                    curveActive = i
                } else {
                    curveDrag?.released = true  // refused: nothing to drag
                    curveDrag?.index = nil
                    curveWant = nil
                }
            } catch {
                curveDrag?.released = true
                curveWant = nil
                failed(error)
            }
            curveFree()
        }
    }

    /// The pointer moved while pressed.
    func curveMove(to u: CGPoint) {
        guard curveDrag != nil else { return }
        curveWant = u
        curvePump()
    }

    /// The pointer was released.
    func curveEnd() {
        curveDrag?.released = true
        curvePump()
    }

    /// An arrow key on a focused point: 1/255 (10/255 with ⇧) through `move`; commits 600 ms after the last key.
    func curveKey(_ i: Int, dx: Double, dy: Double) {
        guard disabled == nil, curvePoints.indices.contains(i), curveDrag == nil || curveDrag?.keys == true else {
            return
        }
        if curveDrag == nil { curveDrag = CurveDrag(base: doc, index: i, channel: curveChannel, keys: true) }
        // Keys sent but not answered add up from where they were taking the point; once answered, the point is
        // wherever the core put it (it may have stopped short), so a key starts from there.
        let from = curveTarget ?? CGPoint(x: curvePoints[i][0], y: curvePoints[i][1])
        curveTarget = CGPoint(x: min(1, max(0, from.x + dx)), y: min(1, max(0, from.y + dy)))
        curveWant = curveTarget
        curveActive = i
        curvePump()
    }

    private func curvePump() {
        guard !curveBusy, let client, let drag = curveDrag else { return }
        guard let i = drag.index, let want = curveWant else {
            if drag.released || drag.keys {
                curveDrag = nil
                curveTarget = nil
                if !drag.keys { gesture(false) }
            }
            return
        }
        curveWant = nil
        curveBusy = true
        let (text, stamp) = (drag.base.text(), epoch.stamp(hash: hash))
        Task {
            do {
                let r = try await client.editCurve(
                    CurveReq(channel: drag.channel, docJson: text, op: .move(index: i, x: want.x, y: want.y)))
                if curveDrag != nil, drag.channel == curveChannel {
                    if epoch.accepts(stamp, hash: hash) {
                        curveApply(r, now: false)
                        if curveWant == nil { curveTarget = nil }  // the next key starts from the answered point
                    } else {
                        endCurve()  // the document under the gesture changed
                    }
                }
            } catch {
                failed(error)
            }
            curveFree()
        }
    }

    /// A double press or Delete on an interior point; the core refuses an end point. One commit at once.
    func curveRemove(_ i: Int) {
        curveOp(.remove(index: i))
    }

    /// "Add point" and "Reset" (and remove): the op on the current document, committed at once.
    func curveOp(_ op: CurveOp) {
        guard let client, let hash, disabled == nil, curveDrag == nil, !curveBusy else { return }
        let (text, channel, stamp) = (doc.text(), curveChannel, epoch.stamp(hash: hash))
        curveBusy = true
        Task {
            do {
                let r = try await client.editCurve(CurveReq(channel: channel, docJson: text, op: op))
                if epoch.accepts(stamp, hash: self.hash), channel == curveChannel {
                    curveApply(r, now: true)
                    curveActive = r.index
                }
            } catch {
                failed(error)
            }
            curveFree()
        }
    }
}
