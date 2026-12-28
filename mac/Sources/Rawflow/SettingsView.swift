// SPDX-License-Identifier: GPL-3.0-or-later
// The Settings view (S10 §2.7.7, S15 §5.2b): an ordinary page with tabs; a change applies at once. Its pieces are in
// SettingsParts.swift. Text from data uses `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.LibraryCopy
import SwiftUI

struct SettingsView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var model: SettingsModel
    @FocusState private var authorFocus: Bool
    @Environment(\.uiPolicy) private var policy

    /// The bundle's version; a build run without a bundle has none.
    private static let version =
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"

    init(app: AppModel, tokens: Tokens) {
        self.app = app
        self.tokens = tokens
        _model = State(initialValue: SettingsModel(app: app))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                PageTitle("Settings", tokens)
                SlidingTabs(
                    items: SettingsTab.allCases, selection: tab, tokens: tokens, help: { "\($0.title) settings" },
                    symbol: \.symbol, title: \.title)
            }
            .padding(.top, Scale.Space.l)
            .settingsColumn()
            SettingsRule(tokens: tokens)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    if let failed = model.failed {
                        HStack(spacing: Scale.Space.s) {
                            NoticeLine(.error, "Your settings could not be read. \(failed)", tokens)
                            Button("Try again") { Task { await model.load() } }.kitButton(.link, tokens)
                                .help("Read the settings again")
                        }
                        .padding(.top, Scale.Space.m)
                    }
                    pane.loading(model.reading, label: "Reading your settings…") {
                        VStack(spacing: Scale.Space.m) {
                            ForEach(0..<4, id: \.self) { _ in SkeletonRow(tokens: tokens) }
                        }
                        .padding(.top, Scale.Space.m)
                    }
                }
                .padding(.vertical, Scale.Space.s)
                .settingsColumn()
                .motion(.standard, value: model.errors)
            }
            // Each tab starts at its top.
            .id(app.settingsTab)
        }
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .tint(tokens(.accent))
        .background(tokens(.bg))
        .task { await model.load() }
        .task(id: app.flow.turn) { await model.loadCopies() }
        .onDisappear { app.settingsRow = nil }
        .alert(
            Text(verbatim: model.plan.map { CopyWords.question($0.copy) } ?? ""),
            isPresented: Binding(get: { model.plan != nil }, set: { if !$0 { model.plan = nil } }), presenting: model.plan
        ) { plan in
            Button("Cancel", role: .cancel) {}.keyboardShortcut(.defaultAction)
            Button("Restore", role: .destructive) { Task { await app.restoreLibrary(plan.copy) } }
        } message: { plan in
            Text(verbatim: CopyWords.sentence(plan))
        }
    }

    private var tab: Binding<SettingsTab> {
        Binding(get: { app.settingsTab }, set: { (app.settingsTab, app.settingsRow) = ($0, nil) })
    }

    @ViewBuilder private var pane: some View {
        VStack(alignment: .leading, spacing: 0) {
            switch app.settingsTab {
            case .general: general
            case .editing: editing
            case .library: library
            case .accounts: CloudAccounts(m: app.cloud, tokens: tokens)
            case .extras: ExtrasList(m: app.extras, tokens: tokens)
            case .about: about
            }
        }
    }

    // MARK: General

    @ViewBuilder private var general: some View {
        row("circle.lefthalf.filled", "Theme", "The same as this Mac, or always the one you choose.", "theme") {
            SlidingTabs(
                items: SettingsModel.themes.map(\.0),
                selection: Binding(get: { app.themeSetting }, set: { model.setTheme($0) }), look: .pill,
                size: .label, tokens: tokens,
                help: { $0 == "system" ? "Follow the Mac's light or dark setting" : "Always use this theme" },
                title: { id in SettingsModel.themes.first { $0.0 == id }?.1 ?? id }
            )
            .fixedSize()
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Theme")
        }
        SettingsRule(tokens: tokens)
        VStack(alignment: .leading, spacing: 0) {
            row("film", "Import page", "How photos look while they come off the card.", "import_style") {}
            ImportStylePicker(selection: app.importStyle, tokens: tokens) { model.setImportStyle($0) }
                .padding(.leading, SettingsMetrics.icon + Scale.Space.m)
                .padding(.bottom, Scale.Space.m)
        }
        .litRow(.importPage, app, tokens)
        SettingsRule(tokens: tokens)
        row("person", "Your name", "Others see it on presets you share.", "author_name") {
            TextField("Your name on presets you share", text: $model.author)
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .frame(width: 200)
                .focused($authorFocus)
                .onSubmit { model.saveAuthor() }
                .onChange(of: authorFocus) { if !authorFocus { model.saveAuthor() } }
                // A click on a tab does not take the focus first.
                .onDisappear { model.saveAuthor() }
                .shake(trigger: model.authorTries)
                .help("Others see this name when they import your presets")
        }
    }

    // MARK: Editing

    @ViewBuilder private var editing: some View {
        toggle(
            "questionmark.circle", "Explain each control",
            "Shows what a control does in the help line, with \"?\" buttons and tips.", "learning_mode",
            Binding(get: { app.learningMode }, set: { model.setLearning($0) }))
        SettingsRule(tokens: tokens)
        row("sidebar.right", "Edit panel", "It shows the controls you use most. Show all of them, or start again.") {
            HStack(spacing: Scale.Space.s) {
                Button("Show everything") { app.edit.panelChange(.showEverything) }.kitButton(.secondary, tokens)
                    .help("Show every control of the Edit panel")
                Button("Reset") { app.edit.panelChange(.resetLayout) }.kitButton(.secondary, tokens)
                    .accessibilityLabel("Reset the Edit panel")
                    .help("Put the Edit panel back as it was at first")
            }
        }
        panelNotice.padding(.leading, SettingsMetrics.icon + Scale.Space.m)
    }

    /// The panel's last change with Undo. Its line is always there, so nothing moves.
    private var panelNotice: some View {
        HStack(spacing: Scale.Space.s) {
            if let notice = app.edit.panelNotice {
                HStack(spacing: Scale.Space.s) {
                    NoticeLine(.info, notice, tokens).lineLimit(1).help(Text(verbatim: notice))
                    Button("Undo") { app.edit.panelChange(.undo) }.kitButton(.link, tokens).help("Undo the panel change")
                    Button("Close", systemImage: "xmark") { app.edit.panelNotice = nil }.kitButton(.icon(), tokens)
                        .help("Close")
                }
                .transition(policy.fade)
            }
        }
        .frame(minHeight: UIPolicy.minimumTarget)
        .motion(app.edit.panelNotice == nil ? .exit : .standard, value: app.edit.panelNotice)
    }

    // MARK: Library

    @ViewBuilder private var library: some View {
        toggle(
            "camera", "Show camera JPEGs", "Lists the camera's own JPEGs next to their RAW files.", "show_paired_jpegs",
            Binding(get: { model.paired }, set: { model.setPaired($0) }))
        SettingsRule(tokens: tokens)
        toggle(
            "externaldrive", "Show backing up and clearing the card",
            "Adds the pages and buttons for copying photos to another place and freeing the card.", "show_backup",
            Binding(get: { app.showsBackingUp }, set: { model.setBackingUp($0) }))
        heading("Copies of your library", "Every edit and rating, copied once a day when something changed. Photos are not part of it.")
        copies
        heading("Where the files are", nil)
        path("Library", model.paths?.dataDir)
        SettingsRule(tokens: tokens)
        path("Cache", model.paths?.cacheDir)
        SettingsRule(tokens: tokens)
        path("Logs", model.paths?.logDir)
    }

    @ViewBuilder private var copies: some View {
        if let why = model.copiesFailed {
            AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await model.loadCopies() } })
        }
        if let copies = model.copies {
            if copies.isEmpty { Text(verbatim: CopyWords.last(copies)).font(.scale(.label)) }
            ForEach(copies, id: \.id, content: copyRow)
        } else if model.copiesFailed == nil {
            SkeletonRow(tokens: tokens)
        }
    }

    private func copyRow(_ copy: LibraryCopy) -> some View {
        VStack(spacing: 0) {
            SettingsRule(tokens: tokens)
            SettingRow(
                icon: "clock.arrow.circlepath", name: CopyWords.title(copy), about: CopyWords.holds(copy),
                error: copy.problem, tokens: tokens
            ) {
                Button("Restore…") { Task { await model.askRestore(copy) } }
                    .kitButton(.secondary, tokens, busy: model.planning == copy.id)
                    .disabled(copy.problem != nil)
                    .accessibilityLabel(Text(verbatim: "Restore the copy of \(CopyWords.title(copy))…"))
                    .help("Go back to the library as it was in this copy. You are asked first.")
            }
        }
    }

    private func path(_ label: String, _ value: String?) -> some View {
        SettingRow(icon: "folder", name: label, about: value ?? "Not known", tokens: tokens) {
            Button("Show in Finder") {
                if let value { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: value)]) }
            }
            .kitButton(.secondary, tokens)
            .disabled(value == nil)
            .accessibilityLabel(Text(verbatim: "Show \(label) in Finder"))
            .help("Show this folder in Finder")
        }
        .textSelection(.enabled)
    }

    // MARK: About

    @ViewBuilder private var about: some View {
        row("info.circle", "rawflow", "Version \(Self.version)") {}.textSelection(.enabled)
        SettingsRule(tokens: tokens)
        row(
            "doc.text", "Free software",
            "Licensed GPL-3.0-or-later. Its open-source parts each keep their own licence, which comes with their source."
        ) {}
    }

    // MARK: Rows

    /// A row; `key` names the setting it holds, whose "Saved" and error show here.
    private func row<Control: View>(
        _ icon: String, _ name: String, _ about: String, _ key: String? = nil, @ViewBuilder control: () -> Control
    ) -> SettingRow<Control> {
        SettingRow(
            icon: icon, name: name, about: about,
            error: key.flatMap { model.errors[$0] }.flatMap { $0.isEmpty ? nil : $0 },
            saved: key != nil && model.saved == key, tokens: tokens, control: control)
    }

    private func toggle(_ icon: String, _ label: String, _ line: String, _ key: String?, _ on: Binding<Bool>) -> some View {
        row(icon, label, line, key) {
            Toggle(isOn: on) { Text(verbatim: label) }.labelsHidden().toggleStyle(.switch).help(Text(verbatim: line))
        }
    }

    private func heading(_ title: String, _ note: String?) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            SectionLabel(title, tokens)
            if let note { Text(verbatim: note).font(.scale(.label)).muted(tokens) }
        }
        .padding(.top, Scale.Space.xl).padding(.bottom, Scale.Space.s)
    }
}

extension View {
    /// The page's one column: the same width on every tab and at every window size.
    fileprivate func settingsColumn() -> some View {
        padding(.horizontal, Scale.Space.xl).frame(maxWidth: 680, alignment: .leading).frame(maxWidth: .infinity)
    }
}
