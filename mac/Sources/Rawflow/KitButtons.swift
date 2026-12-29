// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's buttons, clickable rows and tabs (`design/BRAND.md` principle 4): hover fill, press scale, hand cursor,
// focus ring, and a busy state that cannot fire twice.
import RawflowKit
import SwiftUI

enum KitButton: Equatable {
    /// The view's one main action.
    case primary
    case secondary
    /// Destroys files. Reject is reversible, so it is `secondary` (HANDOVER.md).
    case destructive
    /// A small choice that is on or off: filters, shelves.
    case chip(on: Bool)
    /// An action inside text: "Show details".
    case link
    /// A symbol alone, at least 24 pt each way. Give it a label for VoiceOver and a `.help`.
    case icon(on: Bool = false)
    /// A full-width list row.
    case row(on: Bool = false)
    /// A photo or card: an outline on hover, so nothing tints the photo. No ring: its grid takes the focus as a whole.
    case tile
    /// A `.tile` that is a frame of film: square, and it stays where it is while pressed, so the strip does not tear.
    case frame

    /// A button's height, for a line that keeps its place while it has no button.
    static let height: CGFloat = 28
}

struct KitButtonStyle: ButtonStyle {
    let kind: KitButton
    let tokens: Tokens
    var busy = false

    func makeBody(configuration: Configuration) -> some View {
        Face(configuration: configuration, kind: kind, tokens: tokens, busy: busy)
    }

    private struct Face: View {
        let configuration: Configuration
        let kind: KitButton
        let tokens: Tokens
        let busy: Bool
        @Environment(\.isEnabled) private var enabled
        @Environment(\.isFocused) private var focused
        @State private var hovered = false
        @State private var stage = LoadPhase.Stage.hidden

        private var hot: Bool { hovered && enabled }
        private var pressed: Bool { configuration.isPressed && enabled }

        private var radius: CGFloat {
            switch kind {
            case .chip, .link: Scale.Radius.small
            case .frame: 0
            default: Scale.Radius.medium
            }
        }

        private var solid: Token? {
            switch kind {
            case .primary, .chip(on: true), .icon(on: true), .row(on: true): .accent
            case .destructive: .dangerButton
            default: nil
            }
        }

        private var foreground: Color {
            switch kind {
            case .destructive: .white
            case .icon(on: false): hot ? tokens(.text) : tokens(.muted)
            default: solid == nil ? tokens(.text) : tokens(.onAccent)
            }
        }

        private var fill: Color {
            if let solid { return tokens(solid).opacity(pressed ? 0.8 : hot ? 0.9 : 1) }
            if [.link, .tile, .frame].contains(kind) { return .clear }
            return tokens(.text).opacity(pressed ? 0.14 : hot ? 0.08 : 0)
        }

        /// The outline at rest, for the kinds that need one to look like a control.
        private var outline: Color {
            switch kind {
            case .secondary, .chip(on: false): tokens(.muted).opacity(0.5)
            case .tile, .frame: hot ? tokens(.muted) : .clear
            default: .clear
            }
        }

        @ViewBuilder private var label: some View {
            switch kind {
            case .primary, .secondary, .destructive:
                configuration.label.font(.scale(.body)).fontWeight(.medium).lineLimit(1)
                    .padding(.horizontal, Scale.Space.m).frame(minHeight: KitButton.height)
            case .chip:
                configuration.label.font(.scale(.label)).lineLimit(1)
                    .padding(.horizontal, Scale.Space.s).frame(minHeight: UIPolicy.minimumTarget)
            case .link:
                configuration.label.underline(hot).frame(minHeight: UIPolicy.minimumTarget)
            case .icon:
                configuration.label.labelStyle(.iconOnly)
                    .frame(minWidth: UIPolicy.minimumTarget, minHeight: UIPolicy.minimumTarget)
            case .row:
                configuration.label.frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Scale.Space.s).frame(minHeight: UIPolicy.minimumTarget)
            case .tile, .frame:
                configuration.label
            }
        }

