// SPDX-License-Identifier: GPL-3.0-or-later
// The panel's composite rows (Tauri `Composites.tsx`, `Row.tsx`): HSL, split toning, Rotate, Auto and the white balance
// picker, and the Crop button. Their sliders, labels and tabs come from the core's panel; this only lays them out, and the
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

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            Text(verbatim: control.label).foregroundStyle(tokens(.muted))
            // The model keeps the tab: the "?" explains the open one.
            SlidingTabs(items: tabs.map(\.id), selection: $model.hslTabId, look: .pill, tokens: tokens, help: { _ in "HSL channel" }) { id in
                tabs.first { $0.id == id }?.label ?? id
            }
            .accessibilityLabel("HSL channel")
            ForEach(tabs.first { $0.id == model.hslTabId }?.controls ?? []) { child in
                SliderRow(model: model, control: child, tokens: tokens, value: model.value(child), fine: model.fineRead(child))
                    .equatable()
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
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            Text(verbatim: control.label).foregroundStyle(tokens(.muted))
            ForEach(controls) { child in
                SliderRow(model: model, control: child, tokens: tokens, value: model.value(child), fine: model.fineRead(child))
                    .equatable()
            }
        }
    }
}

/// "Rotate" with its two buttons; the panel row counts as a use of the control, the rail does not.
struct RotateRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        HStack {
            Text(verbatim: control.label)
            Spacer()
            Button("Rotate left") { model.rotate(-1, count: true) }
                .kitButton(.secondary, tokens)
                .help("Rotate left (⌘[)")
            Button("Rotate right") { model.rotate(1, count: true) }
                .kitButton(.secondary, tokens)
                .help("Rotate right (⌘])")
        }
    }
}

/// The Light section's Auto button: sets the Light sliders from the rendered histogram (`edit_auto_light`).
struct AutoRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        Button { model.autoLight() } label: { Text(verbatim: control.label) }
            .kitButton(.secondary, tokens, busy: model.autoEditing == .light)
            .help("Auto light adjustments")
    }
}

/// The panel's Crop button, labelled by the core; it does what the rail button and key R do.
struct CropRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        Button { model.toggleCropping() } label: { Text(verbatim: control.label) }
            .kitButton(.secondary, tokens)
            .help("Crop (R)")
    }
}

struct WbPickerRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        Button { model.togglePicking() } label: { Text(verbatim: control.label) }
            .kitButton(.secondary, tokens)
            .help("White balance picker (W)")
    }
}
