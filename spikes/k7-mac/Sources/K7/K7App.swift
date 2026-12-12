// SPDX-License-Identifier: GPL-3.0-or-later
// K7 spike: one RAW, one exposure slider, frames from `k7_serve` over pipes.
// Env: K7_OPEN=<raw> opens it at start; K7_SWEEP=1 also runs one sweep, prints stats and quits.
import AppKit
import SwiftUI

@main
struct K7App: App {
    @StateObject private var client = ServeClient()

    init() { NSApplication.shared.setActivationPolicy(.regular) }

    var body: some Scene {
        WindowGroup("rawflow K7") {
            ContentView(client: client)
                .frame(minWidth: 800, minHeight: 600)
                .onAppear {
                    NSApp.activate(ignoringOtherApps: true)
                    let env = ProcessInfo.processInfo.environment
                    if let path = env["K7_OPEN"] {
                        client.open(path)
                        // 2 s settle so GPU warm-up after the open is not counted.
                        if let shot = env["K7_SHOT"] {
                            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { snapshot(to: shot) }
                        }
                        if env["K7_SWEEP"] == "1" {
                            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { client.sweep(quitAfter: true) }
                        }
                    }
                }
        }
    }
}

struct ContentView: View {
    @ObservedObject var client: ServeClient

    var body: some View {
        VStack(spacing: 12) {
            ZStack(alignment: .topLeading) {
                Color.black
                if let img = client.image {
                    Image(decorative: img, scale: 2).resizable().scaledToFit()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    Text("Open a RAW to start").foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                Text(client.stats).font(.system(.caption, design: .monospaced))
                    .padding(6).background(.black.opacity(0.6)).foregroundStyle(.white)
                    .padding(8)
            }
            HStack {
                Button("Open RAW…") { pickFile() }
                Text("Exposure")
                Slider(value: Binding(get: { client.ev }, set: { client.request($0) }), in: -3...3) {
                    client.dragging = $0
                    if !$0 { client.request(client.ev) }  // settle with a full-quality frame
                }
                Text(String(format: "%+.2f EV", client.ev)).monospacedDigit().frame(width: 70)
                Button("Sweep") { client.sweep(quitAfter: false) }.disabled(client.image == nil)
            }
            .padding(.horizontal)
        }
        .padding(.bottom, 12)
    }

    private func pickFile() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url { client.open(url.path) }
    }
}

/// Owns the `k7_serve` child. One request in flight; the newest slider value waits (latest wins).
@MainActor
final class ServeClient: ObservableObject {
    @Published var image: CGImage?
    @Published var ev: Double = 0
    @Published var stats = "no frames yet"

    // ponytail: fixed 1600×1067 viewport, the K1/K2 target size; follow the window if the app goes ahead.
    private let viewport = (w: 1600, h: 1067)
    private let proc = Process()
    private let input = Pipe()
    private var reader: FrameReader!
    private var inFlight = false
    private var pending: (ev: Double, since: Double)?
    private var sentSince: Double = 0  // when the slider asked for the value now in flight
    private var sentAt: Double = 0
    private var roundTrips: [Double] = []
    var dragging = false
    private var nextId = 0
    private var latencies: [Double] = []
    private var engineMs: [Double] = []

    init() {
        // spikes/k7-mac/Sources/K7/K7App.swift -> spikes/target/release/k7_serve
        let spikes = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let bin = ProcessInfo.processInfo.environment["K7_SERVE"]
            ?? spikes.appendingPathComponent("target/release/k7_serve").path
        let output = Pipe()
        proc.executableURL = URL(fileURLWithPath: bin)
        proc.standardInput = input
        proc.standardOutput = output
        do { try proc.run() } catch { stats = "cannot start \(bin): \(error)" }
        reader = FrameReader(fd: output.fileHandleForReading.fileDescriptor)
    }

    func open(_ path: String) {
        image = nil
        send(["open": path])
        let reply = reader.readLine()  // ponytail: blocks the UI during the RAW decode (~0.5 s); async if the app goes ahead
        guard reply["ok"] as? Bool == true else { stats = "open failed: \(reply)"; return }
        latencies.removeAll(); engineMs.removeAll()
        request(ev)
    }

    func request(_ value: Double) {
        ev = value
        let now = CACurrentMediaTime()
        if inFlight {
            pending = (value, pending?.since ?? now)
        } else {
            dispatch(value, since: now)
        }
    }

    /// Simulated drag: 120 slider events a second for 3 s, through the same path as a real drag.
    func sweep(quitAfter: Bool) {
        latencies.removeAll(); engineMs.removeAll(); roundTrips.removeAll()
        dragging = ProcessInfo.processInfo.environment["K7_DRAG"] != "0"
        var step = 0
        Timer.scheduledTimer(withTimeInterval: 1.0 / 120, repeats: true) { timer in
            MainActor.assumeIsolated {
                step += 1
                self.request(-2 + 4 * Double(step % 120) / 120)
                if step >= 360 {
                    timer.invalidate()
                    self.dragging = false
                    print(self.stats)
                    print("thermal_state \(ProcessInfo.processInfo.thermalState.rawValue) (0 nominal, 1 fair, 2 serious, 3 critical)")
                    if quitAfter {
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { NSApp.terminate(nil) }
                    }
                }
            }
        }
    }

