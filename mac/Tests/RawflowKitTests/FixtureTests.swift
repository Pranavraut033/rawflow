// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A16, Swift half: every fixture in mac/Tests/Fixtures/ (written by `crates/api/tests/mac_fixtures.rs` from core
// values) decodes with the generated types into the generated enum case, not a struct of optionals, and re-encodes to
// an equal JSON value.
//
// "Equal" compares numbers as numbers (serde writes 10.0, Swift 10). Four fixtures also count an object member
// holding `null` the same as an absent one: serde writes a `None` field as `null` (`IpcError.detail`,
// `HistoryEntry.label` and `rev`, `FineTune.lut` and its curve channels), and quicktype's synthesized `Codable` leaves
// a nil field out. serde reads an absent `Option` field as `None`, so both texts are the same value to the core. Every
// other fixture, the panel with its `"default": null` included, must come back with the same members.
import Foundation
import RawflowProtocol
import Testing

@testable import RawflowKit

/// The fixtures whose serde text holds a `null` member that quicktype's encoder leaves out (see the header).
private let nullAsAbsent: Set<String> = [
    "history.json", "ipc_error_plain.json", "event_job_failed.json", "fine_tune.json",
]

/// Decodes `data` as `T`, re-encodes it, and expects the same JSON value back.
private func roundTrip<T: Codable>(_: T.Type, _ data: Data, _ name: String) throws -> T {
    let value = try JSONDecoder().decode(T.self, from: data)
    let again = try JSONEncoder().encode(value)
    let dropNulls = nullAsAbsent.contains(name)
    let want = canonical(try JSONDecoder().decode(JSON.self, from: data), dropNulls)
    let got = canonical(try JSONDecoder().decode(JSON.self, from: again), dropNulls)
    #expect(want == got, "\(name) re-encoded differently: \(got.text())")
    return value
}

/// Numbers as doubles, and with `dropNulls` object members holding `null` left out (see the header).
private func canonical(_ j: JSON, _ dropNulls: Bool = false) -> JSON {
    switch j {
    case .int(let i): .double(Double(i))
    case .array(let a): .array(a.map { canonical($0, dropNulls) })
    case .object(let o): .object(o.filter { !dropNulls || $0.value != .null }.mapValues { canonical($0, dropNulls) })
    default: j
    }
}

private func eventName(_ e: ServeEvent) -> String {
    switch e {
    case .jobDone: "job_done"
    case .jobFailed: "job_failed"
    case .jobProgress: "job_progress"
    case .libraryChanged: "library_changed"
    case .photoHashed: "photo_hashed"
    case .previewNotice: "preview_notice"
    case .serveReady: "serve_ready"
    case .settingsChanged: "settings_changed"
    }
}

private func kindName(_ k: ControlKind) -> String {
    switch k {
    case .slider: "slider"
    case .switch: "switch"
    case .choice: "choice"
    case .curve: "curve"
    case .hsl: "hsl"
    case .splitTone: "split_tone"
    case .crop: "crop"
    case .rotate: "rotate"
    case .wbPicker: "wb_picker"
    case .auto: "auto"
    case .retouch: "retouch"
    }
}

