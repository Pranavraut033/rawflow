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
            .kitButton(.icon(), tokens)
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
    private static let captionHeight: CGFloat = 20
    /// Three lines of help, the longest text at this width.
    private static let helpHeight: CGFloat = 48

    var body: some View {
        // Everything has its place from the start: a popover keeps the size it opened with, so nothing may grow later.
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            if let explain = model.explain, explain.control.id == control.id {
                let failed = explain.failure != nil
                Text(verbatim: explain.plan?.help ?? "")
                    .font(.scale(.body))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, minHeight: Self.helpHeight, alignment: .topLeading)
                    .loading(explain.plan == nil && !failed, label: "Reading about this control…") {
                        SkeletonText(tokens: tokens, lines: 3)
                    }
                Group {
                    if let failure = explain.failure {
                        VStack(spacing: Scale.Space.m) {
                            NoticeLine(.error, failure, tokens)
                            Button("Try again") { model.explainOpen(control) }.kitButton(.secondary, tokens)
                        }
                    } else if explain.same {
                        NoticeLine(.info, explain.plan?.noChange ?? "", tokens)
                    } else {
                        HStack(alignment: .top, spacing: Scale.Space.s) {
                            ForEach(0..<2, id: \.self) { pane(explain, $0) }
                        }
                    }
                }
                .frame(maxWidth: .infinity, minHeight: Self.frameHeight + Self.captionHeight)
            }
            Button("Close") { model.explainClose(control.id) }
                .kitButton(.secondary, tokens)
                .keyboardShortcut(.cancelAction)
        }
        .padding(Scale.Space.m)
        // Fixed width: NSPopover sizes itself once, on open, so the text and frames that arrive later must fit it.
        .frame(width: Self.frameWidth * 2 + Scale.Space.s + Scale.Space.m * 2, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "About \(control.label)"))
        .onChange(of: model.docStamp) { model.explainDocChanged() }
        .onChange(of: model.hslTabId) { if control.id == "basic.hsl" { model.explainOpen(control) } }
    }

    /// One of the two values: its picture, kept while a newer one is drawn, and its caption.
    private func pane(_ explain: EditModel.Explain, _ i: Int) -> some View {
        let caption = explain.plan.flatMap { $0.captions.indices.contains(i) ? $0.captions[i] : nil }
        let image = explain.images.indices.contains(i) ? explain.images[i] : nil
        return VStack(spacing: Scale.Space.xs) {
            ZStack {
                Rectangle().fill(tokens(.photoSurround))
                if let image {
                    Image(image, scale: 1, label: Text(verbatim: "\(control.label) \(caption ?? "")"))
                        .resizable().scaledToFit()
                }
            }
            .frame(width: Self.frameWidth, height: Self.frameHeight)
            .loading(image == nil, label: "Drawing the photo…") { Skeleton(tokens: tokens) }
            .clipShape(.rect(cornerRadius: Scale.Radius.small))
            Text(verbatim: explain.busy && image != nil ? "\(caption ?? "") \(explain.plan?.updating ?? "")" : caption ?? " ")
                .font(.scale(.caption)).foregroundStyle(tokens(.muted)).lineLimit(1)
        }
    }
}