    private func dispatch(_ value: Double, since: Double) {
        inFlight = true
        sentSince = since
        sentAt = CACurrentMediaTime()
        nextId += 1
        send(["id": nextId, "ev": value, "w": viewport.w, "h": viewport.h, "drag": dragging])
        let reader = self.reader!
        DispatchQueue.global(qos: .userInteractive).async {
            let frame = reader.readFrame()
            DispatchQueue.main.async { self.receive(frame) }
        }
    }

    private func receive(_ frame: Frame?) {
        inFlight = false
        if let f = frame {
            image = f.image
            let now = CACurrentMediaTime()
            latencies.append((now - sentSince) * 1000)
            roundTrips.append((now - sentAt) * 1000)
            roundTrips = Array(roundTrips.suffix(100))
            engineMs.append(f.engineMs)
            latencies = Array(latencies.suffix(100)); engineMs = Array(engineMs.suffix(100))
            stats = String(
                format: "%@  %d×%d  n=%d  drag=%@\nslider→image p50 %.1f  p95 %.1f ms\nround trip   p50 %.1f  p95 %.1f ms\nengine       p50 %.1f  p95 %.1f ms",
                f.backend, f.w, f.h, latencies.count, dragging ? "on" : "off",
                pct(latencies, 0.5), pct(latencies, 0.95), pct(roundTrips, 0.5), pct(roundTrips, 0.95),
                pct(engineMs, 0.5), pct(engineMs, 0.95))
        }
        if let p = pending {
            pending = nil
            dispatch(p.ev, since: p.since)
        }
    }

    private func send(_ obj: [String: Any]) {
        var data = try! JSONSerialization.data(withJSONObject: obj)
        data.append(0x0A)
        input.fileHandleForWriting.write(data)
    }
}

func pct(_ a: [Double], _ p: Double) -> Double {
    guard !a.isEmpty else { return 0 }
    let s = a.sorted()
    return s[min(s.count - 1, Int((Double(s.count) * p).rounded(.up)) - 1)]
}

struct Frame {
    let image: CGImage
    let w: Int, h: Int
    let engineMs: Double
    let backend: String
}

/// Reads `header\n` + raw bytes from the serve process. Only one reader at a time (one request in flight).
final class FrameReader: @unchecked Sendable {
    private let fd: Int32
    private var buf = [UInt8]()
    private var chunk = [UInt8](repeating: 0, count: 1 << 20)

    init(fd: Int32) { self.fd = fd }

    private func fill() -> Bool {
        let n = read(fd, &chunk, chunk.count)
        if n <= 0 { return false }
        buf.append(contentsOf: chunk[0..<n])
        return true
    }

    func readLine() -> [String: Any] {
        while true {
            if let nl = buf.firstIndex(of: 0x0A) {
                let line = Data(buf[0..<nl])
                buf.removeFirst(nl + 1)
                return (try? JSONSerialization.jsonObject(with: line)) as? [String: Any] ?? [:]
            }
            if !fill() { return [:] }
        }
    }

    func readFrame() -> Frame? {
        let h = readLine()
        guard let len = h["len"] as? Int, let w = h["w"] as? Int, let ht = h["h"] as? Int else {
            FileHandle.standardError.write("k7: bad reply \(h)\n".data(using: .utf8)!)
            return nil
        }
        var bytes = Data(count: len)
        let have = min(buf.count, len)
        bytes.replaceSubrange(0..<have, with: buf[0..<have])
        buf.removeFirst(have)
        var got = have
        let ok = bytes.withUnsafeMutableBytes { (p: UnsafeMutableRawBufferPointer) -> Bool in
            while got < len {
                let n = read(fd, p.baseAddress! + got, len - got)
                if n <= 0 { return false }
                got += n
            }
            return true
        }
        if !ok { return nil }
        guard let provider = CGDataProvider(data: bytes as CFData),
              let img = CGImage(
                width: w, height: ht, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        return Frame(image: img, w: w, h: ht, engineMs: h["engine_ms"] as? Double ?? 0,
                     backend: (h["backend"] as? String ?? "?").contains("Gpu") ? "GPU" : "CPU")
    }
}

/// Writes the key window (AppKit controls included) to a PNG, then quits. Spike-only helper.
@MainActor
func snapshot(to path: String) {
    guard let view = NSApp.windows.first?.contentView,
          let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
    view.cacheDisplay(in: view.bounds, to: rep)
    try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    NSApp.terminate(nil)
}
