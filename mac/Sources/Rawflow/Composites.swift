// SPDX-License-Identifier: GPL-3.0-or-later
// The panel's composite rows (Tauri `Composites.tsx`, `Row.tsx`): HSL, colour grading and the white balance
// picker. Their sliders, labels and tabs come from the core's panel; this only lays them out, and the
// panel around them turns them off. The tone curve is `CurveEditor.swift`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PanelSection
import SwiftUI

/// A composite's heading, with its "?" in learning mode and the Reset of all its sliders.
private struct CompositeHeader: View {
    let model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        PanelSubheader(title: control.label, tokens: tokens) {
            if model.learningMode { ExplainButton(model: model, control: control, tokens: tokens) }
            Button("Reset") { if model.disabled == nil { model.reset(control) } }
                .kitButton(.chip(on: false), tokens)
                .disabled(model.controlsOff || !model.hasOwn(control))
                .help(Text(verbatim: "Reset \(control.label)"))
                .accessibilityLabel(Text(verbatim: "Reset \(control.label)"))
        }
    }
}

/// One slider of a composite. Its menu resets it alone.
private struct CompositeSlider: View {
    let model: EditModel
    let control: PanelControl
    let tokens: Tokens
    var oneLine = false

    var body: some View {
        SliderRow(
            model: model, control: control, tokens: tokens, value: model.value(control), oneLine: oneLine,
            fine: model.fineRead(control))
            .equatable()
            .contextMenu { Button("Reset") { if model.disabled == nil { model.reset(control) } } }
    }
}

/// A composite's choice of what its sliders act on, one keyboard stop: ← and → change it.
private struct CompositeTabs: View {
    let label: String
    let control: PanelControl
    let items: [String]
    @Binding var selection: String
    let tokens: Tokens
    let title: (String) -> String

    var body: some View {
        SlidingTabs(items: items, selection: $selection, look: .pill, tokens: tokens, help: { _ in label }, title: title)
            .accessibilityLabel(Text(verbatim: label))
            .panelStop(control.id, ring: tokens)
            .onPanelKey { key in
                guard case .step(let by) = key, abs(by) == 1 else { return false }
                let next = (items.firstIndex(of: selection) ?? 0) + Int(by)
                if items.indices.contains(next) { selection = items[next] }
                return true
            }
            .padding(.bottom, Scale.Space.xs)
    }
}

/// Heading, a segmented tab picker (Hue, Saturation, Luminance) and the open tab's sliders. Usage counts under the
/// HSL control (the core maps the child ids to their owner). In black and white: the Luminance sliders as the mix.
struct HslRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tabs: [PanelSection]
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            CompositeHeader(model: model, control: model.mixer(control), tokens: tokens)
            if model.blackAndWhite {
                Text(verbatim: model.mixNote(control)).font(.scale(.caption)).foregroundStyle(tokens(.muted))
                    .padding(.bottom, Scale.Space.xs)
            } else {
                // The model keeps the tab: the "?" explains the open one.
                CompositeTabs(
                    label: "HSL channel", control: control, items: tabs.map(\.id), selection: $model.hslTabId, tokens: tokens
                ) { id in tabs.first { $0.id == id }?.label ?? id }
            }
            if let tab = tabs.first(where: { $0.id == model.hslTabId }) {
                ForEach(tab.controls) { CompositeSlider(model: model, control: $0, tokens: tokens, oneLine: true) }
            }
        }
    }
}

/// Heading, the choice of tones (Shadows, Midtones, Highlights), its Hue and Strength, and Balance for all three.
struct SplitToneRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let controls: [PanelControl]
    let tokens: Tokens

    private var tones: [String] {
        controls.compactMap(\.group).reduce(into: []) { if $0.last != $1 { $0.append($1) } }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            CompositeHeader(model: model, control: control, tokens: tokens)
            CompositeTabs(
                label: "Tones to colour", control: control, items: tones, selection: $model.gradeTone, tokens: tokens
            ) { $0 }
            ForEach(model.gradeShown(controls)) { CompositeSlider(model: model, control: $0, tokens: tokens) }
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
                .frame(width: PanelGrid.label + PanelGrid.reset, alignment: .leading)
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
