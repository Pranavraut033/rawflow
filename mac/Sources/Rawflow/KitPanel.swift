// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's pieces for the right panel (`design/BRAND.md`): the row grid, the two levels of heading, and the key cap of
// the shortcut sheet.
import RawflowKit
import SwiftUI

/// The columns of a panel row, the same in every row: label, slider (fills), value, reset, "?" in learning mode. The
/// reset and "?" columns are kept while empty (a `Color.clear`, not an empty `Group`), so the sliders line up.
enum PanelGrid {
    static let label: CGFloat = 84
    static let value: CGFloat = 48
    static let reset: CGFloat = 20
    static let help: CGFloat = 20
    static let rowHeight: CGFloat = 26
}

/// The header of a panel section: a hairline over it, a title that opens and closes what follows, and a slot at the
/// right for small buttons. A click eases the change, a key makes it at once. The title takes the focus; its keys are the
/// caller's.
struct PanelSectionHeader<Accessory: View>: View {
    let title: String
    @Binding var open: Bool
    let tokens: Tokens
    @ViewBuilder let accessory: Accessory
    @FocusState private var focused: Bool
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            Button {
                policy.easeIfClicked(open ? .exit : .standard) { open.toggle() }
            } label: {
                HStack(spacing: Scale.Space.xs) {
                    Image(systemName: "chevron.right")
                        .font(.scale(.caption)).fontWeight(.semibold)
                        .foregroundStyle(tokens(.muted))
                        .rotationEffect(.degrees(open ? 90 : 0))
                        .frame(width: Scale.Space.m)
                    Text(verbatim: title).font(.scale(.body)).fontWeight(.semibold).foregroundStyle(tokens(.text))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .frame(minHeight: UIPolicy.minimumTarget)
                .contentShape(.rect)
            }
            .ringButton(tokens)
            // A plain button takes the focus only with Full Keyboard Access on; the panel's keys must reach every header.
            .focusable()
            .focused($focused)
            .focusEffectDisabled()
            .overlay { FocusRingShape(on: focused, tokens: tokens) }
            .accessibilityValue(open ? "expanded" : "collapsed")
            .accessibilityAddTraits(.isHeader)
            accessory
        }
        .padding(.top, Scale.Space.m)
        .padding(.bottom, 6)
        .overlay(alignment: .top) { Rectangle().fill(tokens(.line)).frame(height: 1).accessibilityHidden(true) }
    }
}

extension PanelSectionHeader where Accessory == EmptyView {
    init(title: String, open: Binding<Bool>, tokens: Tokens) {
        self.init(title: title, open: open, tokens: tokens) { EmptyView() }
    }
}

/// A heading inside a section ("Tone curve", "HSL"), with a slot at the right for a small button.
struct PanelSubheader<Accessory: View>: View {
    let title: String
    let tokens: Tokens
    @ViewBuilder let accessory: Accessory

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            Text(verbatim: title).font(.scale(.label)).fontWeight(.semibold).foregroundStyle(tokens(.text)).lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            accessory
        }
        .frame(minHeight: PanelGrid.rowHeight)
    }
}

extension PanelSubheader where Accessory == EmptyView {
    init(title: String, tokens: Tokens) {
        self.init(title: title, tokens: tokens) { EmptyView() }
    }
}

/// A key drawn as a cap; a combination ("⇧⌘Z") as one cap for each key. Takes the text of `KeyMenuItem.symbols`.
struct KeyCap: View {
    let keys: [String]
    let tokens: Tokens

    init(_ combo: String, _ tokens: Tokens) {
        let modifiers = combo.prefix { "⌃⌥⇧⌘".contains($0) }
        keys = modifiers.map(String.init) + [String(combo.dropFirst(modifiers.count))].filter { !$0.isEmpty }
        self.tokens = tokens
    }

    var body: some View {
        HStack(spacing: 2) {
            ForEach(keys, id: \.self) { key in
                Text(verbatim: key)
                    .font(.scale(.caption)).fontWeight(.medium)
                    .foregroundStyle(tokens(.text))
                    .padding(.horizontal, Scale.Space.xs)
                    .frame(minWidth: 20, minHeight: 20)
                    .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
                    .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.muted).opacity(0.5)) }
            }
        }
        .fixedSize()
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: keys.joined(separator: " ")))
    }
}
