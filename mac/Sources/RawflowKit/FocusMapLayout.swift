// SPDX-License-Identifier: GPL-3.0-or-later
// Maps a core `FocusMap` sharpness grid to rects inside the displayed photo rect.
// Layout maths only: sharpness scores are computed in the core.
import CoreGraphics
import struct RawflowProtocol.FocusMap

public enum FocusMapLayout {
    /// Returns the rects (in `photoRect`'s coordinate space) for every row-major cell in `map`
    /// whose sharpness score is `>= threshold`. Empty when dimensions or `photoRect` are non-positive.
    public static func sharpRects(
        in map: FocusMap,
        photoRect: CGRect,
        threshold: Double? = nil
    ) -> [CGRect] {
        // The core says which tiles are this photo's in-focus ones (`FocusMap.sharp`).
        let threshold = threshold ?? map.sharp ?? 1.5  // an older core sends none: its floor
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
