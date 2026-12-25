// SPDX-License-Identifier: GPL-3.0-or-later
// The crop nudge and Rotate coalescing, driven with fake replies (the reply is whenever the test calls `done`).
// `#expect` cannot call a mutating member, so each call is bound to a constant first.
import Testing

@testable import RawflowKit

private typealias Crop = NudgeQueue<String>

@Test
func nudge_keys_add_up_and_a_drag_replaces() {
    var q = Crop()
    q.add("move", dx: 0.01, dy: 0)
    let first = q.next()
    #expect(first?.ask.dx == 0.01)
    let second = q.next()
    #expect(second == nil)  // one in flight
    q.add("move", dx: 0.01, dy: 0)
    q.add("move", dx: 0.01, dy: 0.02)
    #expect(q.pending?.dx == 0.02 && q.pending?.dy == 0.02)  // keys on one handle add up
    q.add("left", dx: 0.01, dy: 0)
    #expect(q.pending?.dx == 0.01)  // another handle replaces
    q.add("move", dx: 0.1, dy: 0, from: [0, 0, 1, 1])
    q.add("move", dx: 0.2, dy: 0, from: [0, 0, 1, 1])
    #expect(q.pending?.dx == 0.2)  // a drag's latest cumulative delta replaces
    let replied = q.done(first!.token)
    #expect(replied)
    let third = q.next()
    #expect(third?.ask.dx == 0.2)
}

@Test
func confirm_waits_for_the_pending_nudges_to_settle() {
    var q = Crop()
    let now = q.confirm()
    #expect(now)  // nothing pending: at once
    q.add("move", dx: 0.01, dy: 0)
    let a = q.next()!
    q.add("move", dx: 0.01, dy: 0)  // one in flight, one queued
    let waits = q.confirm()
    #expect(!waits)
    var go = q.takeConfirm()
    #expect(!go)
    let doneA = q.done(a.token)
    #expect(doneA)
    go = q.takeConfirm()
    #expect(!go)  // the queued ask still has to go
    let b = q.next()!
    go = q.takeConfirm()
    #expect(!go)
    let doneB = q.done(b.token)
    #expect(doneB)
    go = q.takeConfirm()
    #expect(go)  // settled: the draft is final, and Confirm goes once
    go = q.takeConfirm()
    #expect(!go)
}

@Test
func confirm_waits_when_only_a_request_is_in_flight() {
    var q = Crop()
    q.add("move", dx: 0.01, dy: 0)
    let a = q.next()!
    let now = q.confirm()
    #expect(!now)
    let replied = q.done(a.token)
    #expect(replied)
    let go = q.takeConfirm()
    #expect(go)
}

@Test
func nudge_reset_makes_the_reply_stale() {
    var q = Crop()
    q.add("move", dx: 0.01, dy: 0)
    let old = q.next()!
    q.add("move", dx: 0.01, dy: 0)
    _ = q.confirm()
    q.reset()  // another photo, or Cancel
    #expect(q.pending == nil && !q.confirming && q.settled)
    let stale = q.done(old.token)
    #expect(!stale)  // the old reply is dropped
    q.add("move", dx: 0.05, dy: 0)
    let new = q.next()!  // the new photo's ask does not wait for the old reply
    let staleAgain = q.done(old.token)
    #expect(!staleAgain)
    let fresh = q.done(new.token)
    #expect(fresh)
}

@Test
func rotate_presses_add_up_into_one_follow_up() {
    var q = RotateQueue()
    q.add(1)
    let first = q.next()!
    #expect(first.turns == 1)
    q.add(1)
    q.add(1)
    q.add(-1)
    let blocked = q.next()
    #expect(blocked == nil)  // one in flight
    let replied = q.done(first.token)
    #expect(replied)
    let second = q.next()!
    #expect(second.turns == 1)  // +1 +1 -1 sent as one request
    let repliedAgain = q.done(second.token)
    #expect(repliedAgain)
    let none = q.next()
    #expect(none == nil)
}

@Test
func rotate_presses_that_cancel_send_nothing() {
    var q = RotateQueue()
    q.add(1)
    q.add(-1)
    let sent = q.next()
    #expect(sent == nil)
}

@Test
func rotate_reply_for_a_changed_document_is_asked_again() {
    var q = RotateQueue()
    q.add(-1)
    let sent = q.next()!
    let replied = q.done(sent.token)
    #expect(replied)
    q.add(sent.turns)  // the model found the document changed meanwhile: the same turns, on the current one
    let again = q.next()
    #expect(again?.turns == -1)
}

@Test
func rotate_reset_drops_the_reply_and_the_waiting_turns() {
    var q = RotateQueue()
    q.add(1)
    let old = q.next()!
    q.add(1)
    q.reset()
    let stale = q.done(old.token)
    #expect(!stale)
    let none = q.next()
    #expect(none == nil)
    q.add(1)
    let sent = q.next()
    #expect(sent?.turns == 1)
}

@Test
func confirm_waits_for_the_other_asks_too() {
    var q = Crop()
    let turn = q.hold()
    let waits = q.confirm()
    #expect(!waits && !q.settled)
    q.add("move", dx: 0.01, dy: 0)
    let nudge = q.next()!
    q.forget()  // the turn replaced the frame: its nudge is stale, the wait goes on
    let stale = q.done(nudge.token)
    #expect(!stale && q.confirming && !q.settled)
    let released = q.release(turn)
    let go = q.takeConfirm()
    #expect(released && go)
    let old = q.hold()
    q.reset()
    let late = q.release(old)
    #expect(!late && q.settled)
}
