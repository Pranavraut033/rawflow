// SPDX-License-Identifier: GPL-3.0-or-later
// Quick edit in Library's side panel (S15 §2 L3): four sliders and a look for the selected photos. One photo shows its own
// values and several start at 0, "change by"; the core does the sums.
import Foundation
import Observation
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import enum RawflowProtocol.Changed
import enum RawflowProtocol.ItemKey
import enum RawflowProtocol.Skipped
import struct RawflowProtocol.BatchReport
import struct RawflowProtocol.EditQuickBatchReq
import struct RawflowProtocol.FineTuneReq
import struct RawflowProtocol.HashReq
import struct RawflowProtocol.LibraryChanged
import struct RawflowProtocol.QuickEdit
import SwiftUI

@MainActor
@Observable
final class QuickEditModel {
    enum Field: String, CaseIterable {
        case exposure = "basic.exposure_ev"
        case warmth = "basic.temp"
        case contrast = "basic.contrast"
        case straighten = "geometry.straighten"

        var name: String {
            switch self {
            case .exposure: "Exposure"
            case .warmth: "Warmth"
            case .contrast: "Contrast"
            case .straighten: "Straighten"
            }
        }

        func edit(_ v: Double, add: Bool) -> QuickEdit {
            switch self {
            case .exposure: QuickEdit(add: add, exposureEv: v)
            case .warmth: QuickEdit(add: add, temp: v)
            case .contrast: QuickEdit(add: add, contrast: v)
            case .straighten: QuickEdit(add: add, straighten: v)
            }
        }
    }

    /// One drag, or a run of key presses, on one slider: one step on each photo, whatever number of calls it took.
    private struct Drag {
        let field: Field
        /// Several photos: the value is added to what each has.
        let add: Bool
        var targets: [ItemKey]
        var want: Double
        let byPointer: Bool
        var sent: Double?
        var held = true
        var changed: [[Changed]] = []
        var skipped: [[Skipped]] = []
        var unchanged: [String] = []
        var failure: String?
    }

    unowned let app: AppModel
    init(app: AppModel) { self.app = app }

    private(set) var keys: [ItemKey] = []
    /// One photo's values as the core shows them. They stay until the next photo's are read (`ready`).
    private var shown: [Field: Double] = [:]
    private(set) var ready = false
    /// Why the sliders are off for this photo.
    private(set) var off: String?
    /// Goes up when a slider goes back to 0 after a drag on several photos: it glides then.
    private(set) var returns = 0
    /// The drag whose calls run, then those waiting for it.
    private var drags: [Drag] = []
    private var pressed = false
    @ObservationIgnored private var sending = false
    @ObservationIgnored private var asked = 0
    @ObservationIgnored private var quiet: Task<Void, Never>?

    var several: Bool { keys.count > 1 }

    func value(_ field: Field) -> Double {
        // A "change by" starts at 0 again once it is let go, also while its last call runs.
        if let drag = drags.last(where: { $0.field == field && $0.add == several && (!$0.add || $0.held) }) { return drag.want }
        return several ? 0 : shown[field] ?? 0
    }

    /// The slider of the core's panel: its range and step.
    func slider(_ field: Field) -> (range: ClosedRange<Double>, step: Double)? {
        let control = app.edit.panel?.sections.flatMap(\.controls).first { $0.id == field.rawValue }
        guard case .slider(_, let hi, let lo, let step)? = control?.kind else { return nil }
        return (lo...hi, step)
    }

    /// The photos the sliders are for now.
    func use(_ next: [ItemKey]) {
        guard next != keys else { return }
        letGo()
        (keys, ready, off) = (next, next.count > 1, nil)
        read()
    }

    func libraryChanged(_ c: LibraryChanged) {
        if keys.count == 1, let hash = keys[0].hash, c.hashes.contains(hash) { read() }
    }