        var body: some View {
            label
                .opacity(stage == .hidden ? 1 : 0)
                .overlay { if stage != .hidden { BusyMark() } }
                .foregroundStyle(foreground)
                .feedbackFill(fill, cornerRadius: radius, hovered: hovered, pressed: configuration.isPressed)
                .overlay {
                    RoundedRectangle(cornerRadius: radius).strokeBorder(outline).allowsHitTesting(false)
                        .motion(.fast, value: hovered)
                }
                .contentShape(.rect)
                .pressScale(pressed && kind != .frame)
                .opacity(pressed && kind == .frame ? 0.8 : 1)
                .opacity(enabled || busy ? 1 : 0.4)
                .overlay { FocusRingShape(on: focused && kind != .tile && kind != .frame, tokens: tokens, cornerRadius: radius) }
                .hovering($hovered)
                .loadStage(busy, $stage)
        }
    }
}

/// The spinner inside a button or a card: a symbol, so it takes the button's own colour. Still under Reduce Motion.
struct BusyMark: View {
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        Image(systemName: "progress.indicator")
            .symbolEffect(
                .variableColor.iterative, options: .repeat(.continuous), isActive: !policy.settings.reduceMotion)
            .accessibilityLabel("Working")
    }
}

private struct TileRing: ViewModifier {
    let tokens: Tokens
    let cornerRadius: CGFloat
    let outset: CGFloat
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        content.focused($focused)
            .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: cornerRadius, outset: outset) }
    }
}

private struct Picked: ViewModifier {
    let on: Bool
    let tokens: Tokens
    let cornerRadius: CGFloat
    let corner: Alignment
    let tick: Scale.Text
    let inset: CGFloat
    let grows: Bool
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        content
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius)
                    .strokeBorder(tokens(on ? .accent : .line), lineWidth: on ? 2 : 1)
            }
            .overlay(alignment: corner) {
                if on {
                    Image(systemName: "checkmark.circle.fill")
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(tokens(.onAccent), tokens(.accent))
                        .font(.scale(tick))
                        .padding(inset)
                        .transition(grows ? policy.grow(from: .center) : .identity)
                        .accessibilityHidden(true)
                }
            }
            .motion(.standard, value: on && grows)
    }
}

private struct HoverRow: ViewModifier {
    let tokens: Tokens
    let cornerRadius: CGFloat
    @State private var hovered = false

    func body(content: Content) -> some View {
        content
            .feedbackFill(
                tokens(.text).opacity(hovered ? 0.08 : 0), cornerRadius: cornerRadius, hovered: hovered, pressed: false)
            .contentShape(.rect)
            .onHover { hovered = $0 }
    }
}

/// A tool of Edit's column: a quiet fill under the pointer, a stronger one while pressed. No ring of its own: the column
/// takes the focus as a whole and shows where it stands.
struct ToolButtonStyle: ButtonStyle {
    let tokens: Tokens

    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, tokens: tokens) }

    private struct Face: View {
        let configuration: Configuration
        let tokens: Tokens
        @State private var hovered = false
        @Environment(\.isEnabled) private var enabled

        var body: some View {
            configuration.label
                .background(
                    tokens(.text).opacity(!enabled ? 0 : configuration.isPressed ? 0.12 : hovered ? 0.05 : 0),
                    in: .rect(cornerRadius: Scale.Radius.medium))
                .opacity(enabled ? 1 : 0.4)
                .onHover { hovered = $0 }
        }
    }
}

private struct Slides<Value: Equatable>: ViewModifier {
    let byPointer: Bool
    let value: Value
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View { content.animation(byPointer ? policy.swiftUI(.move) : nil, value: value) }
}

extension View {
    /// The marker of the chosen one glides for a click and jumps for a key. Put it on the choices alone.
    func slides(_ byPointer: Bool, value: some Equatable) -> some View { modifier(Slides(byPointer: byPointer, value: value)) }

