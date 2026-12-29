// SPDX-License-Identifier: GPL-3.0-or-later
// The top of the Fine-tune panel, which does not scroll: histogram and clipping switches. And the actions of every panel.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Histogram
import SwiftUI

struct PinnedHistogram: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            // Auto's list stands in this place, of the same height, so no slider moves under the pointer.
            if let list = model.autoShown {
                AutoResults(model: model, list: list, tokens: tokens)
                if list.parts.count == 1 { HistogramBox(model: model, tokens: tokens) }
            } else {
                HistogramBox(model: model, tokens: tokens)
                ClippingRow(model: model, tokens: tokens).frame(height: 20)
            }
        }
        .frame(height: AutoResults.height(3), alignment: .top)
        .pinnedTop(tokens)
    }
}

/// The histogram's own view, so a reply that sets it does not re-run `PanelView`.
private struct HistogramBox: View {
    let model: EditModel
    let tokens: Tokens

    @State private var pointed = false

    var body: some View {
        HistogramView(histogram: model.histogram, tokens: tokens)
            .overlay { if pointed { names.transition(.opacity) } }
            .motion(.fast, value: pointed)
            .onHover { pointed = $0 }
            .lightsParts(model)
    }

    /// The names of the curve's parts, while the pointer is here (S15 §3.9).
    private var names: some View {
        GeometryReader { geo in
            ForEach(CurveRow.parts, id: \.name) { part in
                Rectangle().fill(tokens(.line)).frame(width: 1)
                    .position(x: part.x * geo.size.width, y: geo.size.height / 2)
            }
            PartNames(token: .text, lit: model.litPart, tokens: tokens).background(tokens(.bg).opacity(0.8))
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Under the histogram: the two clipping switches.
struct ClippingRow: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.xs) {
                Text("Clipping").fixedSize().accessibilityHidden(true)
                Spacer(minLength: Scale.Space.xs)
                Text("Highlights").fixedSize().accessibilityHidden(true)
                Toggle("Highlights", isOn: $model.clipHighlights)
                    .accessibilityLabel("Highlight clipping")
                    .help("Highlight clipping (J)")
                Text("Shadows").fixedSize().accessibilityHidden(true).padding(.leading, Scale.Space.xs)
                Toggle("Shadows", isOn: $model.clipShadows)
                    .accessibilityLabel("Shadow clipping")
                    .help("Shadow clipping (J)")
            }
            .labelsHidden()
            .toggleStyle(.switch)
            .controlSize(.mini)
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(.muted))
    }
}

/// At the right of a panel's title: copy and paste, and a menu with what acts on the whole edit. In Fine-tune it also has
/// what the panel shows, and its layout (Tauri `Panel.tsx`).
struct PanelActions: View {
    let model: EditModel
    let tokens: Tokens

    private func tip(_ label: String, _ action: String) -> Text { Text(verbatim: EditView.tip(label, action, model.app.router)) }

    var body: some View {
        let app = model.app
        let off = model.controlsOff || app.batchRunning
        HStack(spacing: Scale.Space.xs) {
            if model.panelTab == .fineTune { AutoChip(model: model, scope: .fineTune, tokens: tokens) }
            Button("Copy") { model.copyEdits() }
                .kitButton(.chip(on: false), tokens)
                .disabled(model.hash == nil || model.controlsOff)
                .help(tip("Copy this photo's edit", "edit.copy"))
            Button("Paste…") { app.paste() }
                .kitButton(.chip(on: false), tokens)
                .disabled(off)
                .help(tip("Choose what to paste", "edit.paste_picker"))
            Menu {
                Button("Use the edit of the photo before") { app.applyPrevious() }.disabled(off || app.previousPhoto == nil)
                Button("Reset to original") { model.resetAll() }.disabled(!model.canReset)
                if model.panelTab == .fineTune {
                    Button("Which do you prefer?…") { model.startPrefer() }.disabled(off)
                    Divider()
                    Group { layout }.disabled(model.panel == nil || model.controlsOff)
                }
            } label: {
                Image(systemName: "ellipsis")
                    .frame(width: UIPolicy.minimumTarget, height: UIPolicy.minimumTarget)
                    .contentShape(.rect)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .hoverRow(tokens)
            .pointerStyle(.link)
            .help("More for this edit")
            .accessibilityLabel("More for this edit")
            .disabled(model.current == nil)
        }
    }

    @ViewBuilder private var layout: some View {
        Toggle(
            "Learning mode",
            isOn: Binding(get: { model.learningMode }, set: { model.setLearningMode($0) }))
        Button("Show everything") { model.panelChange(.showEverything) }
        Button("Reset layout") { model.panelChange(.resetLayout) }
        Menu("Customise") {
            ForEach((model.panel?.sections ?? []).filter(SectionView.adapts)) { section in
                Section(section.label) {
                    ForEach(section.controls.filter { !SectionView.isHiddenInPanel($0) }) { control in
                        Toggle(
                            isOn: Binding(
                                get: { model.isFront(control.id) },
                                set: { model.panelChange($0 ? .pin : .unpin, control.id) })
                        ) { Text(verbatim: control.label) }
                        .disabled(!model.canPin(control.id))
                    }
                }
            }
        }
    }
}

struct HistogramView: View {
    let histogram: Histogram?
    let tokens: Tokens

    var body: some View {
        Canvas { ctx, size in
            guard let h = histogram, let top = h.luma.max(), top > 0 else { return }
            for (bins, token) in [(h.r, Token.danger), (h.g, .success), (h.b, .info), (h.luma, .text)] {
                guard bins.count > 1 else { continue }
                var path = Path()
                path.move(to: CGPoint(x: 0, y: size.height))
                for (i, n) in bins.enumerated() {
                    let x = size.width * Double(i) / Double(bins.count - 1)
                    path.addLine(to: CGPoint(x: x, y: size.height * (1 - min(1, Double(n) / Double(top)))))
                }
                path.addLine(to: CGPoint(x: size.width, y: size.height))
                ctx.fill(path, with: .color(tokens(token).opacity(0.35)))
            }
        }
        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
        .accessibilityLabel("Histogram")
    }
}
