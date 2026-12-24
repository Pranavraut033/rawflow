// SPDX-License-Identifier: GPL-3.0-or-later
import CoreGraphics
import RawflowKit
import Testing

@Test
func toast_pile_folded() {
    // Two older cards peek 10 pt each, as high as the front one; the rest hide behind the third.
    let frames = ToastPile.frames([40, 72, 40, 56, 40], spread: false)
    #expect(frames.map(\.y) == [0, 10, 20, 20, 20])
    #expect(frames.allSatisfy { $0.height == 40 })
    #expect((0..<5).map { ToastPile.scale($0, spread: false) } == [1, 0.95, 0.9, 0.9, 0.9])
    let opacity = (0..<5).map { ToastPile.opacity($0, spread: false) }
    #expect(opacity[0] == 1 && opacity[1] < 1 && opacity[2] < opacity[1] && opacity[2] > 0)
    #expect(opacity[3...].allSatisfy { $0 == 0 })
}

@Test
func toast_pile_spread() {
    let frames = ToastPile.frames([40, 72, 40], spread: true)
    #expect(frames.map(\.y) == [0, 48, 128])
    #expect(frames.map(\.height) == [40, 72, 40])
    #expect((0..<5).allSatisfy { ToastPile.scale($0, spread: true) == 1 && ToastPile.opacity($0, spread: true) == 1 })
    #expect(ToastPile.frames([], spread: true).isEmpty && ToastPile.frames([], spread: false).isEmpty)
}

@Test
func toast_pile_more() {
    #expect(ToastPile.more(0, spread: false) == nil && ToastPile.more(1, spread: false) == nil)
    #expect(ToastPile.more(3, spread: false) == "2 more")
    #expect(ToastPile.more(3, spread: true) == nil)
}

@Test
func toast_pile_clears_the_edit_chrome() {
    // The rail is 44 pt wide, the versions strip 32 pt high under the step bar; "Clear all" fits between the window's top
    // and the pile.
    #expect(ToastPile.leading > 44 && ToastPile.top > ToastPile.stepBar + 32)
    #expect(ToastPile.clearHeight + ToastPile.gap <= ToastPile.top)
}
