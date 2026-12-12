// SPDX-License-Identifier: GPL-3.0-or-later
// K7B: the two k7_serve processes (preview and library), the frame reader, thumbnails and timing.
import AppKit
import ImageIO
import Observation
import QuartzCore
import SwiftUI

let k7bRoot = "/Volumes/ExtSSD/rawflow/tmp/k7b"

/// One `k7_serve` child on its own pipe pair.
final class Serve: @unchecked Sendable {
    let proc = Process()
    let input = Pipe()
    let reader: FrameReader

    init(args: [String]) throws {
        // spikes/k7-mac/Sources/K7B/Serve.swift -> spikes/target/release/k7_serve
        let spikes = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let bin = ProcessInfo.processInfo.environment["K7_SERVE"]
            ?? spikes.appendingPathComponent("target/release/k7_serve").path
        // Only under tmp/k7b, and only when the SSD's rawflow folder is there (never a new root folder).
        guard FileManager.default.fileExists(atPath: "/Volumes/ExtSSD/rawflow/tmp") else {
            throw NSError(domain: "k7b", code: 1, userInfo: [NSLocalizedDescriptionKey: "/Volumes/ExtSSD/rawflow/tmp missing"])
        }
        for d in ["data", "cache"] {
            try FileManager.default.createDirectory(atPath: "\(k7bRoot)/\(d)", withIntermediateDirectories: true)
        }
        var env = ProcessInfo.processInfo.environment
        env["RAWFLOW_DATA_DIR"] = "\(k7bRoot)/data"
        env["RAWFLOW_CACHE_DIR"] = "\(k7bRoot)/cache"
        let output = Pipe()
        proc.executableURL = URL(fileURLWithPath: bin)
        proc.arguments = args
        proc.environment = env
        proc.standardInput = input
        proc.standardOutput = output
        try proc.run()
        reader = FrameReader(fd: output.fileHandleForReading.fileDescriptor)
    }

    func send(_ obj: [String: Any]) {
        var data = try! JSONSerialization.data(withJSONObject: obj)
        data.append(0x0A)
        input.fileHandleForWriting.write(data)
    }
}

struct Reply {
    let header: [String: Any]
    let image: CGImage?
    var tHeader = 0.0, tBody = 0.0  // CACurrentMediaTime when the header line / the body + CGImage were ready
}

/// Reads `header\n` + optional raw bytes. Only one reader at a time (one request in flight per pipe).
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
                return (try? JSONSerialization.jsonObject(with: line)) as? [String: Any] ?? ["ok": false, "error": "bad json"]
            }
            if !fill() { return ["ok": false, "error": "pipe closed"] }
        }
    }

    /// A header line, plus the RGBA body read straight into one buffer when the header has `len`.
    func readReply() -> Reply {
        let h = readLine()
        let tHeader = CACurrentMediaTime()
        guard let len = h["len"] as? Int, let w = h["w"] as? Int, let ht = h["h"] as? Int else {
            return Reply(header: h, image: nil, tHeader: tHeader, tBody: tHeader)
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
        guard ok, let provider = CGDataProvider(data: bytes as CFData),
              let img = CGImage(
                width: w, height: ht, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return Reply(header: ["ok": false, "error": "short frame"], image: nil) }
        return Reply(header: h, image: img, tHeader: tHeader, tBody: CACurrentMediaTime())
    }
}

// MARK: - observed state, split so a frame arrival re-renders only the views that read it

struct Histo {
    let r, g, b, luma: [Double]
    var top: Double { max(r.max() ?? 1, g.max() ?? 1, b.max() ?? 1, luma.max() ?? 1, 1) }
}

@Observable final class Frames {
    var image: CGImage?
    var before: CGImage?
    var histo: Histo?
    var rendering = false
}

@Observable final class StatsText {
    var text = "no frames yet"
    var notice = ""
}

/// Preview pipe: `open` and `set` renders only. One request in flight; the newest edit waits (latest wins).
@MainActor final class Preview {
    let serve: Serve?
    let frames: Frames
    let stats: StatsText
    let edit: Edit
    var viewport = (w: 1600, h: 1067)
    var dragging = false
    var histWhileDragging = false  // K7B_HIST=1: copy the app's GPU path (a histogram with every frame)
    var beforeOn = false { didSet { if beforeOn { pendingBefore = true; pump() } else { frames.before = nil } } }
    var onFrame: (() -> Void)?

    private var inFlight = false
    private var pendingOpen: String?
    private var pendingRender: Double?  // when the oldest waiting edit was made
    private var pendingBefore = false
    private var nextId = 0

