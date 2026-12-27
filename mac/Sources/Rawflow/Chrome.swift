// SPDX-License-Identifier: GPL-3.0-or-later
// The one file where glass and material appear (S14 §2.12, §2.13 item 3). macOS 26 gets Liquid Glass: the window
// toolbar (system), the tool rail's buttons and the state-card buttons. macOS 15 gets the rail on `.regularMaterial`
// and bordered buttons. Toasts are `.regularMaterial` on both. Reduce transparency turns all of it solid. Apart from
// what floats over it (the action bar, the toasts), never on or around the photo.
import RawflowKit
import SwiftUI

struct Tokens {
    let palette: ThemePalette?
    let variant: ThemeVariant

    func callAsFunction(_ token: Token) -> Color {
        guard let palette else { return Color(nsColor: .windowBackgroundColor) }
        let c = palette.color(token, in: variant)
        return Self.srgb(Int(c.r), Int(c.g), Int(c.b))
    }

    /// The colours of a slider's track (`PanelControl.track`): the one place a colour from data, not a token, is made.
    static func track(_ stops: [[Int]]) -> [Color] {
        stops.filter { $0.count == 3 }.map { srgb($0[0], $0[1], $0[2]) }
    }

    private static func srgb(_ r: Int, _ g: Int, _ b: Int) -> Color {
        Color(.sRGB, red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255)
    }
}

struct Backdrop: View {
    let region: ChromeRegion
    let policy: UIPolicy
    let tokens: Tokens

    var body: some View {
        switch policy.backdrop(region) {
        case .solid(let token):
            Rectangle().fill(tokens(token))
        case .glass:
            if #available(macOS 26, *) {
                // On macOS 26 the glass sits on the rail's buttons (`RailButton`); glass on glass muddies both.
                Rectangle().fill(tokens(.surface))
            } else {
                Rectangle().fill(.regularMaterial)
            }
        }
    }
}

/// The tool rail's column. On macOS 26 a `GlassEffectContainer`, so the buttons' glass shapes blend as one.
struct GlassRail<Content: View>: View {
    let glass: Bool
    @ViewBuilder let content: Content

    var body: some View {
        if #available(macOS 26, *), glass {
            GlassEffectContainer(spacing: Scale.Space.xs) { column }
        } else {
            column
        }
    }

    private var column: some View {
        VStack(spacing: Scale.Space.xs) { content }.padding(.vertical, Scale.Space.s)
    }
}

/// Native `ButtonStyle` for `RailButton`: full-rect click target, hover, pressed, disabled and focus-ring states.
struct RailButtonStyle: ButtonStyle {
    let on: Bool
    let glass: Bool
    let tokens: Tokens
    let cornerRadius: CGFloat

    func makeBody(configuration: Configuration) -> some View {
        RailLabel(
            configuration: configuration, on: on, glass: glass, tokens: tokens, cornerRadius: cornerRadius)
    }

    private struct RailLabel: View {
        let configuration: Configuration
        let on: Bool
        let glass: Bool
        let tokens: Tokens
        let cornerRadius: CGFloat
        @Environment(\.isEnabled) private var enabled
        @Environment(\.isFocused) private var focused
        @State private var hovered = false

        private var background: Color {
            if on {
                if !enabled { return tokens(.accent) }
                if configuration.isPressed { return tokens(.accent).opacity(0.75) }
                return hovered ? tokens(.accent).opacity(0.9) : tokens(.accent)
            }
            if glass {
                if configuration.isPressed && enabled { return tokens(.text).opacity(0.14) }
                return hovered && enabled ? tokens(.text).opacity(0.08) : .clear
            }
            if configuration.isPressed && enabled { return tokens(.text).opacity(0.16) }
            return hovered && enabled ? tokens(.text).opacity(0.09) : .clear
        }

        private var foreground: Color {
            if on { return tokens(.onAccent) }
            return hovered && enabled ? tokens(.text) : tokens(.muted)
        }

