// SPDX-License-Identifier: GPL-3.0-or-later
// The versions strip over the photo (S10 §2.7.3): a chip per version, "+", and the count. State and serve calls are
// `EditModel`'s ("MARK: Versions"), the rules the core's.
import AppKit
import RawflowKit
import struct RawflowProtocol.PhotoVersion
import SwiftUI

struct VersionStrip: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @FocusState private var at: Stop?

    private enum Stop: Hashable {
        case chip(Int)
        case add
    }

    private static let addHelp = "New version: keep this edit and try another"

    private var list: [PhotoVersion] { model.versions?.versions ?? [] }
    /// A photo with one version shows only "+".
    private var chips: [PhotoVersion] { list.count > 1 ? list : [] }
    private var stops: [Stop] { chips.map { .chip($0.slot) } + (list.count < VersionTabs.most ? [.add] : []) }

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            ForEach(Array(chips.enumerated()), id: \.element.slot) { index, version in
                if model.renamingVersion == version.slot {
                    NameField(model: model, tokens: tokens) { focus.wrappedValue = .photo }
                } else {
                    chip(version, index)
                }
            }
            if list.count < VersionTabs.most {
                Button(Self.addHelp, systemImage: "plus") { model.addVersion() }
                    .kitButton(.icon(), tokens)
                    .help(Self.addHelp)
                    .pressStop($at, equals: .add, tokens: tokens) { model.addVersion() }
                    .onPanelKey { move($0, from: .add) }
            }
            Spacer(minLength: 0)
            if !chips.isEmpty {
                Text(verbatim: VersionTabs.counter(list.count))
                    .font(.scale(.caption)).monospacedDigit().foregroundStyle(tokens(.muted)).fixedSize()
                    .accessibilityLabel(Text(verbatim: "\(VersionTabs.counter(list.count)) versions"))
            }
        }
        .padding(.horizontal, Scale.Space.s)
        // One height in every state, so the photo under it never moves.
        .frame(height: UIPolicy.minimumTarget + Scale.Space.s)
        // A new version's name field must take the keyboard at once, also while the loading look still ends.
        .disabled(model.versionsOff && model.renamingVersion == nil)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Versions")
        .focused(focus, equals: .versions)
        .onKeyPress(keys: [.tab, EditView.backTab]) { model.renamingVersion == nil ? tab($0, .versions) : .ignored }
        // Tab arrives at the open version; the binding alone would give the first chip.
        .onChange(of: focus.wrappedValue == .versions) { _, on in
            if on, model.renamingVersion == nil, !startedByPointer, let open = model.openVersion, !chips.isEmpty {
                at = .chip(open.slot)
            }
        }
        .alert(
            Text(verbatim: "Delete “\(model.deletingVersion?.name ?? "")”?"),
            isPresented: Binding(get: { model.deletingVersion != nil }, set: { if !$0 { model.deletingVersion = nil } }),
            presenting: model.deletingVersion
        ) { version in
            Button("Cancel", role: .cancel) {}
            Button("Delete version", role: .destructive) { model.deleteVersion(version.slot) }
        } message: { _ in
            Text("This version's edit and its steps in the history go. Undo cannot bring them back.")
        }
    }

    private func chip(_ version: PhotoVersion, _ index: Int) -> some View {
        let on = version.slot == model.openVersion?.slot
        return Button {
            // `clickCount` may be read from a mouse event only.
            if startedByPointer, NSApp.currentEvent?.clickCount == 2 {
                model.beginRename(version)
            } else {
                model.openVersion(version.slot)
                if startedByPointer { focus.wrappedValue = .photo }  // the arrows go on to the next photo
            }
        } label: {
            Text(verbatim: version.name).truncationMode(.tail)
        }
        .kitButton(.chip(on: on), tokens)
        .help(Text(verbatim: "\(version.name)\(index < VersionTabs.most ? " (⌃\(index + 1))" : "") · double-click to rename"))
        .accessibilityLabel(Text(verbatim: VersionTabs.spoken(version.name, at: index, of: chips.count)))
        .accessibilityAddTraits(on ? .isSelected : [])
        .contextMenu { VersionActions(model: model, version: version) }
        .pressStop($at, equals: .chip(version.slot), tokens: tokens, cornerRadius: Scale.Radius.small) {
            model.openVersion(version.slot)
        }
        .onPanelKey { move($0, from: .chip(version.slot)) }
    }

    /// ← and → go along the strip, Esc back to the photo.
    private func move(_ key: PanelKey, from stop: Stop) -> Bool {
        switch key {
        case .step(let by) where abs(by) == 1:
            if let i = stops.firstIndex(of: stop), stops.indices.contains(i + Int(by)) { at = stops[i + Int(by)] }
        case .leave: focus.wrappedValue = .photo
        default: return false
        }
        return true
    }
}

/// A chip being renamed: Return or leaving the field saves, Esc cancels. It starts with the whole name selected, as AppKit
/// does for a field that gets the focus.
private struct NameField: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let done: () -> Void
    @State private var focused = false

    var body: some View {
        KitField(
            placeholder: "Name", text: $model.versionDraft, focus: $focused, spoken: "Version name", tokens: tokens
        )
        .font(.scale(.label))
        .frame(width: 140)
        .onAppear { focused = true }
        .onChange(of: focused) { _, on in
            model.fieldEditing = on
            if !on { model.endRename(save: true) }
        }
        .onDisappear { model.fieldEditing = false }
        .onSubmit {
            model.endRename(save: true)
            done()
        }
        .onExitCommand {
            model.endRename(save: false)
            done()
        }
    }
}

/// What can be done to one version: a chip's context menu, and the menu bar for the open one.
private struct VersionActions: View {
    let model: EditModel
    let version: PhotoVersion

    var body: some View {
        let list = model.versions?.versions ?? []
        Button("Rename") { model.beginRename(version) }
        Button("Duplicate") { model.duplicateVersion(version.slot) }.disabled(list.count >= VersionTabs.most)
        // Only on the open version: it is the one that takes the edits, so the menu never changes a chip out of sight.
        if version.slot == model.openVersion?.slot {
            Menu("Copy edits from") {
                ForEach(list.filter { $0.slot != version.slot }, id: \.slot) { other in
                    Button { model.copyVersion(from: other.slot) } label: { Text(verbatim: other.name) }
                }
            }
        }
        if list.count > 1 {
            Divider()
            Button("Delete version…", role: .destructive) { model.deletingVersion = version }
        }
    }
}

/// Photo › Version in the menu bar: the same actions on the open version, for the keyboard.
struct VersionsMenu: View {
    let app: AppModel

    var body: some View {
        let model = app.edit  // read here: a restored library brings a new one
        let count = model.versions?.versions.count ?? 0
        Menu("Version") {
            Button("New version") { model.addVersion() }.disabled(count >= VersionTabs.most)
            if count > 1, let open = model.openVersion { VersionActions(model: model, version: open) }
        }
        .disabled(app.phase != .ready || app.view != .edit || model.versionsOff)
    }
}