    // Samples. `keepAll` during a sweep; otherwise the last 100.
    var keepAll = false
    var lat: [Double] = [], rt: [Double] = [], eng: [Double] = [], setMs: [Double] = [], histMs: [Double] = []
    var serveMs: [Double] = [], hdr: [Double] = [], body: [Double] = [], hop: [Double] = []
    var frames_ = 0, withHist = 0, errors = 0
    var openMs: Double = 0
    var lastHistPresent = false
    var backend = "?"

    init(frames: Frames, stats: StatsText, edit: Edit) {
        self.frames = frames; self.stats = stats; self.edit = edit
        do { serve = try Serve(args: []) } catch { serve = nil; stats.notice = "preview: \(error.localizedDescription)" }
    }

    func resetSamples() {
        lat.removeAll(); rt.removeAll(); eng.removeAll(); setMs.removeAll(); histMs.removeAll()
        serveMs.removeAll(); hdr.removeAll(); body.removeAll(); hop.removeAll()
        frames_ = 0; withHist = 0; errors = 0
    }

    private var hasPhoto = false

    func open(_ path: String) {
        hasPhoto = true
        pendingOpen = path
        pendingRender = CACurrentMediaTime()
        frames.image = nil; frames.before = nil
        pump()
    }

    func request() {
        guard hasPhoto else { return }  // no render before the first open (the viewport fires first)
        pendingRender = pendingRender ?? CACurrentMediaTime()
        pump()
    }

    private func pump() {
        guard !inFlight, let serve else { return }
        if let p = pendingOpen {
            pendingOpen = nil
            roundTrip(serve, ["open": p]) { r, t0 in
                self.openMs = (CACurrentMediaTime() - t0) * 1000
                if r.header["ok"] as? Bool != true { self.stats.notice = "open failed: \(r.header["error"] ?? "?")" }
            }
        } else if let since = pendingRender {
            pendingRender = nil
            render(serve, since: since, before: false)
        } else if pendingBefore && beforeOn {
            pendingBefore = false
            render(serve, since: CACurrentMediaTime(), before: true)
        }
    }

    private func render(_ serve: Serve, since: Double, before: Bool) {
        nextId += 1
        // ponytail: histogram inline in the reply (ceiling: hist_ms added to that frame), only on settle frames.
        let hist = !before && (!dragging || histWhileDragging)
        let msg: [String: Any] = ["id": nextId, "w": viewport.w, "h": viewport.h, "drag": dragging,
                                  "before": before, "hist": hist, "set": edit.wire()]
        frames.rendering = true
        roundTrip(serve, msg) { r, t0 in
            self.frames.rendering = false
            guard let img = r.image else {
                self.errors += 1
                self.stats.notice = "render: \(r.header["error"] ?? "?")"
                return
            }
            if before { self.frames.before = img; return }
            self.stats.notice = ""
            self.frames.image = img
            let now = CACurrentMediaTime()
            let h = r.header
            self.backend = (h["backend"] as? String ?? "?").contains("Gpu") ? "GPU" : "CPU"
            self.add(&self.lat, (now - since) * 1000)
            self.add(&self.rt, (now - t0) * 1000)
            self.add(&self.eng, h["engine_ms"] as? Double ?? 0)
            self.add(&self.setMs, h["set_ms"] as? Double ?? 0)
            self.add(&self.serveMs, h["serve_ms"] as? Double ?? 0)
            self.add(&self.hdr, (r.tHeader - t0) * 1000)
            self.add(&self.body, (r.tBody - r.tHeader) * 1000)
            self.add(&self.hop, (now - r.tBody) * 1000)
            self.frames_ += 1
            if let hd = h["hist"] as? [String: Any], let hh = Self.histo(hd) {
                self.frames.histo = hh
                self.withHist += 1
                self.lastHistPresent = true
                self.add(&self.histMs, h["hist_ms"] as? Double ?? 0)
            } else {
                self.lastHistPresent = false
            }
            if self.beforeOn { self.pendingBefore = true }
            self.stats.text = String(
                format: "%@ %d×%d drag=%@ n=%d · slider→image p50 %.0f p95 %.0f · rt p50 %.0f p95 %.0f · engine p50 %.0f p95 %.0f ms",
                self.backend, img.width, img.height, self.dragging ? "on" : "off", self.lat.count,
                pct(self.lat, 0.5), pct(self.lat, 0.95), pct(self.rt, 0.5), pct(self.rt, 0.95),
                pct(self.eng, 0.5), pct(self.eng, 0.95))
            self.onFrame?()
        }
    }

