// SPDX-License-Identifier: GPL-3.0-or-later
// The "?" of a panel row in learning mode and its popover (Tauri `Row.tsx`, `ExplainPopover.tsx`): the help line, then
// the photo with the control at each of two values, side by side. Every text and the "no visible change" call come from
// the core; nothing is committed.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.PanelControl
import SwiftUI

struct ExplainButton: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        let shown = Binding(
            get: { model.explain?.control.id == control.id },
            set: { on in if on { model.explainOpen(control) } else { model.explainClose(control.id) } })
        Button { shown.wrappedValue.toggle() } label: { Image(systemName: "questionmark.circle") }
            .buttonStyle(.borderless)
            .help(Text(verbatim: "Explain \(control.label)"))
            .accessibilityLabel(Text(verbatim: "Explain \(control.label)"))
            .popover(isPresented: shown, arrowEdge: .leading) {
                ExplainPopover(model: model, control: control, tokens: tokens)
            }
    }
}

struct ExplainPopover: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    static let frameWidth: CGFloat = 220
    static let frameHeight: CGFloat = 147  // 3:2, the usual RAW frame

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let explain = model.explain, explain.control.id == control.id {
                if let plan = explain.plan {
                    if !plan.help.isEmpty { Text(verbatim: plan.help).fixedSize(horizontal: false, vertical: true) }
                    if explain.same {
                        Text(verbatim: plan.noChange)
                    } else {
                        HStack(alignment: .top, spacing: 8) {
                            ForEach(Array(plan.captions.enumerated()), id: \.offset) { i, caption in
                                VStack(spacing: 4) {
                                    // A fixed slot: a popover keeps the size it opened with, so nothing may grow later.
                                    ZStack {
                                        RoundedRectangle(cornerRadius: 4).fill(.quaternary)
                                        if explain.images.indices.contains(i) {
                                            Image(
                                                explain.images[i], scale: 1,
                                                label: Text(verbatim: "\(control.label) \(caption)")
                                            )
                                            .resizable().scaledToFit()
                                        } else {
                                            ProgressView().controlSize(.small)
                                        }
                                    }
                                    .frame(width: Self.frameWidth, height: Self.frameHeight)
                                    Text(verbatim: explain.busy ? "\(caption) \(plan.updating)" : caption)
                                        .font(.caption)
                                }
                            }
                        }
                    }
                }
                if let failure = explain.failure {
                    Text(verbatim: failure).foregroundStyle(tokens(.danger)).accessibilityAddTraits(.isStaticText)
                }
            }
            Button("Close") { model.explainClose(control.id) }
                .keyboardShortcut(.cancelAction)
        }
        .padding(12)
        // Fixed width: NSPopover sizes itself once, on open, so the text and frames that arrive later must fit it.
        .frame(width: Self.frameWidth * 2 + 8 + 24, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "About \(control.label)"))
        .onChange(of: model.docStamp) { model.explainDocChanged() }
        .onChange(of: model.hslTab) { if control.id == "basic.hsl" { model.explainOpen(control) } }
    }
}
