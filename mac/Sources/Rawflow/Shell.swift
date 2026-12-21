// SPDX-License-Identifier: GPL-3.0-or-later
// The window around every view (Tauri `App.tsx`): the start-up states (S14 §2.14), the toolbar with the
// Library/Edit switch, the job tray and the view buttons, the footer with the help line and notice, the toasts and
// the keyboard shortcuts sheet. Text from data uses `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.JobProgress
import SwiftUI

extension EnvironmentValues {
    /// The window's colours, for sheets whose caller hands them none.
    @Entry var windowTokens = Tokens(palette: nil, variant: .dark)
}

struct RootView: View {
    @Bindable var app: AppModel
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.controlActiveState) private var activeState

    var tokens: Tokens {
        let variant =
            (try? ThemePalette.variant(
                setting: app.themeSetting, systemIsDark: scheme == .dark, increasedContrast: contrast == .increased))
            ?? .dark
        return Tokens(palette: app.palette, variant: variant)
    }

    var policy: UIPolicy {
        UIPolicy(
            settings: AccessibilitySettings(reduceMotion: reduceMotion, reduceTransparency: reduceTransparency),
            announcer: VoiceOverAnnouncer())
    }

    /// Which start-up state shows, without its text: the states fade into each other, a new text does not.
    private var stage: Int {
        switch app.phase {
        case .loading: 0
        case .migrated: 1
        case .failed: 2
        case .engine: 3
        case .ready: 4
        }
    }

    var body: some View {
        // The next state fades in over the background; the last one goes at once.
        let fadeIn = AnyTransition.asymmetric(insertion: policy.fade, removal: .identity)
        ZStack {
            switch app.phase {
            case .ready:
                ShellView(app: app, tokens: tokens, policy: policy)
                    // Never a fade over the photo canvas.
                    .transition(app.view == .edit ? .identity : fadeIn)
            case .loading(let text):
                loading(text).transition(fadeIn)
            case .migrated(let report):
                StartCard(
                    tokens: tokens, icon: nil, title: "Your edits are here",
                    message: "Imported edits from \(report.shoots) shoots (\(report.photos) photos)."
                        + (report.skipped.isEmpty ? "" : " \(report.skipped.count) could not be imported."),
                    details: report.skipped.map { "\($0.source) \($0.id): \($0.why)" }
                ) {
                    Button("Continue") { app.phase = .ready }.kitButton(.primary, tokens)
                        .keyboardShortcut(.defaultAction)
                }
                .transition(fadeIn)
            case .failed(let message, let detail, let retry):
                StartCard(
                    tokens: tokens, icon: "exclamationmark.triangle", title: "rawflow could not start",
                    message: message, details: detail.map { [$0] } ?? []
                ) {
                    Button("Quit") { app.quit() }.kitButton(.secondary, tokens)
                    if retry { restart("Retry") }
                }
                .transition(fadeIn)
            case .engine(let card):
                StartCard(
                    tokens: tokens, icon: "xmark.octagon", title: "Editing has stopped", message: card.text,
                    details: card.lastLine
                ) {
                    if card.actions.contains(.quit) { Button("Quit") { app.quit() }.kitButton(.secondary, tokens) }
                    if card.actions.contains(.restart) { restart("Restart") }
                }
                .transition(fadeIn)
            }
        }
        .motion(.standard, value: stage)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(tokens(.bg))
        .environment(\.windowTokens, tokens)
        .foregroundStyle(tokens(.text))
        .frame(minWidth: 1100, minHeight: 700)
        .task { await app.start() }
        // The window gained focus: read the open view again (S14 §2.12 item 3).
        .onChange(of: activeState) { _, state in
            if state == .key { Task { await app.reread() } }
        }
    }
}

extension RootView {
    private func restart(_ label: String) -> some View {
        Button(label) { Task { await app.restart() } }.kitButton(.primary, tokens).keyboardShortcut(.defaultAction)
    }

