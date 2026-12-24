// SPDX-License-Identifier: GPL-3.0-or-later
// Where each toast lies (`design/BRAND.md`): folded, the newest in front and two older ones peeking out below it;
// spread, a list. `depth` counts from the newest, 0. Lengths are points.
import CoreGraphics

public enum ToastPile {
    /// Toasts kept; the oldest goes when one more comes.
    public static let most = 5
    /// Cards seen in the folded pile.
    static let shown = 3
    /// How far each older card shows below the one before it.
    static let peek: CGFloat = 10
    /// How much smaller each older card is.
    static let step: CGFloat = 0.05
    /// Between cards when spread, and under "Clear all".
    public static let gap = Scale.Space.s
    public static let width: CGFloat = 380
    public static let clearHeight: CGFloat = 28
    /// Past Edit's tool rail (44 wide) and under its step bar and versions strip, the same in every view. "Clear all" fits
    /// above the pile within `top`, so the cards stay under the pointer when they spread.
    public static let leading: CGFloat = 44 + Scale.Space.l
    public static let top: CGFloat = stepBar + 1 + 32 + Scale.Space.s
    /// The height of a trip's step bar, the first thing under the toolbar.
    public static let stepBar: CGFloat = 40

    /// Each card's top and height, newest first, from the heights they ask for. Folded, every card is as high as the
    /// front one, so an older, longer message does not stick out.
    public static func frames(_ heights: [CGFloat], spread: Bool) -> [(y: CGFloat, height: CGFloat)] {
        guard let front = heights.first else { return [] }
        guard spread else { return heights.indices.map { (CGFloat(min($0, shown - 1)) * peek, front) } }
        var y: CGFloat = 0
        return heights.map { height in
            defer { y += height + gap }
            return (y, height)
        }
    }

    /// From the bottom edge, so a smaller card still shows its whole `peek`.
    public static func scale(_ depth: Int, spread: Bool) -> CGFloat {
        spread ? 1 : 1 - CGFloat(min(depth, shown - 1)) * step
    }

    public static func opacity(_ depth: Int, spread: Bool) -> Double {
        if spread { return 1 }
        return depth < shown ? 1 - Double(depth) * 0.15 : 0
    }

    /// "2 more" under the folded pile: all that lie behind the front card.
    public static func more(_ count: Int, spread: Bool) -> String? {
        count > 1 && !spread ? "\(count - 1) more" : nil
    }
}
