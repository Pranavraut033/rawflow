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

    private let columns = [GridItem(.adaptive(minimum: 140), spacing: 8)]
    private let chipColumns = [GridItem(.adaptive(minimum: 96), spacing: 4)]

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
            Text(verbatim: model.usage.map { "Used by \(Self.photos($0)). They will be shown without it." } ?? "Photos using it will be shown without it.")
        }
    }

    private static func photos(_ n: Int) -> String { "\(n) photo\(n == 1 ? "" : "s")" }

    private static func byLine(_ info: PresetsModel.Info) -> String {
        "by \(info.credit.authors.first?.name ?? "unknown") · \(info.credit.license ?? "no licence")"
    }

    // MARK: Header and controls

    private var header: some View {
        HStack(spacing: 8) {
            Text("Presets").font(.title3.weight(.semibold))
            Spacer()
            if !model.problems.isEmpty {
                Button { model.sheet = .problems } label: {
                    Text(verbatim: "⚠ Presets with problems (\(model.problems.count))…")
                }
                .foregroundStyle(tokens(.warning))
            }
            Button { model.sheet = .importing } label: { Label("Import…", systemImage: "square.and.arrow.down") }
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
    }

    private var controls: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(tokens(.muted)).accessibilityHidden(true)
                TextField("Find a preset", text: $model.query).textFieldStyle(.plain)
                    .focused($searching)
                    .onChange(of: searching) { _, on in model.searchFocus = on }
                    .onChange(of: model.searchFocus) { _, on in if on { searching = true } }
                    .onDisappear { model.searchFocus = false }
            }
            .padding(.horizontal, 8).padding(.vertical, 5)
            .frame(maxWidth: 260)
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(tokens(.line), lineWidth: 1))
            LazyVGrid(columns: chipColumns, alignment: .leading, spacing: 4) {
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
        .padding(12)
    }

    private func chip(_ label: String, _ shelf: PresetsModel.Shelf) -> some View {
        let on = !model.searching && model.shelf == shelf
        return Button { model.show(shelf) } label: { Text(verbatim: label).lineLimit(1) }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .tint(on ? tokens(.accent) : nil)
            .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// The photo the cards are drawn on: pick another one here.
    @ViewBuilder private var strip: some View {
        if app.items.isEmpty {
            Text("Add a folder in Library to see each preset on your own photo.").foregroundStyle(tokens(.muted))
        } else {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: "Cards are drawn on " + (model.photo?.name ?? "…"))
                    .font(.caption).foregroundStyle(tokens(.muted))
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: 4) {
                        ForEach(app.items.filter { $0.path != nil }, id: \.key) { item in tile(item) }
                    }
                    .padding(2)
                }
                .frame(height: 52)
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Photo for the cards")
            }
        }
    }

    private func tile(_ item: Item) -> some View {
        let on = model.photo?.key == item.key
        return Button { model.choose(item) } label: {
            Rectangle().fill(tokens(.photoSurround))
                .frame(width: 56, height: 42)
                .overlay {
                    if let image = app.thumbs[item.key] { Image(nsImage: image).resizable().scaledToFill() }
                }
                .clipShape(.rect(cornerRadius: 4))
                .overlay(RoundedRectangle(cornerRadius: 4).stroke(on ? tokens(.accent) : tokens(.line), lineWidth: on ? 2 : 1))
        }
        .buttonStyle(.plain)
        .help(item.name)
        .accessibilityLabel(Text(verbatim: item.name))
        .accessibilityAddTraits(on ? .isSelected : [])
        .task { await app.thumbnail(item) }
    }

    // MARK: Grid

    @ViewBuilder private var content: some View {
        if let failed = model.failed {
            VStack(alignment: .leading, spacing: 8) {
                Label { Text(verbatim: failed) } icon: { Image(systemName: "exclamationmark.triangle") }
                    .foregroundStyle(tokens(.danger))
                Button("Try again") { Task { await model.read() } }
            }
            .padding(12).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } else if model.list == nil {
            HStack { ProgressView().controlSize(.small); Text("Loading presets…") }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    Text(verbatim: model.listTitle).font(.caption.weight(.semibold)).foregroundStyle(tokens(.muted))
                    if model.rows.isEmpty { empty }
                    LazyVGrid(columns: columns, spacing: 8) {
                        ForEach(model.rows, id: \.id) { card($0) }
                    }
                }
                .padding(12)
            }
        }
    }

    @ViewBuilder private var empty: some View {
        if model.searching {
            Text("No preset found.").foregroundStyle(tokens(.muted))
        } else if model.shelf == .mine {
            Text("No presets of your own yet. Save one from the Edit view.")
        } else {
            Text("No presets here.").foregroundStyle(tokens(.muted))
        }
    }

    private func thumb(_ p: PresetEntry) -> some View {
        Rectangle().fill(tokens(.photoSurround))
            .aspectRatio(4 / 3, contentMode: .fit)
            .overlay {
                if let image = model.thumbs[p.id] { Image(decorative: image, scale: 1).resizable().scaledToFill() }
            }
            .clipShape(.rect(cornerRadius: 5))
    }

    private func card(_ p: PresetEntry) -> some View {
        let newer = p.state == .needsNewer
        let on = model.selectedId == p.id
        let fav = model.isFav(p)
        let by = model.info[p.id].map(Self.byLine) ?? PresetsModel.categoryName(p.category)
        return ZStack(alignment: .topTrailing) {
            Button { model.select(p.id) } label: {
                VStack(alignment: .leading, spacing: 2) {
                    thumb(p)
                    Text(verbatim: p.name).font(.system(size: 11, weight: .semibold)).lineLimit(1)
                        .foregroundStyle(newer ? tokens(.muted) : tokens(.text))
                    Text(verbatim: newer ? "⚠ Needs a newer rawflow" : by + (p.hasLut ? " · has a LUT" : ""))
                        .font(.system(size: 11)).foregroundStyle(tokens(.muted)).lineLimit(1)
                }
                .padding(3)
                .frame(maxWidth: .infinity, alignment: .leading)
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(on ? tokens(.accent) : tokens(.line), lineWidth: on ? 2 : 1))
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help(p.name)
            .accessibilityAddTraits(on ? .isSelected : [])
            Button { model.toggleFavourite(p) } label: {
                Image(systemName: fav ? "star.fill" : "star")
                    .foregroundStyle(fav ? tokens(.warning) : tokens(.muted))
                    .frame(width: 26, height: 26)
                    .background(tokens(.surface), in: .rect(cornerRadius: 6))
            }
            .buttonStyle(.plain)
            .padding(6)
            .help("Favourite")
            .accessibilityLabel(Text(verbatim: "Favourite \(p.name)"))
            .accessibilityAddTraits(fav ? .isSelected : [])
        }
    }

    // MARK: Detail

    private var detail: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                if let p = model.selected {
                    selectedDetail(p)
                } else {
                    Text("Pick a preset to see its details.").foregroundStyle(tokens(.muted))
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
        }
        .background(tokens(.surface))
    }

    @ViewBuilder private func selectedDetail(_ p: PresetEntry) -> some View {
        let info = model.info[p.id]
        Text(verbatim: p.name).font(.headline).fixedSize(horizontal: false, vertical: true)
        thumb(p).overlay(RoundedRectangle(cornerRadius: 5).stroke(tokens(.line), lineWidth: 1))
        Text(verbatim: (info.map { Self.byLine($0) + " · " } ?? "") + PresetsModel.categoryName(p.category))
            .font(.caption).foregroundStyle(tokens(.muted))
        Text(verbatim: "\(p.version) · \(p.builtin ? "Built in" : "Yours")").font(.caption).foregroundStyle(tokens(.muted))
        if p.state == .needsNewer {
            Text("⚠ Needs a newer rawflow").foregroundStyle(tokens(.warning))
        }
        if let info { CreditCardView(credit: info.credit, tokens: tokens, model: model) }
        let blocked = p.state != .ok || model.applyTitle != nil
        Button { model.apply(p) } label: { Text("Use on photo").frame(maxWidth: .infinity) }
            .buttonStyle(.borderedProminent)
            .disabled(blocked || model.applying)
            .help(model.applyTitle ?? "")
        if let why = model.applyTitle, p.state == .ok {
            Text(verbatim: why).font(.caption).foregroundStyle(tokens(.muted))
        }
        HStack(spacing: 6) {
            Button("Share…") { model.sheet = .share(p) }.disabled(p.state != .ok)
            Button { model.toggleFavourite(p) } label: { Text(verbatim: (model.isFav(p) ? "★" : "☆") + " Favourite") }
            Button(model.isHidden(p) ? "Unhide" : "Hide") { model.toggleHidden(p) }
        }
        .controlSize(.small)
        if !p.builtin {
            Button("Delete…", role: .destructive) { model.deleting = true }.controlSize(.small)
        }
        if let n = model.usage { Text(verbatim: "Used by \(Self.photos(n))").font(.caption) }
        if p.builtin {
            Text("Built-in presets cannot be changed or deleted. You can hide this one.")
                .font(.caption).foregroundStyle(tokens(.muted))
        }
    }

    private var problems: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Presets with problems").font(.headline)
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(model.problems, id: \.id) { p in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: p.name.isEmpty ? p.id : p.name).bold()
                            Text(verbatim: "⚠ " + PresetsModel.problemText(p))
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: 280)
            HStack {
                Spacer()
                Button("Close") { model.sheet = nil }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 440)
    }
}
