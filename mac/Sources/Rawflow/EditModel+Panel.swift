// SPDX-License-Identifier: GPL-3.0-or-later
// The adjustment panel: its controls and keyboard stops, the Details tab's rows and description, the adaptive layout.
import Foundation
import RawflowKit
import enum RawflowProtocol.Flag
import enum RawflowProtocol.PanelChange
import struct RawflowProtocol.Detail2
import struct RawflowProtocol.DetailsReq
import struct RawflowProtocol.HashReq
import struct RawflowProtocol.InfoSetReq
import struct RawflowProtocol.Item
import struct RawflowProtocol.PanelChangeReq
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PanelSection
import struct RawflowProtocol.PanelState
import struct RawflowProtocol.PhotoInfo
import struct RawflowProtocol.SectionLayout

extension EditModel {
    /// Subject light needs the subject model; without it a line stands in the row's place.
    func missing(_ control: PanelControl) -> Bool { control.id == "normalize.subject_lift" && !subjectModelAvailable }

    /// Reads the details of the open photo; the Details tab asks when it shows or the photo (or its hash) changes. An
    /// answer for another photo is dropped, and a read cut off by the tab leaving is not a failure.
    func loadDetails() async {
        guard let client, let item = current, let path = item.path else { return }
        detailsFailed = false
        let asked = hash
        do {
            let read = try await client.libraryDetails(DetailsReq(hash: asked, path: path))
            if !Task.isCancelled, current?.itemId == item.itemId, hash == asked { details = read }
        } catch {
            if !Task.isCancelled, current?.itemId == item.itemId, hash == asked { detailsFailed = true }
        }
    }

    /// What the Details panel shows at its top, as on a camera's display, and under it with an icon each.
    static let exposureFacts = ["Aperture", "Shutter", "ISO", "Focal length"]
    static let iconFacts = ["Camera", "Lens", "Captured", "GPS", "File name", "Dimensions", "File size"]

    /// The facts of these names the file has, in this order.
    func facts(_ names: [String]) -> [Detail2] {
        names.compactMap { name in importantShown.first { $0.label == name } }
    }

    /// The rows of "All details" the filter leaves: every fact that does not stand at the top.
    var detailsShown: [Detail2] {
        let top = Self.exposureFacts + Self.iconFacts
        return (importantShown.filter { !top.contains($0.label) } + (details?.all ?? [])).filter {
            detailsFilter.isEmpty || $0.label.localizedCaseInsensitiveContains(detailsFilter)
                || $0.value.localizedCaseInsensitiveContains(detailsFilter)
        }
    }

    /// The important rows: the core's facts, then the exposure the preset and Auto aim for, which belongs to the edit.
    var importantShown: [Detail2] {
        (details?.important ?? [])
            + (fineMeta.map { [Detail2(label: "Exposure target", value: String(format: "%+.1f EV", $0.targetEv))] } ?? [])
    }

    /// The Details tab is on screen, so a refused description shows there.
    var infoShown: Bool { app.view == .edit && panelTab == .details && !cropping && !toolOpen }
    func dropRefused(_ field: InfoField) { refusedInfo[field] = nil }

    var detailsKey: String { "\(openings) \(hash ?? current?.path ?? "")" }
    /// The description shown, with what is not saved yet; nil until read, and nothing can be edited before that.
    var info: PhotoInfo? { storedInfo.map { unsavedInfo.reduce($0) { $1.field.set($1.text, in: $0) } } }

    /// Reads the open photo's description; an answer for another photo is dropped, as in `loadDetails`.
    func loadInfo() async {
        guard let client, let asked = hash else { return }
        infoError = nil
        do {
            let read = try await client.libraryInfoGet(HashReq(hash: asked))
            if !Task.isCancelled, hash == asked { storedInfo = read }
        } catch {
            if !Task.isCancelled, hash == asked { infoError = AppModel.errorText(error) }
        }
    }

    /// Shows one field of the photo `asked` at once and saves it after the saves before it, on a record read just then:
    /// the core replaces the whole record. Returns why it failed; that is a toast too when its row is not on screen, and
    /// only a toast for a photo no longer open.
    func saveInfo(_ field: InfoField, _ text: String, of asked: String) async -> String? {
        guard let client else { return refuse(field, text, of: asked, "rawflow is not running. Restart it and try again.") }
        infoSaves += 1
        let id = infoSaves
        if hash == asked { unsavedInfo.append((id, field, text)) }
        let before = infoSaving
        let save = Task { () -> String? in
            _ = await before?.value
            defer { unsavedInfo.removeAll { $0.id == id } }
            do {
                let next = field.set(text, in: try await client.libraryInfoGet(HashReq(hash: asked)))
                try await client.libraryInfoSet(InfoSetReq(hash: asked, info: next))
                let read = (try? await client.libraryInfoGet(HashReq(hash: asked))) ?? next  // the core tidies the text
                if hash == asked { (storedInfo, refusedInfo[field]) = (read, nil) }
                return nil
            } catch {
                return refuse(field, text, of: asked, AppModel.errorText(error))
            }
        }
        infoSaving = save
        return await save.value
    }

