// SPDX-License-Identifier: GPL-3.0-or-later
// Maps a core `FocusMap` sharpness grid to rects inside the displayed photo rect.
// Layout maths only: sharpness scores are computed in the core.
import CoreGraphics
import struct RawflowProtocol.FocusMap

public enum FocusMapLayout {
    /// Sharpness threshold at or above which a grid cell is marked as sharp.
    public static let defaultThreshold = 2.0

    /// Returns the rects (in `photoRect`'s coordinate space) for every row-major cell in `map`
    /// whose sharpness score is `>= threshold`. Empty when dimensions or `photoRect` are non-positive.
    public static func sharpRects(
        in map: FocusMap,
        photoRect: CGRect,
        threshold: Double = defaultThreshold
    ) -> [CGRect] {
        guard map.cols > 0, map.rows > 0, photoRect.width > 0, photoRect.height > 0 else { return [] }
        let cellW = photoRect.width / CGFloat(map.cols)
        let cellH = photoRect.height / CGFloat(map.rows)
        let count = min(map.scores.count, map.cols * map.rows)
        var rects: [CGRect] = []
        rects.reserveCapacity(count)
        for idx in 0..<count where map.scores[idx] >= threshold {
            let row = idx / map.cols
            let col = idx % map.cols
            rects.append(
                CGRect(
                    x: photoRect.minX + CGFloat(col) * cellW,
                    y: photoRect.minY + CGFloat(row) * cellH,
                    width: cellW,
                    height: cellH
                ))
        }
        return rects
    }
}
