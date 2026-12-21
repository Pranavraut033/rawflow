// SPDX-License-Identifier: GPL-3.0-or-later
// The Look section's presets (Tauri `LookPanel.tsx`): search, shelf chips and a grid of cards drawn on this photo.
// Which presets are shown and which is active come from the core (`PresetShelves`); this only lays them out.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.PresetEntry
import SwiftUI

struct LookPresetsView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @FocusState private var searching: Bool
    /// The last change of what is shown was a click on a shelf: only then the cards fade. Typing never animates.
    @State private var shelfClicked = false
    @Environment(\.uiPolicy) private var policy

    private let columns = Array(repeating: GridItem(.flexible(), spacing: Scale.Space.s), count: 3)
    /// Enough rows that what follows the grid starts below the window, so nothing in sight moves when the cards come.
    private static let skeletonCards = 18

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            search
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                shelfChips
                if model.shelves?.shown.isEmpty == true { empty }
                grid
            }
            .loading(model.shelves == nil, label: "Reading the presets…") { skeleton }
        }
        .onChange(of: model.shelf) { model.requeryPresets() }
    }

    private var search: some View {
        HStack(spacing: Scale.Space.xs) {
            Image(systemName: "magnifyingglass").foregroundStyle(tokens(.muted)).accessibilityHidden(true)
            TextField("Find a preset", text: $model.query)
                .textFieldStyle(.plain)
                .help("Find a preset (⌘F)")
                .focused($searching)
                .onChange(of: searching) { _, on in model.searchFocus = on }
                .onChange(of: model.searchFocus) { _, on in if on { searching = true } }
                .onDisappear { model.searchFocus = false }
                .onChange(of: model.query) {
                    shelfClicked = false
                    model.requeryPresets()
                }
            if !model.query.isEmpty {
                Button("Clear search", systemImage: "xmark.circle.fill") {
                    model.query = ""
                    searching = true
                }
                .kitButton(.icon(), tokens)
                .help("Clear search")
            }
        }
        .padding(.leading, Scale.Space.s)
        .padding(.trailing, Scale.Space.xs)
        .frame(height: 28)
        .background { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
        .overlay { FocusRingShape(on: searching, tokens: tokens) }
    }

    private var shelfChips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Scale.Space.xs) {
                ForEach(model.shelves?.shelves ?? [], id: \.self) { name in
                    let on = model.shelf == name
                    Button(name) {
                        shelfClicked = startedByPointer
                        model.shelf = name
                    }
                    .kitButton(.chip(on: on), tokens)
                    .help(Text(verbatim: "Show \(name) presets"))
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Preset shelves")
    }

    private var grid: some View {
        let shown = model.shelves?.shown ?? []
        return LazyVGrid(columns: columns, spacing: Scale.Space.s) {
            ForEach(shown, id: \.id) { entry in
                PresetCard(model: model, entry: entry, image: model.lookThumbs[entry.id], tokens: tokens)
                    .transition(shelfClicked ? policy.fade : .identity)
            }
        }
        .motion(.standard, value: shelfClicked ? shown.map(\.id) : [])
        .clickLapses($shelfClicked, photo: model.current?.key)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Presets")
    }

    @ViewBuilder private var empty: some View {
        if model.query.isEmpty {
            StateCard(
                tokens: tokens, icon: "camera.filters", title: "No presets here",
                message: "This shelf is empty.", action: KitAction("Show all presets") { model.shelf = "All" })
        } else {
            StateCard(
                tokens: tokens, icon: "magnifyingglass", title: "No preset found",
                message: "No preset matches this search.", action: KitAction("Clear search") { model.query = "" })
        }
    }

    private var skeleton: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.xs) {
                ForEach(0..<4, id: \.self) { _ in Skeleton(tokens: tokens).frame(height: UIPolicy.minimumTarget) }
            }
            LazyVGrid(columns: columns, spacing: Scale.Space.s) {
                ForEach(0..<Self.skeletonCards, id: \.self) { _ in
                    VStack(spacing: Scale.Space.xs) {
                        Skeleton(tokens: tokens).aspectRatio(PresetCard.aspect, contentMode: .fit)
                        // As tall as a name.
                        Text(verbatim: " ").font(.scale(.caption)).frame(maxWidth: .infinity)
                            .overlay { Skeleton(tokens: tokens) }
                    }
                    .padding(Scale.Space.xs)
                    .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
                }
            }
        }
    }
}

