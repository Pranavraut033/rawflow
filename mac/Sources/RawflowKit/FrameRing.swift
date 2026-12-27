// SPDX-License-Identifier: GPL-3.0-or-later
// The client side of serve's frame ring (S14 §2.5 items 9-10, §3.3): map the ring file once, read-only, and copy a
// slot out with the double `gen` check. Nothing read from the reply or the slot is trusted: every size is an `Int`
// built with `Int(exactly:)` and every product and sum is overflow-checked, so a bad value drops the frame and
// never traps.
import Darwin
import RawflowAtomic
import Synchronization
import os

/// Why the ring file could not be mapped.
public enum FrameRingError: Error, Equatable {
    /// `slots` or `slot_bytes` from `serve_ready` cannot describe a ring (not positive, not a multiple of 8, so a
    /// slot's `gen` would not be 8-byte aligned for its atomic load, or their product overflows).
    case badGeometry(slots: Int, slotBytes: Int)
    /// `open`, `fstat` or `mmap` failed with this `errno`.
    case system(call: String, errno: Int32)
    /// The file is shorter than `slots × slot_bytes`; mapping it would fault on the missing pages.
    case tooShort(size: Int, expected: Int)
}

/// One frame inside a copied slot: its S09 §3.6 header, and where its RGBA8 pixels start in `CopiedFrames.bytes`.
public struct RingFrame: Equatable, Sendable {
    public let requestId: UInt64
    public let session: UInt64
    public let width: Int
    public let height: Int
    public let kind: UInt8
    public let backend: UInt8
    public let embedded: Bool
    /// Bit `i`: mask `i` of the document is not in the picture. Because nobody was found when the mask looks for people
    /// and `nobodyFound` is set, else because its model is missing.
    public let skippedMasks: UInt8
    public let nobodyFound: Bool
    public let ms: Float
    /// Byte offset of the first pixel in `CopiedFrames.bytes`; the pixels are `width × height × 4` bytes.
    public let pixelOffset: Int
}

/// A slot's payload, copied into memory the client owns, with its walked frame headers.
public struct CopiedFrames: Sendable {
    public let bytes: [UInt8]
    public let frames: [RingFrame]
}

/// Why a frame was dropped. A tear is the slot being reused (debug level, like a superseded frame); every other
/// reason is a malformed reply or slot (error level).
public enum FrameDrop: Equatable, Sendable {
    case slotOutOfRange
    case badCount
    case badGen
    case lenOutOfRange
    /// The slot's `gen` did not equal the reply's before the copy, or changed during it (0 is busy).
    case torn
    case slotLenMismatch
    case truncatedHeader
    case emptyFrame
    case frameOverflow
    case frameTooLong
    case frameCountMismatch
    case firstHeaderMismatch

    public var logLevel: OSLogType { self == .torn ? .debug : .error }
}

public enum FrameCopy: Sendable {
    case frames(CopiedFrames)
    case dropped(FrameDrop)
}

/// The read-only map of one serve process's ring file. A `FrameRing` is bound to that process: on restart the
/// client drops it (which unmaps the file) before it starts the next serve (S14 §2.5 item 11).
public final class FrameRing {
    static let slotHeader = 16
    static let frameHeader = 32

    private let base: UnsafeRawPointer
    private let mapped: Int
    private let slots: Int
    private let slotBytes: Int
    private let log = Logger(subsystem: "rawflow", category: "frames")

    /// Runs between the copy and the second `gen` check. Only tests set it, to rewrite the slot mid-copy (S14-A8).
    var afterCopy: (() -> Void)?

