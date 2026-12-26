// SPDX-License-Identifier: GPL-3.0-or-later
// The retouch tool's input and drawing maths: where the core's marks sit on the canvas, what a click hits, the Size
// slider's scale and the names in the spots list. Where a place on the photo lies in the file is the core's to say.
import CoreGraphics
import RawflowProtocol

/// The shown output on the canvas: fractions of the output (`u`, `v`) to and from points of the canvas.
public struct RetouchMap: Equatable, Sendable {
    /// Points on screen for one pixel of the output.
    public let scale: Double
    private let out: Out
    private let centre: [Double]
    private let middle: CGPoint

    /// `vw`, `vh` and `dpr` as in `ViewMath`: the canvas in device pixels, and those per point.
    public init(out: Out, pos: ViewPos, vw: Double, vh: Double, dpr: Double) {
        let (r, c) = resolve(pos, out, vw, vh)
        // The canvas fits a frame smaller than itself (`scaledToFit`), so a zoom below Fit is drawn as Fit.
        scale = max(r, fitScale(out, vw, vh)) / dpr
        self.out = out
        centre = c
        middle = CGPoint(x: vw / dpr / 2, y: vh / dpr / 2)
    }

    public func point(u: Double, v: Double) -> CGPoint {
        CGPoint(x: middle.x + (u - centre[0]) * out.w * scale, y: middle.y + (v - centre[1]) * out.h * scale)
    }

    /// The place under `p`; outside 0...1 it is off the photo.
    public func fraction(_ p: CGPoint) -> CGPoint {
        CGPoint(x: centre[0] + (p.x - middle.x) / (out.w * scale), y: centre[1] + (p.y - middle.y) / (out.h * scale))
    }

    /// A mark's radius (a fraction of the output's width) in points.
    public func radius(_ r: Double) -> CGFloat { r * out.w * scale }
}

public enum RetouchLayout {
    /// The most spots the core keeps in one document (`edit::MAX_SPOTS`).
    public static let most = 64
    /// A spot smaller than this on screen is still this easy to hit, in points.
    static let reach: CGFloat = 10

    // MARK: Size, 1 to 100: a thousandth of the photo's width each, from the core's smallest radius (0.001) up.

    public static func radius(size: Double) -> Double { min(100, max(1, size)) / 1000 }
    public static func size(radius: Double) -> Double { min(100, max(1, (radius * 1000).rounded())) }
    /// The radius after one press of `[` or `]`: a tenth of the size more or less, at least one. A spot made elsewhere can
    /// be larger than size 100: it steps down from its own radius, and never up.
    public static func step(radius: Double, by direction: Double) -> Double {
        if direction > 0, radius >= Self.radius(size: 100) { return radius }
        let size = (radius * 1000).rounded()
        let next = max(1, size + direction * max(1, (size / 10).rounded()))
        return (direction > 0 ? min(100, next) : next) / 1000
    }

    // MARK: Hits

    public enum Part: Sendable { case target, source }

    public struct Hit: Equatable, Sendable {
        public let index: Int
        public let part: Part

        public init(index: Int, part: Part) {
            self.index = index
            self.part = part
        }
    }

    /// The circle under `p`. The selected spot wins, then a target over a source, then the later spot, which is drawn
    /// above. Where a spot's own two circles overlap, the nearer centre wins.
    public static func hit(_ p: CGPoint, marks: [RetouchMark], map: RetouchMap, selected: Int?) -> Hit? {
        let hits = marks.enumerated().compactMap { i, mark -> Hit? in
            let reach = max(reach, map.radius(mark.r))
            func distance(_ u: Double, _ v: Double) -> CGFloat {
                let c = map.point(u: u, v: v)
                return hypot(p.x - c.x, p.y - c.y)
            }
            let target = distance(mark.u, mark.v)
            let source = mark.su.flatMap { u in mark.sv.map { distance(u, $0) } } ?? .infinity
            guard min(target, source) <= reach else { return nil }
            return Hit(index: i, part: source < target ? .source : .target)
        }
        return hits.first { $0.index == selected } ?? hits.last { $0.part == .target } ?? hits.last
    }

    // MARK: Spots

    /// "Heal 1", "Red-eye 1", "Heal 2": each kind counts by itself.
    public static func names(_ kinds: [SpotKind]) -> [String] {
        var seen: [SpotKind: Int] = [:]
        return kinds.map { kind in
            seen[kind, default: 0] += 1
            return "\(title(kind)) \(seen[kind]!)"
        }
    }

    public static func title(_ kind: SpotKind) -> String {
        switch kind {
        case .heal: "Heal"
        case .redEye: "Red-eye"
        case .clone: "Clone"
        }
    }

    /// The tool's modes, in the order of its tabs.
    public static let modes: [SpotKind] = [.heal, .clone, .redEye]

    /// The mode `by` tabs further along, or the last one there is.
    public static func mode(_ kind: SpotKind, by: Int) -> SpotKind {
        modes[min(modes.count - 1, max(0, (modes.firstIndex(of: kind) ?? 0) + by))]
    }

    /// The tooltip of a mode's tab.
    public static func help(_ kind: SpotKind) -> String {
        switch kind {
        case .heal: "Cover a blemish with a clean part of the photo, matched to the colour and light around it"
        case .clone: "Copy a part of the photo exactly as it is. Unlike Heal, it does not match colour or light"
        case .redEye: "Take the red out of an eye"
        }
    }

    /// `spot` with one circle at `p`. A target takes its source along by the same distance; the source stays on the photo.
    public static func moved(_ spot: Spot, _ part: Part, to p: RetouchPoint) -> Spot {
        func along(_ source: Double?, _ by: Double) -> Double? { source.map { min(1, max(0, $0 + by)) } }
        return switch part {
        case .target:
            Spot(
                feather: spot.feather, kind: spot.kind, r: spot.r, sx: along(spot.sx, p.x - spot.x),
                sy: along(spot.sy, p.y - spot.y), x: p.x, y: p.y)
        case .source:
            Spot(feather: spot.feather, kind: spot.kind, r: spot.r, sx: p.x, sy: p.y, x: spot.x, y: spot.y)
        }
    }

    /// `mark` with its radius `grow` times as large, before the core answers.
    public static func resized(_ mark: RetouchMark, by grow: Double) -> RetouchMark {
        RetouchMark(r: mark.r * grow, su: mark.su, sv: mark.sv, u: mark.u, v: mark.v)
    }

    /// `mark` with one circle moved by (du, dv), as `moved` moves the spot: what a drag shows before the core answers.
    public static func moved(_ mark: RetouchMark, _ part: Part, du: Double, dv: Double) -> RetouchMark {
        let target = part == .target
        return RetouchMark(
            r: mark.r, su: mark.su.map { $0 + du }, sv: mark.sv.map { $0 + dv }, u: mark.u + (target ? du : 0),
            v: mark.v + (target ? dv : 0))
    }
}
