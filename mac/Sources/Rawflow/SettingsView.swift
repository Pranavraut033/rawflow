// SPDX-License-Identifier: GPL-3.0-or-later
// The Settings view (S10 §2.7.7), the content of the Tauri `views/Settings.tsx`: one column of sections; a change
// applies at once. Text from data uses `Text(verbatim:)`.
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
        ScrollView {
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                PageTitle("Settings", tokens)
                if let failed = model.failed {
                    HStack(spacing: Scale.Space.s) {
                        NoticeLine(.error, "Your settings could not be read. \(failed)", tokens)
                        Button("Try again") { Task { await model.load() } }.kitButton(.link, tokens)
                            .help("Read the settings again")
                    }
                }
                sections.loading(model.reading, label: "Reading your settings…") {
                    VStack(spacing: Scale.Space.m) {
                        ForEach(0..<5, id: \.self) { _ in SkeletonCard(tokens: tokens, lines: 1) }
                    }
                }
            }
            .padding(Scale.Space.l)
            .frame(maxWidth: 560, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .tint(tokens(.accent))
        .background(tokens(.bg))
        .task { await model.load() }
        .task(id: app.flow.turn) { await model.loadCopies() }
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

    private var sections: some View {
        VStack(alignment: .leading, spacing: 0) {
            section("Appearance", "theme") {
                SlidingTabs(
                    items: SettingsModel.themes.map(\.0),
                    selection: Binding(get: { app.themeSetting }, set: { model.setTheme($0) }), look: .pill, tokens: tokens,
                    help: { $0 == "system" ? "Follow the Mac's light or dark setting" : "Always use this theme" },
                    title: { id in SettingsModel.themes.first { $0.0 == id }?.1 ?? id }
                )
                .accessibilityLabel("Theme")
            }
            section("Learning mode", "learning_mode") {
                toggle(
                    "Explain each control", "Shows what a control does in the help line, with \"?\" buttons and tips.",
                    Binding(get: { app.learningMode }, set: { model.setLearning($0) }))
            }
            section("Panel") {
                HStack(spacing: Scale.Space.s) {
                    Button("Show everything") { app.edit.panelChange(.showEverything) }.kitButton(.secondary, tokens)
                        .help("Show every control of the Edit panel")
                    Button("Reset layout") { app.edit.panelChange(.resetLayout) }.kitButton(.secondary, tokens)
                        .help("Put the Edit panel back as it was at first")
                }
                panelNotice
            }
            section("Photos", "show_paired_jpegs") {
                toggle(
                    "Show camera JPEGs", "Lists the camera's own JPEGs next to their RAW files.",
                    Binding(get: { model.paired }, set: { model.setPaired($0) }))
            }
            section("Credit", "author_name") {
                Text("Your name on presets you share")
                TextField("Your name on presets you share", text: $model.author)
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                    .focused($authorFocus)
                    .onSubmit { model.saveAuthor() }
                    .onChange(of: authorFocus) { if !authorFocus { model.saveAuthor() } }
                    .shake(trigger: model.authorTries)
                    .help("Others see this name when they import your presets")
            }
            section("Cloud accounts") { CloudAccounts(m: app.cloud, tokens: tokens) }
            section("Extras") { ExtrasList(m: app.extras, tokens: tokens) }
            section("Library copies") { copies }
            section("Paths") {
                path("Library", model.paths?.dataDir)
                path("Cache", model.paths?.cacheDir)
                path("Logs", model.paths?.logDir)
            }
            section("About and licences") {
                Text(verbatim: "rawflow \(Self.version)").textSelection(.enabled)
                Text("rawflow is free software, licensed GPL-3.0-or-later.")
                Text("It is built from open-source parts; each keeps its own licence, which comes with its source.")
                    .foregroundStyle(tokens(.muted))
            }
        }
        // The whole column, so the sections below an error glide with it.
        .motion(.standard, value: model.errors)
    }

    @ViewBuilder private var copies: some View {
        Text("rawflow copies your library, with every edit and rating, once a day when something changed.")
            .font(.scale(.caption)).foregroundStyle(tokens(.muted))
        if let why = model.copiesFailed {
            AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await model.loadCopies() } })
        }
        if let copies = model.copies {
            Text(verbatim: CopyWords.last(copies))
            ForEach(copies, id: \.id, content: copyRow)
        } else if model.copiesFailed == nil {
            SkeletonRow(tokens: tokens)
        }
    }

    private func copyRow(_ copy: LibraryCopy) -> some View {
        HStack(spacing: Scale.Space.s) {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                Text(verbatim: CopyWords.title(copy))
                if let problem = copy.problem {
                    NoticeLine(.warning, problem, tokens).font(.scale(.caption))
                } else {
                    Text(verbatim: CopyWords.holds(copy)).font(.scale(.caption)).foregroundStyle(tokens(.muted))
                }
            }
            Spacer(minLength: 0)
            Button("Restore…") { Task { await model.askRestore(copy) } }
                .kitButton(.secondary, tokens, busy: model.planning == copy.id)
                .disabled(copy.problem != nil)
                .accessibilityLabel(Text(verbatim: "Restore the copy of \(CopyWords.title(copy))…"))
                .help("Go back to the library as it was in this copy. You are asked first.")
        }
    }

    /// The panel's last change with Undo. Its row is always there, so the sections below do not move.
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

    private func toggle(_ label: String, _ about: String, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                Text(verbatim: label)
                Text(verbatim: about).font(.scale(.caption)).foregroundStyle(tokens(.muted))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .toggleStyle(.switch)
        .help(Text(verbatim: about))
    }

    /// A titled group; `key` names the setting it holds, whose "Saved" and error show here.
    private func section<Content: View>(_ title: String, _ key: String? = nil, @ViewBuilder _ content: () -> Content)
        -> some View
    {
        let error = key.flatMap { model.errors[$0] }.flatMap { $0.isEmpty ? nil : $0 }
        let saved = key != nil && model.saved == key
        return VStack(alignment: .leading, spacing: Scale.Space.s) {
            Divider().overlay(Rectangle().fill(tokens(.line)))
            HStack(spacing: Scale.Space.s) {
                SectionLabel(title, tokens)
                if saved {
                    DoneLabel("Saved", tokens).font(.scale(.caption))
                }
            }
            .motion(saved ? .standard : .exit, value: saved)
            content()
            if let error { NoticeLine(.error, error, tokens).transition(policy.fade) }
        }
        .padding(.vertical, Scale.Space.s)
    }

    private func path(_ label: String, _ value: String?) -> some View {
        HStack(spacing: Scale.Space.s) {
            Text(verbatim: label).frame(width: 56, alignment: .leading)
            Text(verbatim: value ?? "Not known").foregroundStyle(tokens(.muted)).textSelection(.enabled)
                .lineLimit(1).truncationMode(.middle)
                .help(Text(verbatim: value ?? ""))
            Spacer(minLength: 0)
            Button("Reveal in Finder") {
                if let value { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: value)]) }
            }
            .kitButton(.link, tokens)
            .disabled(value == nil)
            .help("Show this folder in Finder")
        }
    }
}
