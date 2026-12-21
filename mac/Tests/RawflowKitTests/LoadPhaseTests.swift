// SPDX-License-Identifier: GPL-3.0-or-later
import Testing

@testable import RawflowKit

@Suite struct LoadPhaseTests {
    @Test func a_fast_load_shows_nothing() {
        var load = LoadPhase()
        #expect(load.stage(at: 0) == .hidden && load.nextChange(after: 0) == nil)
        load.set(loading: true, at: 10)
        #expect(load.stage(at: 10.19) == .hidden)
        #expect(load.nextChange(after: 10) == 10 + LoadPhase.showAfter)
        load.set(loading: false, at: 10.19)
        #expect(load.stage(at: 10.3) == .hidden && load.nextChange(after: 10.19) == nil)
    }

    @Test func skeleton_then_spinner_and_each_stays_500_ms() {
        var load = LoadPhase()
        load.set(loading: true, at: 0)
        #expect(load.stage(at: 0.2) == .skeleton)
        #expect(load.nextChange(after: 0.2) == 3)
        #expect(load.stage(at: 3) == .spinner && load.nextChange(after: 3) == nil)

        var short = load
        short.set(loading: false, at: 0.25)
        #expect(short.stage(at: 0.6) == .skeleton)
        #expect(short.nextChange(after: 0.25) == 0.7)
        #expect(short.stage(at: 0.7) == .hidden)

        var long = load
        long.set(loading: false, at: 3.1)
        #expect(long.stage(at: 3.4) == .spinner && long.stage(at: 3.5) == .hidden)

        // Shown long enough already: it goes at once.
        load.set(loading: false, at: 2)
        #expect(load.stage(at: 2) == .hidden)
    }

    @Test func a_new_load_keeps_a_shown_loader_or_starts_afresh() {
        var load = LoadPhase()
        load.set(loading: true, at: 0)
        load.set(loading: false, at: 0.3)
        var again = load
        again.set(loading: true, at: 0.5)
        #expect(again.stage(at: 0.5) == .skeleton && again.stage(at: 1) == .skeleton)
        load.set(loading: true, at: 5)
        #expect(load.stage(at: 5.1) == .hidden && load.stage(at: 5.2) == .skeleton)
    }

    @Test func stagger_is_capped() {
        #expect(LoadPhase.stagger(0) == 0 && LoadPhase.stagger(1) == 0.04 && LoadPhase.stagger(200) == 0.3)
    }
}
