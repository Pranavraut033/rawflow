// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's text, states and messages (`design/BRAND.md`). Its siblings: Motion.swift, KitButtons.swift and
// KitLoading.swift. Text from data uses `Text(verbatim:)`.
import AppKit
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

/// A place for one error that keeps its height (`lines`) while empty, so the buttons under it stay still.
struct ErrorSlot: View {
    let text: String?
    var lines = 1
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        ZStack(alignment: .topLeading) {
            NoticeLine(.error, " ", tokens).lineLimit(lines, reservesSpace: true).hidden()
            if let text { NoticeLine(.error, text, tokens).transition(policy.fade) }
        }
        .motion(text == nil ? .exit : .standard, value: text)
    }
}

/// "Saved" or "Copied" beside the control that did it; it fades in and out, so the caller animates its flag.
struct DoneLabel: View {
    let text: String
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    init(_ text: String, _ tokens: Tokens) {
        self.text = text
        self.tokens = tokens
    }

    var body: some View {
        Label { Text(verbatim: text) } icon: { Image(systemName: "checkmark") }
            .foregroundStyle(tokens(.success)).transition(policy.fade)
    }
}

/// A text field in the theme's colours, with the focus ring. With a `symbol` it is a search or filter field and gets a
/// clear button named `clear`. `focus` lets the owner give it the keyboard and know when it has it.
struct KitField: View {
    let placeholder: String
    @Binding var text: String
    var symbol: String?
    var clear = "Clear search"
    var focus: Binding<Bool>?
    /// What VoiceOver says, when the placeholder is not enough.
    var spoken: String?
    let tokens: Tokens
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            if let symbol { Image(systemName: symbol).foregroundStyle(tokens(.muted)).accessibilityHidden(true) }
            TextField(text: $text) { Text(verbatim: placeholder) }
                .textFieldStyle(.plain)
                .focused($focused)
                .accessibilityLabel(Text(verbatim: spoken ?? placeholder))
            if symbol != nil {
                // The slot stays, so the field keeps its height.
                Button(clear, systemImage: "xmark.circle.fill") {
                    text = ""
                    focused = true
                }
                .kitButton(.icon(), tokens)
                .help(Text(verbatim: clear))
                .opacity(text.isEmpty ? 0 : 1)
                .disabled(text.isEmpty)
                .accessibilityHidden(text.isEmpty)
            }
        }
        .padding(.leading, Scale.Space.s)
        .padding(.trailing, symbol == nil ? Scale.Space.s : 0)
        .frame(minHeight: UIPolicy.minimumTarget)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.small))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)).allowsHitTesting(false) }
        .overlay { FocusRingShape(on: focused, tokens: tokens) }
        .onChange(of: focused) { _, on in focus?.wrappedValue = on }
        .onChange(of: focus?.wrappedValue) { _, on in if on == true { focused = true } }
        .onDisappear { focus?.wrappedValue = false }
    }
}

extension View {
    /// The one look of a sheet, and its size unless its content needs another.
    func sheetPage(_ tokens: Tokens, width: CGFloat = 440, height: CGFloat? = nil) -> some View {
        padding(Scale.Space.xl)
            .frame(width: width, height: height, alignment: .leading)
            .font(.scale(.body))
            .foregroundStyle(tokens(.text))
            .tint(tokens(.accent))
            .background(tokens(.surface))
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
            TickShape().trim(from: 0, to: drawn ? 1 : 0)
                .stroke(tokens(.success), style: StrokeStyle(lineWidth: size / 12, lineCap: .round, lineJoin: .round))
        }
        .frame(width: size, height: size)
        .onAppear { policy.withMotion(.large) { drawn = true } }
        .accessibilityHidden(true)
    }
}

/// A tick inside a circle, for `trim` to draw.
struct TickShape: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.minX + rect.width * 0.28, y: rect.minY + rect.height * 0.52))
        path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.44, y: rect.minY + rect.height * 0.67))
        path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.73, y: rect.minY + rect.height * 0.35))
        return path
    }
}

struct ToastItem: Identifiable {
    let id: Int
    let kind: NoticeKind
    let text: String
    /// "Retry" on a save that failed, "Undo" on a batch.
    var action: KitAction?
}