    private func add(_ a: inout [Double], _ v: Double) {
        a.append(v)
        if !keepAll && a.count > 100 { a.removeFirst(a.count - 100) }
    }

    private static func histo(_ d: [String: Any]) -> Histo? {
        func ch(_ k: String) -> [Double]? { (d[k] as? [NSNumber])?.map(\.doubleValue) }
        guard let r = ch("r"), let g = ch("g"), let b = ch("b"), let l = ch("luma") else { return nil }
        return Histo(r: r, g: g, b: b, luma: l)
    }

    /// Write, read the reply off-main, hand it back on main, then send whatever waits.
    private func roundTrip(_ serve: Serve, _ msg: [String: Any], _ done: @escaping (Reply, Double) -> Void) {
        inFlight = true
        let t0 = CACurrentMediaTime()
        serve.send(msg)
        let reader = serve.reader
        DispatchQueue.global(qos: .userInteractive).async {
            let r = reader.readReply()
            DispatchQueue.main.async {
                self.inFlight = false
                done(r, t0)
                self.pump()
            }
        }
    }
}

struct Item: Identifiable {
    let id: Int
    let name: String
    let path: String?
    let key: [String: Any]?  // the library::ItemKey as JSON, sent back in `{"thumb":key}`
    let kind: String
}

/// Set from a Swift Task's cancel handler, read on the library queue before a request is sent.
final class Flag: @unchecked Sendable {
    private let lock = NSLock()
    private var v = false
    func set() { lock.lock(); v = true; lock.unlock() }
    var on: Bool { lock.lock(); defer { lock.unlock() }; return v }
}

/// Library pipe: one `lib` command at launch (items only, no thumbnails), then one `{"thumb":key}`
/// per filmstrip tile that comes into view. The thumbnail file is then read directly from disk.
@Observable final class Lib {
    var items: [Item] = []
    var active = 0
    var status = "Loading library…"
    var stripPos = ScrollPosition(idType: Int.self)
    @ObservationIgnored var serve: Serve?
    @ObservationIgnored var summary = ""
    // ponytail: one serial queue is the library pipe's one reader; requests from tiles that scrolled
    // away before their turn are skipped, not sent (ceiling: no reordering by visibility).
    @ObservationIgnored private let q = DispatchQueue(label: "k7b.lib", qos: .utility)
    @ObservationIgnored var paths: [Int: String] = [:]
    @ObservationIgnored var thumbReplies = 0
    @ObservationIgnored var thumbSkipped = 0
    @ObservationIgnored var thumbMs: [Double] = []

    @MainActor func load(root: String, done: @escaping @MainActor (Bool) -> Void) {
        do { serve = try Serve(args: ["lib"]) } catch {
            status = "library: \(error.localizedDescription)"; done(false); return
        }
        let serve = serve!
        let t0 = CACurrentMediaTime()
        q.async {
            serve.send(["lib": root, "paired": false, "warm": false])
            let h = serve.reader.readLine()
            DispatchQueue.main.async {
                guard h["ok"] as? Bool == true, let raw = h["items"] as? [[String: Any]] else {
                    self.status = "library failed: \(h["error"] ?? "no items")"
                    done(false)
                    return
                }
                self.items = raw.enumerated().map { i, d in
                    Item(id: i, name: d["name"] as? String ?? "?", path: d["path"] as? String,
                         key: d["key"] as? [String: Any], kind: (d["kind"] as? String ?? "?").lowercased())
                }
                self.summary = String(format: "lib reply %.0f ms (items only, no thumbnail warm): items %d listed %@ scan_ms %@ query_ms %@",
                                      (CACurrentMediaTime() - t0) * 1000, self.items.count, "\(h["listed"] ?? "?")",
                                      "\(h["scan_ms"] ?? "?")", "\(h["query_ms"] ?? "?")")
                print(self.summary)
                self.status = ""
                done(true)
            }
        }
    }

    /// The cached base thumbnail's path for one item (made on the library process on a miss).
    @MainActor func thumb(_ item: Item) async -> String? {
        if let p = paths[item.id] { return p }
        guard let serve, let key = item.key else { return nil }
        let flag = Flag()
        nonisolated(unsafe) let k = key
        let r: (String?, Double?) = await withTaskCancellationHandler {
            await withCheckedContinuation { cont in
                q.async {
                    if flag.on { cont.resume(returning: (nil, nil)); return }
                    serve.send(["thumb": k])
                    let h = serve.reader.readLine()
                    cont.resume(returning: (h["thumb"] as? String, h["thumb_ms"] as? Double))
                }
            }
        } onCancel: { flag.set() }
        guard let ms = r.1 else { thumbSkipped += 1; return nil }
        thumbReplies += 1
        thumbMs.append(ms)
        if let p = r.0 { paths[item.id] = p }
        return r.0
    }
}

