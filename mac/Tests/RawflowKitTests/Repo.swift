// SPDX-License-Identifier: GPL-3.0-or-later
// Test helpers: the repo's own data files (read through #filePath, S14 §2.12 item 2) and a ring file in the §3.3
// layout, written by the test into a temp folder.
import Foundation
import Synchronization
import Testing

/// A file in the repository, found from this source file's path (mac/Tests/RawflowKitTests/Repo.swift).
func repoFile(_ relative: String, from file: String = #filePath) throws -> Data {
    var root = URL(fileURLWithPath: file)
    for _ in 0..<4 { root.deleteLastPathComponent() }
    return try Data(contentsOf: root.appendingPathComponent(relative))
}

/// A ring file with the S14 §3.3 layout (16-byte slot header `gen`, `len`, then the payload; little-endian), but
/// with a small slot so tests stay fast. The file is written in full with zeros first, as serve does.
final class RingFile {
    let slots = 4
    let slotBytes = 4096
    let url: URL
    private let dir: URL

    init() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("rawflow-ring-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        url = dir.appendingPathComponent("4242-frames.bin")
        try Data(count: slots * slotBytes).write(to: url)
    }

    deinit {
        try? FileManager.default.removeItem(at: dir)
    }

    /// One S09 §3.6 frame: the 32-byte header, then `w × h × 4` bytes of `fill`.
    static func frame(
        requestId: UInt64, session: UInt64, w: UInt32, h: UInt32, kind: UInt8 = 0, fill: UInt8 = 0x7f,
        pixels: Bool = true
    ) -> [UInt8] {
        var v: [UInt8] = []
        withUnsafeBytes(of: requestId.littleEndian) { v += $0 }
        withUnsafeBytes(of: session.littleEndian) { v += $0 }
        withUnsafeBytes(of: w.littleEndian) { v += $0 }
        withUnsafeBytes(of: h.littleEndian) { v += $0 }
        v += [kind, 1, 0, 0]
        withUnsafeBytes(of: Float(2.5).bitPattern.littleEndian) { v += $0 }
        if pixels { v += [UInt8](repeating: fill, count: Int(w) * Int(h) * 4) }
        return v
    }

    /// Writes a slot's `gen`, `len` and payload in place.
    func write(slot: Int, gen: UInt64, len: Int, payload: [UInt8]) throws {
        var bytes: [UInt8] = []
        withUnsafeBytes(of: gen.littleEndian) { bytes += $0 }
        withUnsafeBytes(of: UInt64(len).littleEndian) { bytes += $0 }
        try put(bytes + payload, at: slot * slotBytes)
    }

    /// Stores a new `gen` in a slot's header only.
    func setGen(slot: Int, _ gen: UInt64) throws {
        try put(withUnsafeBytes(of: gen.littleEndian) { Array($0) }, at: slot * slotBytes)
    }

    private func put(_ bytes: [UInt8], at offset: Int) throws {
        let handle = try FileHandle(forWritingTo: url)
        defer { try? handle.close() }
        try handle.seek(toOffset: UInt64(offset))
        try handle.write(contentsOf: Data(bytes))
    }
}

/// The skip kinds of S11 §4.
private let skipKinds: Set<String> = ["gpu", "samples", "samples-sep", "rclone", "model", "slow", "platform"]
/// Whether this test process has started its skip log yet.
private let skipLogStarted = Mutex(false)

/// S11 §4's skip, as `crates/core/tests/common/mod.rs` has it: never silent. Prints `SKIP <kind>: <reason>` to stderr
/// and appends it to `mac/.build/test-skips/RawflowKitTests.log` (`RAWFLOW_SKIP_LOG` overrides; truncated at this
/// process's first skip); the caller then returns. With `RAWFLOW_NO_SKIP=1` the test fails instead.
func skip(_ kind: String, _ reason: String, from file: String = #filePath) {
    precondition(skipKinds.contains(kind), "unknown skip kind \(kind)")
    let line = "SKIP \(kind): \(reason)"
    if ProcessInfo.processInfo.environment["RAWFLOW_NO_SKIP"] == "1" {
        Issue.record("\(line) (RAWFLOW_NO_SKIP=1)")
        return
    }
    FileHandle.standardError.write(Data("\(line)\n".utf8))
    var mac = URL(fileURLWithPath: file)
    for _ in 0..<3 { mac.deleteLastPathComponent() }
    let log =
        ProcessInfo.processInfo.environment["RAWFLOW_SKIP_LOG"].map { URL(fileURLWithPath: $0) }
        ?? mac.appendingPathComponent(".build/test-skips/RawflowKitTests.log")
    skipLogStarted.withLock { started in
        let fm = FileManager.default
        try? fm.createDirectory(at: log.deletingLastPathComponent(), withIntermediateDirectories: true)
        if !started || !fm.fileExists(atPath: log.path) {
            try? Data().write(to: log)
            started = true
        }
        if let handle = try? FileHandle(forWritingTo: log) {
            _ = try? handle.seekToEnd()
            try? handle.write(contentsOf: Data("\(line)\n".utf8))
            try? handle.close()
        }
    }
}
