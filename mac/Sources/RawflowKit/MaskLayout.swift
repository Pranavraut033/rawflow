// SPDX-License-Identifier: GPL-3.0-or-later
// The Masks tool's input maths and words: which handle is under the pointer, what a drag of it makes of the shape, the
// sliders, the brush size and the names in the list. What a mask covers and what may be stored is the core's to say.
import CoreGraphics
import Foundation
import RawflowProtocol

public enum MaskLayout {
    /// The most masks the core keeps in one document (`edit::MAX_MASKS`).
    public static let most = 8

    // MARK: Kinds

    /// A lasso has no Add button: it is drawn from the command line only (`edit local <photo> lasso`).
    public enum Kind: CaseIterable, Sendable { case linear, radial, brush, people, sky, lasso }

    public static func title(_ kind: Kind) -> String {
        switch kind {
        case .linear: "Linear"
        case .radial: "Radial"
        case .brush: "Brush"
        case .people: "People"
        case .sky: "Sky"
        case .lasso: "Lasso"
        }
    }

    /// The tooltip of an Add button.
    public static func help(_ kind: Kind) -> String {
        switch kind {
        case .linear: "A change that fades out along a line"
        case .radial: "A change inside a soft oval"
        case .brush: "Paint where the change goes"
        case .people: "Finds the people in the photo"
        case .sky: "A gradient from the top that keeps to the bright parts. It is listed as Linear"
        case .lasso: "A change inside a drawn loop"
        }
    }

    /// What a mask is called after: its first shape.
    public static func kind(_ mask: LocalMask) -> Kind {
        switch mask.parts.first?.shape {
        case .radial: .radial
        case .brush: .brush
        case .subject: .people
        case .sky: .sky
        case .lasso: .lasso
        case .linear, nil: .linear
        }
    }

    /// "Linear 1", "People 1", "Linear 2": each kind counts by itself.
    public static func names(_ masks: [LocalMask]) -> [String] {
        var seen: [Kind: Int] = [:]
        return masks.map { mask in
            let kind = kind(mask)
            seen[kind, default: 0] += 1
            return "\(title(kind)) \(seen[kind]!)"
        }
    }

    public static func findsPeople(_ mask: LocalMask) -> Bool {
        mask.parts.contains { if case .subject = $0.shape { true } else { false } }
    }

    /// Why a mask is not in the picture; nil when it is. `skipped` is the frame's word for it, `nobody` that the model
    /// found no one in this photo, `model` that the people download is here.
    public static func note(_ mask: LocalMask, skipped: Bool, nobody: Bool, model: Bool) -> String? {
        if findsPeople(mask) {
            if !model { return "Not in the picture: it needs the people download." }
            if nobody { return "No person found. Try Radial or Brush." }
            return skipped ? "Not in the picture: it was made with another people download." : nil
        }
        return skipped ? "Not in the picture: this version cannot find the sky." : nil
    }

    // MARK: Sliders

    public struct Slider: Sendable, Identifiable {
        /// The field of `LocalAdjust`, as `LocalOp.setSlider` takes it.
        public let id: String
        public let label: String
        public let range: ClosedRange<Double>
        public let step: Double
        let field: KeyPath<LocalAdjust, Double?> & Sendable

        public func value(_ mask: LocalMask) -> Double { mask.adjust?[keyPath: field] ?? 0 }
    }

    private static func slider(_ id: String, _ label: String, _ field: KeyPath<LocalAdjust, Double?> & Sendable) -> Slider {
        Slider(id: id, label: label, range: -100...100, step: 1, field: field)
    }

    public static let front = [
        Slider(id: "exposure_ev", label: "Exposure", range: -3...3, step: 0.05, field: \.exposureEv),
        slider("highlights", "Highlights", \.highlights), slider("shadows", "Shadows", \.shadows),
        slider("temp", "Temperature", \.temp),
    ]
    public static let more = [
        slider("contrast", "Contrast", \.contrast), slider("whites", "Whites", \.whites),
        slider("blacks", "Blacks", \.blacks), slider("tint", "Tint", \.tint),
        slider("saturation", "Saturation", \.saturation),
    ]

    // MARK: Brightness range, two of `MaskRange.luma`'s four stops; the outer two are the soft ends.