    /// The library's shape until it opens, or the count once the edits of rawflow 1 come in.
    @ViewBuilder private func loading(_ text: String) -> some View {
        if let p = app.jobs.values.first, p.total > 0 {
            StateCard(tokens: tokens) {
                Text(verbatim: text).font(.scale(.heading))
                ProgressView(value: Double(p.done), total: Double(p.total)).frame(width: 240)
                    .motion(.standard, value: p.done)
                Text(verbatim: "\(p.done) of \(p.total)").font(.scale(.label)).monospacedDigit()
                    .foregroundStyle(tokens(.muted))
            }
        } else {
            Color.clear.loading(true, label: text) { LibrarySkeleton(tokens: tokens) }
        }
    }
}

extension EngineCard {
    fileprivate var lastLine: [String] {
        if case .stopped(let last) = self, !last.isEmpty { [last] } else { [] }
    }
}

/// A region filled with the background, its content in the middle.
struct StateCard<Content: View>: View {
    let tokens: Tokens
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: Scale.Space.m) { content }
            .padding(Scale.Space.xl)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(tokens(.bg))
    }
}

/// A start-up state: what happened, its raw reason behind "Show details", and one or two actions. Without an icon it
/// is good news and draws the tick.
private struct StartCard<Actions: View>: View {
    let tokens: Tokens
    let icon: String?
    let title: String
    let message: String
    let details: [String]
    @ViewBuilder let actions: Actions
    @State private var open = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(spacing: Scale.Space.m) {
            if let icon {
                Image(systemName: icon).font(.largeTitle).foregroundStyle(tokens(.danger)).accessibilityHidden(true)
            } else {
                SuccessMark(tokens: tokens)
            }
            VStack(spacing: Scale.Space.xs) {
                Text(verbatim: title).font(.scale(.heading))
                Text(verbatim: message).font(.scale(.body)).foregroundStyle(tokens(.muted))
            }
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            if !details.isEmpty {
                Button(open ? "Hide details" : "Show details") { policy.withMotion(open ? .exit : .standard) { open.toggle() } }
                    .kitButton(.link, tokens).font(.scale(.label))
                if open {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: Scale.Space.xs) {
                            ForEach(Array(details.enumerated()), id: \.offset) { _, line in Text(verbatim: line) }
                        }
                        .font(.scale(.caption)).foregroundStyle(tokens(.muted)).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .frame(height: 120)
                    .transition(policy.grow(from: .top))
                }
            }
            HStack(spacing: Scale.Space.s) { actions }
        }
        .padding(Scale.Space.xl)
        .frame(maxWidth: 440)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        .padding(Scale.Space.xl)
    }
}

/// The ready window: the open view over the footer, the toolbar as the header.
struct ShellView: View {
    @Bindable var app: AppModel
    @Environment(\.openWindow) private var openWindow
    let tokens: Tokens
    let policy: UIPolicy
    @State private var toastHovered = false

    /// What the toast countdown depends on: the oldest toast leaves first, then the next gets its own time.
    private struct ToastClock: Equatable {
        let oldest: ToastItem.ID?
        let paused: Bool
    }

