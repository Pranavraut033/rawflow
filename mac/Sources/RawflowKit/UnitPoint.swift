// SPDX-License-Identifier: GPL-3.0-or-later
// Where a click landed on the fitted photo, as a fraction of it: input mapping for the white balance picker.
import CoreGraphics

/// `p` inside `rect` as (u, v) in 0...1; a point outside the rect, or a rect with no size, is clamped.
public func unitPoint(_ p: CGPoint, in rect: CGRect) -> CGPoint {
    guard rect.width > 0, rect.height > 0 else { return CGPoint(x: 0.5, y: 0.5) }
    return CGPoint(
        x: min(1, max(0, (p.x - rect.minX) / rect.width)), y: min(1, max(0, (p.y - rect.minY) / rect.height)))
}

/// `unitPoint` with y up: 0 is the bottom edge of `rect`, 1 the top (the tone curve graph's output axis).
public func unitPointFlipped(_ p: CGPoint, in rect: CGRect) -> CGPoint {
    let u = unitPoint(p, in: rect)
    return CGPoint(x: u.x, y: 1 - u.y)
}
