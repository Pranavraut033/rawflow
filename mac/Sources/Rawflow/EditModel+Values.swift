// SPDX-License-Identifier: GPL-3.0-or-later
// Slider, switch and geometry values: reading them, writing them into the document, group reset, white balance pick.
import Foundation
import QuartzCore
import RawflowKit
import enum RawflowProtocol.Group
import enum RawflowProtocol.JSON
import struct RawflowProtocol.FineField
import struct RawflowProtocol.FineTune
import struct RawflowProtocol.FineTuneReq
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PickWhiteReq
import struct RawflowProtocol.ResetGroupReq

extension EditModel {
    func pickZoom(by factor: Double) { pickZoom = min(16, max(2, pickZoom * factor)) }

    /// Asks the core for the fine-tune values of the document shown. One request at a time; a reply is applied
    /// only to the document it was asked of, else the document is asked again, except mid-drag (the commit at the
    /// release asks). Never from a drag tick.
    func refreshFine() {
        guard !fineBusy, let client, let asked = hash else { return }
        fineBusy = true
        let text = doc
        Task {
            var reply: FineTune?
            do { reply = try await client.editFineTune(FineTuneReq(docJson: text.text())) } catch { failed(error) }
            fineBusy = false
            if doc == text, hash == asked {
                if let reply {
                    fineMeta = reply
                    fine = Dictionary(reply.fields.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
                }
            } else if !schedule.dragging {
                refreshFine()
            }
        }
    }

    // MARK: Editing

    /// The photo's own value of a fine-tune field, read from the live document (a switch is 0/1).
    private func currentOwn(_ f: FineField) -> Double? {
        if case .bool(let on)? = DocPath.get(doc, f.path) { return on ? 1 : 0 }
        return DocPath.get(doc, f.path)?.number
    }

    /// The knob position: with a fine-tune field the total over the preset, pinned to the track; else the document's
    /// value.
    func value(_ control: PanelControl) -> Double {
        if let f = fine[control.id], case .slider(_, let hi, let lo, _) = control.kind {
            return min(hi, max(lo, f.shown(own: currentOwn(f), lo: lo)))
        }
        if let v = DocPath.get(doc, control.id)?.number { return v }
        if case .slider(let d, _, _, _) = control.kind { return d ?? 0 }
        return 0
    }

    static func format(_ v: Double, step: Double) -> String { SliderText.format(v, step: step) }

    struct FineRead: Equatable {
        let total: Double
        let text: String
        let tick: Double?
        let a11y: String
        let locked: Bool
        let own: Double?
    }

    private var hasPreset: Bool { fineMeta.map { $0.preset != nil && !$0.presetMissing } ?? false }

    func fineRead(_ control: PanelControl) -> FineRead? {
        guard let f = fine[control.id], case .slider(_, let hi, let lo, let step) = control.kind else { return nil }
        let own = currentOwn(f)
        let shown = f.shown(own: own, lo: lo)
        let total = Self.format(shown, step: step)
        let tick = hasPreset ? f.tick(lo: lo, hi: hi) : nil
        let signed: String? = own.flatMap { $0 == 0 ? nil : (($0 < 0 ? "-" : "+") + Self.format(abs($0), step: step)) }
        return FineRead(
            total: shown, text: total, tick: tick,
            a11y: tick == nil ? total : f.a11y(total: total, tick: Self.format(f.base, step: step), own: signed),
            locked: !f.live, own: own)
    }

    /// A switch's state with a fine-tune field: the total over the preset is on.
    func switchShown(_ control: PanelControl) -> Bool? { fineShown(control.id).map { $0 > 0 } }

    /// The total over the preset that the render uses; nil without a fine-tune field.
    func fineShown(_ id: String) -> Double? { fine[id].map { $0.shown(own: currentOwn($0), lo: -.infinity) } }

    /// The preset holds this switch or slider ("From the preset"): changing own would change nothing.
    func switchLocked(_ control: PanelControl) -> Bool { fine[control.id]?.live == false }
    func locked(_ control: PanelControl) -> Bool { fine[control.id]?.live == false }

    func now() -> Double { CACurrentMediaTime() }

    /// Input stamps the slider→pixels clock once per render (`--perf`).
    func stampInput() {
        if perf != nil, inputAt == nil { inputAt = now() }
    }

    func syncCurve() {
        let curve = DocPath.op(doc, "curve")
        if curve != curveDoc { curveDoc = curve }
    }

    private func put(_ control: PanelControl, _ value: JSON?) { put(control, [(path: control.id, value: value)]) }

    /// One change, written to every path it owns (a fine-tune field's own and its seed) as one document change.
    private func put(_ control: PanelControl, _ writes: [(path: String, value: JSON?)]) {
        touched.insert(control.id)
        for w in writes { doc = DocPath.set(doc, w.path, w.value) }
        syncCurve()
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        epoch.bump()
        stampInput()
        if !schedule.dragging { pumpThumbs() }  // while a slider is dragged it waits for the release
    }

    /// A slider gesture starts or ends (S14 §2.6 items 2 and 5).
    func gesture(_ active: Bool) {
        if active {
            noteCropStep()  // in the crop tool: what was nudged before it is a step of its own
            schedule.begin()
        } else {
            schedule.release(at: now())
            pumpThumbs()
        }
        ticker.run(true)
    }

    /// A slider value from its control: `dragging: true` while the gesture runs, false 150 ms after the last change or at
    /// release. A change outside a gesture (VoiceOver increment) counts as a nudge. The knob glides, the document keeps
    /// stepped values: tenths of a step with `fine` (an Option-drag).
    func change(_ control: PanelControl, to value: Double, fine isFine: Bool = false) {
        guard case .slider(_, let hi, let lo, let full) = control.kind else { return }
        let step = isFine ? full / 10 : full
        if let f = fine[control.id] {
            let own = f.own(forPosition: value, lo: lo, hi: hi, step: step)
            guard own != currentOwn(f) else { return }  // a move inside one step: nothing changed
            putOwn(control, f, own)
        } else {
            let v = Self.snap(value, lo: lo, hi: hi, step: step)
            guard v != self.value(control) else { return }
            put(control, .number(v))
        }
        schedule.change(at: now())
        ticker.run(true)
    }

    /// A fine-tune field's own value, with its seed, in one document change.
    private func putOwn(_ control: PanelControl, _ f: FineField, _ own: Double) {
        put(control, f.writes(own: own).map { (path: $0.path, value: JSON?.some(.number($0.value))) })
    }

    /// Arrow keys on a focused slider: `steps` panel steps, a tenth with ⌘ (`PanelKey.step`). Added to the value as it is,
    /// so what was typed between two steps stays; commits after 600 ms of quiet.
    func nudge(_ control: PanelControl, steps: Double) {
        guard case .slider(_, let hi, let lo, let step) = control.kind else { return }
        if let f = fine[control.id] {
            putOwn(control, f, f.nudged(own: currentOwn(f), steps: 1, step: steps * step))
        } else {
            put(control, .number(Self.snap(value(control) + steps * step, lo: lo, hi: hi, step: 0)))
        }
        schedule.nudge(at: now())
        ticker.run(true)
    }

    /// A typed value (Return in the value field), a fine-tune field's total: kept as typed within the range, and committed
    /// at once.
    func enter(_ control: PanelControl, _ typed: Double) {
        guard case .slider(_, let hi, let lo, _) = control.kind else { return }
        if let f = fine[control.id] {
            putOwn(control, f, f.own(forPosition: typed, lo: lo, hi: hi, step: 0))
        } else {
            put(control, .number(Self.snap(typed, lo: lo, hi: hi, step: 0)))
        }
        schedule.set(at: now())
        ticker.run(true)
    }

    static func snap(_ v: Double, lo: Double, hi: Double, step: Double) -> Double {
        FineInput.snap(v, lo: lo, hi: hi, step: step)
    }

    /// Backspace, double-click or the context menu: every path the control owns (`fields`) is removed; commits at once.
    func reset(_ control: PanelControl) {
        touched.insert(control.id)
        for path in control.fields { doc = DocPath.set(doc, path, nil) }
        syncCurve()
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        epoch.bump()
        stampInput()
        pumpThumbs()
        schedule.set(at: now())
        ticker.run(true)
    }

    /// A split-toning saturation that is reset or back at 0 takes its side's hue along: the render does not use it, and it
    /// may be only the one the first move wrote (`FineField.seed`). At the commit, so a drag through 0 keeps the hue.
    func dropUnusedHues() {
        for sat in touched where sat.hasPrefix("basic.split_tone.") && sat.hasSuffix("_sat") {
            guard (DocPath.get(doc, sat)?.number ?? 0) == 0 else { continue }
            doc = DocPath.set(doc, sat.replacingOccurrences(of: "_sat", with: "_hue"), nil)
        }
    }

    /// Reads a numeric geometry field (`geometry.straighten`, `geometry.vertical`, `geometry.horizontal`), default 0.
    func geometryValue(_ path: String) -> Double {
        DocPath.get(doc, path)?.number ?? 0
    }

    /// One value outside the panel's controls: a geometry field, or the retouch spots.
    func putPath(_ path: String, _ value: JSON?) {
        doc = DocPath.set(doc, path, value)
        syncCurve()
        docVersion += 1
        docStamp += 1
        epoch.bump()
        stampInput()
        if !schedule.dragging { pumpThumbs() }
    }

    /// Writes a numeric geometry path (straighten, vertical, horizontal) through the throttled drag/nudge schedule.
    func setGeometry(_ path: String, to value: Double, lo: Double, hi: Double, step: Double) {
        let v = Self.snap(value, lo: lo, hi: hi, step: step)
        guard v != geometryValue(path) else { return }
        putPath(path, abs(v) < 1e-9 ? nil : .number(v))
        schedule.change(at: now())
        ticker.run(true)
    }

    /// Arrow keys on a geometry control, as `nudge`.
    func nudgeGeometry(_ path: String, steps: Double, lo: Double, hi: Double, step: Double) {
        let v = Self.snap(geometryValue(path) + steps * step, lo: lo, hi: hi, step: 0)
        guard v != geometryValue(path) else { return }
        putPath(path, abs(v) < 1e-9 ? nil : .number(v))
        schedule.nudge(at: now())
        ticker.run(true)
    }

    func nudgeGeometry(_ path: String, steps: Int, lo: Double, hi: Double, step: Double) {
        nudgeGeometry(path, steps: Double(steps), lo: lo, hi: hi, step: step)
    }

    /// A typed geometry value, as `enter`: `step` does not round it.
    func typeGeometry(_ path: String, _ text: String, lo: Double, hi: Double, step: Double) {
        guard let typed = SliderText.number(text) else { return }
        let v = Self.snap(typed, lo: lo, hi: hi, step: 0)
        putPath(path, abs(v) < 1e-9 ? nil : .number(v))
        schedule.set(at: now())
        ticker.run(true)
    }

    func resetGeometry(_ path: String) {
        guard DocPath.get(doc, path) != nil else { return }
        putPath(path, nil)
        schedule.set(at: now())
        ticker.run(true)
    }

    /// A whole-document change made here (rotate, flip, white balance pick): one commit with origin edit.
    func replaced(_ next: JSON) {
        doc = next
        syncCurve()
        docVersion += 1
        docStamp += 1  // the open explain popover follows every change; ExplainAsk throttles
        epoch.bump()
        stampInput()
        pumpThumbs()
        schedule.set(at: now())
        ticker.run(true)
        refreshFine()
    }

    /// Whether a composite of plain sliders has a value of the photo's own, so its Reset has something to do.
    func hasOwn(_ control: PanelControl) -> Bool {
        control.fields.contains { abs(DocPath.get(doc, $0)?.number ?? 0) > 1e-9 }
    }

    /// The photo has values of its own in this section, as the core last answered (`FineTune.edited`): a move shows here
    /// once it is saved.
    func isEdited(_ section: String) -> Bool { fineMeta?.edited.contains(section) == true }

    /// Whether a section's Reset has something to do. It stays on when the core's answer could not be read.
    func canReset(section: String) -> Bool {
        fineMeta == nil ? !opening && !fineBusy : isEdited(section)
    }

    /// A section header's Reset: the core's `edit_reset_group` drops what the section owns; the pending edit commits
    /// first, and a reply for a document that changed meanwhile is dropped.
    func resetSection(_ id: String) {
        guard disabled == nil, let group = Group(rawValue: id), let hash else { return }
        Task {
            await flush()
            guard hash == self.hash, disabled == nil else { return }  // another photo came meanwhile
            _ = await resetGroup(group, section: true)
        }
    }

    /// False when it failed or the document changed meanwhile.
    func resetGroup(_ group: RawflowProtocol.Group, section: Bool = false) async -> Bool {
        guard let client, let hash else { return false }
        let (text, version) = (doc.text(), docVersion)
        do {
            let req = ResetGroupReq(docJson: text, group: group, section: section)
            let next = try JSON(encoding: try await client.editResetGroup(req))
            guard hash == self.hash, version == docVersion else { return false }
            replaced(next)
            return true
        } catch {
            failed(error)
            return false
        }
    }

    /// The white balance picker on or off (the panel button, the rail, key W; Esc cancels).
    func togglePicking() {
        pokeActionBar()
        if picking {
            picking = false
        } else if disabled == nil {
            if cropping { return keepCrop { self.togglePicking() } }
            picking = true
            confirmRetouch()
        }
    }

    /// A click (or Enter) on the photo while picking: the core finds the neutral, `basic.wb_pick` takes it.
    func pickWhite(_ u: Double, _ v: Double) {
        picking = false
        guard let client, let session, disabled == nil else { return }
        let (text, version, slot) = (doc.text(), docVersion, openVersion?.slot)
        Task {
            do {
                let xy = try await client.previewPickWhite(PickWhiteReq(docJson: text, session: session, u: u, v: v))
                guard self.session == session, slot == openVersion?.slot else { return }
                guard version == docVersion else { return pickWhite(u, v) }  // the document changed: pick on the new one
                replaced(DocPath.set(doc, "basic.wb_pick", .array(xy.map(JSON.number))))
            } catch {
                failed(error)
            }
        }
    }

    func setToggle(_ control: PanelControl, _ on: Bool) {
        put(control, .bool(on))
        schedule.set(at: now())
        ticker.run(true)
    }

    func setChoice(_ control: PanelControl, _ option: String) {
        put(control, .string(option))
        schedule.set(at: now())
        ticker.run(true)
    }

    // MARK: --perf sweep (S14 §4)

    /// Sweeps Exposure at 120 changes a second for 3 s through the drag path, under an activity assertion so App
    /// Nap cannot stall it (K7b run 3). It ends like a drag, with one release, after putting the starting value
    /// back, so the photo's look is unchanged.
    func sweep() async {
        guard !sweeping, session != nil,
            let control = panel?.sections.flatMap(\.controls).first(where: { $0.id == "basic.exposure_ev" }),
            case .slider(_, let hi, let lo, let step) = control.kind
        else { return }
        sweeping = true
        let touchedBefore = touched  // the sweep is not the user's use of Exposure
        let activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .latencyCritical], reason: "rawflow --perf sweep")
        defer {
            ProcessInfo.processInfo.endActivity(activity)
            sweeping = false
        }
        let before = DocPath.get(doc, control.id)
        let clock = ContinuousClock()
        let start = clock.now
        gesture(true)
        for i in 0..<360 {
            let phase = sin(Double(i) / 120 * 2 * .pi)  // one full swing a second
            change(control, to: Self.snap((lo + hi) / 2 + phase * (hi - lo) / 4, lo: lo, hi: hi, step: step))
            try? await clock.sleep(until: start + .microseconds(8333 * (i + 1)))
        }
        put(control, before)
        touched = touchedBefore
        schedule.change(at: now())
        gesture(false)
    }
}