    /// A click fades the new view in and drops the old one; a key cuts. Edit always cuts: its canvas never fades.
    private var viewChange: AnyTransition {
        app.viewByPointer && app.view != .edit ? .asymmetric(insertion: policy.fade, removal: .identity) : .identity
    }

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                switch app.view {
                case .edit: EditView(model: app.edit, tokens: tokens, policy: policy).transition(.identity)
                case .library: LibraryView(app: app, tokens: tokens).transition(viewChange)
                case .card: CardView(app: app, tokens: tokens).transition(viewChange)
                case .export: ExportView(app: app, tokens: tokens).transition(viewChange)
                case .presets:
                    PresetsView(app: app, model: app.presetShelf, tokens: tokens).transition(viewChange)
                case .settings: SettingsView(app: app, tokens: tokens).transition(viewChange)
                }
            }
            .motion(.standard, value: app.view)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay(alignment: .bottom) {
                ToastStack(items: app.toasts, tokens: tokens, hover: { toastHovered = $0 }) { id in
                    app.toasts.removeAll { $0.id == id }
                }
                .padding(.bottom, Scale.Space.l)
            }
            Divider().overlay(Rectangle().fill(tokens(.line)))
            footer.frame(height: 22).background(Backdrop(region: .footer, policy: policy, tokens: tokens))
        }
        // The oldest toast goes after 4 s, one that failed or offers an action after 8; the pointer pauses the count.
        .task(id: ToastClock(oldest: app.toasts.first?.id, paused: toastHovered)) {
            guard let toast = app.toasts.first, !toastHovered else { return }
            let long = toast.kind == .error || toast.action != nil
            try? await Task.sleep(for: .seconds(ToastTimer.duration * (long ? 2 : 1)))
            if !Task.isCancelled { app.toasts.removeAll { $0.id == toast.id } }
        }
        // The last toast went from under the pointer, which reports no leave.
        .onChange(of: app.toasts.isEmpty) { _, empty in if empty { toastHovered = false } }
        // A notice gives the footer back to the help line.
        .task(id: app.notice) {
            guard let notice = app.notice else { return }
            try? await Task.sleep(for: .seconds(notice.alert ? 12 : 6))
            if !Task.isCancelled { app.notice = nil }
        }
        // The header is the window's own toolbar: Liquid Glass on macOS 26, the standard toolbar before.
        .navigationTitle("rawflow")
        .navigationSubtitle(Text(verbatim: app.view == .edit ? app.edit.current?.name ?? "" : ""))
        .toolbar { toolbar }
        // A window of its own, not a sheet: AppKit will not quit while a sheet is attached.
        .onChange(of: app.shortcuts) { _, open in
            if open {
                openWindow(id: ShortcutsSheet.windowId)
                app.shortcuts = false
            }
        }
    }

    // MARK: Toolbar (Tauri `App.tsx` top bar)

    /// Every button keeps its place in every view; the open view's is lit.
    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            Button("Back", systemImage: "chevron.left") { app.back() }
                .kitButton(.icon(), tokens).help("Back (Esc)")
                .disabled(!app.nav.canGoBack)
                // While cropping, Esc cancels the crop.
                .keyboardShortcut(
                    app.nav.canGoBack && !(app.view == .edit && app.edit.cropping) ? .cancelAction : nil)
        }
        // Centred, away from the window title.
        ToolbarItem(placement: .principal) {
            Picker("View", selection: Binding(get: { app.view }, set: { app.go($0) })) {
                Text("Library").tag(AppView.library)
                Text("Edit").tag(AppView.edit)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
        }
        ToolbarItemGroup(placement: .primaryAction) {
            ForEach(Navigation.tray(app.jobs, view: app.view), id: \.progress.job) { row in
                JobChip(label: row.label, progress: row.progress, tokens: tokens) { app.cancel(row.progress.job) }
                    .staggerIn(0, active: true)
            }
            viewButton("Card", "sdcard", .card)
            viewButton("Presets", "camera.filters", .presets)
            viewButton("Export", "square.and.arrow.up", .export)
            viewButton("Settings", "gearshape", .settings)
        }
    }

    private func viewButton(_ label: String, _ symbol: String, _ view: AppView) -> some View {
        let on = app.view == view
        return Button(label, systemImage: symbol) { app.go(view) }.kitButton(.icon(on: on), tokens).help(label)
            .accessibilityAddTraits(on ? .isSelected : [])
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: Scale.Space.m) {
            ZStack(alignment: .leading) {
                if let notice = app.notice {
                    HStack(spacing: Scale.Space.xs) {
                        if notice.alert {
                            Image(systemName: NoticeKind.warning.symbol).foregroundStyle(tokens(.warning))
                        }
                        Text(verbatim: notice.text).foregroundStyle(tokens(.text))
                    }
                    .help(Text(verbatim: notice.text))
                    .transition(policy.fade)
                } else {
                    Text(verbatim: app.view.help).transition(policy.fade)
                }
            }
            .lineLimit(1)
            .motion(.standard, value: app.notice)
            Spacer()
            Group {
                if app.view == .edit { editStatus }
                if app.view == .library {
                    Text(verbatim: AppModel.photos(app.items.count)).monospacedDigit()
                }
                if let perf = app.perf {
                    Text(verbatim: perf.readout).monospacedDigit()
                }
            }
            .lineLimit(1)
            .layoutPriority(1)
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(.muted))
        .padding(.horizontal, Scale.Space.m)
        .frame(maxHeight: .infinity)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var editStatus: some View {
        if let banner = app.edit.banner {
            Label { Text(verbatim: banner) } icon: { Image(systemName: "exclamationmark.triangle") }
        } else if app.edit.offline {
            Label("Offline", systemImage: "externaldrive.badge.xmark")
        } else {
            Text(verbatim: AppModel.photos(app.items.count)).monospacedDigit()
        }
    }
}

