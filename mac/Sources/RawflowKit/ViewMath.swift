// SPDX-License-Identifier: GPL-3.0-or-later
// Zoom and pan arithmetic for the photo, ported from `app/src/views/edit/viewMath.ts` (S03 `View`: zoom ratio 1.0 =
// 100 %, `center` 0..1 of the cropped output, viewport in device pixels). Pure functions; the Edit view uses them for
// pointer-anchored zoom, pan and the stand-in transform shown until the next render arrives.
import Foundation
import struct RawflowProtocol.Geometry
import struct RawflowProtocol.Meta

public enum ViewMath {
    public static let minZoom = 0.05
    public static let maxZoom = 8.0
    /// Minimum zoom as a fraction of the fit scale (allows zooming out below Fit, centred with margin).
    public static let minFitFraction = 0.25

    public static func minZoomRatio(fit: Double) -> Double {
        max(1e-4, fit * minFitFraction)
    }
}

/// The view asked of the core: `zoom` is a ratio (1 = 100 %), nil = Fit; `center` is 0..1 of the output.
public struct ViewPos: Hashable, Sendable {
    public var zoom: Double?
    public var center: [Double]

    public init(zoom: Double? = nil, center: [Double] = [0.5, 0.5]) {
        self.zoom = zoom
        self.center = center
    }

    public static let fit = ViewPos()
}

/// Output size in pixels.
public struct Out: Hashable, Sendable {
    public var w: Double
    public var h: Double

    public init(w: Double, h: Double) {
        self.w = w
        self.h = h
    }
}

/// v1 straighten's inscribed-crop factor (core geometry.rs `Straighten::new`): output = source × k.
public func inscribe(_ deg: Double, _ ratio: Double) -> Double {
    let r = abs(deg) * Double.pi / 180
    return 1 / (cos(r) + sin(r) * ratio)
}

/// The cropped output's size from the file's size and the geometry, as the core chains it (orientation, rotate,
/// straighten, crop). ponytail: lens distortion and rounding are left out; a few pixels off only shifts the zoom
/// anchor by as much.
public func outSize(_ meta: Meta?, _ g: Geometry) -> Out? {
    guard let meta, meta.width > 0, meta.height > 0 else { return nil }
    var (w, h) = meta.orientation >= 5 ? (Double(meta.height), Double(meta.width)) : (Double(meta.width), Double(meta.height))
    if (g.rotate ?? 0) % 180 != 0 { swap(&w, &h) }
    let s = g.straighten ?? 0
    if abs(s) > 0.01 {
        let k = inscribe(s, max(w, h) / min(w, h))
        (w, h) = (w * k, h * k)
    }
    if let c = g.crop, c.count == 4 { (w, h) = (w * c[2], h * c[3]) }
    return Out(w: w, h: h)
}

public func fitScale(_ o: Out, _ vw: Double, _ vh: Double) -> Double { min(vw / o.w, vh / o.h) }

private func clamp(_ n: Double, _ lo: Double, _ hi: Double) -> Double { min(hi, max(lo, n)) }

/// The centre the core will use: clamped so the visible rectangle stays inside the picture (S03 item 9).
public func clampCenter(_ c: [Double], _ o: Out, _ r: Double, _ vw: Double, _ vh: Double) -> [Double] {
    func axis(_ x: Double, _ size: Double, _ v: Double) -> Double {
        let half = v / (2 * size * r)
        return half >= 0.5 ? 0.5 : clamp(x, half, 1 - half)
    }
    return [axis(c[0], o.w, vw), axis(c[1], o.h, vh)]
}

/// Ratio and clamped centre actually shown for a view.
public func resolve(_ v: ViewPos, _ o: Out, _ vw: Double, _ vh: Double) -> (r: Double, c: [Double]) {
    guard let z = v.zoom else { return (fitScale(o, vw, vh), [0.5, 0.5]) }
    return (z, clampCenter(v.center, o, z, vw, vh))
}

/// Zoom by `factor` keeping the picture point under (px, py) still; px, py in device pixels from the viewport's
/// centre. Allows zooming below Fit down to `ViewMath.minFitFraction` × Fit, centred with margin.
public func zoomAt(
    _ v: ViewPos, _ o: Out, _ vw: Double, _ vh: Double, factor: Double, px: Double, py: Double
) -> ViewPos {
    let (r, c) = resolve(v, o, vw, vh)
    let fit = fitScale(o, vw, vh)
    let r2 = clamp(r * factor, ViewMath.minZoomRatio(fit: fit), ViewMath.maxZoom)
    if abs(r2 - fit) <= fit * 0.001 { return .fit }
    let u = c[0] + px / (o.w * r)
    let w = c[1] + py / (o.h * r)
    return ViewPos(
        zoom: r2, center: clampCenter([u - px / (o.w * r2), w - py / (o.h * r2)], o, r2, vw, vh))
}

/// A double-click at (px, py), device pixels from the viewport's centre: from Fit to 100 % with the picture point under
/// it kept still, as near as the picture's edge allows; from any other zoom back to Fit.
public func zoomToggled(_ v: ViewPos, _ o: Out, _ vw: Double, _ vh: Double, px: Double, py: Double) -> ViewPos {
    guard v.zoom == nil else { return .fit }
    var to = zoomAt(v, o, vw, vh, factor: 1 / fitScale(o, vw, vh), px: px, py: py)
    to.zoom = 1  // exactly, as Z: the division may miss it by a hair
    return to
}

/// Pan by (dx, dy) device pixels of screen movement (content follows the scroll direction, as Figma).
public func panBy(_ v: ViewPos, _ o: Out, _ vw: Double, _ vh: Double, dx: Double, dy: Double) -> ViewPos {
    guard let z = v.zoom else { return v }
    let (r, c) = resolve(v, o, vw, vh)
    return ViewPos(zoom: z, center: clampCenter([c[0] + dx / (o.w * r), c[1] + dy / (o.h * r)], o, r, vw, vh))
}

/// The transform that makes the frame on screen (rendered for `drawn`) look like `want` until its render arrives:
/// scale about the frame's centre, then shift by (dx, dy) points. `dpr` (the backing scale) turns device pixels
/// into points. Nil when there is nothing to show.
public func viewTransform(
    _ drawn: ViewPos, _ want: ViewPos, _ o: Out, _ vw: Double, _ vh: Double, dpr: Double
) -> (scale: Double, dx: Double, dy: Double)? {
    let a = resolve(drawn, o, vw, vh)
    let b = resolve(want, o, vw, vh)
    let sc = b.r / a.r
    let tx = (a.c[0] - b.c[0]) * o.w * b.r / dpr
    let ty = (a.c[1] - b.c[1]) * o.h * b.r / dpr
    if abs(sc - 1) < 1e-4 && abs(tx) < 0.5 && abs(ty) < 0.5 { return nil }
    return (sc, tx, ty)
}
