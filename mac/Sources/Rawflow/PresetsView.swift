// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets view (S10 §2.7.4, Tauri `views/Presets.tsx`): shelves over a grid of preset cards drawn on a photo,
// the photo to draw them on above the grid, and the detail of the picked preset on the right. The view holds layout
// and input only; `PresetsModel` reads the list again after every change. Text from data uses `Text(verbatim:)`.
import RawflowKit
import SwiftUI
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Item
import struct RawflowProtocol.PresetEntry
import enum RawflowProtocol.PresetState

struct PresetsView: View {
    @Bindable var app: AppModel
    @Bindable var model: PresetsModel
    let tokens: Tokens
    @FocusState private var searching: Bool
    @Environment(\.uiPolicy) private var policy

    private let columns = [GridItem(.adaptive(minimum: 140), spacing: Scale.Space.s)]
    private let chipColumns = [GridItem(.adaptive(minimum: 120), spacing: Scale.Space.xs)]
    private static let cardShape: CGFloat = 4 / 3

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().overlay(Rectangle().fill(tokens(.line)))
            HStack(spacing: 0) {
                VStack(spacing: 0) {
                    controls
                    Divider().overlay(Rectangle().fill(tokens(.line)))
                    content
                }
                Divider().overlay(Rectangle().fill(tokens(.line)))
                detail.frame(width: 280)
            }
        }
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .background(tokens(.bg))
        .task { await model.load() }
        .onDisappear { model.close() }
        .onChange(of: model.rows.map(\.id)) { model.drawCards() }
        .sheet(item: $model.sheet) { sheet in
            switch sheet {
            case .importing: ImportSheet(model: model, tokens: tokens)
            case .share(let p): ShareSheet(model: model, tokens: tokens, preset: p)
            case .problems: problems
            }
        }
        .alert(
            Text(verbatim: "Delete \"\(model.selected?.name ?? "")\"?"), isPresented: $model.deleting
        ) {
            Button("Cancel", role: .cancel) {}.keyboardShortcut(.defaultAction)
            Button("Delete", role: .destructive) { if let p = model.selected { model.delete(p) } }
        } message: {
            Text(verbatim: model.usage.map { "Used by \(AppModel.photos($0)). They will be shown without it." } ?? "Photos using it will be shown without it.")
        }
    }

    private static func byLine(_ info: PresetsModel.Info) -> String {
        "by \(info.credit.authors.first?.name ?? "unknown") · \(info.credit.license ?? "no licence")"
    }

    /// A click animates the change; a key does not.
    private func animated(_ change: () -> Void) {
        if startedByPointer { policy.withMotion(.standard, change) } else { change() }
    }

    // MARK: Header and controls

    private var header: some View {
        HStack(spacing: Scale.Space.s) {
            PageTitle("Presets", tokens)
            Spacer()
            if !model.problems.isEmpty {
                Button { model.sheet = .problems } label: {
                    Label {
                        Text(verbatim: "Presets with problems (\(model.problems.count))…")
                    } icon: {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(tokens(.warning))
                    }
                }
                .kitButton(.secondary, tokens)
                .help("See which presets could not be loaded")
                .transition(policy.fade)
            }
            Button { model.sheet = .importing } label: { Label("Import…", systemImage: "square.and.arrow.down") }
                .kitButton(.secondary, tokens)
                .help("Add a preset from a code, a file or a QR image")
        }
        .motion(.standard, value: model.problems.isEmpty)
        .padding(Scale.Space.l)
    }

    private var controls: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: "magnifyingglass").foregroundStyle(tokens(.muted)).accessibilityHidden(true)
                TextField("Find a preset", text: $model.query).textFieldStyle(.plain)
                    .focused($searching)
                    .onChange(of: searching) { _, on in model.searchFocus = on }
                    .onChange(of: model.searchFocus) { _, on in if on { searching = true } }
                    .onDisappear { model.searchFocus = false }
                Button("Clear search", systemImage: "xmark.circle.fill") { model.query = "" }
                    .kitButton(.icon(), tokens)
                    .help("Clear search")
                    .opacity(model.query.isEmpty ? 0 : 1)
                    .disabled(model.query.isEmpty)
                    .accessibilityHidden(model.query.isEmpty)
            }
            .padding(.leading, Scale.Space.s)
            .frame(maxWidth: 260)
            .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
            .overlay { FocusRingShape(on: searching, tokens: tokens) }
            LazyVGrid(columns: chipColumns, alignment: .leading, spacing: Scale.Space.xs) {
                chip("All", .all)
                chip("Yours (\(model.mine.count))", .mine)
                chip("Favourites", .favourites)
                ForEach(PresetsModel.categories, id: \.id) { chip($0.name, .category($0.id)) }
                chip("Hidden (\(model.hiddenRows.count))", .hidden)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Preset shelves")
            strip
        }
        .padding(.horizontal, Scale.Space.l).padding(.vertical, Scale.Space.m)
    }

    private func chip(_ label: String, _ shelf: PresetsModel.Shelf) -> some View {
        let on = !model.searching && model.shelf == shelf
        return Button { animated { model.show(shelf) } } label: {
            Text(verbatim: label).frame(maxWidth: .infinity)
        }
        .kitButton(.chip(on: on), tokens)
        .help(Text(verbatim: label))
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// The photo the cards are drawn on: pick another one here.
    @ViewBuilder private var strip: some View {
        if app.items.isEmpty {
            HStack(spacing: Scale.Space.s) {
                NoticeLine(.info, "Add a folder in Library to see each preset on your own photo.", tokens)
                Button("Go to Library") { app.go(.library) }.kitButton(.link, tokens).help("Open Library")
            }
        } else {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                SectionLabel(model.photo.map { "Cards are drawn on \($0.name)" } ?? "Pick a photo to draw the cards on", tokens)
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: Scale.Space.xs) {
                        ForEach(app.items.filter { $0.path != nil }, id: \.key) { item in
                            StripTile(app: app, item: item, on: model.photo?.key == item.key, tokens: tokens) {
                                model.choose(item)
                            }
                        }
                    }
                    .padding(Scale.Space.xs)
                }
                .frame(height: 52)
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Photo for the cards")
            }
        }
    }

    // MARK: Grid

    private var content: some View {
        shelf.loading(model.list == nil && model.failed == nil, label: "Reading the presets…") {
            LazyVGrid(columns: columns, spacing: Scale.Space.s) {
                ForEach(0..<12, id: \.self) { _ in SkeletonTile(tokens: tokens, aspect: Self.cardShape) }
            }
            .padding(Scale.Space.l)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    @ViewBuilder private var shelf: some View {
        if model.list == nil {
            if let failed = model.failed {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The presets could not be read", message: failed,
                    action: KitAction("Try again") { Task { await model.read() } })
            } else {
                Color.clear
            }
        } else {
            VStack(alignment: .leading, spacing: 0) {
                if let failed = model.failed {
                    HStack(spacing: Scale.Space.s) {
                        NoticeLine(.error, "This list may be out of date. \(failed)", tokens)
                        Button("Try again") { Task { await model.read() } }.kitButton(.link, tokens)
                            .help("Read the presets again")
                    }
                    .padding([.horizontal, .top], Scale.Space.l)
                }
                if model.rows.isEmpty { empty } else { grid }
            }
        }
    }

    private var grid: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                SectionLabel(model.listTitle, tokens)
                LazyVGrid(columns: columns, spacing: Scale.Space.s) {
                    ForEach(model.rows, id: \.id) {
                        // Typing in the search changes the cards at once.
                        card($0).transition(model.searching ? .identity : policy.fade)
                    }
                }
                // A preset added or deleted.
                .motion(.move, value: model.list?.count)
            }
            .padding(Scale.Space.l)
        }
    }

    @ViewBuilder private var empty: some View {
        let all = KitAction("Show all presets") { animated { model.show(.all) } }
        if model.searching {
            StateCard(
                tokens: tokens, icon: "magnifyingglass", title: "No preset found",
                message: "Nothing matches \"\(model.query)\".", action: KitAction("Clear search") { model.query = "" })
        } else {
            switch model.shelf {
            case .mine:
                StateCard(
                    tokens: tokens, icon: "camera.filters", title: "No presets of your own yet",
                    message: "Save one from the Edit view, or import one.",
                    action: KitAction("Import a preset…") { model.sheet = .importing })
            case .favourites:
                StateCard(
                    tokens: tokens, icon: "star", title: "No favourites yet",
                    message: "Click the star on a preset to keep it here.", action: all)
            case .hidden:
                StateCard(
                    tokens: tokens, icon: "eye.slash", title: "No hidden presets",
                    message: "Presets you hide are kept here.", action: all)
            case .all, .category:
                StateCard(
                    tokens: tokens, icon: "camera.filters", title: "No presets here",
                    message: "This shelf is empty.", action: model.shelf == .all ? nil : all)
            }
        }
    }

    /// The preset on the photo, or a plain symbol when there is no photo or the preset cannot be drawn.
    @ViewBuilder private func thumb(_ p: PresetEntry) -> some View {
        if model.drawable && p.state == .ok {
            FadeImage(
                image: model.thumbs[p.id], failed: model.thumbsFailed.contains(p.id), aspect: Self.cardShape,
                contentMode: .fill, tokens: tokens)
        } else {
            RoundedRectangle(cornerRadius: Scale.Radius.small).fill(tokens(.photoSurround))
                .aspectRatio(Self.cardShape, contentMode: .fit)
                .overlay { Image(systemName: "camera.filters").foregroundStyle(tokens(.muted)).accessibilityHidden(true) }
        }
    }

    private func card(_ p: PresetEntry) -> some View {
        let newer = p.state == .needsNewer
        let on = model.selectedId == p.id
        let fav = model.isFav(p)
        let by = model.info[p.id].map(Self.byLine) ?? PresetsModel.categoryName(p.category)
        return ZStack(alignment: .topTrailing) {
            Button { model.select(p.id) } label: {
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    thumb(p)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(verbatim: p.name).fontWeight(.semibold).foregroundStyle(tokens(newer ? .muted : .text))
                        HStack(spacing: Scale.Space.xs) {
                            if newer { Image(systemName: "exclamationmark.triangle").foregroundStyle(tokens(.warning)) }
                            Text(verbatim: newer ? "Needs a newer rawflow" : by + (p.hasLut ? " · has a LUT" : ""))
                        }
                        .foregroundStyle(tokens(.muted))
                    }
                    .font(.scale(.caption)).lineLimit(1)
                }
                .padding(Scale.Space.xs)
                .frame(maxWidth: .infinity, alignment: .leading)
                .modifier(Picked(on: on, cornerRadius: Scale.Radius.medium, tokens: tokens))
                .contentShape(.rect)
            }
            .kitButton(.tile, tokens)
            .modifier(TileRing(cornerRadius: Scale.Radius.medium, tokens: tokens))
            .help(Text(verbatim: p.name))
            .accessibilityAddTraits(on ? .isSelected : [])
            Button { animated { model.toggleFavourite(p) } } label: { star(fav) }
                .kitButton(.icon(), tokens)
                .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
                .padding(Scale.Space.s)
                .help(fav ? "Remove from favourites" : "Add to favourites")
                .accessibilityLabel(Text(verbatim: "Favourite \(p.name)"))
                .accessibilityAddTraits(fav ? .isSelected : [])
        }
    }

    /// Fills when it is on; the swap animates with the click that made it.
    private func star(_ on: Bool) -> some View {
        Image(systemName: on ? "star.fill" : "star").foregroundStyle(tokens(on ? .warning : .muted))
            .contentTransition(.symbolEffect(.replace))
    }

    // MARK: Detail

    private var detail: some View {
        ZStack {
            if let p = model.selected {
                ScrollView {
                    VStack(alignment: .leading, spacing: Scale.Space.s) { selectedDetail(p) }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(Scale.Space.m)
                }
            } else {
                StateCard(
                    tokens: tokens, icon: "camera.filters", title: "No preset picked",
                    message: "Pick a preset to see its details.")
            }
        }
        .frame(maxHeight: .infinity)
        .background(tokens(.surface))
    }

    /// The buttons come before what arrives later (its use and credit), so they stay where they are.
    @ViewBuilder private func selectedDetail(_ p: PresetEntry) -> some View {
        let info = model.info[p.id]
        let fav = model.isFav(p)
        Text(verbatim: p.name).font(.scale(.heading)).fixedSize(horizontal: false, vertical: true)
        thumb(p).overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
        caption("\(PresetsModel.categoryName(p.category)) · \(p.version) · \(p.builtin ? "Built in" : "Yours")")
        if p.state == .needsNewer { NoticeLine(.warning, "Needs a newer rawflow", tokens) }
        Button { model.apply(p) } label: { Text("Use on photo").frame(maxWidth: .infinity) }
            .kitButton(.primary, tokens, busy: model.applying)
            .disabled(p.state != .ok || model.applyTitle != nil)
            .help(Text(verbatim: model.applyTitle ?? "Apply this preset to \(model.photo?.name ?? "the photo")"))
        // Always one line high: why the button is off, else where the preset is used.
        caption((p.state == .ok ? model.applyTitle : nil) ?? model.usage.map { "Used by \(AppModel.photos($0))" } ?? " ")
        HStack(spacing: Scale.Space.xs) {
            Button("Share…") { model.sheet = .share(p) }.kitButton(.secondary, tokens).disabled(p.state != .ok)
                .help("Share as a code, a QR image or a file")
            Button(model.isHidden(p) ? "Unhide" : "Hide") { animated { model.toggleHidden(p) } }
                .kitButton(.secondary, tokens)
                .help(model.isHidden(p) ? "Show this preset on its shelves again" : "Move this preset to the Hidden shelf")
            if !p.builtin {
                Button("Delete…") { model.deleting = true }.kitButton(.secondary, tokens).help("Delete this preset")
            }
            Spacer(minLength: 0)
            Button { animated { model.toggleFavourite(p) } } label: { star(fav) }
                .kitButton(.icon(), tokens)
                .help(fav ? "Remove from favourites" : "Add to favourites")
                .accessibilityLabel("Favourite")
                .accessibilityAddTraits(fav ? .isSelected : [])
        }
        if p.builtin { caption("Built-in presets cannot be changed or deleted. You can hide this one.") }
        ZStack {
            if let info { CreditCardView(credit: info.credit, tokens: tokens, model: model) }
        }
        .loading(info == nil && model.readingInfo, label: "Reading the credit…") { SkeletonCard(tokens: tokens, lines: 3) }
        .id(p.id)
    }

    private func caption(_ text: String) -> some View {
        Text(verbatim: text).font(.scale(.caption)).foregroundStyle(tokens(.muted))
            .fixedSize(horizontal: false, vertical: true)
    }

    private var problems: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Presets with problems", tokens)
            ScrollView {
                VStack(alignment: .leading, spacing: Scale.Space.m) {
                    ForEach(model.problems, id: \.id) { p in
                        VStack(alignment: .leading, spacing: Scale.Space.xs) {
                            Text(verbatim: p.name.isEmpty ? p.id : p.name).fontWeight(.semibold)
                            NoticeLine(.warning, PresetsModel.problemText(p), tokens)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: 280)
            HStack {
                Spacer()
                Button("Close") { model.sheet = nil }.kitButton(.secondary, tokens).keyboardShortcut(.defaultAction)
            }
        }
        .sheetPage(tokens)
    }
}