    /// Reads one photo's values, unless a slider moves them: its end reads them again.
    private func read() {
        asked += 1
        let (id, photo) = (asked, keys)
        guard photo.count == 1, drags.isEmpty, let client = app.client else { return }
        // Once it is read its key changes, and `use` asks again.
        guard let hash = photo[0].hash else { return off = "This photo is still being read." }
        Task {
            do {
                let state = try await client.libraryState(HashReq(hash: hash))
                guard let doc = state.document.doc else {
                    if id == asked { off = "Open this photo in Edit: its edit cannot be changed here." }
                    return
                }
                let fine = try await client.editFineTune(FineTuneReq(docJson: doc.text()))
                guard id == asked, drags.isEmpty else { return }
                shown = Dictionary(uniqueKeysWithValues: Field.allCases.map { f in (f, fine.fields.first { $0.path == f.rawValue }?.shown ?? 0) })
                (ready, off) = (true, nil)
            } catch {
                if id == asked { off = AppModel.errorText(error) }
            }
        }
    }

    // MARK: Moving a slider

    func hold(_ field: Field, _ down: Bool) {
        letGo()
        pressed = down
    }

    func set(_ field: Field, _ value: Double) {
        guard ready, off == nil, !app.batchRunning, let slider = slider(field), !(several && field == .straighten) else { return }
        let v = FineInput.snap(value, lo: slider.range.lowerBound, hi: slider.range.upperBound, step: slider.step)
        guard v != self.value(field) else { return }
        if let last = drags.last, last.held, last.field == field {
            drags[drags.count - 1].want = v
        } else {
            let byPointer = pressed
            letGo()
            pressed = byPointer  // `letGo` ends the drag before, not this press
            drags.append(Drag(field: field, add: several, targets: keys, want: v, byPointer: pressed))
            app.batch = nil  // its Undo was for the change before this one
        }
        if !pressed {  // keys: the step ends when they are quiet
            quiet?.cancel()
            quiet = Task {
                try? await Task.sleep(for: .milliseconds(600))
                if !Task.isCancelled { letGo() }
            }
        }
        send()
    }

    /// The slider is let go: what it stands at is the drag's last value.
    func letGo() {
        quiet?.cancel()
        pressed = false
        guard let last = drags.last, last.held else { return }
        if last.add, last.byPointer { returns += 1 }
        drags[drags.count - 1].held = false
        send()
    }

    /// Every change is saved.
    func settle() async {
        letGo()
        while !drags.isEmpty { try? await Task.sleep(for: .milliseconds(5)) }
    }

    /// One call at a time, with the newest value: serve runs calls beside each other. Each takes the place of the drag's
    /// last one (`replaces`), so the sum always counts from the start of the drag.
    private func send() {
        guard !sending, let drag = drags.first else { return }
        guard drag.want != drag.sent, !drag.targets.isEmpty, let client = app.client else {
            if !drag.held { end(drag) }
            return
        }
        sending = true
        Task {
            if drag.sent == nil { await app.edit.flush() }  // a change still waiting in Edit comes first
            let want = drags[0].want
            do {
                let r = try await client.editQuickBatch(
                    EditQuickBatchReq(edit: drag.field.edit(want, add: drag.add), replaces: drag.changed, targets: drag.targets))
                // A photo that was skipped stays out, or the next value would be added on top of this one.
                let out = Set(r.skipped.compactMap { pair in pair.lazy.compactMap { if case .itemKey(let k) = $0 { k } else { nil } }.first })
                drags[0].targets.removeAll { out.contains($0) }
                (drags[0].changed, drags[0].unchanged, drags[0].failure) = (r.changed, r.unchanged, nil)
                drags[0].skipped += r.skipped
            } catch {
                drags[0].failure = AppModel.errorText(error)
            }
            drags[0].sent = want
            sending = false
            send()
        }
    }

