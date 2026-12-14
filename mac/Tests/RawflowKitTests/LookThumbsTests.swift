// SPDX-License-Identifier: GPL-3.0-or-later
// The Look thumbnails' schedule: settle, batches of 6, one at a time, a new document asks again.
import Testing

@testable import RawflowKit

private let ids = (1...14).map { "p\($0)" }

@Test
func look_thumbs_settle_then_batches_one_at_a_time() {
    var t = LookThumbs()
    #expect(t.next(key: "a", ids: ids, now: 10).isEmpty)  // the key is new: settling
    #expect(t.next(key: "a", ids: ids, now: 10.39).isEmpty)
    let first = t.next(key: "a", ids: ids, now: 10.4)
    #expect(first == Array(ids.prefix(6)))  // at most 6
    #expect(t.next(key: "a", ids: ids, now: 10.5).isEmpty)  // one at a time
    t.done(first, key: "a")
    let second = t.next(key: "a", ids: ids, now: 10.6)
    #expect(second == Array(ids[6..<12]))
    t.done(second, key: "a")
    let third = t.next(key: "a", ids: ids, now: 10.7)
    #expect(third == ["p13", "p14"])
    t.done(third, key: "a")
    #expect(t.next(key: "a", ids: ids, now: 11).isEmpty)  // nothing missing
}

@Test
func look_thumbs_key_change_restarts_settle_and_asks_again() {
    var t = LookThumbs()
    _ = t.next(key: "a", ids: ids, now: 0)
    let batch = t.next(key: "a", ids: ids, now: 0.5)
    t.done(batch, key: "a")
    #expect(t.next(key: "b", ids: ids, now: 1).isEmpty)  // settling again
    #expect(t.remaining(at: 1.1) > 0.29)
    #expect(t.next(key: "b", ids: ids, now: 1.4) == batch)  // asked again for the new key
}

@Test
func look_thumbs_failed_batch_is_not_retried_until_the_key_changes() {
    var t = LookThumbs()
    let few = ["p1", "p2"]
    _ = t.next(key: "a", ids: few, now: 0)
    let batch = t.next(key: "a", ids: few, now: 0.4)
    #expect(batch == few)
    t.done(batch, key: "a")  // failed
    #expect(t.next(key: "a", ids: few, now: 5).isEmpty)
    #expect(t.next(key: "a", ids: few, now: 50).isEmpty)
    _ = t.next(key: "b", ids: few, now: 60)
    #expect(t.next(key: "b", ids: few, now: 60.4) == few)
}

@Test
func look_thumbs_late_answer_of_an_old_key_marks_nothing() {
    var t = LookThumbs()
    _ = t.next(key: "a", ids: ids, now: 0)
    let batch = t.next(key: "a", ids: ids, now: 0.4)
    _ = t.next(key: "b", ids: ids, now: 0.5)  // the document changed while the batch was out
    t.done(batch, key: "a")
    #expect(t.next(key: "b", ids: ids, now: 0.9) == batch)
}
