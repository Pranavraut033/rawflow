// SPDX-License-Identifier: GPL-3.0-or-later
// The arithmetic of the kit's slider (`KitSlider`): where a value sits on the track, what the fill covers, and what a
// drag means. In points, with x from the track's left end. Pure, so tests run it without a window.

/// A track of `width` points. The knob's centre stops half a knob from each end.
public struct SliderTrack: Equatable, Sendable {
    public static let knob = 14.0

    let range: ClosedRange<Double>
    let width: Double

    public init(range: ClosedRange<Double>, width: Double) {
        self.range = range
        self.width = width
    }

    private var travel: Double { max(width - Self.knob, 0) }
    private var span: Double { range.upperBound - range.lowerBound }
    /// What one point of pointer movement is worth.
    var perPoint: Double { travel > 0 ? span / travel : 0 }

    func clamp(_ value: Double) -> Double { min(max(value, range.lowerBound), range.upperBound) }

    /// The knob's centre at `value`.
    public func x(of value: Double) -> Double {
        Self.knob / 2 + (span > 0 ? (clamp(value) - range.lowerBound) / span * travel : 0)
    }

    public func value(at x: Double) -> Double { clamp(range.lowerBound + (x - Self.knob / 2) * perPoint) }

    /// The filled part, from `origin` to `value`. An origin at an end of the range fills from the track's very end.
    public func fill(from origin: Double, to value: Double) -> ClosedRange<Double> {
        let start = origin <= range.lowerBound ? 0 : origin >= range.upperBound ? width : x(of: origin)
        let end = x(of: value)
        return min(start, end)...max(start, end)
    }
}

/// One drag. It is measured from an anchor, so the knob stays under the pointer after a pull past the end of the track;
/// turning `fine` on or off moves the anchor to where the knob is, so the knob never jumps.
public struct SliderDrag: Equatable, Sendable {
    /// What a fine (Option) drag moves, of a plain one.
    public static let fineScale = 0.1

    public private(set) var value: Double
    private var anchorX: Double
    private var anchorValue: Double
    private var lastX: Double
    private var fine: Bool

    /// A press at `x`. On the knob, or with `fine`, the value stays; elsewhere on the track the knob jumps there.
    public init(at x: Double, value: Double, fine: Bool, on track: SliderTrack) {
        let held = fine || abs(x - track.x(of: value)) <= SliderTrack.knob / 2
        self.value = held ? track.clamp(value) : track.value(at: x)
        anchorX = x
        anchorValue = self.value
        lastX = x
        self.fine = fine
    }

    public mutating func move(to x: Double, fine: Bool, on track: SliderTrack) {
        if fine != self.fine {
            (anchorX, anchorValue, self.fine) = (lastX, value, fine)
        }
        lastX = x
        value = track.clamp(anchorValue + (x - anchorX) * track.perPoint * (fine ? Self.fineScale : 1))
    }
}
