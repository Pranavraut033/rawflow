// SPDX-License-Identifier: GPL-3.0-or-later
// Edit's part of the window's toolbar (S15 §3.1): which photo and version is open, undo, how the photo is looked at, and
// Export. What changes the photo is at the right, never here. Native controls only (`design/BRAND.md`, "Header").
import RawflowKit
import enum RawflowProtocol.Flag
import struct RawflowProtocol.PhotoVersion
import SwiftUI

/// Library and Edit as tabs: plain words, a line under the open one, in the same place in every view (S15 L4).
struct ViewTabs: View {
    let app: AppModel
    let tokens: Tokens

    var body: some View {
        SlidingTabs(
            items: [AppView.library, .edit], selection: Binding(get: { app.view }, set: { app.go($0) }), size: .heading,
            tokens: tokens, help: { $0 == .library ? "Library (G)" : "Edit (E)" }
        ) { $0 == .library ? "Library" : "Edit" }
        .padding(.horizontal, Scale.Space.s)
        .accessibilityLabel("View")
    }
}

struct EditBar: ToolbarContent {
    let app: AppModel
    @Bindable var model: EditModel
    let tokens: Tokens

    private func tip(_ label: String, _ action: String) -> Text { Text(verbatim: EditView.tip(label, action, app.router)) }

    var body: some ToolbarContent {
        PlainToolbarItem {
            if let photo = model.current {
                HStack(spacing: Scale.Space.xs) {
                    FlagMenu(app: app, model: model, tokens: tokens)
                    Text(verbatim: photo.name).font(.scale(.body)).lineLimit(1).truncationMode(.middle)
                        .frame(maxWidth: 150, alignment: .leading)
                        .fixedSize()
                        .help(Text(verbatim: photo.name))
                }
            }
        }
        ToolbarItem(placement: .navigation) {
            if model.current != nil { VersionMenu(model: model) }
        }
        ToolbarPush()
        ToolbarItemGroup(placement: .primaryAction) {
            Button("Undo", systemImage: "arrow.uturn.backward") { model.undo() }
                .help(tip("Undo", "edit.undo"))
                .disabled(model.controlsOff || !app.enabled("edit.undo"))
            Button("Redo", systemImage: "arrow.uturn.forward") { model.redo() }
                .help(tip("Redo", "edit.redo"))
                .disabled(model.controlsOff || !app.enabled("edit.redo"))
        }
        ToolbarGap()
        ToolbarItemGroup(placement: .primaryAction) {
            Toggle(isOn: Binding(get: { model.showBefore }, set: { model.holdBefore($0) })) { Text("Before") }
                .help("The photo before your edits (hold \\, or press and hold the photo)")
                .disabled(model.controlsOff)
            Toggle(isOn: Binding(get: { model.split }, set: { if $0 != model.split { model.toggleSplit() } })) {
                Label("Before and after, side by side", systemImage: "square.split.2x1")
            }
            .help(tip("Before and after, side by side", "view.split"))
            .disabled(model.current == nil || model.toolOpen)
        }
        ToolbarItem(placement: .primaryAction) { zoom }
        ToolbarGap()
        // The kit's own button: the system's draws no accent in a toolbar. Without glass behind it, all of it takes the click.
        PlainToolbarItem(placement: .primaryAction) {
            Button("Export") { app.go(.export) }.kitButton(.primary, tokens).help(tip("Export", "go.export"))
        }
        ToolbarItem(placement: .primaryAction) {
            Menu("More", systemImage: "ellipsis") {
                Button("Import from card", systemImage: "sdcard") { app.go(.card) }
                if app.backingUpShown { Button("Backups", systemImage: "externaldrive") { app.go(.backups) } }
                Button("Presets", systemImage: "camera.filters") { app.go(.presets) }
                Divider()
                Button("Settings", systemImage: "gearshape") { app.go(.settings) }
            }
            .menuIndicator(.hidden)
            .help(app.backingUpShown ? "Card, backups, presets and settings" : "Card, presets and settings")
        }
    }

    /// A click goes between Fit and 100 %; its arrow has the rest of what helps to look closer.
    private var zoom: some View {
        Menu {
            Button("Fit") { model.zoom(to: nil) }
            Button("100 %") { model.zoom(to: 1) }
            Button("Zoom in") { model.zoomIn() }
            Button("Zoom out") { model.zoomOut() }.disabled(!model.canZoomOut)
            Divider()
            Toggle("Show what is sharp", isOn: Binding(get: { model.focusPeek }, set: { if $0 != model.focusPeek { model.toggleFocusPeek() } }))
            Button("Close-ups of faces") {
                model.closeupsOpen = true
                model.openTool(.details)
            }
        } label: {
            Text(verbatim: model.zoomLabel).monospacedDigit().frame(minWidth: 40)
        } primaryAction: {
            model.zoomToggle()
        }
        .help("Fit or 100 % (Z, or double-click the photo) · pinch or ⌘-scroll to zoom")
        .disabled(model.controlsOff || model.cropping || model.picking)
        .accessibilityLabel(Text(verbatim: "Zoom: \(model.zoomLabel)"))
    }
}

