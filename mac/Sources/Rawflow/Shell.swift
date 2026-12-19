// SPDX-License-Identifier: GPL-3.0-or-later
// The window around every view (Tauri `App.tsx`): the start-up states (S14 §2.14), the toolbar with the
// Library/Edit switch, the job tray and the view buttons, the footer with the help line and notice, the toast and
// the keyboard shortcuts sheet. Text from data uses `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.JobProgress
import SwiftUI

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

    var body: some View {
        Group {
            switch app.phase {
            case .ready:
                ShellView(app: app, tokens: tokens, policy: policy)
            case .loading(let text):
                StateCard(tokens: tokens) {
                    ProgressView()
                    Text(verbatim: text)
                }
            case .migrated(let report):
                StateCard(tokens: tokens) {
                    Label("Done", systemImage: "checkmark.circle").font(.headline)
                    Text(verbatim: "Imported edits from \(report.shoots) shoots (\(report.photos) photos).")
                    if !report.skipped.isEmpty {
                        DisclosureGroup {
                            ForEach(Array(report.skipped.enumerated()), id: \.offset) { _, n in
                                Text(verbatim: "\(n.source) \(n.id): \(n.why)").font(.caption)
                                    .foregroundStyle(tokens(.muted)).frame(maxWidth: .infinity, alignment: .leading)
                            }
                        } label: {
                            Text(verbatim: "\(report.skipped.count) skipped — show details")
                        }
                    }
                    Button("Continue") { app.phase = .ready }.glassButton(prominent: true)
                        .keyboardShortcut(.defaultAction)
                }
            case .failed(let message, let retry):
                StateCard(tokens: tokens) {
                    Label { Text(verbatim: message) } icon: { Image(systemName: "exclamationmark.triangle") }
                    HStack {
                        if retry { Button("Retry") { Task { await app.restart() } }.glassButton(prominent: true) }
                        Button("Quit") { app.quit() }.glassButton()
                    }
                }
            case .engine(let card):
                StateCard(tokens: tokens) {
                    Label { Text(verbatim: card.text) } icon: { Image(systemName: "xmark.octagon") }
                    if case .stopped(let last) = card, !last.isEmpty {
                        Text(verbatim: last).font(.caption).foregroundStyle(tokens(.muted))
                    }
                    HStack {
                        ForEach(card.actions, id: \.self) { action in
                            switch action {
                            case .restart:
                                Button("Restart") { Task { await app.restart() } }.glassButton(prominent: true)
                            case .quit:
                                Button("Quit") { app.quit() }.glassButton()
                            }
                        }
                    }
                }
            }
        }
        .foregroundStyle(tokens(.text))
        .frame(minWidth: 1100, minHeight: 700)
        .task { await app.start() }
        // The window gained focus: read the open view again (S14 §2.12 item 3).
        .onChange(of: activeState) { _, state in
            if state == .key { Task { await app.reread() } }
        }
    }
}

struct StateCard<Content: View>: View {
    let tokens: Tokens
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 12) { content }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(tokens(.bg))
    }
}

/// The ready window: the open view over the footer, the toolbar as the header.
struct ShellView: View {
    @Bindable var app: AppModel
    @Environment(\.openWindow) private var openWindow
    let tokens: Tokens
    let policy: UIPolicy
    @State private var toastTimer = ToastTimer()
    @State private var toastTask: Task<Void, Never>?

