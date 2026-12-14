// SPDX-License-Identifier: GPL-3.0-or-later
// S10 §2.2a fine-tune input: what a slider shows and writes for a `FineField`.
import RawflowProtocol
import Testing

@testable import RawflowKit

private func field(
    _ blend: Blend = .add, base: Double, own: Double? = nil, offset: Double? = nil, unset: Double? = nil,
    ownLo: Double = -100, ownHi: Double = 100, seed: Seed? = nil
) -> FineField {
    FineField(
        base: base, blend: blend, live: true, offset: offset ?? (blend == .add ? base : 0), own: own, ownHi: ownHi,
        ownLo: ownLo, path: "basic.contrast", seed: seed, shown: 0, unset: unset ?? base)
}

@Test
func fineInput_round_trip_on_the_step_grid() {
    let f = field(base: 0.73 * 20)  // 14.6
    for own in stride(from: -100.0, through: 100.0, by: 1) {
        let position = f.shown(own: own, lo: -100)
        #expect(abs(position - (14.6 + own)) < 1e-9)
        #expect(f.own(forPosition: position, lo: -100, hi: 100, step: 1) == own)
    }
}

@Test
func fineInput_pins_a_base_past_the_track() {
    let f = field(base: 150, ownLo: -200, ownHi: 200)
    #expect(f.tick(lo: 0, hi: 100) == 100)
    #expect(f.shown(own: 5, lo: -200) == 155)
    #expect(f.shown(own: nil, lo: -200) == 150)
}

@Test
func fineInput_nudge_starts_from_nil_own() {
    let add = field(base: 14.6)
    #expect(add.nudged(own: nil, steps: 1, step: 1) == 1)
    #expect(add.nudged(own: nil, steps: -10, step: 1) == -10)
    let replace = field(.replace, base: 1.5, ownLo: 0.5, ownHi: 5)
    #expect(replace.nudged(own: nil, steps: 1, step: 0.1) == 1.6)
    #expect(replace.nudged(own: nil, steps: -100, step: 0.1) == 0.5)  // clamped to own_lo
}

@Test
func fineInput_writes_the_seed_only_when_own_is_not_zero() {
    let f = field(base: 0, seed: Seed(path: "basic.split_tone.shadow_hue", value: 210))
    #expect(f.writes(own: 0).map(\.path) == ["basic.contrast"])
    #expect(f.writes(own: 12).map(\.path) == ["basic.contrast", "basic.split_tone.shadow_hue"])
    #expect(f.writes(own: 12).last?.value == 210)
    #expect(field(base: 0).writes(own: 12).count == 1)
}

@Test
func fineInput_floors_the_eight_at_the_track() {
    // own -30 over a preset fade of 40 shows 10; own -30 with no preset shows 0; own may go to -100, the track starts at 0.
    #expect(field(base: 40).shown(own: -30, lo: 0) == 10)
    #expect(field(base: 0).shown(own: -30, lo: 0) == 0)
    // a field whose own range starts at the track's lo is not floored beyond it
    #expect(field(base: 0, ownLo: -100).shown(own: -30, lo: -100) == -30)
    // a position below the preset's part gives a negative own on the grid
    #expect(field(base: 40).own(forPosition: 0, lo: 0, hi: 100, step: 1) == -40)
}

@Test
func fineInput_a11y_text() {
    let f = field(base: 0)
    #expect(f.a11y(total: "12", tick: "10", own: nil) == "12, preset 10")
    #expect(f.a11y(total: "12", tick: "10", own: "+2") == "12, preset 10, this photo +2")
}
