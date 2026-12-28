// SPDX-License-Identifier: GPL-3.0-or-later
// The one file where glass and material appear (S14 §2.12, §2.13 item 3). The window's toolbar is the system's own glass;
// here are its spacing and its one tinted button, and the toasts on `.regularMaterial`. Reduce transparency turns the
// toasts solid. Never on or around the photo.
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
            Rectangle().fill(.regularMaterial)
        }
    }
}

/// Toolbar content without the round glass behind it: words, not buttons.
struct PlainToolbarItem<Content: View>: ToolbarContent {
    var placement = ToolbarItemPlacement.navigation
    @ViewBuilder let content: Content

    var body: some ToolbarContent {
        if #available(macOS 26, *) {
            ToolbarItem(placement: placement) { content }.sharedBackgroundVisibility(.hidden)
        } else {
            ToolbarItem(placement: placement) { content }
        }
    }
}

/// Keeps two groups of toolbar buttons in glass of their own.
struct ToolbarGap: ToolbarContent {
    var body: some ToolbarContent {
        if #available(macOS 26, *) { ToolbarSpacer(.fixed, placement: .primaryAction) }
    }
}

extension View {
    /// A toast's surface: system material under a wash of `surface`, so text stays readable over any photo; solid under
    /// reduce transparency. Not Liquid Glass, because the cards lie on each other.
    func toastGlass(_ policy: UIPolicy, _ tokens: Tokens) -> some View {
        let glass = policy.backdrop(.toast) == .glass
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
