// SPDX-License-Identifier: GPL-3.0-or-later
// Zoom and pan, and the before and split views.
import RawflowKit
import struct RawflowProtocol.Geometry
import struct RawflowProtocol.View

extension EditModel {
    // MARK: Zoom and pan (Tauri `session.ts`): the arithmetic is `ViewMath.swift`.

    /// What a render asks for: Fit while the crop tool or the picker is on (they sit on the whole picture).
    var shownPos: ViewPos { cropping || picking ? .fit : viewPos }

    func pokeActionBar() { barPoke += 1 }

    /// Zoom and pan are free: a photo is open and no tool is using the whole picture.
    var canZoom: Bool { disabled == nil && !cropping && !picking }
    /// Whether zooming out further is allowed (down to 0.25× Fit).
    var canZoomOut: Bool {
        guard canZoom else { return false }
        guard let g = geo() else { return true }
        let fit = fitScale(g.o, g.vw, g.vh)
        let r = shownPos.zoom ?? fit
        return r > ViewMath.minZoomRatio(fit: fit) * 1.001
    }
    /// Whether the currently shown zoom is larger than Fit (draggable to pan).
    var isZoomedIn: Bool {
        guard let z = shownPos.zoom, let g = geo() else { return false }
        return z > fitScale(g.o, g.vw, g.vh) * 1.001
    }
    /// "Fit" or "NN%" for the action bar.
    var zoomLabel: String { shownPos.zoom.map { "\(Int(($0 * 100).rounded()))%" } ?? "Fit" }

    func wire(_ v: ViewPos) -> RawflowProtocol.View {
        RawflowProtocol.View(center: v.center, viewport: viewport.viewport, zoom: v.zoom.map { .ratio($0) } ?? .fit)
    }

    /// The output size and the viewport in device pixels; nil before the photo's size is known.
    func geo() -> (o: Out, vw: Double, vh: Double)? {
        let g = Geometry(
            crop: DocPath.get(doc, "geometry.crop").flatMap(Self.rect), flipH: nil, flipV: nil,
            horizontal: DocPath.get(doc, "geometry.horizontal")?.number,
            rotate: DocPath.get(doc, "geometry.rotate")?.number.map { Int($0) },
            straighten: DocPath.get(doc, "geometry.straighten")?.number,
            vertical: DocPath.get(doc, "geometry.vertical")?.number)
        guard let o = outSize(meta, g) else { return nil }
        return (o, Double(viewport.viewport[0]), Double(viewport.viewport[1]))
    }

    /// The stand-in for the frame on screen until the one for `shownPos` arrives (scale about its centre, then
    /// shift, in points). Reads the document only while a render is pending, so a drag does not redraw the canvas.
    var standIn: (scale: Double, dx: Double, dy: Double)? {
        guard drawnPos != shownPos, let g = geo() else { return nil }
        return viewTransform(drawnPos, shownPos, g.o, g.vw, g.vh, dpr: pointScale)
    }

    func setPos(_ v: ViewPos) {
        guard v != viewPos else { return }
        viewPos = v
        hoverFrame = nil  // rendered for the old view
        invalidate()
        if let id = hovering { hover(id) }
    }

    /// Z: Fit ↔ 100 %, centred.
    func zoomToggle() {
        guard canZoom else { return }
        pokeActionBar()
        setPos(ViewPos(zoom: viewPos.zoom == nil ? 1 : nil))
    }
    /// A double-click on the photo at (px, py), points from the canvas centre: Fit ↔ 100 % there. Not while a tool has the
    /// photo's clicks.
    func zoomToggle(px: Double, py: Double) {
        guard canZoom, !toolOpen else { return }
        guard let g = geo() else { return zoomToggle() }
        pokeActionBar()
        setPos(zoomToggled(viewPos, g.o, g.vw, g.vh, px: px * pointScale, py: py * pointScale))
    }
    /// ⌘+: Fit → 100 %, else twice as much (snapping to Fit if crossing near it), up to the largest zoom.
    func zoomIn() {
        guard canZoom else { return }
        pokeActionBar()
        guard let z = viewPos.zoom else { return setPos(ViewPos(zoom: 1, center: viewPos.center)) }
        let next = min(ViewMath.maxZoom, z * 2)
        if let g = geo() {
            let fit = fitScale(g.o, g.vw, g.vh)
            if abs(next - fit) <= fit * 0.001 { return setPos(.fit) }
            setPos(ViewPos(zoom: next, center: clampCenter(viewPos.center, g.o, next, g.vw, g.vh)))
        } else {
            setPos(ViewPos(zoom: next, center: viewPos.center))
        }
    }
    /// ⌘−: half as much, down to `ViewMath.minFitFraction` × Fit (centred with margin below Fit).
    func zoomOut() {
        guard canZoom else { return }
        pokeActionBar()
        guard let g = geo() else {
            let next = max(ViewMath.minZoom, (viewPos.zoom ?? 1) / 2)
            return setPos(ViewPos(zoom: next, center: viewPos.center))
        }
        let fit = fitScale(g.o, g.vw, g.vh)
        let r = viewPos.zoom ?? fit
        let next = max(ViewMath.minZoomRatio(fit: fit), r / 2)
        if abs(next - fit) <= fit * 0.001 { return setPos(.fit) }
        setPos(ViewPos(zoom: next, center: clampCenter(viewPos.center, g.o, next, g.vw, g.vh)))
    }

    /// ⌘-scroll or pinch: zoom by `factor` about (px, py), points from the canvas centre.
    func zoomAt(factor: Double, px: Double, py: Double) {
        guard canZoom, let g = geo() else { return }
        pokeActionBar()
        setPos(RawflowKit.zoomAt(viewPos, g.o, g.vw, g.vh, factor: factor, px: px * pointScale, py: py * pointScale))
    }

    /// Scroll or drag: moves the view by (dx, dy) points; nothing at or below Fit.
    /// `force` allows panning while Space is held even if another tool is active.
    func panBy(dx: Double, dy: Double, force: Bool = false) {
        guard (force ? disabled == nil : canZoom), let g = geo() else { return }
        pokeActionBar()
        setPos(RawflowKit.panBy(viewPos, g.o, g.vw, g.vh, dx: dx * pointScale, dy: dy * pointScale))
    }

    func toggleBefore() {
        showBefore.toggle()
        if showBefore { split = false }
        invalidate()
    }

    /// `\` held: the before frame shows from key down to key up (repeats change nothing).
    func holdBefore(_ on: Bool) {
        guard showBefore != on else { return }
        pokeActionBar()
        showBefore = on  // the split, if on, stays on and shows again at key up (`splitShown`)
        invalidate()
    }

    /// The split is drawn unless `\` is held, which shows the before frame whole.
    var splitShown: Bool { split && !showBefore }

    /// The split mode on or off. Turning it on renders a settled after frame, after which the before frame goes. Not while
    /// Retouch or Masks is open: the divider would take the clicks.
    func toggleSplit() {
        guard !toolOpen else { return }
        pokeActionBar()
        split.toggle()
        if split { showBefore = false }
        invalidate()
    }
}
