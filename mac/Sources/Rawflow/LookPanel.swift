// SPDX-License-Identifier: GPL-3.0-or-later
// The Look section's presets (Tauri `LookPanel.tsx`): search, shelf chips and a grid of cards drawn on this photo.
// Which presets are shown and which is active come from the core (`PresetShelves`); this only lays them out.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.PresetEntry
import SwiftUI

struct LookPresetsView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @FocusState private var searching: Bool

    private let columns = Array(repeating: GridItem(.flexible(), spacing: 6), count: 3)

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            search
            shelfChips
            if let shelves = model.shelves, shelves.shown.isEmpty {
                Text("No preset found.").foregroundStyle(tokens(.muted))
            }
            LazyVGrid(columns: columns, spacing: 6) {
                ForEach(model.shelves?.shown ?? [], id: \.id) { entry in card(entry) }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Presets")
        }
        .onChange(of: model.shelf) { model.requeryPresets() }
    }

    private var search: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").foregroundStyle(tokens(.muted)).accessibilityHidden(true)
            TextField("Find a preset", text: $model.query)
                .textFieldStyle(.plain)
                .focused($searching)
                .onChange(of: searching) { _, on in model.searchFocus = on }
                .onChange(of: model.searchFocus) { _, on in if on { searching = true } }
                .onDisappear { model.searchFocus = false }
                .onChange(of: model.query) { model.requeryPresets() }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(tokens(.line), lineWidth: 1))
    }

    private var shelfChips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
                ForEach(model.shelves?.shelves ?? [], id: \.self) { name in
                    let on = model.shelf == name
                    Button { model.shelf = name } label: { Text(verbatim: name) }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .tint(on ? tokens(.accent) : nil)
                        .accessibilityAddTraits(on ? .isSelected : [])
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Preset shelves")
    }

    private func card(_ entry: PresetEntry) -> some View {
        let ok = entry.state == .ok
        let on = model.shelves?.active == entry.id
        return Button { model.applyPreset(entry) } label: {
            VStack(alignment: .leading, spacing: 3) {
                Rectangle().fill(tokens(.photoSurround))
                    .aspectRatio(4 / 3, contentMode: .fit)
                    .overlay {
                        if let image = model.lookThumbs[entry.id] {
                            Image(decorative: image, scale: 1).resizable().scaledToFill()
                        }
                    }
                    .clipShape(.rect(cornerRadius: 5))
                Text(verbatim: entry.name).font(.system(size: 11)).lineLimit(1).truncationMode(.tail)
            }
            .padding(3)
            .overlay(
                RoundedRectangle(cornerRadius: 8).stroke(on ? tokens(.accent) : tokens(.line), lineWidth: on ? 2 : 1)
            )
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(!ok)
        .help(ok ? entry.name : "This preset cannot be used.")
        .onHover { model.hover(ok && $0 ? entry.id : nil) }
        .accessibilityLabel(Text(verbatim: entry.name))
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The Look tab: Auto with its reason, the presets, Strength, then Save / Share / Import.
struct LookPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var saving = false
    @State private var docJson = ""
    @State private var activeId: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                Button { model.auto() } label: {
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: "sparkles")
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Auto").bold()
                            (model.autoReason == nil
                                ? Text("Pick a look for this photo and say why.") : Text("Chosen for this photo:"))
                            .font(.system(size: 11)).foregroundStyle(tokens(.muted))
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(10)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .help("Auto (A)")
                AutoParts(model: model, tokens: tokens)
                    .padding([.horizontal, .bottom], model.autoReason == nil ? 0 : 10)
            }
            .overlay(
                RoundedRectangle(cornerRadius: 10).stroke(
                    model.autoReason == nil ? tokens(.line) : tokens(.accent), lineWidth: 1))
            LookPresetsView(model: model, tokens: tokens)
            if let panel = model.panel {
                StrengthRow(model: model, control: panel.strength, tokens: tokens)
            }
            HStack(spacing: 4) {
                Button { openSave() } label: { Image(systemName: "square.and.arrow.down") }
                    .buttonStyle(.borderless)
                    .help("Save as preset…")
                    .accessibilityLabel("Save as preset…")
                ForEach(
                    [("square.and.arrow.up", "Share…"), ("tray.and.arrow.down", "Import…")], id: \.1
                ) { symbol, label in
                    Button {} label: { Image(systemName: symbol) }
                        .buttonStyle(.borderless)
                        .disabled(true)
                        .help("Comes with the Presets view.")
                        .accessibilityLabel(label)
                }
            }
        }
        .disabled(model.disabled != nil)
        .padding(PanelView.rowPadding)
        .sheet(isPresented: $saving, onDismiss: { model.requeryPresets() }) {
            SaveSheet(model: model.app.presetShelf, tokens: tokens, docJson: docJson, activeId: activeId)
        }
    }

    /// Save as preset…: what waits in a control is committed first, then the sheet opens on this photo's look.
    private func openSave() {
        Task {
            await model.flush()
            docJson = model.doc.text()
            // Only a preset that is installed can be kept as the base: its id, or the id before `@`.
            let used = DocPath.get(model.doc, "preset")?.string
            let bare = used.map(PresetsModel.bareId)
            activeId = model.app.presets.first { used != nil && ($0.id == used || PresetsModel.bareId($0.id) == bare) }?.id
            if let client = model.app.client,
                case .string(let name)? = try? await client.settingsGet()["author_name"]
            {
                model.app.presetShelf.author = name
            }
            saving = true
        }
    }
}
