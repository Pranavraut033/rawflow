// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's pieces for the right panel (`design/BRAND.md`): the row grid, the two levels of heading, and the key cap of
// the shortcut sheet.
import RawflowKit
import SwiftUI

/// The columns of a panel row, the same in every row: label, reset, slider (fills), value, which ends at the panel's edge.
/// The reset column is kept while empty (a `Color.clear`, not an empty `Group`), so nothing moves when a value changes.
enum PanelGrid {
    static let label: CGFloat = 84
    static let value: CGFloat = 48
    static let reset: CGFloat = 20
    static let help: CGFloat = 20
    static let rowHeight: CGFloat = 26
}

/// What is open at the right of the photo, by name, at the same place and height for every tool.
struct PanelTitle<Accessory: View>: View {
    let title: String
    let tokens: Tokens
    @ViewBuilder let accessory: Accessory

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            Text(verbatim: title).font(.scale(.heading)).foregroundStyle(tokens(.text)).lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            accessory
        }
        .padding(.horizontal, Scale.Space.m)
        .frame(height: 44)
    }
}

/// The header of a panel section: a hairline over it, an icon, a title that opens and closes what follows, and a slot at the
/// right for small buttons. A click eases the change, a key makes it at once. The title takes the focus; its keys are the
/// caller's.
struct PanelSectionHeader<Accessory: View>: View {
    let title: String
    var symbol: String?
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
                    if let symbol {
                        Image(systemName: symbol).font(.scale(.body)).foregroundStyle(tokens(.muted))
                            .frame(width: 20, alignment: .leading).accessibilityHidden(true)
                    }
                    Text(verbatim: title).font(.scale(.body)).fontWeight(.semibold).foregroundStyle(tokens(.text))
                        .lineLimit(1)
                    Image(systemName: "chevron.right")
                        .font(.scale(.caption)).imageScale(.small).fontWeight(.semibold)
                        .foregroundStyle(tokens(.muted))
                        .rotationEffect(.degrees(open ? 90 : 0))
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

/// A slider in a tool's panel, on two lines as `SliderRow`: the name and value, then the slider across the row. Its keys are
/// `PanelKey`'s; Return is Done. `set` gets the value as dragged and rounds it itself.
struct ToolSlider<Stop: Hashable>: View {
    let name: String
    let value: Double
    let range: ClosedRange<Double>
    var step = 1.0
    /// Where the fill starts on a ± slider.
    var origin: Double?
    let help: String
    let tokens: Tokens
    let focus: FocusState<Stop?>.Binding
    let stop: Stop
    let set: (Double) -> Void
    /// Backspace, 0 or a double-click on the name; nil for a slider without a default.
    var reset: (() -> Void)?
    let hold: (Bool) -> Void
    let done: () -> Void

    private func nudge(_ steps: Double) { set(min(range.upperBound, max(range.lowerBound, value + steps * step))) }

    var body: some View {
        let text = SliderText.format(value, step: step)
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(verbatim: name).foregroundStyle(tokens(.muted))
                    .contentShape(.rect)
                    .onTapGesture(count: 2) { reset?() }
                Spacer(minLength: 0)
                Text(verbatim: text).monospacedDigit().foregroundStyle(tokens(.text))
            }
            .frame(height: PanelGrid.rowHeight)
            .accessibilityHidden(true)
            KitSlider(
                value: value, range: range, label: name, origin: origin, tokens: tokens, set: set, onEditingChanged: hold
            )
            .accessibilityValue(Text(verbatim: text))
            .accessibilityAdjustableAction { nudge($0 == .increment ? 1 : -1) }
            .focused(focus, equals: stop)
            .onPanelKey { key in
                switch key {
                case .step(let by): nudge(by)
                case .enter: done()
                case .reset where reset != nil: reset?()
                default: return false
                }
                return true
            }
        }
        .help(Text(verbatim: help))
    }
}

/// A switch in a tool's panel. The row takes the focus; Space and Return switch it.
struct ToolSwitch<Stop: Hashable>: View {
    let name: String
    @Binding var on: Bool
    let help: String
    let tokens: Tokens
    let focus: FocusState<Stop?>.Binding
    let stop: Stop

    var body: some View {
        HStack {
            Text(verbatim: name).foregroundStyle(tokens(.muted)).accessibilityHidden(true)
            Spacer(minLength: 0)
            Toggle(isOn: $on) { Text(verbatim: name) }
                .labelsHidden().toggleStyle(.switch).controlSize(.mini)
        }
        .frame(height: PanelGrid.rowHeight)
        .help(Text(verbatim: help))
        .rowFocus(focus, equals: stop, tokens: tokens)
        .onKeyPress(keys: [.space, .return]) { press in
            if press.phase == .down { on.toggle() }
            return .handled
        }
    }
}

/// Cancel and Done under a tool's panel.
struct ToolFooter<Stop: Hashable>: View {
    let tokens: Tokens
    let focus: FocusState<Stop?>.Binding
    let stops: (cancel: Stop, done: Stop)
    let cancel: () -> Void
    let done: () -> Void

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            Spacer(minLength: 0)
            Button("Cancel", action: cancel)
                .kitButton(.secondary, tokens)
                .help("Cancel (Esc)")
                .pressStop(focus, equals: stops.cancel, tokens: tokens, press: cancel)
            Button("Done", action: done)
                .kitButton(.primary, tokens)
                .help("Done (Return)")
                .pressStop(focus, equals: stops.done, tokens: tokens, press: done)
        }
        .padding(Scale.Space.m)
        .overlay(alignment: .top) { Rectangle().fill(tokens(.line)).frame(height: 1).accessibilityHidden(true) }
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