private struct FlagMenu: View {
    let app: AppModel
    let model: EditModel
    let tokens: Tokens
    @State private var changes = 0
    @Environment(\.uiPolicy) private var policy

    private func set(_ flag: Flag) {
        guard let open = model.current else { return }
        app.flag(flag, targets: [open])
        if !policy.settings.reduceMotion { changes += 1 }
    }

    var body: some View {
        let (symbol, words, token): (String, String, Token) =
            switch model.currentFlag {
            case .pick: ("checkmark.circle.fill", "Kept", .success)
            case .reject: ("xmark.circle.fill", "Rejected", .danger)
            case .none: ("flag", "No flag", .muted)
            }
        Menu {
            Button("Keep (P)") { set(.pick) }
            Button("Reject (X)") { set(.reject) }
            Button("Unflag (U)") { set(.none) }
        } label: {
            Image(systemName: symbol).foregroundStyle(tokens(token)).symbolEffect(.bounce, value: changes)
                .frame(width: UIPolicy.minimumTarget, height: UIPolicy.minimumTarget)
                .contentShape(.rect)
        }
        .menuStyle(.button).buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
        .hoverRow(tokens)
        .help(Text(verbatim: "\(words) · Keep (P), Reject (X) or Unflag (U)"))
        .accessibilityLabel(Text(verbatim: "Flag: \(words)"))
    }
}

/// "Version: Original": the photo's versions, what can be done with the open one, and how to try another.
private struct VersionMenu: View {
    @Bindable var model: EditModel

    private static let name = VersionTabs.shown

    var body: some View {
        let list = model.versions?.versions ?? []
        Menu {
            ForEach(list, id: \.slot) { version in
                Toggle(isOn: Binding(get: { version.slot == model.openVersion?.slot }, set: { _ in model.openVersion(version.slot) })) {
                    Text(verbatim: Self.name(version.name))
                }
            }
            Divider()
            if let open = model.openVersion {
                VersionActions(model: model, version: open)
                Divider()
            }
            TryAnotherVersion(model: model)
        } label: {
            Text(verbatim: "Version: \(Self.name(model.openVersion?.name ?? "Version 1"))").lineLimit(1)
                .frame(maxWidth: 170)
        }
        .disabled(model.versionsOff)
        .help("Several edits of one photo (⌃1 to ⌃5)")
    }
}

/// The menu's last row says what it does, because a bare "+" did not.
private struct TryAnotherVersion: View {
    let model: EditModel

    var body: some View {
        let full = (model.versions?.versions.count ?? 0) >= VersionTabs.most
        Button { model.addVersion() } label: {
            Text("Try another version")
            Text(verbatim: full ? "A photo has \(VersionTabs.most) at most." : "Keeps this edit and starts a copy.")
        }
        .disabled(full)
    }
}

private struct VersionActions: View {
    let model: EditModel
    let version: PhotoVersion

    var body: some View {
        let list = model.versions?.versions ?? []
        Button("Rename…") { model.beginRename(version) }
        if list.count > 1 {
            Menu("Copy edits from") {
                ForEach(list.filter { $0.slot != version.slot }, id: \.slot) { other in
                    Button { model.copyVersion(from: other.slot) } label: { Text(verbatim: VersionTabs.shown(other.name)) }
                }
            }
            Button("Delete version…", role: .destructive) { model.deletingVersion = version }
        }
    }
}

/// Photo › Version in the menu bar: the same actions on the open version, for the keyboard.
struct VersionsMenu: View {
    let app: AppModel

    var body: some View {
        let model = app.edit  // read here: a restored library brings a new one
        Menu("Version") {
            if let open = model.openVersion { VersionActions(model: model, version: open) }
            TryAnotherVersion(model: model)
        }
        .disabled(app.phase != .ready || app.view != .edit || model.versionsOff)
    }
}

private struct VersionQuestions: ViewModifier {
    @Bindable var model: EditModel

    func body(content: Content) -> some View {
        content
            .alert(
                "Name this version",
                isPresented: Binding(get: { model.renamingVersion != nil }, set: { if !$0 { model.endRename(save: false) } }),
                presenting: model.renamingVersion
            ) { slot in
                TextField("Name", text: $model.versionDraft)
                Button("Save") { model.rename(slot, to: model.versionDraft) }.keyboardShortcut(.defaultAction)
                Button("Cancel", role: .cancel) {}
            }
            .alert(
                Text(verbatim: "Delete “\(VersionTabs.shown(model.deletingVersion?.name ?? ""))”?"),
                isPresented: Binding(get: { model.deletingVersion != nil }, set: { if !$0 { model.deletingVersion = nil } }),
                presenting: model.deletingVersion
            ) { version in
                Button("Cancel", role: .cancel) {}
                Button("Delete version", role: .destructive) { model.deleteVersion(version.slot) }
            } message: { _ in
                Text("This version's edit and its steps in the history go. Undo cannot bring them back.")
            }
    }
}

extension View {
    /// The name field and the delete question of the version menu.
    func versionQuestions(_ model: EditModel) -> some View { modifier(VersionQuestions(model: model)) }
}
