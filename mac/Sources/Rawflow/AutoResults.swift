// SPDX-License-Identifier: GPL-3.0-or-later
// Auto's buttons with their badge, and the list of what Auto did (S15 §3.4).
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import enum RawflowProtocol.AutoScope
import enum RawflowProtocol.ItemKey
import struct RawflowProtocol.AutoPart
import struct RawflowProtocol.AutoReplaces
import SwiftUI

enum AutoWords {
    /// What the badge says: which values set by hand Auto will replace, or on how many of `photos` there are some.
    static func warning(_ found: AutoReplaces?, photos: Int = 1) -> String? {
        guard let found, found.photos > 0 else { return nil }
        if photos > 1 {
            return "\(found.photos) of \(photos) photos \(found.photos == 1 ? "has" : "have") values set by hand. "
                + "Auto will replace them. Undo brings them back."
        }
        var names: [String] = []
        for value in found.values where !names.contains(value.label) { names.append(value.label) }
        guard let last = names.last else { return nil }
        if names.count == 1 { return "You set \(last) by hand. Auto will replace it. Undo brings it back." }
        return "You set \(names.dropLast().joined(separator: ", ")) and \(last) by hand. Auto will replace them. Undo brings them back."
    }

    static func help(_ scope: AutoScope) -> String {
        switch scope {
        case .all, .fineTune: "Measure this photo and correct its light, white balance and noise"
        case .light: "Measure this photo and correct its light"
        case .wb: "Measure this photo and correct its white balance"
        case .detail: "Measure this photo and reduce its noise"
        }
    }

    static func name(_ scope: AutoScope) -> String {
        switch scope {
        case .all: "Auto"
        case .fineTune: "Auto for Fine-tune"
        case .light: "Auto for Light"
        case .wb: "Auto for White balance"
        case .detail: "Auto for Detail"
        }
    }
}

extension View {
    /// The hand on an Auto button that would replace values set by hand, with the reason as its tooltip and for VoiceOver.
    /// It lies on the corner, so the button keeps its size and place.
    func handBadge(_ warning: String?, help: String, _ tokens: Tokens) -> some View {
        overlay(alignment: .topTrailing) {
            if warning != nil {
                Image(systemName: "hand.raised.fill")
                    .font(.scale(.caption)).imageScale(.small).foregroundStyle(tokens(.text))
                    .frame(width: 16, height: 16)
                    .background(tokens(.surface), in: .circle)
                    .overlay { Circle().strokeBorder(tokens(.warning)) }
                    .offset(x: 6, y: -6)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
        }
        .help(Text(verbatim: warning ?? help))
        .accessibilityHint(Text(verbatim: warning ?? help))
    }
}

/// "Auto" in a panel's or a section's heading.
struct AutoChip: View {
    let model: EditModel
    let scope: AutoScope
    let tokens: Tokens

    var body: some View {
        Button("Auto") { model.autoFix(scope) }
            .kitButton(.chip(on: false), tokens, busy: model.autoEditing == .fix(scope))
            .disabled(model.controlsOff)
            .handBadge(AutoWords.warning(model.autoHand[scope]), help: AutoWords.help(scope), tokens)
            .accessibilityLabel(Text(verbatim: AutoWords.name(scope)))
    }
}

/// Auto for the whole photo, above the tools. Outlined: it does something, the tools under it open something.
struct AutoMaster: View {
    let model: EditModel
    let tokens: Tokens
    let pressed: () -> Void
    @State private var stage = LoadPhase.Stage.hidden

    var body: some View {
        let busy = model.autoEditing == .fix(.all)
        Button {
            pressed()
            model.autoFix(.all)
        } label: {
            VStack(spacing: Scale.Space.xs) {
                Image(systemName: "wand.and.stars").font(.title3).opacity(stage == .hidden ? 1 : 0)
                    .overlay { if stage != .hidden { BusyMark() } }
                    .frame(height: 20)
                Text("Auto").font(.scale(.caption)).fontWeight(.semibold)
            }
            .foregroundStyle(tokens(.text))
            .frame(width: ToolColumn.width - Scale.Space.l, height: 52)
            .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.muted).opacity(0.5)) }
            .contentShape(.rect)
        }
        .buttonStyle(ToolButtonStyle(tokens: tokens))
        .loadStage(busy, $stage)
        .allowsHitTesting(!busy)
        .disabled(model.controlsOff)
        .handBadge(
            AutoWords.warning(model.autoHand[.all]),
            help: EditView.tip("Auto", "edit.auto", model.app.router) + ": " + AutoWords.help(.all), tokens)
        .accessibilityLabel("Auto")
    }
}