/// "Reading folder… 3 of 10", a slim bar and Cancel; never a bare percentage (HANDOVER; Tauri `Progress.tsx`).
/// ponytail: no failed count: `JobProgress` does not carry one; the end report names unreadable files.
struct JobChip: View {
    let label: String
    let progress: JobProgress
    let tokens: Tokens
    let cancel: () -> Void

    var body: some View {
        let text = "\(progress.done) of \(progress.total)"
        HStack(spacing: Scale.Space.s) {
            Text(verbatim: label)
            // As wide as its widest, so the bar and what follows stay put as the number grows.
            Text(verbatim: "\(progress.total) of \(progress.total)").hidden()
                .overlay(alignment: .trailing) { Text(verbatim: text) }
            ProgressView(value: Double(progress.done), total: Double(max(progress.total, 1)))
                .frame(width: 80)
                .motion(.standard, value: progress.done)
                .accessibilityLabel(Text(verbatim: label))
                .accessibilityValue(Text(verbatim: text))
            Button("Cancel", systemImage: "xmark", action: cancel).kitButton(.icon(), tokens).help("Cancel")
        }
        .font(.scale(.caption)).monospacedDigit().foregroundStyle(tokens(.muted))
        .fixedSize()
    }
}

/// Every `keys.json` row (S10-A36, Tauri `ShortcutOverlay.tsx`), by menu, in a window of its own; Esc or Close shuts it.
struct ShortcutsSheet: View {
    static let windowId = "shortcuts"
    let items: [KeyMenuItem]
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme

    /// Its own window, outside `RootView`: it follows the system's light or dark, not the theme setting.
    private var tokens: Tokens { Tokens(palette: AppModel.bundledPalette, variant: scheme == .dark ? .dark : .light) }

    /// The menus in the order `keys.json` names them.
    private var menus: [String] {
        items.map(\.menu).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            ScrollView {
                LazyVGrid(
                    columns: [GridItem(.flexible(), spacing: Scale.Space.xl), GridItem(.flexible())],
                    alignment: .leading, spacing: Scale.Space.xs
                ) {
                    ForEach(menus, id: \.self) { menu in
                        Section {
                            ForEach(items.filter { $0.menu == menu }, id: \.action) { row($0) }
                        } header: {
                            SectionLabel(menu, tokens).padding(.top, Scale.Space.m)
                        }
                    }
                }
            }
            HStack {
                Spacer()
                Button("Close") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
            }
        }
        .padding(Scale.Space.xl)
        .frame(width: 680, height: 600)
        .foregroundStyle(tokens(.text))
        .background(tokens(.bg))
    }

    private func row(_ item: KeyMenuItem) -> some View {
        HStack(spacing: Scale.Space.xs) {
            Text(verbatim: item.label).font(.scale(.body)).lineLimit(1)
            Spacer()
            ForEach(item.shown, id: \.self) { key in HintChip(KeyMenuItem.symbols(key), tokens) }
        }
        .frame(minHeight: UIPolicy.minimumTarget)
    }
}
