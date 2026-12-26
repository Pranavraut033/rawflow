// SPDX-License-Identifier: GPL-3.0-or-later
// The top of the Fine-tune tab, which does not scroll: histogram, clipping switches and the panel menu.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Histogram
import SwiftUI

struct PinnedHistogram: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HistogramBox(model: model, tokens: tokens).frame(height: 72)
            ClippingRow(model: model, tokens: tokens)
        }
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, Scale.Space.xs)
        // One point down, over the line of the first heading: a single line at rest and while the rows scroll under it.
        .overlay(alignment: .bottom) { Rectangle().fill(tokens(.line)).frame(height: 1).offset(y: 1) }
        .zIndex(1)
    }
}

/// The histogram's own view, so a reply that sets it does not re-run `PanelView`.
private struct HistogramBox: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View { HistogramView(histogram: model.histogram, tokens: tokens) }
}

/// Under the histogram: the two clipping switches and the panel menu. It just fits the panel's width, so a switch stands
/// close to its word and the menu reaches into the panel's margin.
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
            PanelMenu(model: model, tokens: tokens).padding(.trailing, -Scale.Space.s)
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(.muted))
    }
}

/// What the panel shows, and its layout (Tauri `Panel.tsx`).
private struct PanelMenu: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        Menu {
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
                        }
                    }
                }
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
        .help("Panel menu")
        .accessibilityLabel("Panel menu")
        .disabled(model.panel == nil || model.controlsOff)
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
