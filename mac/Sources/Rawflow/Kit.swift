// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's text, states and messages (`design/BRAND.md`). Its siblings: Motion.swift, KitButtons.swift and
// KitLoading.swift. Text from data uses `Text(verbatim:)`.
import RawflowKit
import SwiftUI

extension Font {
    /// The only fonts a view uses: `.font(.scale(.label))`.
    static func scale(_ size: Scale.Text) -> Font {
        .system(size: size.rawValue, weight: size.semibold ? .semibold : .regular)
    }
}

/// The title of a page or sheet.
struct PageTitle: View {
    let text: String
    let tokens: Tokens

    init(_ text: String, _ tokens: Tokens) {
        self.text = text
        self.tokens = tokens
    }

    var body: some View {
        Text(verbatim: text).font(.scale(.title)).foregroundStyle(tokens(.text)).accessibilityAddTraits(.isHeader)
    }
}

/// The small heading over a group of controls.
struct SectionLabel: View {
    let text: String
    let tokens: Tokens

    init(_ text: String, _ tokens: Tokens) {
        self.text = text
        self.tokens = tokens
    }

    var body: some View {
        Text(verbatim: text).font(.scale(.caption)).fontWeight(.semibold).foregroundStyle(tokens(.muted))
            .accessibilityAddTraits(.isHeader)
    }
}

/// A short hint or tag on a solid chip, readable over the photo's surround.
struct HintChip: View {
    let text: String
    var symbol: String?
    let tokens: Tokens

    init(_ text: String, symbol: String? = nil, _ tokens: Tokens) {
        self.text = text
        self.symbol = symbol
        self.tokens = tokens
    }

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            if let symbol { Image(systemName: symbol).accessibilityHidden(true) }
            Text(verbatim: text)
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(.text))
        .padding(.horizontal, Scale.Space.s)
        .padding(.vertical, Scale.Space.xs)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.small))
    }
}

/// How a message is meant. Always a symbol and text, never colour alone.
enum NoticeKind: Equatable {
    case info, success, warning, error

    var symbol: String {
        switch self {
        case .info: "info.circle"
        case .success: "checkmark.circle.fill"
        case .warning: "exclamationmark.triangle"
        case .error: "xmark.octagon"
        }
    }

    var token: Token {
        switch self {
        case .info: .info
        case .success: .success
        case .warning: .warning
        case .error: .danger
        }
    }
}

/// One line of status inside a view: a coloured symbol and plain text.
struct NoticeLine: View {
    let kind: NoticeKind
    let text: String
    let tokens: Tokens

    init(_ kind: NoticeKind, _ text: String, _ tokens: Tokens) {
        self.kind = kind
        self.text = text
        self.tokens = tokens
    }

    var body: some View {
        Label {
            Text(verbatim: text).foregroundStyle(tokens(.text))
        } icon: {
            Image(systemName: kind.symbol).foregroundStyle(tokens(kind.token))
        }
        .font(.scale(.label))
    }
}

/// A button's words and what it does, for the pieces that hold one.
struct KitAction {
    let label: String
    let run: () -> Void

    init(_ label: String, run: @escaping () -> Void) {
        self.label = label
        self.run = run
    }
}

/// What a `StateCard` holds in its icon, title, message and action form.
struct StateMessage: View {
    let tokens: Tokens
    let icon: String
    let iconToken: Token
    let title: String
    let message: String
    let action: KitAction?

    var body: some View {
        VStack(spacing: Scale.Space.m) {
            Image(systemName: icon).font(.largeTitle).foregroundStyle(tokens(iconToken)).accessibilityHidden(true)
            VStack(spacing: Scale.Space.xs) {
                Text(verbatim: title).font(.scale(.heading)).foregroundStyle(tokens(.text))
                Text(verbatim: message).font(.scale(.body)).foregroundStyle(tokens(.muted))
            }
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            if let action { Button(action.label, action: action.run).kitButton(.primary, tokens) }
        }
        .padding(Scale.Space.xl)
        .frame(maxWidth: 380)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
    }
}

extension StateCard where Content == StateMessage {
    /// An empty or error state that fills its region: icon, title, one sentence, one action. For an error pass
    /// `iconToken: .danger`.
    init(
        tokens: Tokens, icon: String, iconToken: Token = .muted, title: String, message: String,
        action: KitAction? = nil
    ) {
        self.init(tokens: tokens) {
            StateMessage(
                tokens: tokens, icon: icon, iconToken: iconToken, title: title, message: message, action: action)
        }
    }
}

/// The tick that draws itself when an import, backup or export finishes.
struct SuccessMark: View {
    let tokens: Tokens
    var size: CGFloat = 40
    @State private var drawn = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        ZStack {
            Circle().fill(tokens(.success).opacity(0.15))
            Tick().trim(from: 0, to: drawn ? 1 : 0)
                .stroke(tokens(.success), style: StrokeStyle(lineWidth: size / 12, lineCap: .round, lineJoin: .round))
        }
        .frame(width: size, height: size)
        .onAppear { policy.withMotion(.large) { drawn = true } }
        .accessibilityHidden(true)
    }

    private struct Tick: Shape {
        func path(in rect: CGRect) -> Path {
            var path = Path()
            path.move(to: CGPoint(x: rect.minX + rect.width * 0.28, y: rect.minY + rect.height * 0.52))
            path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.44, y: rect.minY + rect.height * 0.67))
            path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.73, y: rect.minY + rect.height * 0.35))
            return path
        }
    }
}

struct ToastItem: Identifiable {
    let id: Int
    let kind: NoticeKind
    let text: String
    /// "Retry" on a save that failed, "Undo" on a batch.
    var action: KitAction?
}

/// The toasts, newest at the bottom. The caller holds the list and the timers (`ToastTimer`); `hover` lets it pause them.
struct ToastStack: View {
    let items: [ToastItem]
    let tokens: Tokens
    let hover: (Bool) -> Void
    let close: (ToastItem.ID) -> Void
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(spacing: Scale.Space.s) {
            ForEach(items) { item in
                ToastCard(item: item, tokens: tokens) { close(item.id) }
                    .transition(policy.slide(from: .bottom))
            }
        }
        .onHover(perform: hover)
        .motion(.standard, value: items.map(\.id))
    }
}

private struct ToastCard: View {
    let item: ToastItem
    let tokens: Tokens
    let close: () -> Void
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: Scale.Space.m) {
            Image(systemName: item.kind.symbol).foregroundStyle(tokens(item.kind.token))
                .accessibilityHidden(true)
            Text(verbatim: item.text).font(.scale(.body)).foregroundStyle(tokens(.text)).lineLimit(3)
            if let action = item.action {
                Button(action.label) {
                    action.run()
                    close()
                }
                .kitButton(.secondary, tokens)
            }
            Button("Close", systemImage: "xmark", action: close).kitButton(.icon(), tokens).help("Close")
        }
        .padding(.leading, Scale.Space.m)
        .padding(.trailing, Scale.Space.xs)
        .padding(.vertical, Scale.Space.xs)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        .shadow(radius: Scale.Space.s, y: Scale.Space.xs)
        .frame(maxWidth: 480)
        .onAppear { policy.announce(item.text) }
    }
}