/// Filmstrip thumbnails: decoded from the cached JPEG files, off-main, downsampled to the tile.
enum Thumbs {
    nonisolated(unsafe) static let cache = NSCache<NSString, CGImage>()
    @MainActor static var decoded = 0

    static func load(_ path: String, px: Int) async -> CGImage? {
        if let c = cache.object(forKey: path as NSString) { return c }
        let img: CGImage? = await withCheckedContinuation { cont in
            DispatchQueue.global(qos: .utility).async {
                let url = URL(fileURLWithPath: path) as CFURL
                guard let src = CGImageSourceCreateWithURL(url, nil) else { cont.resume(returning: nil); return }
                let opts: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                             kCGImageSourceThumbnailMaxPixelSize: px,
                                             kCGImageSourceCreateThumbnailWithTransform: true,
                                             kCGImageSourceShouldCacheImmediately: true]
                cont.resume(returning: CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary))
            }
        }
        if let img {
            cache.setObject(img, forKey: path as NSString)
            await MainActor.run { decoded += 1 }
        }
        return img
    }
}

/// Where the measured views sat on screen (global frames), and how often the histogram drew.
@MainActor enum Vis {
    static var rects: [String: CGRect] = [:]
    nonisolated(unsafe) static var histDraws = 0
    static var stripX: CGFloat = 0, stripW: CGFloat = 0, stripContentW: CGFloat = 0

    /// Whether `name` lies vertically inside the right panel's visible rect (rows bleed left by design).
    static func line() -> String {
        guard let panel = rects["panel"] else { return "panel rect unknown" }
        return ["histogram", "exposure"].map { n in
            guard let r = rects[n] else { return "\(n) not laid out" }
            let vis = r.minY >= panel.minY && r.maxY <= panel.maxY ? "fully visible"
                : r.maxY > panel.minY && r.minY < panel.maxY ? "partly visible" : "NOT visible"
            return String(format: "%@ %@ (y %.0f..%.0f in panel %.0f..%.0f)", n, vis, r.minY, r.maxY, panel.minY, panel.maxY)
        }.joined(separator: "; ")
    }
}

/// Display-link frame intervals, recorded only while `on`.
@MainActor final class Ticks {
    static let shared = Ticks()
    var on = false { didSet { if on { intervals.removeAll(); refresh.removeAll(); last = nil } } }
    var intervals: [Double] = [], refresh: [Double] = []
    private var last: Double?

    func tick(_ l: CADisplayLink) {
        guard on else { last = nil; return }
        if let p = last { intervals.append((l.timestamp - p) * 1000) }
        last = l.timestamp
        refresh.append((l.targetTimestamp - l.timestamp) * 1000)
    }

    func summary() -> String {
        let r = pct(refresh, 0.5)
        let hitches = intervals.filter { $0 > 1.5 * r }.count
        return String(format: "display: refresh %.2f ms (%.0f Hz), frames %d, hitches(>1.5x) %d, interval p50 %.2f p95 %.2f max %.2f ms",
                      r, r > 0 ? 1000 / r : 0, intervals.count, hitches,
                      pct(intervals, 0.5), pct(intervals, 0.95), intervals.max() ?? 0)
    }
}

final class LinkNSView: NSView {
    private var link: CADisplayLink?
    override func viewDidMoveToWindow() {
        link?.invalidate(); link = nil
        guard window != nil else { return }
        let l = displayLink(target: self, selector: #selector(tick(_:)))
        l.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        l.add(to: .main, forMode: .common)
        link = l
    }
    @objc func tick(_ l: CADisplayLink) { MainActor.assumeIsolated { Ticks.shared.tick(l) } }
}

struct DisplayLinkHost: NSViewRepresentable {
    func makeNSView(context: Context) -> LinkNSView { LinkNSView() }
    func updateNSView(_ v: LinkNSView, context: Context) {}
}

func pct(_ a: [Double], _ p: Double) -> Double {
    guard !a.isEmpty else { return 0 }
    let s = a.sorted()
    return s[max(0, min(s.count - 1, Int((Double(s.count) * p).rounded(.up)) - 1))]
}

/// Writes the window (AppKit-cached; glass may not appear in this capture) to a PNG, then quits.
@MainActor func snapshot(to path: String) {
    guard let view = NSApp.windows.first?.contentView,
          let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
    view.cacheDisplay(in: view.bounds, to: rep)
    try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    NSApp.terminate(nil)
}
