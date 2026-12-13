// SPDX-License-Identifier: GPL-3.0-or-later
// The `--perf` record (S14 §4): the last 100 samples of each timing, their p50 and p95, and display hitches.
// Budgets are recorded, never asserted (S03 §2 row 24); the owner reads the footer and the JSON line at quit.
import Foundation
import RawflowProtocol

public struct PerfLog: Sendable {
    public enum Metric: String, CaseIterable, Sendable {
        /// Input event → the frame's image committed and the next display refresh fired.
        case sliderToPixels = "slider_to_pixels"
        /// Request written → reply read.
        case roundTrip = "round_trip"
        /// The frame header's `ms`: the engine's render time.
        case engine
        /// (Request written → frame copied out) − engine `ms`.
        case handoff
        /// The copy of the slot into the client's buffer.
        case copyOut = "copy_out"

        var short: String {
            switch self {
            case .sliderToPixels: "slider→px"
            case .roundTrip: "rt"
            case .engine: "engine"
            case .handoff: "handoff"
            case .copyOut: "copy"
            }
        }
    }

    public static let window = 100
    private var samples: [Metric: [Double]] = [:]
    /// Display refreshes that came more than 1.5 refresh intervals after the one before, while the display link
    /// ran without a pause. S14 §4 names hitches without defining them; this is the simplest reading.
    public private(set) var hitches = 0

    public init() {}

    /// Records one sample in milliseconds; only the newest 100 per metric are kept.
    public mutating func record(_ metric: Metric, _ ms: Double) {
        var s = samples[metric, default: []]
        s.append(ms)
        if s.count > Self.window { s.removeFirst(s.count - Self.window) }
        samples[metric] = s
    }

    public mutating func hitch() { hitches += 1 }

    /// p50 and p95 by nearest rank, or nil with no samples.
    public func percentiles(_ metric: Metric) -> (p50: Double, p95: Double)? {
        let s = (samples[metric] ?? []).sorted()
        guard !s.isEmpty else { return nil }
        func rank(_ p: Double) -> Double { s[max(0, Int((p * Double(s.count)).rounded(.up)) - 1)] }
        return (rank(0.50), rank(0.95))
    }

    /// One line for the footer: `metric p50/p95 ms` for each metric with samples, then the hitches.
    public var readout: String {
        let parts = Metric.allCases.compactMap { m in
            percentiles(m).map { "\(m.short) \(Self.ms($0.p50))/\(Self.ms($0.p95))" }
        }
        return (parts + ["hitches \(hitches)"]).joined(separator: " · ") + " (p50/p95 ms)"
    }

    /// The one JSON line written to stdout at quit, with serve's start time.
    public func summary(serveStartMs: Double?) -> String {
        var perf: [String: JSON] = ["hitches": .int(Int64(hitches))]
        for m in Metric.allCases {
            guard let p = percentiles(m) else { continue }
            perf[m.rawValue] = .object([
                "p50": .double(p.p50), "p95": .double(p.p95), "n": .int(Int64(samples[m]?.count ?? 0)),
            ])
        }
        perf["serve_start_ms"] = serveStartMs.map(JSON.double) ?? .null
        return JSON.object(["perf": .object(perf)]).text()
    }

    private static func ms(_ v: Double) -> String { String(format: "%.1f", v) }
}
