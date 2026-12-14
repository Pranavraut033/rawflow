// SPDX-License-Identifier: GPL-3.0-or-later
// Fine-tune slider input (S10 §2.2a): what a slider shows and writes for a `FineField`, the core's per-field values of
// a document over its preset. The front end writes only the photo's own value; the preset stays live in the core.
import RawflowProtocol

public enum FineInput {
    /// Clamps to the range and snaps to the step from `lo`; rounded to 1e-6 so 0.05 steps stay short in the JSON.
    public static func snap(_ v: Double, lo: Double, hi: Double, step: Double) -> Double {
        let stepped = step > 0 ? lo + ((v - lo) / step).rounded() * step : v
        return (min(hi, max(lo, stepped)) * 1e6).rounded() / 1e6
    }
}

extension FineField {
    /// The total the render uses for the photo's `own` (nil = absent): the slider position and the value text.
    /// `lo` is the track's low end. ponytail: a field whose own range goes below the track (the eight 0..100
    /// add-fields) has its total floored at the track's `lo`; the core floors those at 0 (S01 §3.3, S10 §2.2a).
    public func shown(own: Double?, lo: Double) -> Double {
        let total = own.map { offset + $0 } ?? unset
        return ownLo < lo ? max(total, lo) : total
    }

    /// The own value for a slider `pos` (or a typed total): `add` subtracts the preset's part, the others take
    /// it as is; snapped to the step from the track's `lo` and clamped to the own range. `hi` is the track's end;
    /// a typed total may pass it, so it is not clamped here.
    public func own(forPosition pos: Double, lo: Double, hi: Double, step: Double) -> Double {
        let raw = blend == .add ? pos - offset : pos
        let onGrid = step > 0 ? lo + ((raw - lo) / step).rounded() * step : raw  // own may sit below the track's lo
        return FineInput.snap(onGrid, lo: ownLo, hi: ownHi, step: 0)
    }

    /// The own value `steps` panel steps from the current one: `add` counts from its own (0 when absent), the
    /// others from what they show. Clamped to the own range.
    public func nudged(own: Double?, steps: Int, step: Double) -> Double {
        let from = blend == .add ? own ?? 0 : shown(own: own, lo: -.infinity)
        return FineInput.snap(from + Double(steps) * step, lo: ownLo, hi: ownHi, step: 0)
    }

    /// Where the preset alone sits on the track; past the end it pins there.
    public func tick(lo: Double, hi: Double) -> Double { min(hi, max(lo, base)) }

    /// What one change writes: the field's own, and the seed (a split saturation's hue) once own is not 0.
    public func writes(own: Double) -> [(path: String, value: Double)] {
        var out = [(path: path, value: own)]
        if own != 0, let seed { out.append((path: seed.path, value: seed.value)) }
        return out
    }

    /// The spoken value, from numbers the caller has formatted; `own` is the photo's signed part, if it has one.
    public func a11y(total: String, tick: String, own: String?) -> String {
        "\(total), preset \(tick)" + (own.map { ", this photo \($0)" } ?? "")
    }
}
