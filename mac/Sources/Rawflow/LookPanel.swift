// SPDX-License-Identifier: GPL-3.0-or-later
// The Look section's presets (Tauri `LookPanel.tsx`): search, shelf chips and a grid of cards drawn on this photo.
// Which presets are shown and which is active come from the core (`PresetShelves`); this only lays them out.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.ClipboardEntry
import struct RawflowProtocol.PresetEntry
import SwiftUI

struct LookPresetsView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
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
                if model.shelvesFailed { failure }
                shelfChips
                if model.shelves?.shown.isEmpty == true { empty }
                grid
            }
            .loading(model.shelves == nil && !model.shelvesFailed, label: "Reading the presets…") { skeleton }
        }
        .onChange(of: model.shelf) { model.requeryPresets() }
    }

    private var search: some View {
        KitField(
            placeholder: "Find a preset", text: $model.query, symbol: "magnifyingglass", focus: $model.searchFocus,
            tokens: tokens
        )
        .help("Find a preset (⌘F)")
        .onChange(of: model.query) {
            shelfClicked = false
            model.requeryPresets()
        }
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

    /// The list could not be read: a card when there is none, a line over the one still shown.
    @ViewBuilder private var failure: some View {
        if model.shelves == nil {
            StateCard(
                tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger, title: "No presets",
                message: "The presets could not be read.", action: KitAction("Retry") { model.requeryPresets() })
        } else {
            HStack(spacing: Scale.Space.s) {
                NoticeLine(.error, "The presets could not be read.", tokens)
                Button("Retry") { model.requeryPresets() }.kitButton(.link, tokens)
            }
        }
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

/// One preset drawn on this photo. The pointer on it previews it on the canvas; a click applies it; its menu makes it a
/// favourite, as the star in the Presets view does.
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
        let failed = model.lookThumbFailed(entry.id)
        Button {
            clicked = startedByPointer && !on
            model.applyPreset(entry)
        } label: {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                if ok, model.current?.path != nil {
                    // After a failure `picture` may be the last photo's.
                    FadeImage(
                        image: failed ? nil : picture, failed: failed, aspect: Self.aspect, contentMode: .fill,
                        tokens: tokens)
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
        .tileRing(tokens, outset: 3)
        .disabled(!ok)
        .contextMenu {
            let presets = model.app.presetShelf
            if ok {
                Button(presets.isFav(entry) ? "Remove from favourites" : "Add to favourites") { presets.toggleFavourite(entry) }
            }
        }
        .help(ok ? "\(entry.name) · right-click for favourites" : "This preset cannot be used.")
        .onHover { model.hover(ok && $0 ? .look(entry.id) : nil) }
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

    func body(content: Content) -> some View {
        content
            .picked(on, tokens, corner: .topTrailing, tick: .heading, inset: Scale.Space.s, grows: clicked)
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

/// The top of the Look tab, which does not scroll: the preset this photo uses and its Strength, so both are in sight
/// however far down the picked card is.
struct PinnedLook: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PresetInfo(model: model, tokens: tokens)
            if let panel = model.panel {
                StrengthRow(model: model, control: panel.strength, tokens: tokens).disabled(model.controlsOff)
            }
        }
        .allowsHitTesting(!model.opening)  // as `LookPanel`
        .pinnedTop(tokens)
    }
}

/// The preset this photo uses and, at the right, its colour table (S10 §2.2a info line). Its own view: it reads the
/// document. Always one line, so nothing under it moves when a card is picked.
private struct PresetInfo: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        let (name, table) = text
        HStack(spacing: Scale.Space.s) {
            Text(verbatim: name).truncationMode(.tail).help(Text(verbatim: name))
            Spacer(minLength: 0)
            if let table {
                Text(verbatim: table).font(.scale(.caption)).foregroundStyle(tokens(.muted)).fixedSize()
            }
        }
        .lineLimit(1)
        .frame(minHeight: UIPolicy.minimumTarget)
        .accessibilityElement(children: .combine)
        .loading(model.fineMeta == nil && (model.opening || model.fineBusy), label: "Reading the preset…") {
            SkeletonText(tokens: tokens)
        }
    }

    private var text: (name: String, table: String?) {
        guard let preset = DocPath.get(model.doc, "preset")?.string else { return ("No preset", nil) }
        // The core's answer about the preset before this one says nothing of this one.
        let meta = model.fineMeta.flatMap { $0.preset == preset ? $0 : nil }
        if meta?.presetMissing == true { return ("This photo's preset is not installed.", nil) }
        // `app.presets` has the name when the shelf or the search hides the card.
        let name = ((model.shelves?.shown ?? []) + model.app.presets).first { $0.id == preset }?.name
        return (
            "Preset: \(name ?? PresetsModel.bareId(preset))",
            meta?.lut.map { "Colour table, \(Int(($0 * 100).rounded()))%" }
        )
    }
}

