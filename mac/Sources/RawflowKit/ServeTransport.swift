// SPDX-License-Identifier: GPL-3.0-or-later
// The pipe pair under a ServeClient (S14 §2.2, §2.9). `ProcessTransport` runs `rawflow serve`; tests give the client
// a fake one. Either way, serve's stdout lines and its end reach the client through the same actor entry points
// (`ServeClient.receive`, `ServeClient.ended`), so a test drives exactly the code the app runs.
import Darwin
import Foundation

/// What a ServeClient needs from the process it talks to.
public protocol ServeTransport: AnyObject, Sendable {
    /// Writes one request line (newline included) to serve's stdin.
    func send(_ line: Data) throws
    /// Closes serve's stdin. End of input starts serve's quit sequence (S14 §2.9 item 2).
    func closeInput()
    /// True until the process has exited.
    var running: Bool { get }
    /// SIGTERM, the client's last resort 12 s after stdin closed (S14 §2.9 item 2).
    func terminate()
}

/// `rawflow serve` as a child process.
/// `@unchecked Sendable`: `Process` is not marked Sendable, but `isRunning` and `terminate()` are safe from any
/// thread, and the stdin handle is written only from the client actor.
public final class ProcessTransport: ServeTransport, @unchecked Sendable {
    private let process: Process
    private let input: FileHandle
    private let output: FileHandle
    private let errors: FileHandle

    /// Launches `<binary> serve` with three pipes, in `environment` when given (tests point it at temp dirs).
    public init(binary: URL, environment: [String: String]? = nil) throws {
        // A write to a serve that has gone must be an error, not a signal that ends the app.
        signal(SIGPIPE, SIG_IGN)
        process = Process()
        process.executableURL = binary
        process.arguments = ["serve"]
        if let environment { process.environment = environment }
        let stdin = Pipe()
        let stdout = Pipe()
        let stderr = Pipe()
        process.standardInput = stdin
        process.standardOutput = stdout
        process.standardError = stderr
        input = stdin.fileHandleForWriting
        output = stdout.fileHandleForReading
        errors = stderr.fileHandleForReading
        try process.run()
    }

    public func send(_ line: Data) throws { try input.write(contentsOf: line) }
    public func closeInput() { try? input.close() }
    public var running: Bool { process.isRunning }
    public func terminate() { process.terminate() }

    /// Feeds serve's stdout lines and stderr bytes to `client`. Both pipes use `readabilityHandler` (GCD threads):
    /// `FileHandle.bytes` makes a blocking `read()` on the small cooperative pool, and with the stderr reader
    /// holding the only free thread stdout was never read.
    func attach(_ client: ServeClient) {
        let (chunks, sink) = AsyncStream.makeStream(of: Data.self)
        output.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty {  // EOF: serve has gone
                handle.readabilityHandler = nil
                sink.finish()
            } else {
                sink.yield(chunk)
            }
        }
        // One consumer keeps replies and events in serve's order.
        Task { [weak client] in
            // Split on `\n` only (S14 §3.1). `bytes.lines` also splits on `\r`, U+0085, U+2028 and U+2029, which
            // serde_json writes unescaped inside strings, so a path holding one would cut a line in two.
            var pending = Data()
            for await chunk in chunks {
                pending.append(chunk)
                while let nl = pending.firstIndex(of: 0x0A) {
                    let line = Data(pending[pending.startIndex..<nl])
                    pending.removeSubrange(pending.startIndex...nl)
                    if !line.isEmpty { await client?.receive(line) }
                }
            }
            await client?.ended()
        }
        // Drained so serve never blocks on a full stderr pipe; the client keeps the last 4 KiB (S14 §2.8 item 3).
        errors.readabilityHandler = { [weak client] handle in
            let chunk = handle.availableData
            if chunk.isEmpty {
                handle.readabilityHandler = nil
                return
            }
            Task { await client?.keepStderr(chunk) }
        }
    }
}