/// The accent outline and tick of the picked card or photo.
private struct Picked: ViewModifier {
    let on: Bool
    let cornerRadius: CGFloat
    let tokens: Tokens

    func body(content: Content) -> some View {
        content
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius)
                    .strokeBorder(tokens(on ? .accent : .line), lineWidth: on ? 2 : 1)
            }
            .overlay(alignment: .topLeading) {
                if on {
                    Image(systemName: "checkmark.circle.fill")
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(tokens(.onAccent), tokens(.accent))
                        .padding(Scale.Space.xs)
                        .accessibilityHidden(true)
                }
            }
    }
}

/// The focus ring of a card or photo, which `.tile` leaves to its grid: here each one takes the focus itself. Drawn
/// outside, so the picked outline stays visible.
private struct TileRing: ViewModifier {
    let cornerRadius: CGFloat
    let tokens: Tokens
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        content.focused($focused)
            .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: cornerRadius, outset: 2) }
    }
}

/// One photo of the strip. It reads its own thumbnail, again when the app drops it after an edit.
private struct StripTile: View {
    let app: AppModel
    let item: Item
    let on: Bool
    let tokens: Tokens
    let choose: () -> Void
    @State private var failed = false

    var body: some View {
        let image = app.thumbs[item.key]
        Button(action: choose) {
            FadeImage(image: image, failed: failed, aspect: 4 / 3, contentMode: .fill, tokens: tokens)
                .frame(width: 56, height: 42)
                .modifier(Picked(on: on, cornerRadius: Scale.Radius.small, tokens: tokens))
        }
        .kitButton(.tile, tokens)
        .modifier(TileRing(cornerRadius: Scale.Radius.small, tokens: tokens))
        .help(Text(verbatim: item.name))
        .accessibilityLabel(Text(verbatim: item.name))
        .accessibilityAddTraits(on ? .isSelected : [])
        .task(id: image == nil) {
            guard image == nil else { return }
            failed = false
            await app.thumbnail(item)
            failed = !Task.isCancelled && app.thumbs[item.key] == nil
        }
    }
}
