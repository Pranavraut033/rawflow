// SPDX-License-Identifier: GPL-3.0-or-later
// The Settings view (S10 §2.7.7), the content of the Tauri `views/Settings.tsx`: one column of sections; a change
// applies at once. Text from data uses `Text(verbatim:)`.
import AppKit
import RawflowKit
import SwiftUI

struct SettingsView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var model: SettingsModel
    @FocusState private var authorFocus: Bool

    init(app: AppModel, tokens: Tokens) {
        self.app = app
        self.tokens = tokens
        _model = State(initialValue: SettingsModel(app: app))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text("Settings").font(.title3.weight(.semibold)).padding(.bottom, 8)
                section("Appearance", error: model.errors["theme"]) {
                    Picker("Theme", selection: Binding(get: { app.themeSetting }, set: { model.setTheme($0) })) {
                        ForEach(SettingsModel.themes, id: \.0) { Text(verbatim: $0.1).tag($0.0) }
                    }
                    .labelsHidden().pickerStyle(.radioGroup).horizontalRadioGroupLayout()
                }
                section("Learning mode", error: model.errors["learning_mode"]) {
                    Toggle(
                        isOn: Binding(get: { app.learningMode }, set: { model.setLearning($0) })
                    ) {
                        Text(verbatim: (app.learningMode ? "On" : "Off") + " — explains each control in the help line, shows \"?\" and tips")
                    }
                    .toggleStyle(.switch)
                }
                section("Panel", error: nil) {
                    HStack {
                        Button("Show everything") { app.edit.panelChange(.showEverything) }
                        Button("Reset layout") { app.edit.panelChange(.resetLayout) }
                    }
                    if let notice = app.edit.panelNotice {
                        HStack {
                            Text(verbatim: notice)
                            Button("Undo") { app.edit.panelChange(.undo) }
                            Button("Close") { app.edit.panelNotice = nil }
                        }
                        .foregroundStyle(tokens(.muted))
                    }
                }
                section("Photos", error: model.errors["show_paired_jpegs"]) {
                    Toggle(
                        isOn: Binding(get: { model.paired }, set: { model.setPaired($0) })
                    ) {
                        Text(verbatim: (model.paired ? "On" : "Off") + " — show camera JPEGs next to their RAW files")
                    }
                    .toggleStyle(.switch)
                }
                section("Credit", error: model.errors["author_name"]) {
                    Text("Your name on presets you share")
                    TextField("Your name on presets you share", text: $model.author)
                        .labelsHidden()
                        .focused($authorFocus)
                        .onSubmit { model.saveAuthor() }
                        .onChange(of: authorFocus) { if !authorFocus { model.saveAuthor() } }
                }
                section("Paths", error: nil) {
                    path("Library", model.paths?.dataDir)
                    path("Cache", model.paths?.cacheDir)
                    path("Logs", model.paths?.logDir)
                }
                section("About and licences", error: nil) {
                    Text("rawflow is free software, licensed GPL-3.0-or-later.")
                    Text("It is built from open-source parts; each keeps its own licence, which comes with its source.")
                        .foregroundStyle(tokens(.muted))
                }
            }
            .padding(.horizontal, 24).padding(.vertical, 16)
            .frame(maxWidth: 560, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .foregroundStyle(tokens(.text))
        .background(tokens(.bg))
        .task { await model.load() }
    }

    private func section<Content: View>(_ title: String, error: String?, @ViewBuilder _ content: () -> Content)
        -> some View
    {
        VStack(alignment: .leading, spacing: 6) {
            Divider().overlay(Rectangle().fill(tokens(.line)))
            Text(verbatim: title).font(.caption.weight(.semibold)).foregroundStyle(tokens(.muted))
            content()
            if let error, !error.isEmpty {
                Label { Text(verbatim: error) } icon: { Image(systemName: "exclamationmark.triangle") }
                    .foregroundStyle(tokens(.danger))
            }
        }
        .padding(.vertical, 12)
    }

    private func path(_ label: String, _ value: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: label)
            HStack {
                Text(verbatim: value ?? "…").foregroundStyle(tokens(.muted)).textSelection(.enabled)
                if let value {
                    Button("Reveal in Finder") {
                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: value)])
                    }
                    .buttonStyle(.link)
                }
            }
        }
    }
}
