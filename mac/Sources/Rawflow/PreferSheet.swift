// SPDX-License-Identifier: GPL-3.0-or-later
// "Which do you prefer?" (S15 §4): two versions of the person's own photo, one choice at a time. And the line that offers it.
import AppKit
import RawflowKit
import SwiftUI

extension View {
    func preferSheet(_ model: EditModel, _ tokens: Tokens) -> some View {
        sheet(isPresented: Binding(get: { model.prefer != nil }, set: { if !$0 { model.prefer?.finish() } })) {
            if let questions = model.prefer { PreferSheet(questions: questions, tokens: tokens) }
        }
    }
}

private struct PreferSheet: View {
    let questions: PreferModel
    let tokens: Tokens
    /// The tick on the chosen picture eases in for a click only.
    @State private var clicked = false
    @FocusState private var here: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            HStack(alignment: .firstTextBaseline) {
                PageTitle("Which do you prefer?", tokens)
                Spacer()
                if let pair = questions.shown?.pair {
                    Text(verbatim: "\(pair.step + 1) of \(pair.total)").monospacedDigit().foregroundStyle(tokens(.muted))
                }
            }
            Text("Choose with a click, or with ← and →. Your choices become this photo's edit.")
                .foregroundStyle(tokens(.muted))
            HStack(alignment: .top, spacing: Scale.Space.l) {
                side(.a, "ArrowLeft")
                side(.b, "ArrowRight")
            }
            .loading(questions.shown == nil && questions.failure == nil, label: "Drawing two versions of your photo…") {
                HStack(spacing: Scale.Space.l) {
                    ForEach(0..<2, id: \.self) { _ in
                        Skeleton(tokens: tokens).frame(width: PreferModel.picture.width, height: PreferModel.picture.height)
                    }
                }
                .frame(maxHeight: .infinity, alignment: .top)
            }
            HStack(spacing: Scale.Space.s) {
                ErrorSlot(text: questions.failure, tokens: tokens)
                if questions.failure != nil { Button("Try again") { questions.retry() }.kitButton(.link, tokens) }
                Spacer()
                Button("Skip") { questions.finish() }
                    .kitButton(.secondary, tokens)
                    .keyboardShortcut(.cancelAction)
                    .help("Stop here and keep what you chose (Esc)")
            }
        }
        .sheetPage(tokens, width: PreferModel.picture.width * 2 + Scale.Space.l + Scale.Space.xl * 2)
        .focusable()
        .focused($here)
        .focusEffectDisabled()
        .onAppear { here = true }
        .onKeyPress(keys: [.leftArrow, .rightArrow], phases: .down) { press in
            clicked = false
            questions.choose(press.key == .leftArrow ? .a : .b)
            return .handled
        }
    }

    private func side(_ side: PreferModel.Side, _ key: String) -> some View {
        let label = questions.shown.map { side == .a ? $0.pair.a.label : $0.pair.b.label } ?? " "
        let image = questions.shown.map { side == .a ? $0.a : $0.b }
        return Button {
            clicked = startedByPointer
            questions.choose(side)
        } label: {
            VStack(spacing: Scale.Space.s) {
                // A new picture cuts in: the two are compared, so nothing may blend them.
                Rectangle().fill(tokens(.photoSurround))
                    .overlay { if let image { Image(nsImage: image).resizable().scaledToFit() } }
                    .frame(width: PreferModel.picture.width, height: PreferModel.picture.height)
                    .clipShape(.rect(cornerRadius: Scale.Radius.medium))
                    .picked(questions.picked == side, tokens, corner: .topTrailing, tick: .heading, inset: Scale.Space.s, grows: clicked)
                HStack(spacing: Scale.Space.s) {
                    KeyCap(KeyMenuItem.symbols(key), tokens).accessibilityHidden(true)
                    Text(verbatim: label).fontWeight(.medium)
                }
                .frame(minHeight: UIPolicy.minimumTarget)
            }
        }
        .kitButton(.tile, tokens)
        .tileRing(tokens)
        .accessibilityLabel(Text(verbatim: label))
        .accessibilityAddTraits(questions.picked == side ? .isSelected : [])
    }
}

/// Offers the questions in Fine-tune, once per library and only while no photo in it has an edit. It waits to
/// come or go while the pointer is on the rows under it.
struct PreferOffer: View {
    let model: EditModel
    let pointed: Bool
    let tokens: Tokens
    @State private var shown = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let open = model.offer == true && model.history?.isEmpty == true && model.current != nil
        VStack(spacing: 0) {
            if shown {
                HStack(alignment: .top, spacing: Scale.Space.xs) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Not sure where to start?").foregroundStyle(tokens(.muted)).frame(minHeight: UIPolicy.minimumTarget)
                        Button("Compare two versions of this photo") {
                            shown = false
                            model.startPrefer()
                        }
                        .kitButton(.link, tokens)
                        .help("A few quick choices give this photo its first edit")
                    }
                    Spacer(minLength: 0)
                    Button("Close", systemImage: "xmark") {
                        policy.easeIfClicked(.exit) { shown = false }
                        model.dropOffer()
                    }
                    .kitButton(.icon(), tokens).help("Do not offer this again")
                }
                .font(.scale(.label))
                .padding(.horizontal, PanelView.rowPadding)
                .padding(.vertical, Scale.Space.xs)
                .transition(policy.fade)
            }
        }
        .task { await model.readOffer() }
        .onChange(of: open, initial: true) { if !pointed { shown = open } }
        .onChange(of: pointed) { if !pointed { shown = open } }
        .onChange(of: model.history?.isEmpty == false) { _, edited in if edited { model.offer = false } }
    }
}