        var body: some View {
            configuration.label
                .frame(width: 28, height: 28)
                .feedbackFill(
                    background, cornerRadius: cornerRadius, hovered: hovered, pressed: configuration.isPressed)
                .foregroundStyle(foreground)
                .contentShape(.rect)
                .pressScale(configuration.isPressed)
                .opacity(enabled ? 1 : 0.38)
                .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: cornerRadius) }
                .hovering($hovered)
        }
    }
}

/// One icon button of the rail: interactive Liquid Glass on macOS 26 when off; a solid accent fill when on.
struct RailButton: View {
    let symbol: String
    let on: Bool
    let glass: Bool
    let tokens: Tokens
    /// The tooltip. Set on the button inside the glass: an interactive glass effect takes the hover, so a `.help`
    /// outside it never shows.
    var help = ""
    let action: () -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        // The on button keeps a solid accent fill: a glass tint fades in an inactive window, and `onAccent` on a
        // faded tint drops below 3:1. Solid `accent`/`onAccent` is a pair `check_contrast.py` checks.
        if #available(macOS 26, *), glass, !on {
            Button(action: action) {
                Image(systemName: symbol)
                    .frame(width: 28, height: 28)
                    .contentShape(.rect)
            }
            .buttonStyle(RailButtonStyle(on: false, glass: true, tokens: tokens, cornerRadius: Scale.Radius.medium))
            .focusEffectDisabled()
            .help(help)
            .glassEffect(.regular.interactive(enabled), in: .rect(cornerRadius: Scale.Radius.medium))
        } else {
            Button(action: action) {
                Image(systemName: symbol)
                    .frame(width: 28, height: 28)
                    .contentShape(.rect)
            }
            .buttonStyle(RailButtonStyle(on: on, glass: false, tokens: tokens, cornerRadius: Scale.Radius.medium))
            .focusEffectDisabled()
            .help(help)
        }
    }
}

extension View {
    /// A floating bar over the canvas: a Liquid Glass capsule on macOS 26, `.regularMaterial` before, solid
    /// `surface` under reduce transparency.
    @ViewBuilder func glassBar(_ backdrop: RawflowKit.Backdrop, tokens: Tokens) -> some View {
        switch backdrop {
        case .solid(let token):
            background(tokens(token), in: .capsule)
        case .glass:
            if #available(macOS 26, *) {
                glassEffect(.regular.interactive(), in: .capsule)
            } else {
                background(.regularMaterial, in: .capsule)
            }
        }
    }

    /// A toast's surface: system material under a wash of `surface`, so text stays readable over any photo; solid under
    /// reduce transparency. Not Liquid Glass, because the cards lie on each other.
    func toastGlass(_ policy: UIPolicy, _ tokens: Tokens) -> some View {
        let glass = policy.backdrop(.actionBar) == .glass
        let shape = RoundedRectangle(cornerRadius: Scale.Radius.medium)
        return background { if glass { shape.fill(tokens(.surface).opacity(0.6)) } }
            .background {
                // The shadow is this layer's own: on the card it would also fall from the text onto the glass.
                shape.fill(glass ? AnyShapeStyle(.regularMaterial) : AnyShapeStyle(tokens(.surface)))
                    .shadow(radius: Scale.Space.s, y: Scale.Space.xs)
                    // In the app's own theme, which may not be the system's.
                    .environment(\.colorScheme, tokens.variant == .light ? .light : .dark)
            }
            .overlay { shape.strokeBorder(tokens(.line)).allowsHitTesting(false) }
    }

    /// `.glass` / `.glassProminent` on macOS 26, `.bordered` / `.borderedProminent` before.
    @ViewBuilder func glassButton(prominent: Bool = false) -> some View {
        if #available(macOS 26, *) {
            if prominent { buttonStyle(.glassProminent) } else { buttonStyle(.glass) }
        } else {
            if prominent { buttonStyle(.borderedProminent) } else { buttonStyle(.bordered) }
        }
    }
}

/// Posts live messages to VoiceOver.
struct VoiceOverAnnouncer: Announcer {
    func announce(_ text: String) {
        Task { @MainActor in AccessibilityNotification.Announcement(text).post() }
    }
}