/// Auto on several photos, each measured on its own; one undo.
struct AutoBatchButton: View {
    let app: AppModel
    let keys: [ItemKey]
    let kind: KitButton
    /// As wide as its place.
    var wide = false
    let tokens: Tokens
    @State private var found: AutoReplaces?

    private struct Ask: Equatable {
        let keys: [ItemKey]
        let turn: Int
    }

    var body: some View {
        Button { app.autoFix(keys) } label: { Text("Auto").frame(maxWidth: wide ? .infinity : nil) }
            .kitButton(kind, tokens)
            .handBadge(
                AutoWords.warning(found, photos: keys.count),
                help: keys.count > 1 ? "Measure each photo and correct its light, white balance and noise" : AutoWords.help(.all), tokens)
            // `flow.turn` goes up after every edit, once they are quiet, and at the end of every job.
            .task(id: Ask(keys: keys, turn: app.flow.turn)) {
                try? await Task.sleep(for: .milliseconds(400))
                guard !Task.isCancelled else { return }
                let now = await app.autoReplaces(keys)
                if !Task.isCancelled { found = now }
            }
            .onChange(of: keys) { found = nil }
    }
}

/// What Auto did, a row for each part, in the core's words. What it changed can be taken back part by part.
struct AutoResults: View {
    let model: EditModel
    let list: AutoList
    let tokens: Tokens

    /// Its place among the panel's keyboard stops.
    nonisolated static let section = "auto"
    nonisolated static let close = "close"

    private static let row = UIPolicy.minimumTarget
    static func height(_ parts: Int) -> CGFloat { row * CGFloat(parts + 1) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Scale.Space.s) {
                Text("Auto").fontWeight(.semibold).accessibilityAddTraits(.isHeader)
                if list.again { Text("Nothing more to do").foregroundStyle(tokens(.muted)) }
                Spacer(minLength: 0)
                Button("Close", systemImage: "xmark") { model.closeAutoList() }
                    .kitButton(.icon(), tokens).help("Close this list")
                    .stop(Self.close, tokens) { model.closeAutoList() }
            }
            .frame(height: Self.row)
            ForEach(Array(list.parts.enumerated()), id: \.element.id) { i, part in
                row(part).staggerIn(i, active: list.clicked)
            }
        }
        .font(.scale(.label))
        .lineLimit(1)
        .environment(\.panelSection, Self.section)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("What Auto did")
    }

    private func row(_ part: AutoPart) -> some View {
        let changed = part.state == .changed
        let back = list.back.contains(part.id)
        return HStack(spacing: Scale.Space.s) {
            Image(systemName: back ? "arrow.uturn.backward" : changed ? "checkmark" : "minus")
                .foregroundStyle(tokens(.muted)).frame(width: 16).accessibilityHidden(true)
            Text(verbatim: part.words).foregroundStyle(tokens(changed && !back ? .text : .muted))
            Spacer(minLength: 0)
            if back {
                Text("Taken back").foregroundStyle(tokens(.muted))
            } else if changed {
                Button("Take back") { model.autoTakeBack(part) }
                    .kitButton(.link, tokens, busy: model.autoEditing == .back(part.id))
                    .disabled(model.controlsOff)
                    .help("Put this part back to what it was before Auto")
                    .accessibilityLabel(Text(verbatim: "Take back: \(part.words)"))
                    .stop(part.id.rawValue, tokens) { model.autoTakeBack(part) }
            }
        }
        .frame(height: Self.row)
    }
}

extension View {
    /// A button the panel's arrows reach; Return presses it.
    fileprivate func stop(_ id: String, _ tokens: Tokens, press: @escaping () -> Void) -> some View {
        panelStop(id, ring: tokens).onPanelKey {
            if $0 == .enter { press() }
            return $0 == .enter
        }
    }
}
