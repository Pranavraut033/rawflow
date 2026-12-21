// SPDX-License-Identifier: GPL-3.0-or-later
// The kit slider's arithmetic: value and position, the fill, and plain and fine drags.
import Testing

@testable import RawflowKit

/// 200 points of travel for −100…100: one point is one unit.
private let track = SliderTrack(range: -100...100, width: 214)

@Test
func slider_value_and_position_agree() {
    #expect(track.x(of: -100) == 7)
    #expect(track.x(of: 0) == 107)
    #expect(track.x(of: 100) == 207)
    #expect(track.x(of: 500) == 207)
    #expect(track.value(at: 132) == 25)
    #expect(track.value(at: -40) == -100)
    // A range or a width of nothing gives a place, not a NaN.
    #expect(SliderTrack(range: 1...1, width: 214).x(of: 1) == 7)
    #expect(SliderTrack(range: 0...1, width: 0).value(at: 3) == 0)
}

@Test
func slider_fills_from_its_origin() {
    #expect(track.fill(from: 0, to: 25) == 107...132)
    #expect(track.fill(from: 0, to: -25) == 82...107)
    #expect(track.fill(from: 0, to: 0) == 107...107)
    #expect(track.fill(from: -100, to: 0) == 0...107)
}

@Test
func slider_drag_tracks_the_pointer_and_option_is_a_tenth() {
    // On the knob nothing jumps; elsewhere on the track the knob goes to the pointer.
    var drag = SliderDrag(at: 110, value: 0, fine: false, on: track)
    #expect(drag.value == 0)
    #expect(SliderDrag(at: 157, value: 0, fine: false, on: track).value == 50)
    #expect(SliderDrag(at: 157, value: 0, fine: true, on: track).value == 0)

    drag.move(to: 130, fine: false, on: track)
    #expect(drag.value == 20)
    // Option pressed half-way: from here on a tenth, with no jump; released, from where the knob is.
    drag.move(to: 140, fine: true, on: track)
    #expect(abs(drag.value - 21) < 1e-9)
    drag.move(to: 150, fine: false, on: track)
    #expect(abs(drag.value - 31) < 1e-9)
    // Past the end and back: the knob waits for the pointer.
    drag.move(to: 400, fine: false, on: track)
    #expect(drag.value == 100)
    drag.move(to: 150, fine: false, on: track)
    #expect(abs(drag.value - 31) < 1e-9)
}