    private func refuse(_ field: InfoField, _ text: String, of asked: String, _ reason: String) -> String? {
        guard hash == asked else {
            app.say(.error, "The \(field.label.lowercased()) of the photo before was not saved. \(reason)")
            return nil
        }
        refusedInfo[field] = (reason, text)
        if !infoShown { app.say(.error, "The \(field.label.lowercased()) was not saved. \(reason)") }
        return reason
    }

    /// A section's controls in the core's layout order; unknown ids and the controls shown elsewhere are left out.
    func controls(_ section: PanelSection, _ list: KeyPath<SectionLayout, [String]>) -> [PanelControl] {
        let items: [PanelControl]
        if let layout = layout?.sections.first(where: { $0.id == section.id }) {
            items = layout[keyPath: list].compactMap { id in section.controls.first { $0.id == id } }
        } else {
            items = section.controls.filter { list == \.front ? $0.front : !$0.front }
        }
        return items.filter { !SectionView.isHiddenInPanel($0) }
    }

    /// Where ↑ and ↓ can go in the open tab, in the order `PanelView` draws it. Asked at the press, so it is never stale.
    var panelStops: [PanelStops] {
        guard let list = autoShown else { return tabStops }
        let left = list.parts.filter { $0.state == .changed && !list.back.contains($0.id) }.map(\.id.rawValue)
        return [PanelStops(id: AutoResults.section, controls: left + [AutoResults.close])] + tabStops
    }

    private var tabStops: [PanelStops] {
        if panelTab == .details { return detailsStops }
        guard let panel, !controlsOff else { return [] }
        switch panelTab {
        case .details: return []
        case .history:
            let steps = (history ?? []).flatMap { row in
                [row.stop] + (openSteps.contains(row.key) ? row.steps.map(\.stop) : [])
            }
            return (namedSteps.isEmpty ? [] : [PanelStops(id: HistoryList.named, controls: namedSteps.map(\.stop))])
                + [PanelStops(id: HistoryList.steps, controls: steps)]
        case .look:
            // Without a preset Strength is off, and it has no heading to stand on in its place.
            let strength = PanelStops(id: "look", controls: [panel.strength.id])
            return (DocPath.get(doc, "preset") == nil ? [] : [strength]) + notesStops
        case .fineTune: break
        }
        return notesStops + panel.sections.filter { SectionView.hasVisibleControls($0) }.map { section in
            var ids = controls(section, \.front).flatMap(stops)
            let more = controls(section, \.more)
            if !more.isEmpty { ids.append(SectionView.more) }
            if moreOpen.contains(section.id) { ids += more.flatMap(stops) }
            return PanelStops(id: section.id, controls: ids)
        }
    }

    /// Photo notes start closed, so ↓ meets the heading; open, its "Go to" buttons.
    private var notesStops: [PanelStops] {
        guard current != nil else { return [] }
        let links = openSections.contains(PhotoNotesFold.section) ? notesShown.filter { noteLabel($0) != nil } : []
        return [PanelStops(id: PhotoNotesFold.section, controls: links.map(\.id))]
    }

    /// The Details rows; reading and copying work also while the controls are off.
    private var detailsStops: [PanelStops] {
        guard current != nil else { return [] }
        let closeups = PanelStops(
            id: DetailsPanel.closeups,
            controls: closeupsOpen ? [CloseUpsFold.loupe] + (canZoom ? faces.map { CloseUpsFold.face($0.id) } : []) : [])
        let fields = info == nil ? [] : InfoField.allCases.map(\.rawValue)
        let about = PanelStops(
            id: DetailsPanel.description, controls: fields + [DetailsPanel.rating, DetailsPanel.flag])
        guard details != nil else { return [about, closeups] }
        let open = openSections.contains(DetailsPanel.all)
        return [
            PanelStops(
                id: DetailsPanel.important, controls: facts(Self.exposureFacts + Self.iconFacts).map(\.label) + [DetailsPanel.copyAll]),
            about, closeups,
            PanelStops(id: DetailsPanel.all, controls: open ? detailsShown.map(\.label) : []),
        ]
    }