/// One preset drawn on this photo. The pointer on it previews it on the canvas; a click applies it.
private struct PresetCard: View {
    let model: EditModel
    let entry: PresetEntry
    let image: CGImage?
    let tokens: Tokens
    /// `image` for `FadeImage`, which tells images apart by object: made once per image, not on every redraw.
    @State private var picture: NSImage?
    /// A picture was here before: its replacement (the next photo, an edit) cuts in, only a first picture fades.
    @State private var quiet = false
    @State private var clicked = false
    @FocusState private var focused: Bool

    static let aspect: CGFloat = 4 / 3

    init(model: EditModel, entry: PresetEntry, image: CGImage?, tokens: Tokens) {
        self.model = model
        self.entry = entry
        self.image = image
        self.tokens = tokens
        _picture = State(initialValue: image.map { NSImage(cgImage: $0, size: .zero) })
    }

    var body: some View {
        let ok = entry.state == .ok
        let on = model.shelves?.active == entry.id
        Button {
            clicked = startedByPointer && !on
            model.applyPreset(entry)
        } label: {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                if ok, model.current?.path != nil {
                    FadeImage(image: picture, aspect: Self.aspect, contentMode: .fill, tokens: tokens)
                        .transaction {
                            guard quiet else { return }
                            $0.animation = nil
                            $0.disablesAnimations = true
                        }
                } else {
                    // No picture is coming, so nothing loads: the preset cannot be used, or no photo file is open.
                    RoundedRectangle(cornerRadius: Scale.Radius.small).fill(tokens(.photoSurround))
                        .aspectRatio(Self.aspect, contentMode: .fit)
                        .overlay {
                            Image(systemName: "camera.filters").foregroundStyle(tokens(.muted))
                                .accessibilityHidden(true)
                        }
                }
                Text(verbatim: entry.name).font(.scale(.caption)).lineLimit(1).truncationMode(.tail)
            }
            .padding(Scale.Space.xs)
            .modifier(InUse(on: on, clicked: $clicked, tokens: tokens))
        }
        .kitButton(.tile, tokens)
        .focused($focused)
        // The tile style draws no ring. Outside the card: the look in use has an accent stroke on its edge.
        .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: Scale.Radius.medium, outset: 3) }
        .disabled(!ok)
        .help(ok ? entry.name : "This preset cannot be used.")
        .onHover { model.hover(ok && $0 ? entry.id : nil) }
        .onChange(of: image) { _, new in
            // The model drops the images on every photo switch: the old one stays until the new one is drawn.
            guard let new else { return }
            quiet = picture != nil
            picture = NSImage(cgImage: new, size: .zero)
        }
        .clickLapses($clicked, photo: model.current?.key)
        .accessibilityLabel(Text(verbatim: entry.name))
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The accent outline and tick on the look this photo uses. They ease in after a click on this card; after a key, an
/// undo or another photo they are just there.
private struct InUse: ViewModifier {
    let on: Bool
    @Binding var clicked: Bool
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        content
            .overlay {
                RoundedRectangle(cornerRadius: Scale.Radius.medium)
                    .strokeBorder(tokens(on ? .accent : .line), lineWidth: on ? 2 : 1)
            }
            .overlay(alignment: .topTrailing) {
                if on {
                    Image(systemName: "checkmark.circle.fill")
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(tokens(.onAccent), tokens(.accent))
                        .font(.scale(.heading))
                        .padding(Scale.Space.s)
                        .transition(clicked ? policy.grow(from: .center) : .identity)
                        .accessibilityHidden(true)
                }
            }
            .motion(.standard, value: on && clicked)
            .onChange(of: on) { clicked = false }
    }
}

extension View {
    /// Forgets a click that nothing came of (it failed, or changed nothing), so a later key does not animate for it.
    fileprivate func clickLapses(_ clicked: Binding<Bool>, photo: some Equatable) -> some View {
        onChange(of: photo) { clicked.wrappedValue = false }
            .task(id: clicked.wrappedValue) {
                guard clicked.wrappedValue else { return }
                try? await Task.sleep(for: .seconds(2))
                if !Task.isCancelled { clicked.wrappedValue = false }
            }
    }
}

