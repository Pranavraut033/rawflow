// SPDX-License-Identifier: GPL-3.0-or-later
// K7B spike: a SwiftUI copy of the Tauri Edit view layout over two k7_serve processes.
// Env: K7B_ROOT=<folder> (default the samples), K7B_SWEEP=1 (5 s scripted load, print, quit),
// K7B_SCROLL=0 (no filmstrip scroll in the sweep), K7B_DRAG=0/1, K7B_HIST=1 (histogram with every
// drag frame, as the app does on the GPU), K7_SHOT=<png> (snapshot at 4 s, quit), K7_SERVE=<bin>.
import AppKit
import Observation
import SwiftUI

@main
struct K7BApp: App {
    @State private var model = Model()

    init() { NSApplication.shared.setActivationPolicy(.regular) }

    var body: some Scene {
        WindowGroup("rawflow K7B") {
            EditScreen(m: model)
                .frame(minWidth: 1100, minHeight: 700)
                .preferredColorScheme(.dark)
                .onAppear {
                    NSApp.activate(ignoringOtherApps: true)
                    model.start()
                }
        }
        .defaultSize(width: 1440, height: 900)
    }
}

/// Toggles and view state of the Edit screen (kept apart from frames and sliders).
@Observable final class UI {
    var beforeOn = false
    var divider = 0.5
    var level = false
    var wbPick = false
    var crop = false
    var zoom100 = false
    var fineTune = false
    var groups: Set<String> = ["Light", "Colour"]
    var hslTab = "hue"
    var shelf = "All"
    var search = ""
    var preset: String?
    var clipHi = false
    var clipLo = false
    var historyOpen = false
    var panelToFineTune = false  // sweep only: scroll the right panel to Fine-tune
}

struct PresetInfo: Identifiable { let id: String; let name: String; let category: String }

@MainActor final class Model {
    let frames = Frames()
    let stats = StatsText()
    let edit = Edit()
    let history = History()
    let lib = Lib()
    let ui = UI()
    let presets: [PresetInfo]
    let preview: Preview
    private var memo: [String: [String: Any]] = [:]  // ponytail: per-photo edits in memory only
    private var current: String?
    private var started = false
    private let env = ProcessInfo.processInfo.environment
    private var sweepArmed = false
    private var shotTaken = false
    private let launched = CACurrentMediaTime()
    private var firstFrame = false

    init() {
        preview = Preview(frames: frames, stats: stats, edit: edit)
        // The repo's bundled presets, for names and shelves only.
        let dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("presets")
        let files = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        presets = files.filter { $0.pathExtension == "json" }.sorted { $0.path < $1.path }.compactMap { u in
            guard let d = try? JSONSerialization.jsonObject(with: Data(contentsOf: u)) as? [String: Any],
                  let id = d["id"] as? String else { return nil }
            return PresetInfo(id: id, name: d["name"] as? String ?? id, category: d["category"] as? String ?? "other")
        }
    }

