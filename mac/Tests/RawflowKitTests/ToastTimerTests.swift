// SPDX-License-Identifier: GPL-3.0-or-later
import Testing

@testable import RawflowKit

@Test
func toast_timer_schedules_and_dismisses_on_matching_generation() {
    var t = ToastTimer()
    #expect(!t.shouldSchedule)

    t.show("Copied")
    let gen1 = t.generation
    #expect(t.shouldSchedule)
    #expect(ToastTimer.duration == 4.0)

    t.show("Pasted")
    #expect(t.generation > gen1)
    let staleFired = t.timerFired(generation: gen1)
    #expect(!staleFired)
    #expect(t.text == "Pasted")

    let fired = t.timerFired(generation: t.generation)
    #expect(fired)
    #expect(t.text == nil)
    #expect(!t.shouldSchedule)
}

@Test
func toast_timer_pauses_on_hover_and_restarts_on_leave() {
    var t = ToastTimer()
    t.show("Saved")
    let genBefore = t.generation

    t.setHovered(true)
    #expect(!t.shouldSchedule)
    let hoverFired = t.timerFired(generation: genBefore)
    #expect(!hoverFired)
    #expect(t.text == "Saved")

    t.setHovered(false)
    #expect(t.shouldSchedule)
    #expect(t.generation > genBefore)
    let staleFired = t.timerFired(generation: genBefore)
    #expect(!staleFired)
    let fired = t.timerFired(generation: t.generation)
    #expect(fired)
    #expect(t.text == nil)
}

@Test
func toast_timer_dismiss_clears_state_and_hover() {
    var t = ToastTimer()
    t.show("Hello")
    t.setHovered(true)
    t.dismiss()
    #expect(t.text == nil)
    #expect(!t.hovered)
    #expect(!t.shouldSchedule)
}