    /// Maps `path` with `PROT_READ` and `MAP_SHARED`. `slots` and `slotBytes` are `serve_ready`'s.
    public init(path: String, slots: Int, slotBytes: Int) throws(FrameRingError) {
        let (total, overflow) = slots.multipliedReportingOverflow(by: slotBytes)
        guard slots >= 1, slotBytes > Self.slotHeader + Self.frameHeader, slotBytes % 8 == 0, !overflow else {
            throw .badGeometry(slots: slots, slotBytes: slotBytes)
        }
        let fd = open(path, O_RDONLY | O_CLOEXEC)
        guard fd >= 0 else { throw .system(call: "open", errno: errno) }
        defer { close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0 else { throw .system(call: "fstat", errno: errno) }
        guard let size = Int(exactly: info.st_size), size >= total else {
            throw .tooShort(size: Int(clamping: info.st_size), expected: total)
        }
        let map = mmap(nil, total, PROT_READ, MAP_SHARED, fd, 0)
        guard let map, map != MAP_FAILED else { throw .system(call: "mmap", errno: errno) }
        base = UnsafeRawPointer(map)
        mapped = total
        self.slots = slots
        self.slotBytes = slotBytes
    }

    deinit {
        munmap(UnsafeMutableRawPointer(mutating: base), mapped)
    }

    /// Copies the frames a `FrameRef` reply names out of the ring (S14 §2.5 item 9), or says why they were dropped.
    /// The arguments are the reply's fields; a dropped frame is logged here and shows nothing new.
    public func copyOut(
        slot: Int, gen: Int, len: Int, count: Int, width: Int, height: Int, kind: Int, requestId: Int, session: Int
    ) -> FrameCopy {
        let result = copy(
            slot: slot, gen: gen, len: len, count: count,
            first: (width, height, kind, requestId, session))
        if case .dropped(let why) = result {
            log.log(
                level: why.logLevel,
                "frame dropped: \(String(describing: why), privacy: .public) slot \(slot) gen \(gen) len \(len)")
        }
        return result
    }

    private func copy(
        slot: Int, gen: Int, len: Int, count: Int, first: (Int, Int, Int, Int, Int)
    ) -> FrameCopy {
        // 1. Validate the reply (item 10).
        guard slot >= 0, slot < slots else { return .dropped(.slotOutOfRange) }
        guard count >= 1 else { return .dropped(.badCount) }
        guard gen >= 1, let want = UInt64(exactly: gen) else { return .dropped(.badGen) }
        guard len >= Self.frameHeader, len <= slotBytes - Self.slotHeader else { return .dropped(.lenOutOfRange) }
        // slot < slots and slots × slotBytes fit in an Int (checked in init), so this cannot overflow.
        let at = slot * slotBytes

        // 2. The slot's gen equals the reply's (an acquire load), then an acquire fence.
        guard readGen(at) == want else { return .dropped(.torn) }
        atomicMemoryFence(ordering: .acquiring)
        // 3. The slot's len equals the reply's; copy len bytes into a buffer the client owns.
        guard Int(exactly: readU64(at + 8)) == len else { return .dropped(.slotLenMismatch) }
        let source = UnsafeRawBufferPointer(start: base + at + Self.slotHeader, count: len)
        let bytes = [UInt8](unsafeUninitializedCapacity: len) { buffer, initialised in
            UnsafeMutableRawBufferPointer(buffer).copyMemory(from: source)
            initialised = len
        }
        afterCopy?()
        // 4. An acquire fence (an acquire load alone does not order the plain copy before it), then gen again: a
        // change means the slot was reused during the copy.
        atomicMemoryFence(ordering: .acquiring)
        guard readGen(at) == want else { return .dropped(.torn) }

        // 5. Validate the frame headers in the copy.
        return walk(bytes, count: count, first: first)
    }

    private func walk(_ bytes: [UInt8], count: Int, first: (Int, Int, Int, Int, Int)) -> FrameCopy {
        var frames: [RingFrame] = []
        var at = 0
        while at < bytes.count {
            guard bytes.count - at >= Self.frameHeader else { return .dropped(.truncatedHeader) }
            guard frames.count < count else { return .dropped(.frameCountMismatch) }
            let frame = bytes.withUnsafeBytes { raw in
                RingFrame(
                    requestId: UInt64(littleEndian: raw.loadUnaligned(fromByteOffset: at, as: UInt64.self)),
                    session: UInt64(littleEndian: raw.loadUnaligned(fromByteOffset: at + 8, as: UInt64.self)),
                    width: Int(UInt32(littleEndian: raw.loadUnaligned(fromByteOffset: at + 16, as: UInt32.self))),
                    height: Int(UInt32(littleEndian: raw.loadUnaligned(fromByteOffset: at + 20, as: UInt32.self))),
                    kind: raw[at + 24],
                    backend: raw[at + 25],
                    embedded: raw[at + 26] & 1 != 0,
                    skippedMasks: raw[at + 27],
                    nobodyFound: raw[at + 26] & 2 != 0,
                    ms: Float(
                        bitPattern: UInt32(littleEndian: raw.loadUnaligned(fromByteOffset: at + 28, as: UInt32.self))),
                    pixelOffset: at + Self.frameHeader)
            }
            guard frame.width >= 1, frame.height >= 1 else { return .dropped(.emptyFrame) }
            let (pixels, o1) = frame.width.multipliedReportingOverflow(by: frame.height)
            let (rgba, o2) = pixels.multipliedReportingOverflow(by: 4)
            let (size, o3) = rgba.addingReportingOverflow(Self.frameHeader)
            guard !o1, !o2, !o3 else { return .dropped(.frameOverflow) }
            guard size <= bytes.count - at else { return .dropped(.frameTooLong) }
            frames.append(frame)
            at += size
        }
        // The loop ends with at == bytes.count, so the frame sizes sum to exactly len.
        guard frames.count == count else { return .dropped(.frameCountMismatch) }
        let (width, height, kind, requestId, session) = first
        guard let head = frames.first, head.width == width, head.height == height, Int(head.kind) == kind,
            UInt64(exactly: requestId) == head.requestId, UInt64(exactly: session) == head.session
        else { return .dropped(.firstHeaderMismatch) }
        return .frames(CopiedFrames(bytes: bytes, frames: frames))
    }

    /// A slot's `gen`: an acquire load through the `RawflowAtomic` C target, since serve stores it atomically from
    /// another process (S14 §2.5 item 9). `offset` is a slot start, 8-byte aligned: the map is page aligned and
    /// `slotBytes % 8 == 0` (checked in init).
    private func readGen(_ offset: Int) -> UInt64 {
        UInt64(littleEndian: rawflow_load_acquire_u64(base + offset))
    }

    /// A little-endian u64 of the map at `offset` (the slot's `len`, read after the acquire fence); callers keep
    /// `offset + 8 <= mapped`.
    private func readU64(_ offset: Int) -> UInt64 {
        UInt64(littleEndian: base.loadUnaligned(fromByteOffset: offset, as: UInt64.self))
    }
}