    var body: some View {
        VStack(spacing: 0) {
            Group {
                switch app.view {
                case .edit: EditView(model: app.edit, tokens: tokens, policy: policy)
                case .library: LibraryView(app: app, tokens: tokens)
                case .card: CardView(app: app, tokens: tokens)
                case .export: ExportView(app: app, tokens: tokens)
                case .presets: PresetsView(app: app, model: app.presetShelf, tokens: tokens)
                case .settings: SettingsView(app: app, tokens: tokens)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            Divider().overlay(Rectangle().fill(tokens(.line)))
            footer.frame(height: 22).background(Backdrop(region: .footer, policy: policy, tokens: tokens))
        }
        .overlay(alignment: .bottom) { toast }
        .onChange(of: app.toastStamp, initial: true) { _, _ in
            toastTimer.show(app.toast)
            syncToastTask()
        }
        .onChange(of: app.toast) { _, next in
            if next == nil {
                toastTimer.dismiss()
                syncToastTask()
            }
        }
        .onDisappear {
            toastTask?.cancel()
            toastTask = nil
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

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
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
            }
            if app.view != .card { viewButton("Card", "sdcard", .card) }
            if app.view != .presets { viewButton("Presets", "camera.filters", .presets) }
            viewButton("Export", "square.and.arrow.up", .export)
            if app.view != .export && app.view != .settings { viewButton("Settings", "gearshape", .settings) }
            if app.nav.canGoBack {
                let back = Button("Back", systemImage: "chevron.left") { app.back() }
                    .help("Back (Esc)")
                if app.toast == nil && !(app.view == .edit && app.edit.cropping) {
                    back.keyboardShortcut(.cancelAction)
                } else {
                    back
                }
            }
        }
    }

    private func viewButton(_ label: String, _ symbol: String, _ view: AppView) -> some View {
        Button(label, systemImage: symbol) { app.go(view) }.help(label)
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: 10) {
            if let notice = app.notice {
                if notice.alert {
                    Label { Text(verbatim: notice.text) } icon: { Image(systemName: "exclamationmark.triangle") }
                } else {
                    Text(verbatim: notice.text)
                }
            } else {
                Text(verbatim: app.view.help).lineLimit(1)
            }
            Spacer()
            if app.view == .edit { editStatus }
            if let perf = app.perf {
                Text(verbatim: perf.readout).monospacedDigit()
            }
        }
        .font(.system(size: 11))
        .foregroundStyle(tokens(.muted))
        .padding(.horizontal, 10)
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
            Text(verbatim: "\(app.items.count) photos")
        }
    }

    // MARK: Toast (one at a time, Tauri `components/Toast.tsx`)

    private func dismissToast() {
        toastTimer.dismiss()
        toastTask?.cancel()
        toastTask = nil
        app.toast = nil
    }

    private func syncToastTask() {
        toastTask?.cancel()
        toastTask = nil
        guard toastTimer.shouldSchedule else { return }
        let gen = toastTimer.generation
        toastTask = Task {
            try? await Task.sleep(for: .seconds(ToastTimer.duration))
            guard !Task.isCancelled else { return }
            if toastTimer.timerFired(generation: gen) {
                app.toast = nil
            }
        }
    }

    @ViewBuilder private var toast: some View {
        if let text = app.toast {
            HStack(spacing: 12) {
                Text(verbatim: text)
                Button("Close", systemImage: "xmark") { dismissToast() }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .keyboardShortcut(.cancelAction)
                    .help("Close (Esc)")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(tokens(.surface), in: .rect(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(tokens(.line)))
            .padding(.bottom, 40)
            .accessibilityElement(children: .combine)
            .onHover { inside in
                toastTimer.setHovered(inside)
                syncToastTask()
            }
            .onAppear { AccessibilityNotification.Announcement(text).post() }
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
        HStack(spacing: 6) {
            Text(verbatim: "\(label) \(text)").font(.system(size: 11)).foregroundStyle(tokens(.muted))
            ProgressView(value: Double(progress.done), total: Double(max(progress.total, 1)))
                .frame(width: 80)
                .accessibilityLabel(Text(verbatim: label))
                .accessibilityValue(Text(verbatim: text))
            Button("Cancel", systemImage: "xmark", action: cancel).labelStyle(.iconOnly).help("Cancel")
        }
    }
}

/// Every `keys.json` row (S10-A36, Tauri `ShortcutOverlay.tsx`), in a window of its own; Esc or Close shuts it.
struct ShortcutsSheet: View {
    static let windowId = "shortcuts"
    let items: [KeyMenuItem]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ScrollView {
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 24), GridItem(.flexible())], spacing: 4) {
                    ForEach(items, id: \.action) { item in
                        HStack {
                            Text(verbatim: item.label)
                            Spacer()
                            Text(verbatim: item.shown.map(KeyMenuItem.symbols).joined(separator: " ")).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            HStack {
                Spacer()
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 680, height: 600)
    }
}