/// The Look tab: Auto with its reason, the presets, Strength, then Save / Share / Import.
struct LookPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var sheet: Sheet?
    /// Save as preset… is getting the photo's look ready.
    @State private var preparing = false
    @State private var autoClicked = false
    /// The controls look off. It follows `model.disabled` after 200 ms, so a photo that opens fast does not flicker.
    @State private var dimmed = false

    private enum Sheet: Identifiable {
        case save(docJson: String, activeId: String?)
        case importing
        case share(PresetEntry)

        var id: String {
            switch self {
            case .save: "save"
            case .importing: "import"
            case .share(let preset): "share:\(preset.id)"
            }
        }
    }

    /// The preset this photo uses, when it can be shared. `app.presets` has it when the shelf or search hides it.
    private var shareable: PresetEntry? {
        guard let active = model.shelves?.active else { return nil }
        return ((model.shelves?.shown ?? []) + model.app.presets).first { $0.id == active && $0.state == .ok }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            auto
            LookPresetsView(model: model, tokens: tokens)
            if let panel = model.panel {
                // Off at once: its keys would change the document of a photo that is still opening.
                StrengthRow(model: model, control: panel.strength, tokens: tokens).disabled(model.disabled != nil)
            }
            actions
        }
        .allowsHitTesting(model.disabled == nil)
        .disabled(dimmed)
        .padding(PanelView.rowPadding)
        .task(id: model.disabled != nil) {
            if model.disabled != nil { try? await Task.sleep(for: .seconds(LoadPhase.showAfter)) }
            if !Task.isCancelled { dimmed = model.disabled != nil }
        }
        .sheet(item: $sheet, onDismiss: { model.requeryPresets() }) { sheet in
            switch sheet {
            case .save(let docJson, let activeId):
                SaveSheet(model: model.app.presetShelf, tokens: tokens, docJson: docJson, activeId: activeId)
            case .importing: ImportSheet(model: model.app.presetShelf, tokens: tokens)
            case .share(let preset): ShareSheet(model: model.app.presetShelf, tokens: tokens, preset: preset)
            }
        }
    }

    private var auto: some View {
        Button {
            autoClicked = startedByPointer && model.autoReason == nil
            model.auto()
        } label: {
            HStack(alignment: .top, spacing: Scale.Space.s) {
                Image(systemName: "sparkles")
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    Text("Auto").bold()
                    // The core's own sentence: the preset, why, then the lens and ISO.
                    Text(verbatim: model.autoReason ?? "Pick a look for this photo and say why.")
                        .font(.scale(.caption)).foregroundStyle(tokens(.muted))
                        .lineLimit(2, reservesSpace: true)
                }
                Spacer(minLength: 0)
            }
            .padding(Scale.Space.s)
            .modifier(InUse(on: model.autoReason != nil, clicked: $autoClicked, tokens: tokens))
            .contentShape(.rect)
        }
        .ringButton(tokens, cornerRadius: Scale.Radius.medium)
        .clickLapses($autoClicked, photo: model.current?.key)
        .help(Text(verbatim: model.autoReason.map { "Auto (A): \($0)" } ?? "Auto (A)"))
    }

    private var actions: some View {
        HStack(spacing: Scale.Space.s) {
            Button("Save…") { openSave() }
                .kitButton(.secondary, tokens, busy: preparing)
                .help("Save as preset…")
                .accessibilityLabel("Save as preset…")
            Button("Share…") { sheet = shareable.map(Sheet.share) }
                .kitButton(.secondary, tokens)
                .disabled(shareable == nil)
                .help(shareable == nil ? "Choose a preset to share it." : "Share this photo's preset…")
            Button("Import…") { sheet = .importing }
                .kitButton(.secondary, tokens)
                .help("Import a preset…")
        }
    }

    /// Save as preset…: what waits in a control is committed first, then the sheet opens on this photo's look.
    private func openSave() {
        guard model.disabled == nil, !preparing else { return }
        preparing = true
        Task {
            defer { preparing = false }
            await model.flush()
            let docJson = model.doc.text()
            // Only a preset that is installed can be kept as the base: its id, or the id before `@`.
            let used = DocPath.get(model.doc, "preset")?.string
            let bare = used.map(PresetsModel.bareId)
            let activeId = model.app.presets.first {
                used != nil && ($0.id == used || PresetsModel.bareId($0.id) == bare)
            }?.id
            if let client = model.app.client,
                case .string(let name)? = try? await client.settingsGet()["author_name"]
            {
                model.app.presetShelf.author = name
            }
            sheet = .save(docJson: docJson, activeId: activeId)
        }
    }
}
