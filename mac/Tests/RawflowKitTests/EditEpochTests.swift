// SPDX-License-Identifier: GPL-3.0-or-later
// A reply is applied only to the document it was asked of.
import Testing

@testable import RawflowKit

@Test
func epoch_reply_applies_only_while_the_stamp_holds() {
    var e = EditEpoch()
    let stamp = e.stamp(hash: "a")
    #expect(e.accepts(stamp, hash: "a"))
    #expect(!e.accepts(stamp, hash: "b"))  // another photo
    e.bump()  // open, undo, Auto, a slider
    #expect(!e.accepts(stamp, hash: "a"))
    #expect(e.accepts(e.stamp(hash: "a"), hash: "a"))
}
