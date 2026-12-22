// SPDX-License-Identifier: GPL-3.0-or-later
// The panel's composite rows (Tauri `Composites.tsx`, `Row.tsx`): HSL, split toning and the white balance
// picker. Their sliders, labels and tabs come from the core's panel; this only lays them out, and the
// panel around them turns them off. The tone curve is `CurveEditor.swift`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PanelSection
import SwiftUI

/// Heading, a segmented tab picker (Hue, Saturation, Luminance) and the open tab's sliders. Usage counts under the
/// HSL control (the core maps the child ids to their owner).
struct HslRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tabs: [PanelSection]
    let tokens: Tokens

    /// The colour alone ("Red"): the open tab above already says "hue", and the full label stays in the tooltip.
    private func short(_ child: PanelControl, in tab: PanelSection) -> PanelControl {
        let tail = " " + tab.label.lowercased()
        guard child.label.hasSuffix(tail) else { return child }
        return PanelControl(
            fields: child.fields, front: child.front, group: child.group, id: child.id, kind: child.kind,
            label: child.label, short: String(child.label.dropLast(tail.count)))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: control.label, tokens: tokens)
            // The model keeps the tab: the "?" explains the open one.
            SlidingTabs(items: tabs.map(\.id), selection: $model.hslTabId, look: .pill, tokens: tokens, help: { _ in "HSL channel" }) { id in
                tabs.first { $0.id == id }?.label ?? id
            }
            .accessibilityLabel("HSL channel")
            .panelStop(control.id, ring: tokens)
            .onPanelKey { key in
                guard case .step(let by) = key, abs(by) == 1 else { return false }
                let next = (tabs.firstIndex { $0.id == model.hslTabId } ?? 0) + Int(by)
                if tabs.indices.contains(next) { model.hslTabId = tabs[next].id }
                return true
            }
            .padding(.bottom, Scale.Space.xs)
            if let tab = tabs.first(where: { $0.id == model.hslTabId }) {
                ForEach(tab.controls) { child in
                    SliderRow(
                        model: model, control: short(child, in: tab), tokens: tokens, value: model.value(child),
                        fine: model.fineRead(child)
                    )
                    .equatable()
                }
            }
        }
    }
}

/// Heading and the split-toning sliders.
struct SplitToneRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let controls: [PanelControl]
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: control.label, tokens: tokens)
            ForEach(controls) { child in
                SliderRow(model: model, control: child, tokens: tokens, value: model.value(child), fine: model.fineRead(child))
                    .equatable()
            }
        }
    }
}

struct WbPickerRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        // On the panel grid like every other row: the name in the label column, the button over the slider column.
        HStack(spacing: Scale.Space.s) {
            Text("Picker").font(.scale(.label)).foregroundStyle(tokens(.muted))
                .frame(width: PanelGrid.label, alignment: .leading)
            Button { model.togglePicking() } label: {
                Label(model.picking ? "Click the photo…" : "Pick from photo", systemImage: "eyedropper")
                    .lineLimit(1)
                    .frame(maxWidth: .infinity)
            }
            .kitButton(.chip(on: model.picking), tokens)
            .accessibilityLabel(Text(verbatim: control.label))
            .help("White balance picker (W): click something that should be grey or white")
            .panelStop(control.id, ring: tokens)
            .onPanelKey {
                if $0 == .enter { model.togglePicking() }
                return $0 == .enter
            }
        }
        .frame(height: PanelGrid.rowHeight)
    }
}
