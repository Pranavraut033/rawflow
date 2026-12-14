// SPDX-License-Identifier: GPL-3.0-or-later
// The one file where glass and material appear (S14 §2.12, §2.13 item 3). macOS 26 gets Liquid Glass: the window
// toolbar (system), the tool rail's buttons and the state-card buttons. macOS 15 gets the rail on `.regularMaterial`
// and bordered buttons. Reduce transparency turns all of it solid. Never on or around the photo.
import RawflowKit
import SwiftUI

struct Tokens {
    let palette: ThemePalette?
    let variant: ThemeVariant

    func callAsFunction(_ token: Token) -> Color {
        guard let palette else { return Color(nsColor: .windowBackgroundColor) }
        let c = palette.color(token, in: variant)
        return Color(.sRGB, red: Double(c.r) / 255, green: Double(c.g) / 255, blue: Double(c.b) / 255)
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
            GlassEffectContainer(spacing: 4) { column }
        } else {
            column
        }
    }

    private var column: some View {
        VStack(spacing: 4) { content }.padding(.vertical, 8)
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
                    .foregroundStyle(tokens(.muted))
            }
            .ringButton(tokens, cornerRadius: 8)
            .help(help)
            .glassEffect(.regular.interactive(enabled), in: .rect(cornerRadius: 8))
        } else {
            Button(action: action) {
                Image(systemName: symbol)
                    .frame(width: 28, height: 28)
                    .background(on ? tokens(.accent) : .clear, in: .rect(cornerRadius: 6))
                    .foregroundStyle(on ? tokens(.onAccent) : tokens(.muted))
            }
            .ringButton(tokens, cornerRadius: 6)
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