/// The toasts as a pile at the window's top left, newest in front. The pointer, the keyboard or a click spreads it into a
/// list with "Clear all" over a dimmed window; leaving, Esc or a click beside it folds it. Lay it over the whole window.
/// The caller holds the list, oldest first, and the countdown (`ToastTimer.duration`), which waits while `open`.
struct ToastStack: View {
    let items: [ToastItem]
    let tokens: Tokens
    @Binding var open: Bool
    let close: (ToastItem.ID) -> Void
    let clear: () -> Void
    @State private var hovered = false
    @FocusState private var at: Stop?
    /// Tab stepped in: only then do the buttons take the focus, so a click on one never takes it from the photo.
    @State private var keys = false
    @State private var chip = CGSize.zero
    @Environment(\.uiPolicy) private var policy

    fileprivate enum Stop: Hashable {
        case clear
        case action(ToastItem.ID)
        case close(ToastItem.ID)
    }

    /// One toast has nothing to spread: `open` only stops its countdown.
    private var spread: Bool { open && items.count > 1 }

    var body: some View {
        ZStack(alignment: .topLeading) {
            if spread {
                Rectangle().fill(.black.opacity(0.35)).contentShape(.rect).onTapGesture(perform: fold)
                    .accessibilityHidden(true).transition(policy.fade)
            }
            // Always there, so that the first toast slides in and the last one out; empty, it has no height.
            pile
                .accessibilityHidden(items.isEmpty)
                .padding(.leading, ToastPile.leading)
                // "Clear all" takes the room above the pile, so the cards stay where they are.
                .padding(.top, ToastPile.top - (spread ? ToastPile.clearHeight + ToastPile.gap : 0))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .motion(.large, value: items.map(\.id))
        .motion(.large, value: spread)
        .onChange(of: at) { _, stop in open = stop != nil || hovered }
        .onChange(of: open) { _, open in if !open { keys = false } }
        // The last toast went from under the pointer, which reports no leave.
        .onChange(of: items.isEmpty) { _, empty in if empty { fold() } }
        // Opened by VoiceOver, nothing leaves the pile: with one toast left the countdown goes on.
        .onChange(of: items.count) { _, count in if count < 2, !hovered, at == nil { open = false } }
    }

    private var pile: some View {
        VStack(alignment: .leading, spacing: ToastPile.gap) {
            if spread {
                Button("Clear all", action: clear).kitButton(.secondary, tokens)
                    .toastStop($at, equals: .clear, keys: keys, tokens: tokens, press: clear)
                    .frame(height: ToastPile.clearHeight)
                    .toastGlass(policy, tokens)
                    .transition(policy.fade)
            }
            PileLayout(spread: spread) {
                ForEach(Array(items.reversed().enumerated()), id: \.element.id) { depth, item in
                    let live = spread || depth == 0
                    ToastCard(item: item, tokens: tokens, live: live, at: $at, keys: keys) { drop(item) }
                        .scaleEffect(ToastPile.scale(depth, spread: spread), anchor: .bottom)
                        .opacity(ToastPile.opacity(depth, spread: spread))
                        .zIndex(-Double(depth))
                        .transition(policy.slide(from: .leading))
                }
            }
            if let more = ToastPile.more(items.count, spread: spread) {
                HintChip(more, tokens)
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { chip = $0 }
                    .frame(width: ToastPile.width)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Shows all messages")
                    .accessibilityAction { open = true }
                    .transition(policy.fade)
            }
        }
        .contentShape(PileArea(chip: items.count > 1 && !spread ? chip : nil))
        .onTapGesture { open = true }
        .onHover {
            hovered = $0
            open = $0 || at != nil
        }
        .background { if open { KeyCatcher(key: key).frame(width: 0, height: 0) } }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Messages")
    }

    private func fold() {
        hovered = false
        at = nil
        open = false
    }

    /// Closes a toast. If it had the keyboard, the newest one left takes it.
    private func drop(_ item: ToastItem) {
        let had = at == .action(item.id) || at == .close(item.id)
        if had { at = items.last { $0.id != item.id }.map { .close($0.id) } }
        close(item.id)
    }

    /// While the pile is open, Esc folds it before it means Back, and Tab steps into it from wherever the focus is.
    private func key(_ key: KeyCatcher.Key) -> Bool {
        switch key {
        case .escape:
            guard spread || at != nil else { return false }
            fold()
        case .tab:
            guard at == nil, let front = items.last else { return false }
            keys = true
            // On the next turn, when the buttons can take it.
            Task { at = front.action == nil ? .close(front.id) : .action(front.id) }
        }
        return true
    }
}

extension View {
    /// `pressStop` once Tab stepped into the pile; before, a plain button that has the focus only with Full Keyboard Access.
    @ViewBuilder fileprivate func toastStop(
        _ at: FocusState<ToastStack.Stop?>.Binding, equals stop: ToastStack.Stop, keys: Bool, tokens: Tokens,
        press: @escaping () -> Void
    ) -> some View {
        if keys { pressStop(at, equals: stop, tokens: tokens, press: press) } else { focused(at, equals: stop) }
    }
}

/// Where the pile takes the pointer: folded, the cards and the chip centred under them, not the empty strips beside the
/// chip; spread (no chip), all of it, so the gaps do not fold it.
private struct PileArea: Shape {
    let chip: CGSize?