    func start() {
        guard !started else { return }
        started = true
        if let shot = env["K7_SHOT"] {
            ui.fineTune = true
            // Fallback only: the real snapshot is taken 1 s after the first frame (open can take > 6 s).
            DispatchQueue.main.asyncAfter(deadline: .now() + 90) { snapshot(to: shot) }
        }
        preview.histWhileDragging = env["K7B_HIST"] == "1"
        sweepArmed = env["K7B_SWEEP"] == "1"
        if sweepArmed {
            ui.fineTune = true  // the sweep measures the full panel: histogram and sliders on screen
            // Watchdog: a cold thumbnail cache or a broken serve must not leave the sweep hanging.
            DispatchQueue.main.asyncAfter(deadline: .now() + 180) {
                print("sweep watchdog: no result after 180 s (\(self.lib.status) \(self.stats.notice))")
                NSApp.terminate(nil)
            }
        }
        lib.load(root: env["K7B_ROOT"] ?? "/Volumes/ExtSSD/rawflow/samples") { ok in
            guard ok else {
                if self.sweepArmed { print("sweep aborted: \(self.lib.status)"); NSApp.terminate(nil) }
                return
            }
            if let first = self.lib.items.firstIndex(where: { $0.kind == "raw" && $0.path != nil }) { self.select(first) }
        }
        preview.onFrame = { [weak self] in
            guard let self else { return }
            if !self.firstFrame {
                // The first preview no longer waits for thumbnails: `lib` replies before any are made.
                self.firstFrame = true
                print(String(format: "launch→first frame %.0f ms (open_ms %.0f)", (CACurrentMediaTime() - self.launched) * 1000, self.preview.openMs))
            }
            if let shot = self.env["K7_SHOT"], !self.shotTaken {
                self.shotTaken = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 1) { snapshot(to: shot) }
            }
            guard self.sweepArmed else { return }
            self.sweepArmed = false
            self.ui.panelToFineTune = true  // histogram and the Exposure row on screen for the sweep
            // 1 s settle so the GPU warm-up after the open is not counted.
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { self.sweep() }
        }
    }

    func select(_ i: Int) {
        guard lib.items.indices.contains(i), let path = lib.items[i].path else { return }
        if let c = current { memo[c] = edit.wire() }
        current = path
        lib.active = i
        edit.load(memo[path] ?? [:])
        history.reset(edit.wire())
        preview.open(path)
    }

    // MARK: edits

    func changed(_ c: Ctl, _ v: Double) {
        c.value = c.snap(v)
        preview.request()
    }

    func dragging(_ c: Ctl, _ on: Bool) {
        preview.dragging = on
        if !on {
            preview.request()  // settle frame: full quality plus histogram
            commit(c.label)
        }
    }

    func commit(_ label: String) {
        history.push(label, edit.wire())
        preview.request()
    }

    func reset(_ c: Ctl) { c.value = c.def; commit("Reset \(c.label)") }

    func undo(_ by: Int) {
        guard let d = history.step(by) else { return }
        edit.load(d)
        preview.request()
    }

    func rotate(_ by: Int) { edit.rotate = ((edit.rotate + by) % 360 + 360) % 360; commit("Rotate") }

    func setBefore(_ on: Bool) { ui.beforeOn = on; preview.beforeOn = on }

    // MARK: sweep

    /// 5 s: Exposure dragged at 120 events/s while the filmstrip scrolls through every photo.
    private func sweep() {
        let scroll = env["K7B_SCROLL"] != "0"
        let drag = env["K7B_DRAG"] != "0"
        let n = lib.items.count
        let exposure = edit["basic.exposure_ev"]
        preview.resetSamples()
        preview.keepAll = true
        preview.dragging = drag
        let thumbs0 = Thumbs.decoded, replies0 = lib.thumbReplies, skipped0 = lib.thumbSkipped, ms0 = lib.thumbMs.count
        let draws0 = Vis.histDraws
        let visStart = Vis.line()
        let x0 = Vis.stripX
        let maxX = max(0, Vis.stripContentW - Vis.stripW)
        var moves = 0, lastX = x0
        print(String(format: "SWEEP_START %.3f", Date().timeIntervalSince1970))
        Ticks.shared.on = true
        var step = 0
        let t = Timer(timeInterval: 1.0 / 120, repeats: true) { timer in
            MainActor.assumeIsolated {
                step += 1
                self.changed(exposure, -2 + 4 * Double(step % 120) / 120)
                // Continuous: a new x offset on every tick, start to end of the strip in 5 s.
                if scroll { self.lib.stripPos.scrollTo(x: maxX * CGFloat(step) / 600) }
                if Vis.stripX != lastX { moves += 1; lastX = Vis.stripX }
                if step >= 600 {
                    timer.invalidate()
                    print(String(format: "SWEEP_END %.3f", Date().timeIntervalSince1970))
                    Ticks.shared.on = false
                    let p = self.preview
                    let report = [
                        "K7B sweep: 600 events in 5 s, drag=\(drag ? "on" : "off"), scroll=\(scroll ? "on" : "off"), photos \(n), backend \(p.backend)",
                        self.lib.summary,
                        String(format: "viewport %d×%d px, open_ms %.0f", p.viewport.w, p.viewport.h, p.openMs),
                        String(format: "frames %d, errors %d", p.frames_, p.errors),
                        String(format: "slider→image p50 %.1f p95 %.1f ms", pct(p.lat, 0.5), pct(p.lat, 0.95)),
                        String(format: "round trip   p50 %.1f p95 %.1f ms", pct(p.rt, 0.5), pct(p.rt, 0.95)),
                        String(format: "engine       p50 %.1f p95 %.1f ms", pct(p.eng, 0.5), pct(p.eng, 0.95)),
                        String(format: "set_ms       p50 %.2f p95 %.2f ms", pct(p.setMs, 0.5), pct(p.setMs, 0.95)),
                        String(format: "serve_ms     p50 %.1f p95 %.1f ms (whole k7_serve handler)", pct(p.serveMs, 0.5), pct(p.serveMs, 0.95)),
                        String(format: "split: send→header p50 %.1f p95 %.1f · body read+CGImage p50 %.1f p95 %.1f · main-thread hop p50 %.1f p95 %.1f ms",
                                      pct(p.hdr, 0.5), pct(p.hdr, 0.95), pct(p.body, 0.5), pct(p.body, 0.95), pct(p.hop, 0.5), pct(p.hop, 0.95)),
                        "histogram in \(p.withHist) of \(p.frames_) sweep frames",
                        "filmstrip: tiles decoded before sweep \(thumbs0), decoded during sweep \(Thumbs.decoded - thumbs0)",
                        String(format: "filmstrip scroll: x %.0f -> %.0f of max %.0f pt (%.0f pt/s), offset changed on %d of 600 ticks",
                               x0, Vis.stripX, maxX, (Vis.stripX - x0) / 5, moves),
                        { let ms = Array(self.lib.thumbMs[ms0...]); return String(format: "library pipe during sweep: thumb replies %d, skipped (scrolled away) %d, thumb_ms p50 %.1f p95 %.1f max %.1f, over 20 ms (made, not cached) %d",
                               self.lib.thumbReplies - replies0, self.lib.thumbSkipped - skipped0, pct(ms, 0.5), pct(ms, 0.95), ms.max() ?? 0, ms.filter { $0 > 20 }.count) }(),
                        "visible at SWEEP_START: \(visStart)",
                        "visible at SWEEP_END: \(Vis.line())",
                        "histogram canvas draws during sweep: \(Vis.histDraws - draws0)",
                        Ticks.shared.summary(),
                    ]
                    // One settle frame (drag off, histogram on), then quit.
                    p.keepAll = false
                    p.dragging = false
                    var late = 0
                    p.onFrame = {
                        // A drag frame already in flight lands first; wait for the settle frame (or give up after 3).
                        late += 1
                        guard p.lastHistPresent || late >= 3 else { return }
                        print(report.joined(separator: "\n"))
                        print("settle frame: histogram \(p.lastHistPresent ? "present" : "absent"), hist_ms p50 \(String(format: "%.1f", pct(p.histMs, 0.5)))")
                        print("thermal_state \(ProcessInfo.processInfo.thermalState.rawValue) (0 nominal, 1 fair, 2 serious, 3 critical)")
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { NSApp.terminate(nil) }
                    }
                    p.request()
                }
            }
        }
        RunLoop.main.add(t, forMode: .common)
    }
}
