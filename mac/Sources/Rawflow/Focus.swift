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
    var cornerRadius: CGFloat = 4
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

extension View {
    /// The ring on a view whose focus the caller tracks (the photo, the filmstrip, the help line).
    func focusRing(_ on: Bool, tokens: Tokens, cornerRadius: CGFloat = 4) -> some View {
        focusEffectDisabled().overlay { FocusRingShape(on: on, tokens: tokens, cornerRadius: cornerRadius) }
    }
}

/// A plain button with the ring: the rail, the section headers, history rows, value buttons, filmstrip tiles and
/// the action bar. A plain button takes focus only with Full Keyboard Access on.
struct RingButtonStyle: ButtonStyle {
    let tokens: Tokens
    var cornerRadius: CGFloat = 4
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

        var body: some View {
            configuration.label
                .opacity(enabled ? (configuration.isPressed ? 0.6 : 1) : 0.4)
                .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: cornerRadius, outset: outset) }
        }
    }
}

extension View {
    /// `RingButtonStyle` with the system ring off.
    func ringButton(_ tokens: Tokens, cornerRadius: CGFloat = 4, outset: CGFloat = 0) -> some View {
        buttonStyle(RingButtonStyle(tokens: tokens, cornerRadius: cornerRadius, outset: outset)).focusEffectDisabled()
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