    /// The kit's button styles. While `busy` the button cannot fire, keeps its width, and shows a spinner after 200 ms.
    func kitButton(_ kind: KitButton, _ tokens: Tokens, busy: Bool = false) -> some View {
        buttonStyle(KitButtonStyle(kind: kind, tokens: tokens, busy: busy)).focusEffectDisabled().disabled(busy)
    }

    /// The hover fill for a row that is not a button itself (it holds a toggle or its own buttons). A clickable row is a
    /// button with `.kitButton(.row(on:))`.
    func hoverRow(_ tokens: Tokens, cornerRadius: CGFloat = Scale.Radius.medium) -> some View {
        modifier(HoverRow(tokens: tokens, cornerRadius: cornerRadius))
    }

    /// The focus ring of a `.tile` that takes the focus itself, not through its grid. Outside its edge by default, so a
    /// picked outline stays visible.
    func tileRing(_ tokens: Tokens, cornerRadius: CGFloat = Scale.Radius.medium, outset: CGFloat = 2) -> some View {
        modifier(TileRing(tokens: tokens, cornerRadius: cornerRadius, outset: outset))
    }

    /// The outline of a card, and the accent outline and tick once it is the picked one. The tick eases in only while
    /// `grows`: after a click, never for a key.
    func picked(
        _ on: Bool, _ tokens: Tokens, cornerRadius: CGFloat = Scale.Radius.medium, corner: Alignment = .topLeading,
        tick: Scale.Text = .body, inset: CGFloat = Scale.Space.xs, grows: Bool = false
    ) -> some View {
        modifier(
            Picked(
                on: on, tokens: tokens, cornerRadius: cornerRadius, corner: corner, tick: tick, inset: inset, grows: grows))
    }
}

/// Tabs with an underline, or a segmented control with a pill. The indicator slides for a click and jumps for a key.
struct SlidingTabs<Value: Hashable>: View {
    enum Look { case underline, pill }

    let items: [Value]
    @Binding var selection: Value
    var look = Look.underline
    var size = Scale.Text.body
    let tokens: Tokens
    var help: (Value) -> String = { _ in "" }
    /// A symbol over each title; it bounces once when its tab is clicked.
    var symbol: ((Value) -> String)?
    let title: (Value) -> String
    @Namespace private var space
    @State private var byPointer = false
    @State private var bounces: [Value: Int] = [:]
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: look == .pill ? 0 : Scale.Space.l) {
            ForEach(items, id: \.self) { item in
                let on = item == selection
                Button {
                    byPointer = startedByPointer && !on
                    if startedByPointer && !policy.settings.reduceMotion { bounces[item, default: 0] += 1 }
                    selection = item
                } label: {
                    VStack(spacing: Scale.Space.xs) {
                        if let symbol {
                            Image(systemName: symbol(item)).symbolEffect(.bounce, value: bounces[item, default: 0])
                                .frame(height: 18).accessibilityHidden(true)
                        }
                        Text(verbatim: title(item))
                    }
                        .padding(.vertical, symbol == nil ? 0 : Scale.Space.s)
                        .foregroundStyle(tokens(on ? (look == .pill ? .onAccent : .text) : .muted))
                        .padding(.horizontal, look == .pill ? Scale.Space.m : 0)
                        .frame(minHeight: UIPolicy.minimumTarget)
                        .background(alignment: .bottom) { if on { indicator } }
                        .contentShape(.rect)
                }
                .ringButton(tokens)
                .accessibilityAddTraits(on ? .isSelected : [])
                .help(Text(verbatim: help(item)))
            }
        }
        .font(size == .heading ? .title3 : .scale(size))
        .background {
            if look == .pill { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
        }
        // Only the tabs: the content that follows the selection is not in this animation.
        .slides(byPointer, value: selection)
        .onChange(of: selection) { byPointer = false }
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private var indicator: some View {
        switch look {
        case .underline:
            Rectangle().fill(tokens(.accent)).frame(height: 2).matchedGeometryEffect(id: "indicator", in: space)
        case .pill:
            RoundedRectangle(cornerRadius: Scale.Radius.small).fill(tokens(.accent))
                .matchedGeometryEffect(id: "indicator", in: space)
        }
    }
}