/// One check per fixture file; each decodes into the generated type and looks at the enum case it landed in.
private let checks: [String: @Sendable (Data, String) throws -> Void] = [
    "panel.json": { data, name in
        let panel = try roundTrip(Panel.self, data, name)
        #expect(panel.sections.map(\.id) == ["light", "wb", "colour", "detail", "effects", "geometry", "optics"])
        let controls = panel.sections.flatMap(\.controls) + [panel.strength]
        #expect(
            Set(controls.map { kindName($0.kind) })
                == [
                    "slider", "switch", "choice", "curve", "hsl", "split_tone", "crop", "rotate", "wb_picker", "auto",
                    "retouch",
                ])
        for control in controls {
            switch control.kind {
            case .slider(let d, let hi, let lo, let step):
                #expect(lo < hi && step > 0, "\(control.id)")
                if let d { #expect(d >= lo && d <= hi, "\(control.id)") }
            case .choice(let d, let options):
                #expect(options.map(\.value).contains(d), "\(control.id)")
            default:
                break
            }
        }
        #expect(panel.strength.kind == .slider(default: 1, hi: 1.5, lo: 0, step: 0.01))
        let exposure = controls.first { $0.id == "basic.exposure_ev" }
        #expect(exposure?.kind == .slider(default: 0, hi: 3, lo: -3, step: 0.05))
    },
    "photo_state.json": { data, name in
        let state = try roundTrip(PhotoState.self, data, name)
        guard case .current(let doc) = state.document else {
            Issue.record("document is not Current")
            return
        }
        #expect(doc.v == 2 && state.flag == .pick)
        #expect(state.document.doc?["v"] == .int(2))
    },
    "edit_doc_full.json": { data, name in
        // Every field of the document survives the generated `EditDoc`, which is how the app holds a photo's
        // document (`StateDoc.doc`); a dropped field would be lost at the next commit.
        let doc = try roundTrip(EditDoc.self, data, name)
        let held = try #require(StateDoc.current(doc).doc)
        #expect(canonical(held) == canonical(try JSONDecoder().decode(JSON.self, from: data)))
        #expect(doc.ops?.count == 8)
    },
    "history.json": { data, name in
        let entries = try roundTrip([HistoryEntry].self, data, name)
        let cases = entries.map { e -> String in
            switch e.document {
            case .current: "current"
            case .newer(let raw, let v): v == 4 && raw == #"{"v":4}"# ? "newer" : "newer?"
            case .unreadable(let text): text == "{" ? "unreadable" : "unreadable?"
            }
        }
        #expect(cases == ["current", "newer", "unreadable"])
        #expect(entries.map(\.isCursor) == [true, false, false])
    },
    "histogram.json": { data, name in
        let h = try roundTrip(Histogram.self, data, name)
        #expect([h.r, h.g, h.b, h.luma].allSatisfy { $0.count == 256 })
    },
    "fine_tune.json": { data, name in
        let f = try roundTrip(FineTune.self, data, name)
        let contrast = f.fields.first { $0.path == "basic.contrast" }
        #expect(contrast?.blend == .add && contrast?.ownLo == -100 && f.preset == "punchy@1.0.0")
        // `shown` of every field is the helper's total; the nine 0..100 add-fields have a track that starts at 0.
        let nine: Set<String> = [
            "basic.split_tone.shadow_sat", "basic.split_tone.midtone_sat", "basic.split_tone.highlight_sat",
            "detail.sharpen.amount", "detail.nr.luma", "detail.nr.color", "detail.dehaze", "effects.fade", "effects.grain.amount",
        ]
        for field in f.fields {
            let lo = nine.contains(field.path) ? 0 : -Double.infinity
            #expect(abs(field.shown(own: field.own, lo: lo) - field.shown) < 1e-4, "\(field.path)")
        }
    },
    "presets.json": { data, name in
        let presets = try roundTrip([PresetEntry].self, data, name)
        #expect(presets.map(\.state) == [.ok, .needsNewer, .problem("not JSON")])
    },
    "ipc_error_detail.json": { data, name in
        let e = try roundTrip(IPCError.self, data, name)
        #expect(e.code == .eDocRange && e.detail?["path"] == .string("basic.exposure_ev"))
    },
    "ipc_error_plain.json": { data, name in
        let e = try roundTrip(IPCError.self, data, name)
        #expect(e.code == .eInternal && e.detail == nil)
    },
    "frame_ref.json": { data, name in
        let f = try roundTrip(FrameRef.self, data, name)
        #expect(f.requestId == 17 && f.w == 1600 && f.ms == 12.5)
    },
    "serve_ready.json": { data, name in
        let r = try roundTrip(ServeReady.self, data, name)
        #expect(r.supported.contains(ServeClient.protocolVersion))
        #expect(r.backend == .cpu(reason: "RAWFLOW_NO_GPU is set"))
    },
    "backend_gpu.json": { data, name in
        let backend = try roundTrip(Backend.self, data, name)
        #expect(backend == .gpu(adapter: "Apple M1 Pro"))
    },
]

/// `event_<name>[_<result>].json`: decodes as `ServeEvent` into the case of its name.
private func checkEvent(_ data: Data, _ name: String) throws {
    let event = try roundTrip(ServeEvent.self, data, name)
    #expect(name.hasPrefix("event_\(eventName(event))"), "\(name) decoded as \(eventName(event))")
    if case .jobDone(let done) = event {
        let result: String =
            switch done.result {
            case .migrate(let r): r.photos == 40 ? "migrate" : "migrate?"
            case .scan(let r): r.listed == 3 ? "scan" : "scan?"
            case .ensureHashed(let hash): hash.count == 64 ? "ensure_hashed" : "ensure_hashed?"
            default: "other"
            }
        #expect(name == "event_job_done_\(result).json")
    }
    if case .jobFailed(let failed) = event { #expect(failed.error.code == .eJobBusy) }
}

@Test
func s14_a16_protocol_decodes_fixtures() throws {
    var root = URL(fileURLWithPath: #filePath)
    for _ in 0..<2 { root.deleteLastPathComponent() }  // mac/Tests/
    let dir = root.appendingPathComponent("Fixtures")
    let names = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasSuffix(".json") }.sorted()
    let events = names.filter { $0.hasPrefix("event_") }
    // Every fixture is checked, and every check has its fixture.
    #expect(Set(names).subtracting(events) == Set(checks.keys))
    #expect(nullAsAbsent.isSubset(of: names))
    #expect(events.count == 10)
    for name in names {
        let data = try Data(contentsOf: dir.appendingPathComponent(name))
        if let check = checks[name] { try check(data, name) } else { try checkEvent(data, name) }
    }

    // A tagged enum refuses an impossible value instead of decoding a struct of optionals.
    for bad in [#"{"kind":"slider","lo":0}"#, #"{"kind":"switch"}"#, #"{"kind":"knob"}"#, #"{"lo":0,"hi":1}"#] {
        #expect(throws: DecodingError.self) { try JSONDecoder().decode(ControlKind.self, from: Data(bad.utf8)) }
    }
    #expect(throws: DecodingError.self) {
        try JSONDecoder().decode(JobResult.self, from: Data(#"{"kind":"migrate","value":"x"}"#.utf8))
    }
    // `Setting` (tagged by `key`, S09 §3.9) lands in its case and refuses a value of the wrong type or an unknown key.
    let theme = try JSONDecoder().decode(Setting.self, from: Data(#"{"key":"theme","value":"dark"}"#.utf8))
    #expect(theme == .theme(value: .dark))
    let sorted = JSONEncoder()
    sorted.outputFormatting = .sortedKeys
    #expect(try sorted.encode(theme) == Data(#"{"key":"theme","value":"dark"}"#.utf8))
    for bad in [#"{"key":"theme","value":5}"#, #"{"key":"nope","value":1}"#, #"{"value":"dark"}"#] {
        #expect(throws: DecodingError.self) { try JSONDecoder().decode(Setting.self, from: Data(bad.utf8)) }
    }
}
