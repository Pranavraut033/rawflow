// SPDX-License-Identifier: GPL-3.0-or-later
// The "?" popover's asking, driven with a fake clock. `#expect` cannot call a mutating member, so each call is bound
// to a constant first.
import Testing

@testable import RawflowKit

@Test
func explain_first_ask_at_once_then_one_in_flight() {
    var a = ExplainAsk()
    let token = a.open("basic.exposure_ev")
    let first = a.next(at: 10)
    #expect(first == token)
    let second = a.next(at: 11)
    #expect(second == nil)  // one in flight
    #expect(a.busy)
    let shown = a.done(token)
    #expect(shown)
    #expect(!a.busy)
}

@Test
func explain_later_asks_wait_for_quiet() {
    var a = ExplainAsk()
    let token = a.open("curve")
    _ = a.next(at: 0)
    _ = a.done(token)
    a.changed(at: 1)
    a.changed(at: 1.2)  // a drag keeps pushing the ask back
    let early = a.next(at: 1.4)
    #expect(early == nil)
    #expect(a.remaining(at: 1.4)! > 0.04)
    let late = a.next(at: 1.46)
    #expect(late == token)
}

@Test
func explain_change_before_the_first_ask_keeps_it_at_once() {
    var a = ExplainAsk()
    let token = a.open("curve")
    a.changed(at: 5)
    let first = a.next(at: 5)
    #expect(first == token)
}

@Test
func explain_superseded_asks_again_after_quiet() {
    var a = ExplainAsk()
    let token = a.open("curve")
    _ = a.next(at: 0)
    let retry = a.superseded(token, at: 2)
    #expect(retry)
    #expect(a.busy)
    let early = a.next(at: 2.1)
    #expect(early == nil)
    let again = a.next(at: 2.25)
    #expect(again == token)
}

@Test
func explain_reply_for_a_closed_or_other_control_is_dropped() {
    var a = ExplainAsk()
    let old = a.open("curve")
    _ = a.next(at: 0)
    a.close()
    #expect(!a.busy)
    let closed = a.done(old)
    #expect(!closed)
    let fresh = a.open("basic.hsl")
    _ = a.next(at: 1)
    let stale = a.done(old)  // a reply of the first popover arrives late
    #expect(!stale)
    #expect(fresh != old)
    let superseded = a.superseded(old, at: 1)
    #expect(!superseded)
}

@Test
func explain_reopen_waits_for_the_request_in_flight() {
    var a = ExplainAsk()
    let old = a.open("curve")
    _ = a.next(at: 0)
    let fresh = a.open("basic.hsl")
    let blocked = a.next(at: 1)
    #expect(blocked == nil)  // one in flight, even for a popover that is gone
    let dropped = a.done(old)
    #expect(!dropped)
    let sent = a.next(at: 1)
    #expect(sent == fresh)
}
