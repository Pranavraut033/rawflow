// SPDX-License-Identifier: GPL-3.0-or-later
// The loupe and face close-ups.
import CoreGraphics
import Foundation
import RawflowKit
import struct RawflowProtocol.PreviewHistogramReq
import struct RawflowProtocol.PreviewRenderReq
import struct RawflowProtocol.View
import typealias RawflowProtocol.SessionId

extension EditModel {
    // MARK: Close-ups: a 1:1 loupe under the pointer and a crop of each face the core finds (`preview_faces`).
    // ponytail: both render on the core's main lane (no view-taking command has its own), so they go only while no
    // main render is in flight or an edit is running, one at a time; a superseded one waits for the next change.

    struct CloseFace: Identifiable {
        let id: Int
        /// x0, y0, x1, y1 as fractions of the rendered photo.
        let box: [Double]
        var image: CGImage?
        /// The document the image was rendered for (or tried for).
        var key: String?
    }

    static let loupeSize = CGSize(width: 256, height: 160)
    static let faceSide: CGFloat = 40
    static let mostFaces = 6

    /// The fold is open and its tab on screen, with no tool in the panel's place.
    private var closeupsShown: Bool { closeupsOpen && infoShown }

    func resetCloseups() {
        loupe = nil
        faces = []
        facesKnown = false
        facesFailed = false
        facesDoc = nil
        loupePoint = nil
        loupeDirty = false
    }

    /// Looks again 400 ms after the last change (a drag asks once), and when the fold opens or comes on screen.
    func closeupsSoon() {
        closeupsTimer?.cancel()
        guard closeupsShown else { return }
        closeupsTimer = Task {
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { await refreshCloseups() }
        }
    }

    private func refreshCloseups() async {
        guard closeupsShown, let client, let session, let asked = hash, stored == .ok, !schedule.editing else { return }
        loupeDirty = loupeOn && loupePoint != nil  // the edit changed what is under the pointer
        let text = doc.text()
        if text != facesDoc {
            do {
                let boxes = try await client.previewFaces(PreviewHistogramReq(docJson: text, session: session))
                guard asked == hash, self.session == session else { return }  // the latest photo wins
                // An old crop stays on its tile until the new one is drawn, so tiles do not blink.
                faces = boxes.filter { $0.count == 4 }.prefix(Self.mostFaces).enumerated().map { i, box in
                    CloseFace(id: i, box: box, image: faces.indices.contains(i) ? faces[i].image : nil, key: nil)
                }
                facesDoc = text
                facesKnown = true
                facesFailed = false
            } catch ServeError.ipc(let err) where err.code == .ePreviewSession {
            } catch {
                if asked == hash { facesFailed = true }
                failed(error)
            }
        }
        closePump()
    }

    /// The pointer over the photo, in points from the canvas centre: the loupe follows it. Off the picture or at
    /// nil the last loupe stays.
    func loupeMove(_ p: CGPoint?) {
        guard closeupsShown, loupeOn, let p, !uncropped, let g = geo() else { return }
        let (r, c) = resolve(shownPos, g.o, g.vw, g.vh)
        let u = c[0] + p.x * pointScale / (g.o.w * r)
        let v = c[1] + p.y * pointScale / (g.o.h * r)
        guard (0...1).contains(u), (0...1).contains(v) else { return }
        loupePoint = [u, v]
        loupeDirty = true
        closePump()
    }

    /// The next close-up render: the loupe first, then the faces without a crop of the current document.
    private func closePump() {
        guard closeupsShown, !closeBusy, afterInFlight == 0, !schedule.editing, !uncropped, let session, let g = geo()
        else { return }
        if loupeOn, loupeDirty, let at = loupePoint {
            loupeDirty = false
            let size = Self.loupeSize
            let view = RawflowProtocol.View(
                center: at, viewport: [Int(size.width * pointScale), Int(size.height * pointScale)], zoom: .ratio(1))
            closeRender(session, doc.text(), view) { [self] in if let image = $0 { loupe = image } }
            return
        }
        guard let text = facesDoc, let i = faces.firstIndex(where: { $0.key != text }) else { return }
        let b = faces[i].box
        let side = Int(Self.faceSide * pointScale)
        // The face box fills about two thirds of the tile.
        let ratio = Double(side) * 0.66 / max(1, (b[2] - b[0]) * g.o.w, (b[3] - b[1]) * g.o.h)
        let view = RawflowProtocol.View(
            center: [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2], viewport: [side, side],
            zoom: .ratio(min(ViewMath.maxZoom, max(ViewMath.minZoom, ratio))))
        closeRender(session, text, view) { [self] image in
            guard faces.indices.contains(i), faces[i].box == b else { return }
            if let image { faces[i].image = image }
            faces[i].key = text  // tried: a failure waits for the next document change
        }
    }

    private func closeRender(
        _ session: SessionId, _ text: String, _ view: RawflowProtocol.View, done: @escaping (CGImage?) -> Void
    ) {
        guard let client else { return }
        closeBusy = true
        Task {
            var image: CGImage?
            do {
                let result = try await client.previewRender { id in
                    PreviewRenderReq(
                        before: false, clipHighlights: false, clipShadows: false, docJson: text, dragging: false,
                        requestId: id, session: session, showMask: nil, uncropped: false, view: view)
                }
                if self.session == session, let copied = result.frames, let f = copied.frames.first,
                    closeLanes.admit(session: f.session, kind: f.kind, requestId: f.requestId)
                {
                    image = Self.image(copied, f)
                }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSuperseded || err.code == .ePreviewSession {
            } catch {
                failed(error)
            }
            closeBusy = false
            if self.session == session { done(image) }
            closePump()
        }
    }

    /// A face tile was clicked: the main view centres on it with the face filling about 60 % of the view.
    func zoomToFace(_ i: Int) {
        guard canZoom, faces.indices.contains(i), let g = geo() else { return }
        let b = faces[i].box
        let z = 0.6 * min(g.vw / max(1, (b[2] - b[0]) * g.o.w), g.vh / max(1, (b[3] - b[1]) * g.o.h))
        setPos(
            z <= fitScale(g.o, g.vw, g.vh) * 1.001
                ? .fit
                : ViewPos(zoom: min(ViewMath.maxZoom, z), center: [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2]))
    }
}
