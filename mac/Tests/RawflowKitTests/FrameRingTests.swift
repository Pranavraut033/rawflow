// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A8 (reader half) and S14-A32: FrameRing's copy-out and its validation of the reply and the slot.
import Foundation
import Testing

@testable import RawflowKit

/// The frames of a copy, or nil when it was dropped.
private func framesOf(_ copy: FrameCopy) -> CopiedFrames? {
    if case .frames(let f) = copy { return f }
    return nil
}

/// The drop reason of a copy, or nil when it gave frames.
private func dropOf(_ copy: FrameCopy) -> FrameDrop? {
    if case .dropped(let why) = copy { return why }
    return nil
}

@Test
func s14_a8_frame_ring_tear_dropped() throws {
    let file = try RingFile()
    let ring = try FrameRing(path: file.url.path, slots: file.slots, slotBytes: file.slotBytes)
    var payload = RingFile.frame(requestId: 41, session: 2, w: 8, h: 6, fill: 0xab)
    (payload[26], payload[27]) = (0b10, 0b101)  // nobody found; masks 0 and 2 left out
    try file.write(slot: 1, gen: 2, len: payload.count, payload: payload)
    func read(gen: Int) -> FrameCopy {
        ring.copyOut(
            slot: 1, gen: gen, len: payload.count, count: 1, width: 8, height: 6, kind: 0, requestId: 41,
            session: 2)
    }

    // A slot whose gen matches is copied: the bytes are the payload, and the header is walked.
    let copied = try #require(framesOf(read(gen: 2)))
    #expect(copied.bytes == payload)
    #expect(
        copied.frames == [
            RingFrame(
                requestId: 41, session: 2, width: 8, height: 6, kind: 0, backend: 1, embedded: false,
                skippedMasks: 0b101, nobodyFound: true, ms: 2.5, pixelOffset: 32)
        ])

    // A reply whose gen the slot no longer holds (the slot was reused before the copy) is dropped.
    #expect(dropOf(read(gen: 1)) == .torn)

    // The slot is rewritten during the copy (a newer write took it): the second gen check drops it.
    ring.afterCopy = { try? file.setGen(slot: 1, 6) }
    #expect(dropOf(read(gen: 2)) == .torn)
    ring.afterCopy = nil

    // A busy slot (gen 0, a write in progress) never gives a frame, and a reply cannot name gen 0.
    try file.setGen(slot: 1, 0)
    #expect(dropOf(read(gen: 6)) == .torn)
    #expect(dropOf(read(gen: 0)) == .badGen)

    // A tear is logged like a superseded frame (debug), not as an error.
    #expect(FrameDrop.torn.logLevel == .debug)

    // Published again, it reads.
    try file.setGen(slot: 1, 10)
    #expect(framesOf(read(gen: 10))?.bytes == payload)
}

@Test
func s14_a32_malformed_frame_ref_dropped() throws {
    let file = try RingFile()
    let ring = try FrameRing(path: file.url.path, slots: file.slots, slotBytes: file.slotBytes)
    let good = RingFile.frame(requestId: 7, session: 3, w: 4, h: 4)
    var gen: UInt64 = 0

    /// Writes `payload` (with in-slot `len` = `slotLen`, default its size) into slot 0 under a new gen and copies it
    /// out with the reply's fields.
    func check(
        _ payload: [UInt8], slotLen: Int? = nil, slot: Int = 0, len: Int? = nil, count: Int = 1, w: Int = 4,
        h: Int = 4, kind: Int = 0, requestId: Int = 7, session: Int = 3
    ) throws -> FrameCopy {
        gen += 1
        try file.write(slot: 0, gen: gen, len: slotLen ?? payload.count, payload: payload)
        return ring.copyOut(
            slot: slot, gen: Int(gen), len: len ?? payload.count, count: count, width: w, height: h, kind: kind,
            requestId: requestId, session: session)
    }

    let cases: [(String, FrameDrop, () throws -> FrameCopy)] = [
        ("slot 4 of 4", .slotOutOfRange, { try check(good, slot: 4) }),
        ("len 0", .lenOutOfRange, { try check(good, len: 0) }),
        ("len = slot_bytes - 15", .lenOutOfRange, { try check(good, len: file.slotBytes - 15) }),
        ("in-slot len differs", .slotLenMismatch, { try check(good, slotLen: good.count - 4) }),
        ("w 0", .emptyFrame, { try check(RingFile.frame(requestId: 7, session: 3, w: 0, h: 4), w: 0) }),
        (
            "w = h = 2^31", .frameOverflow,
            {
                try check(
                    RingFile.frame(requestId: 7, session: 3, w: 1 << 31, h: 1 << 31, pixels: false),
                    w: 1 << 31, h: 1 << 31)
            }
        ),
        ("count 3, 2 frames", .frameCountMismatch, { try check(good + good, count: 3) }),
        ("sizes 1 byte short of len", .truncatedHeader, { try check(good + [0]) }),
        ("first request_id differs", .firstHeaderMismatch, { try check(good, requestId: 8) }),
        ("count 0", .badCount, { try check(good, count: 0) }),
        ("frame longer than the bytes left", .frameTooLong, { try check(Array(good.dropLast(4))) }),
        ("2 frames, count 1", .frameCountMismatch, { try check(good + good, count: 1) }),
        ("first w differs", .firstHeaderMismatch, { try check(good, w: 5) }),
        ("first h differs", .firstHeaderMismatch, { try check(good, h: 5) }),
        ("first kind differs", .firstHeaderMismatch, { try check(good, kind: 1) }),
        ("first session differs", .firstHeaderMismatch, { try check(good, session: 4) }),
    ]
    for (name, reason, run) in cases {
        let copy = try run()
        #expect(dropOf(copy) == reason, "\(name)")
        #expect(reason.logLevel == .error, "\(name) logs at error level")
    }

    // A valid FrameRef after them still gives its frame.
    let copied = try #require(framesOf(try check(good)))
    #expect(copied.bytes == good)
    #expect(copied.frames.count == 1)

    // Several frames back to back in one slot (look thumbs) walk by their own headers.
    let three = good + RingFile.frame(requestId: 7, session: 3, w: 2, h: 3) + good
    let walked = try #require(framesOf(try check(three, count: 3)))
    #expect(walked.frames.map(\.pixelOffset) == [32, 32 + 64 + 32, 32 + 64 + 32 + 24 + 32])

    // The map refuses a file shorter than slots × slot_bytes, and a geometry that overflows.
    #expect(throws: FrameRingError.tooShort(size: 4 * 4096, expected: 5 * 4096)) {
        try FrameRing(path: file.url.path, slots: 5, slotBytes: file.slotBytes)
    }
    #expect(throws: FrameRingError.badGeometry(slots: 4, slotBytes: Int.max)) {
        try FrameRing(path: file.url.path, slots: 4, slotBytes: Int.max)
    }
    // A slot size that is not a multiple of 8 would leave `gen` unaligned for its atomic load.
    #expect(throws: FrameRingError.badGeometry(slots: 4, slotBytes: 4092)) {
        try FrameRing(path: file.url.path, slots: 4, slotBytes: 4092)
    }
}