    private func end(_ drag: Drag) {
        drags.removeFirst()
        let photos = AppModel.photos(drag.changed.count)
        let text = SliderText.format(drag.want, step: slider(drag.field)?.step ?? 1)
        let said: (String, NoticeKind)? =
            if let failure = drag.failure {
                (drag.changed.isEmpty ? failure : "Only part of this change was saved. \(failure)", .error)
            } else if !drag.changed.isEmpty {
                (
                    "\(drag.field.name) \(drag.add && drag.want > 0 ? "+" : "")\(text) on \(photos)."
                        + (drag.skipped.isEmpty ? "" : " \(drag.skipped.count) skipped"), drag.skipped.isEmpty ? .success : .warning
                )
            } else if !drag.skipped.isEmpty {
                ("No photo was changed. \(drag.skipped.count) skipped", .warning)
            } else {
                nil
            }
        if let said, drags.isEmpty, !app.batchRunning, app.quick === self {
            app.batch = BatchNote(
                text: said.0,
                report: BatchReport(cancelled: false, changed: drag.changed, skipped: drag.skipped, unchanged: drag.unchanged), kind: said.1)
        }
        if !drag.add, drag.failure == nil, drag.targets == keys {
            shown[drag.field] = drag.want
        }
        if drags.isEmpty { read() }
        send()
    }
}

struct QuickEditControls: View {
    let app: AppModel
    let keys: [ItemKey]
    let tokens: Tokens
    @State private var stage = LoadPhase.Stage.hidden
    @FocusState private var focus: QuickEditModel.Field?

    var body: some View {
        let quick = app.quick
        let none = keys.isEmpty
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                SectionLabel("Quick edit", tokens)
                // One line for each case, so nothing moves with the selection.
                Text(verbatim: line(quick)).font(.scale(.caption)).foregroundStyle(tokens(.muted)).lineLimit(2, reservesSpace: true)
            }
            AutoBatchButton(app: app, keys: keys, kind: .secondary, wide: true, tokens: tokens)
                .disabled(none || app.batchRunning)
            VStack(alignment: .leading, spacing: 0) {
                ForEach(QuickEditModel.Field.allCases, id: \.self) { slider($0, quick) }
            }
            .motion(.move, value: quick.returns)
            .disabled(none || app.batchRunning || quick.off != nil || stage != .hidden)
            .loadStage(!none && !quick.ready && quick.off == nil, $stage)
            .onPanelKey { key in
                guard case .control(let by) = key, let focus, let i = fields.firstIndex(of: focus) else { return false }
                if fields.indices.contains(i + by) { self.focus = fields[i + by] }
                return true
            }
            Menu {
                ForEach(app.presets) { p in Button(p.name) { app.applyPreset(p.id) } }
            } label: {
                Text("Look").frame(maxWidth: .infinity)
            }
            .menuStyle(.button).menuIndicator(.hidden).kitButton(.secondary, tokens)
            .help("Put one look on \(keys.count > 1 ? "every selected photo" : "this photo")")
            .disabled(none || app.presets.isEmpty || app.batchRunning)
        }
        .onChange(of: keys, initial: true) { quick.use(keys) }
        .onDisappear { quick.letGo() }
    }

    /// Those the keys stop at.
    private var fields: [QuickEditModel.Field] { QuickEditModel.Field.allCases.filter { $0 != .straighten || keys.count == 1 } }

    private func line(_ quick: QuickEditModel) -> String {
        if keys.isEmpty { return "Choose a photo to change it here." }
        if let off = quick.off { return off }
        return keys.count > 1 ? "Moves all \(keys.count) photos, each from the values it has." : "Changes this photo."
    }

    @ViewBuilder private func slider(_ field: QuickEditModel.Field, _ quick: QuickEditModel) -> some View {
        if let slider = quick.slider(field) {
            let alone = field == .straighten && keys.count > 1
            ToolSlider(
                name: field.name, value: quick.value(field), range: slider.range, step: slider.step, origin: 0,
                help: alone ? "An angle belongs to one photo. Select one to straighten it."
                    : keys.count > 1 ? "Change \(field.name.lowercased()) by this much on every selected photo" : field.name,
                tokens: tokens, focus: $focus, stop: field, set: { quick.set(field, $0) }, hold: { quick.hold(field, $0) },
                done: { quick.letGo() }
            )
            .disabled(alone)
        }
    }
}