/// The Look tab under `PinnedLook`: "Suggest a look" with its reason, the copied edits, the presets, then Save / Share / Import.
struct LookPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var sheet: Sheet?
    /// Save as preset… is getting the photo's look ready.
    @State private var preparing = false
    @State private var autoClicked = false
    @State private var autoStage = LoadPhase.Stage.hidden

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
            auto.disabled(model.controlsOff)
            if !model.app.clipboard.isEmpty { CopiedEdits(model: model, tokens: tokens) }
            // Retry must work without a photo too.
            LookPresetsView(model: model, tokens: tokens).disabled(model.controlsOff && !model.shelvesFailed)
            actions.disabled(model.controlsOff)
        }
        // As the Fine-tune tab: a photo that opens fast does not grey the panel. Until it is open nothing takes a click
        // here, and the model and `SliderRow` refuse the keys.
        .allowsHitTesting(!model.opening)
        .padding(PanelView.rowPadding)
        .sheet(
            item: $sheet,
            onDismiss: {
                model.requeryPresets()
                model.refreshFine()  // an import may have brought the preset that was not installed
            }
        ) { sheet in
            switch sheet {
            case .save(let docJson, let activeId):
                SaveSheet(model: model.app.presetShelf, tokens: tokens, docJson: docJson, activeId: activeId)
            case .importing: ImportSheet(model: model.app.presetShelf, tokens: tokens)
            case .share(let preset): ShareSheet(model: model.app.presetShelf, tokens: tokens, preset: preset)
            }
        }
    }

    private var autoText: String {
        if autoStage != .hidden { return "Picking a look…" }
        return model.autoReason ?? "Picks one for this photo and says why."
    }

    private var auto: some View {
        Button {
            autoClicked = startedByPointer && model.autoReason == nil
            model.auto()
        } label: {
            HStack(alignment: .top, spacing: Scale.Space.s) {
                Image(systemName: "sparkles").opacity(autoStage == .hidden ? 1 : 0)
                    .overlay { if autoStage != .hidden { BusyMark() } }
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    Text("Suggest a look").bold()
                    // The core's own sentence: the preset, why, then the lens and ISO.
                    Text(verbatim: autoText)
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
        .loadStage(model.autoBusy, $autoStage)
        .clickLapses($autoClicked, photo: model.current?.key)
        .help(Text(verbatim: model.autoReason ?? "Pick a look for this photo"))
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

/// "Copied edits": the clipboard history in sight (pinned first, then the most recent), each with the photo it came
/// from. A click pastes that entry into the open photo with the groups last chosen, as ⌘V does; the menu pins and
/// removes. "Paste edits…" still chooses the groups. Not shown while nothing is copied.
private struct CopiedEdits: View {
    let model: EditModel
    let tokens: Tokens

    private static let width: CGFloat = 72

    var body: some View {
        let app = model.app
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            PanelSubheader(title: "Copied edits", tokens: tokens)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: Scale.Space.xs) {
                    ForEach(Array(app.clipboard.enumerated()), id: \.offset) { index, entry in
                        tile(entry, at: index)
                    }
                }
            }
            .disabled(model.controlsOff || app.batchRunning)
            if let error = app.clipboardError { NoticeLine(.error, error, tokens) }
        }
    }

    private func tile(_ entry: ClipboardEntry, at index: Int) -> some View {
        let app = model.app
        let pinned = entry.pinned == true
        return Button {
            app.pasteEntry(entry)
        } label: {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                SourceThumb(
                    source: entry.source, tokens: tokens, width: Self.width, height: Self.width * 3 / 4,
                    load: { await app.clipboardThumbnail($0) }
                )
                .overlay(alignment: .topTrailing) {
                    if pinned {
                        Image(systemName: "pin.fill").font(.scale(.caption)).foregroundStyle(tokens(.onAccent))
                            .padding(Scale.Space.xs).background(tokens(.accent), in: .circle)
                            .padding(Scale.Space.xs).accessibilityHidden(true)
                    }
                }
                Text(verbatim: entry.label).font(.scale(.caption)).lineLimit(1).truncationMode(.tail)
                    .frame(width: Self.width, alignment: .leading)
            }
            .padding(Scale.Space.xs)
        }
        .kitButton(.tile, tokens)
        .tileRing(tokens, outset: 3)
        .help(Text(verbatim: "Paste into this photo: \(entry.label) · right-click to pin or remove"))
        .accessibilityLabel(Text(verbatim: "Paste \(entry.label)\(pinned ? ", pinned" : "")"))
        .contextMenu {
            Button("Paste into this photo") { app.pasteEntry(entry) }
            Button(pinned ? "Unpin" : "Pin") { app.toggleClipboardPin(at: index) }
            Divider()
            Button("Remove", role: .destructive) { app.removeClipboardEntry(at: index) }
        }
    }
}