    /// The picture is fully grey, by the photo or its preset; a preset at low Strength leaves colour, so it is not.
    var blackAndWhite: Bool {
        let id = "basic.monochrome"
        return fineShown(id).map { $0 > 0.999 } ?? (DocPath.get(doc, id) == .bool(true))
    }

    /// The colour mixer as it is now, in black and white under the mix's name. Its Reset clears the hidden hues and
    /// saturations too, because they still change the greys.
    func mixer(_ control: PanelControl) -> PanelControl {
        guard blackAndWhite else { return control }
        return PanelControl(
            fields: control.fields, front: control.front, group: control.group, id: control.id, kind: control.kind,
            label: "Black and white mix", short: control.short, track: control.track)
    }

    /// The line under the mix's heading: what stops its sliders from working, else what else acts, else what it does.
    func mixNote(_ control: PanelControl) -> String {
        if fineShown("basic.saturation") ?? DocPath.get(doc, "basic.saturation")?.number ?? 0 <= -99.5 {
            return "Raise Saturation to use the mix"
        }
        if control.fields.contains(where: { !$0.hasSuffix(".l") && abs(DocPath.get(doc, $0)?.number ?? 0) > 1e-9 }) {
            return "Your HSL Hue and Saturation changes act here too. Reset clears them."
        }
        return "Make each colour lighter or darker"
    }

    /// Colour grading's sliders for the chosen tones, then the one for all of them.
    func gradeShown(_ sliders: [PanelControl]) -> [PanelControl] { sliders.filter { $0.group == nil || $0.group == gradeTone } }

    /// A row's stops: its own, and its sliders'. A control the preset holds takes no focus.
    private func stops(_ control: PanelControl) -> [String] {
        func free(_ sliders: [PanelControl]) -> [String] { sliders.filter { !locked($0) }.map(\.id) }
        return switch control.kind {
        case _ where missing(control): [control.id]  // its button to Settings
        case .hsl(let tabs): (blackAndWhite ? [] : [control.id]) + free(tabs.first { $0.id == hslTabId }?.controls ?? [])
        case .splitTone(let sliders): [control.id] + free(gradeShown(sliders))
        default: free([control])
        }
    }

    /// Trip folder id of the open photo: the active folder filter, or the library folder containing its path.
    var currentFolderId: Int? {
        if let f = app.folder { return f }
        return current?.path.flatMap { app.folders.holding([$0]) }
    }

    /// What a fine-tune slider shows besides its knob: the true total (it may pass the track), the tick, the
    /// spoken value and whether the preset holds it. Nil for a control without a field.
    /// The open photo as the library list has it, or with its own marks when a filter left it out. Found by its id: the
    /// key of a photo opened before it was hashed is out of date.
    private var listed: Item? {
        current.map { open in
            app.items.first { $0.itemId == open.itemId || $0.key == open.key } ?? app.marked(open)
        }
    }
    /// The open photo's current cull flag, kept in sync with the library list.
    var currentFlag: Flag { listed?.flag ?? .none }
    /// Its stars, likewise.
    var currentRating: Int { listed?.rating ?? 0 }

    // MARK: Adaptive panel (S10 §2.4): the rules are the core's; this only sends the change and shows the result.

    func show(_ state: PanelState) {
        layout = state
        if let notice = state.notice { panelNotice = notice }
    }

    /// Whether a control shows before its section's "More".
    func isFront(_ id: String) -> Bool { layout?.sections.contains { $0.front.contains(id) } ?? false }

    /// Whether Pin (for a control under "More") or Unpin (for one before it) does something: not in a section that always
    /// shows all of its controls, and the last control before "More" stays there.
    func canPin(_ id: String) -> Bool {
        guard let section = panel?.sections.first(where: { $0.controls.contains { $0.id == id } }),
            SectionView.adapts(section)
        else { return false }
        guard let shown = layout?.sections.first(where: { $0.id == section.id }) else { return true }
        return shown.front != [id]
    }

    /// Pin, Unpin, Show everything, Reset layout, or Undo of the notice.
    func panelChange(_ change: PanelChange, _ id: String? = nil) {
        guard let client else { return }
        Task {
            do {
                let state = try await client.editPanelChange(PanelChangeReq(change: change, id: id))
                if change == .undo { panelNotice = nil }
                show(state)
            } catch { failed(error) }
        }
    }
}
