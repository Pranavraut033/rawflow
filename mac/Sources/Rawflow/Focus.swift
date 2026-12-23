// SPDX-License-Identifier: GPL-3.0-or-later
// The focus ring of S14 §2.13 item 4 (`HANDOVER.md:123`): 2 pt in the `text` token, at least 3:1, on every focusable
// view of the Edit view. It replaces the system's accent-coloured ring, which is neither that colour nor that width,
// so native controls match it too. Drawn inside the view's bounds, so nothing around the photo changes.
import RawflowKit
import SwiftUI

/// The ring itself, shown when `on`.
struct FocusRingShape: View {
    let on: Bool
    let tokens: Tokens
    var cornerRadius: CGFloat = Scale.Radius.small
    /// Drawn this far outside the view: the filmstrip tiles, whose selection is a 2 pt stroke on their edge.
    var outset: CGFloat = 0

    var body: some View {
        if on {
            RoundedRectangle(cornerRadius: cornerRadius + outset)
                .strokeBorder(tokens(UIPolicy.focusRingToken), lineWidth: UIPolicy.focusRingWidth)
                .padding(-outset)
                .allowsHitTesting(false)
        }
    }
}

/// A plain button with the ring, a hover fill and the press scale: the section headers, history rows, value buttons
/// and the action bar. A plain button takes focus only with Full Keyboard Access on.
struct RingButtonStyle: ButtonStyle {
    let tokens: Tokens
    var cornerRadius: CGFloat = Scale.Radius.small
    var outset: CGFloat = 0

    func makeBody(configuration: Configuration) -> some View {
        RingLabel(configuration: configuration, tokens: tokens, cornerRadius: cornerRadius, outset: outset)
    }

    private struct RingLabel: View {
        let configuration: Configuration
        let tokens: Tokens
        let cornerRadius: CGFloat
        let outset: CGFloat
        @Environment(\.isFocused) private var focused
        @Environment(\.isEnabled) private var enabled
        @State private var hovered = false

        var body: some View {
            configuration.label
                .feedbackFill(
                    tokens(.text).opacity(!enabled ? 0 : configuration.isPressed ? 0.14 : hovered ? 0.08 : 0),
                    cornerRadius: cornerRadius, hovered: hovered, pressed: configuration.isPressed)
                .pressScale(configuration.isPressed)
                .opacity(enabled ? 1 : 0.4)
                .hovering($hovered)
                .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: cornerRadius, outset: outset) }
        }
    }
}

extension View {
    /// `RingButtonStyle` with the system ring off.
    func ringButton(_ tokens: Tokens, cornerRadius: CGFloat = Scale.Radius.small, outset: CGFloat = 0) -> some View {
        buttonStyle(RingButtonStyle(tokens: tokens, cornerRadius: cornerRadius, outset: outset)).focusEffectDisabled()
    }

    /// Makes a button a stop of its tool's panel: it takes the focus also without Full Keyboard Access, and Space or
    /// Return presses it (`press` is the button's own action).
    func pressStop<Stop: Hashable>(
        _ focus: FocusState<Stop?>.Binding, equals stop: Stop, tokens: Tokens,
        cornerRadius: CGFloat = Scale.Radius.medium, press: @escaping () -> Void
    ) -> some View {
        focusable()
            .focused(focus, equals: stop)
            .focusEffectDisabled()
            .overlay { FocusRingShape(on: focus.wrappedValue == stop, tokens: tokens, cornerRadius: cornerRadius) }
            .onKeyPress(keys: [.space, .return]) { key in
                if key.phase == .down { press() }  // a key held down presses once
                return .handled
            }
    }

    /// Binds a region's first control to the Edit view's focus stop, so Tab from another region lands on it.
    @ViewBuilder func focusEntry(_ focus: FocusState<FocusStop?>.Binding?, _ stop: FocusStop) -> some View {
        if let focus { focused(focus, equals: stop) } else { self }
    }
}

/// A native control (slider, switch, menu) with the ring in place of the system's.
struct Ringed<Content: View>: View {
    let tokens: Tokens
    /// The Edit view's focus, when this control is its region's entry (the right panel's first slider).
    var entry: FocusState<FocusStop?>.Binding?
    var stop: FocusStop = .rightPanel
    @ViewBuilder let content: Content
    @FocusState private var focused: Bool

    var body: some View {
        content
            .focused($focused)
            .focusEntry(entry, stop)
            .focusEffectDisabled()
            .padding(2)
            .overlay { FocusRingShape(on: focused, tokens: tokens) }
    }
}