    /// The brightness, 0 to 1, from which and up to which the mask is full.
    public static func brightness(_ luma: [Double]?) -> (from: Double, to: Double) {
        luma.flatMap { $0.count == 4 ? ($0[1], $0[2]) : nil } ?? (0, 1)
    }

    /// `luma` with one end moved, never past the other. A soft end keeps its width, at least a tenth; all of it is nil.
    public static func luma(_ luma: [Double]?, from: Double? = nil, to: Double? = nil) -> [Double]? {
        let old = luma.flatMap { $0.count == 4 ? $0 : nil } ?? [0, 0, 1, 1]
        let low = from.map { min(max(0, $0), old[2]) } ?? old[1]
        let high = to.map { max(min(1, $0), old[1]) } ?? old[2]
        if low <= 0, high >= 1 { return nil }
        return [max(0, low - max(0.1, old[1] - old[0])), low, high, min(1, high + max(0.1, old[3] - old[2]))]
    }

    // MARK: Brush: size 1 to 100, a radius of up to a quarter of the shown photo's width.

    public static func radius(size: Double) -> Double { min(100, max(1, size)) / 400 }
    public static func size(radius: Double) -> Double { min(100, max(1, (radius * 400).rounded())) }

    // MARK: Handles

    /// A handle of one shape, at its place on the shown photo. Gradient: 0 where it is full, 1 where it ends, 2 between
    /// them, which moves both. Ellipse: 0 its centre, then the ends of `rx`, `ry`, −`rx`, −`ry`.
    public struct Grip: Equatable, Sendable {
        public let part: Int
        public let handle: Int
        public let u: Double
        public let v: Double
    }

    /// The handles of `mask` as the core places them (`preview_local_marks`, one mark per shape).
    public static func grips(_ mask: LocalMask, _ marks: [LocalMark]) -> [Grip] {
        zip(mask.parts, marks).enumerated().flatMap { part, pair -> [Grip] in
            var at = pair.1.handles.filter { $0.count == 2 }
            switch pair.0.shape {
            case .linear where at.count == 2: at.append([(at[0][0] + at[1][0]) / 2, (at[0][1] + at[1][1]) / 2])
            case .radial where at.count == 5: break
            default: return []
            }
            return at.enumerated().map { Grip(part: part, handle: $0, u: $1[0], v: $1[1]) }
        }
    }

    /// The handle nearest to `p`, within the reach of a retouch ring.
    public static func hit(_ p: CGPoint, _ grips: [Grip], map: RetouchMap) -> Grip? {
        func away(_ g: Grip) -> CGFloat {
            let at = map.point(u: g.u, v: g.v)
            return hypot(p.x - at.x, p.y - at.y)
        }
        return grips.min { away($0) < away($1) }.flatMap { away($0) <= RetouchLayout.reach ? $0 : nil }
    }

    /// `shape` with one handle at `p`, a place on the decoded frame, whose height ÷ width is `aspect`. An end of an ellipse
    /// sets its radius and turns the ellipse towards `p`. The core keeps the numbers within what can be stored.
    public static func moved(_ shape: MaskShape, _ handle: Int, to p: LocalPoint, aspect: Double) -> MaskShape {
        switch shape {
        case .linear(let x0, let x1, let y0, let y1):
            let (dx, dy) = (p.x - (x0 + x1) / 2, p.y - (y0 + y1) / 2)
            return switch handle {
            case 0: .linear(x0: p.x, x1: x1, y0: p.y, y1: y1)
            case 1: .linear(x0: x0, x1: p.x, y0: y0, y1: p.y)
            default: .linear(x0: x0 + dx, x1: x1 + dx, y0: y0 + dy, y1: y1 + dy)
            }
        case .radial(let angle, let feather, let rx, let ry, let x, let y):
            guard handle > 0 else { return .radial(angle: angle, feather: feather, rx: rx, ry: ry, x: p.x, y: p.y) }
            // Radii are fractions of the width, so heights are measured in widths too.
            let (dx, dy) = (p.x - x, (p.y - y) * aspect)
            let (r, wide) = (hypot(dx, dy), handle % 2 == 1)
            let turned = atan2(dy, dx) * 180 / .pi - Double(handle - 1) * 90
            return .radial(angle: turned, feather: feather, rx: wide ? r : rx, ry: wide ? ry : r, x: x, y: y)
        case .brush, .lasso, .subject, .sky: return shape
        }
    }
}