    func path(in rect: CGRect) -> Path {
        guard let chip else { return Path(rect) }
        let cards = max(0, rect.height - chip.height - ToastPile.gap)
        var path = Path(CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: cards))
        path.addRect(
            CGRect(x: rect.midX - chip.width / 2, y: rect.maxY - chip.height, width: chip.width, height: chip.height))
        return path
    }
}

/// Lays the cards out by `ToastPile`, newest first.
private struct PileLayout: Layout {
    let spread: Bool

    private func frames(_ subviews: Subviews) -> [(y: CGFloat, height: CGFloat)] {
        let ideal = ProposedViewSize(width: ToastPile.width, height: nil)
        return ToastPile.frames(subviews.map { $0.sizeThatFits(ideal).height }, spread: spread)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        CGSize(width: ToastPile.width, height: frames(subviews).map { $0.y + $0.height }.max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (subview, frame) in zip(subviews, frames(subviews)) {
            subview.place(
                at: CGPoint(x: bounds.minX, y: bounds.minY + frame.y),
                proposal: ProposedViewSize(width: ToastPile.width, height: frame.height))
        }
    }
}

/// Sees Esc and Tab before the views and the toolbar's shortcuts do; `key` says whether it took them. An `NSEvent`
/// monitor, because the focus is usually elsewhere and the toolbar's Back also has Esc.
private struct KeyCatcher: NSViewRepresentable {
    enum Key { case escape, tab }

    let key: (Key) -> Bool

    final class Catcher: NSView {
        var key: ((Key) -> Bool)?
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                let (code, number) = (event.keyCode, event.windowNumber)
                let taken = MainActor.assumeIsolated {
                    // A sheet is a window of its own and keeps its keys.
                    guard let self, number == self.window?.windowNumber else { return false }
                    switch code {
                    case 53: return self.key?(.escape) ?? false
                    case 48 where !(self.window?.firstResponder is NSText): return self.key?(.tab) ?? false
                    default: return false
                    }
                }
                return taken ? nil : event
            }
        }
    }

    func makeNSView(context: Context) -> Catcher { Catcher() }
    func updateNSView(_ view: Catcher, context: Context) { view.key = key }
}

private struct ToastCard: View {
    let item: ToastItem
    let tokens: Tokens
    /// In front or spread; one that only peeks out shows no text and takes no click or key.
    let live: Bool
    let at: FocusState<ToastStack.Stop?>.Binding
    let keys: Bool
    let close: () -> Void
    @Environment(\.uiPolicy) private var policy

    private func act() {
        item.action?.run()
        close()
    }

    var body: some View {
        HStack(spacing: Scale.Space.m) {
            Image(systemName: item.kind.symbol).foregroundStyle(tokens(item.kind.token))
                .accessibilityHidden(true)
            Text(verbatim: item.text).font(.scale(.body)).foregroundStyle(tokens(.text)).lineLimit(3)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let action = item.action {
                Button(action.label, action: act).kitButton(.secondary, tokens)
                    .toastStop(at, equals: .action(item.id), keys: keys, tokens: tokens, press: act)
                    .fixedSize()
            }
            Button("Close", systemImage: "xmark", action: close).kitButton(.icon(), tokens).help("Close")
                .toastStop(at, equals: .close(item.id), keys: keys, tokens: tokens, press: close)
        }
        .padding(.leading, Scale.Space.m)
        .padding(.trailing, Scale.Space.xs)
        .padding(.vertical, Scale.Space.s)
        .opacity(live ? 1 : 0)
        .disabled(!live)
        .accessibilityHidden(!live)
        // The glass takes the size the pile gives it, whatever the text needs.
        .frame(width: ToastPile.width)
        .frame(minHeight: 0, maxHeight: .infinity)
        .toastGlass(policy, tokens)
        .onAppear { policy.announce(item.text) }
    }
}
