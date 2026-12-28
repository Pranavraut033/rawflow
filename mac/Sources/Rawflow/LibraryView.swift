// SPDX-License-Identifier: GPL-3.0-or-later
// The Library view (S10 §2.7.2), the layout of the Tauri `views/Library.tsx`: folders, trips and smart lists on
// the left, the filter bar and the photo grid in the middle, the selection's actions and the info card on the
// right. Text from data uses `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.BatchReport
import struct RawflowProtocol.Folder
import struct RawflowProtocol.GridOptions
import struct RawflowProtocol.IPCError
import struct RawflowProtocol.Item
import struct RawflowProtocol.MergePlan
import struct RawflowProtocol.Meta
import struct RawflowProtocol.Trip
import struct RawflowProtocol.TripStatusReq
import enum RawflowProtocol.Flag
import enum RawflowProtocol.JobKind
import enum RawflowProtocol.Smart
import enum RawflowProtocol.Sort
import SwiftUI

/// The side columns' widths, shared with the skeleton.
private enum Column {
    static let sidebar: CGFloat = 220
    static let panel: CGFloat = 260
}

struct LibraryView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var dropping = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        Group {
            if app.items.isEmpty && !app.reading && app.itemsError != nil {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The library could not be read", message: app.itemsError ?? "",
                    action: KitAction("Try again", run: retry))
            } else if app.items.isEmpty && !app.reading && app.folders.isEmpty && !app.options.narrowed {
                WelcomeView(app: app, tokens: tokens)
            } else {
                HStack(spacing: 0) {
                    SidebarView(app: app, tokens: tokens).frame(width: Column.sidebar).background(tokens(.surface))
                    Divider().overlay(Rectangle().fill(tokens(.line)))
                    VStack(spacing: 0) {
                        if let folder = app.folder {
                            TripBar(app: app, trip: TripStatusReq(folder: folder, trip: nil), tokens: tokens)
                                .background(tokens(.surface))
                            Divider().overlay(Rectangle().fill(tokens(.line)))
                        }
                        FilterBar(app: app, tokens: tokens)
                        Divider().overlay(Rectangle().fill(tokens(.line)))
                        ZStack {
                            if app.items.isEmpty { empty } else { PhotoGrid(app: app, tokens: tokens) }
                        }
                        // Only an empty grid waits; with photos on screen the old ones stay until the new arrive.
                        .loading(waiting, label: "Looking for photos…") {
                            SkeletonGrid(tokens: tokens, size: app.thumbSize.points)
                        }
                        .overlay(alignment: .top) { readError }
                    }
                    .frame(minWidth: 0)
                    .background(tokens(.bg))
                    Divider().overlay(Rectangle().fill(tokens(.line)))
                    SelectionPanel(app: app, tokens: tokens).frame(width: Column.panel).background(tokens(.surface))
                }
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let folder = urls.first(where: \.hasDirectoryPath) else { return false }
            app.addFolder(folder)
            return true
        } isTargeted: {
            dropping = $0
        }
        .overlay {
            Rectangle().strokeBorder(tokens(.accent), lineWidth: 2).opacity(dropping ? 1 : 0)
                .motion(.fast, value: dropping).allowsHitTesting(false)
        }
        .alert(
            "Cannot use this folder", isPresented: Binding(get: { app.folderError != nil }, set: { _ in app.folderError = nil })
        ) {
            Button("OK") {}
        } message: {
            Text(verbatim: app.folderError ?? "")
        }
    }

    /// With a filter on, an empty answer is an answer, though photos are still being read: "Show all" must stay in reach.
    private var waiting: Bool {
        app.items.isEmpty && (app.itemsLoading || (app.reading && !app.options.narrowed))
    }

    private func retry() { Task { await app.loadItems() } }

    @ViewBuilder private var empty: some View {
        if app.options.narrowed {
            StateCard(
                tokens: tokens, icon: "line.3.horizontal.decrease.circle", title: "No photo matches",
                message: "The filters hide every photo in this folder.",
                action: KitAction("Show all") { app.setOptions(app.options.cleared) })
        } else {
            StateCard(
                tokens: tokens, icon: "photo.on.rectangle.angled", title: "No photos here",
                message: "This folder has no photos rawflow can read.",
                action: KitAction("Add folder…") { app.addFolder() })
        }
    }

    /// A failed read while photos are on screen: it lies over the grid, so nothing shifts.
    private var readError: some View {
        ZStack {
            if let error = app.itemsError, !app.items.isEmpty {
                HStack(spacing: Scale.Space.m) {
                    NoticeLine(.error, error, tokens).lineLimit(2)
                    Spacer()
                    Button("Try again", action: retry).kitButton(.secondary, tokens)
                }
                .padding(.horizontal, Scale.Space.m)
                .padding(.vertical, Scale.Space.xs)
                .background(tokens(.surface))
                .overlay(alignment: .bottom) { Rectangle().fill(tokens(.line)).frame(height: 1) }
                .transition(policy.slide(from: .top))
            }
        }
        .motion(.standard, value: app.itemsError)
        .clipped()
    }
}

/// The library's shape while rawflow starts.
struct LibrarySkeleton: View {
    let tokens: Tokens

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: Scale.Space.xs) { ForEach(0..<6, id: \.self) { _ in SkeletonRow(tokens: tokens) } }
                .padding(Scale.Space.m)
                .frame(maxHeight: .infinity, alignment: .top)
                .frame(width: Column.sidebar)
                .background(tokens(.surface))
            SkeletonGrid(tokens: tokens, size: ThumbSize().points).padding(.top, FilterBar.height)
            VStack(spacing: Scale.Space.l) { ForEach(0..<3, id: \.self) { _ in SkeletonCard(tokens: tokens) } }
                .padding(Scale.Space.m)
                .frame(maxHeight: .infinity, alignment: .top)
                .frame(width: Column.panel)
                .background(tokens(.surface))
        }
    }
}

/// The grid's measures, for the photos and their skeleton.
private func stripGrid(_ width: CGFloat, size: CGFloat) -> StripGrid {
    StripGrid(width: width, photo: size, film: Film.frame(.zero), gap: Film.rowGap, inset: Scale.Space.s)
}

/// Frames that touch in a row, and rows a little apart.
private struct StripRows<Content: View>: View {
    let grid: StripGrid
    @ViewBuilder let content: Content

    var body: some View {
        LazyVGrid(
            columns: Array(repeating: GridItem(.fixed(grid.cell.width), spacing: 0), count: grid.columns),
            alignment: .leading, spacing: grid.gap
        ) { content }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(grid.inset)
    }
}

private struct SkeletonGrid: View {
    let tokens: Tokens
    let size: CGFloat

    var body: some View {
        GeometryReader { geo in
            let grid = stripGrid(geo.size.width, size: size)
            let rows = Int(geo.size.height / (grid.cell.height + grid.gap)) + 1
            StripRows(grid: grid) {
                ForEach(0..<grid.columns * rows, id: \.self) { _ in
                    FilmFrame(tokens: tokens) {
                        Rectangle().fill(tokens(.photoSurround)).aspectRatio(3 / 2, contentMode: .fit)
                            .overlay { Skeleton(tokens: tokens, cornerRadius: .zero) }
                    }
                }
            }
        }
        .clipped()
    }
}

/// First run, no folder yet: bring in a shoot from a card or a folder, and the learning-mode switch.
struct WelcomeView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var error: String?

    var body: some View {
        VStack(spacing: Scale.Space.l) {
            PageTitle("Bring in a shoot", tokens)
            HStack(spacing: Scale.Space.m) {
                WelcomeCard(
                    tokens: tokens, symbol: "sdcard", title: "From an SD card",
                    line: "Import, cull, edit, export, back\u{00A0}up, free card"
                ) { app.go(.card) }
                WelcomeCard(
                    tokens: tokens, symbol: "folder.badge.plus", title: "From a folder",
                    line: "Photos already on this Mac", busy: app.addingFolder
                ) { app.addFolder() }
                .keyboardShortcut(.defaultAction)
            }
            Toggle(
                "Explain things as I go (learning mode)",
                isOn: Binding(
                    get: { app.learningMode },
                    set: { on in Task { error = await app.setLearningMode(on) } })
            )
            .toggleStyle(.switch)
            .font(.scale(.body))
            // Always there, so the card keeps its height when a save fails.
            NoticeLine(.error, error ?? " ", tokens).lineLimit(1).opacity(error == nil ? 0 : 1)
                .accessibilityHidden(error == nil)
                .motion(.standard, value: error)
        }
        .padding(Scale.Space.xl)
        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.large))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.large).strokeBorder(tokens(.line)) }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(tokens(.photoSurround))
    }
}

/// A way to start, as a card.
private struct WelcomeCard: View {
    let tokens: Tokens
    let symbol: String
    let title: String
    let line: String
    var busy = false
    let action: () -> Void
    @State private var stage = LoadPhase.Stage.hidden

    var body: some View {
        Button(action: action) {
            VStack(spacing: Scale.Space.s) {
                Image(systemName: symbol).font(.title).foregroundStyle(tokens(.accent)).accessibilityHidden(true)
                    .opacity(stage == .hidden ? 1 : 0)
                    .overlay { if stage != .hidden { ProgressView().controlSize(.small) } }
                Text(verbatim: title).font(.scale(.heading))
                Text(verbatim: line).font(.scale(.label)).foregroundStyle(tokens(.muted))
                    .multilineTextAlignment(.center)
            }
            .padding(Scale.Space.m)
            .frame(width: 200, height: 128)
            .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
            .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        }
        // Not the kit's `busy`: that hides the whole label, here the card.
        .kitButton(.tile, tokens)
        .tileRing(tokens)
        .disabled(busy)
        .loadStage(busy, $stage)
    }
}

// MARK: Sidebar (Tauri `library/Sidebar.tsx`)

struct SidebarView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var removing: Folder?
    @State private var removeError: String?
    @State private var renaming: Trip?
    @State private var merging: Trip?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    SectionLabel("Folders", tokens)
                    Spacer()
                    Button("Add folder…", systemImage: "folder.badge.plus") { app.addFolder() }
                        .kitButton(.icon(), tokens, busy: app.addingFolder).help("Add folder… (⌘O)")
                }
                .padding(.leading, Scale.Space.s)
                row("square.grid.2x2", "All folders", on: app.folder == nil) { app.choose(folder: nil) }
                ForEach(app.folders, id: \.id) { folder in
                    let trip = app.trips.first { $0.folder == folder.id }
                    FolderRow(
                        app: app, tokens: tokens, folder: folder, trip: trip, rename: { renaming = trip },
                        merge: { merging = trip }, remove: { removing = folder })
                }
                SectionLabel("Smart lists", tokens)
                    .padding(.top, Scale.Space.l).padding(.bottom, Scale.Space.xs).padding(.leading, Scale.Space.s)
                smart(.unedited, "circle.dashed", "Not yet edited")
                smart(.unexported, "square.and.arrow.up", "Edited, not exported")
                // ponytail: "Suggested rejects" comes with Card's Cull, whose results it lists.
            }
            .padding(Scale.Space.s)
        }
        // The chips follow the step bar: read again after whatever may have moved a trip on.
        .task(id: app.flow.turn) { if app.tripsTurn != app.flow.turn { await app.loadTrips() } }
        .alert(
            "Remove this folder from the library?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), presenting: removing
        ) { folder in
            Button("Cancel", role: .cancel) {}
            Button("Remove", role: .destructive) { Task { removeError = await app.removeFolder(folder.id) } }
        } message: { folder in
            Text(verbatim: "\(folder.path)\n\nThe photos stay in the folder and their edits are kept; adding the folder again brings them back.")
        }
        .alert(
            "Could not remove the folder",
            isPresented: Binding(get: { removeError != nil }, set: { if !$0 { removeError = nil } })
        ) {
            Button("OK") {}
        } message: {
            Text(verbatim: removeError ?? "")
        }
        .sheet(item: $renaming) { trip in RenameTripSheet(app: app, tokens: tokens, trip: trip) }
        .sheet(item: $merging) { trip in MergeTripSheet(app: app, tokens: tokens, trip: trip) }
    }

    private func row(_ symbol: String, _ label: String, on: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: Scale.Space.s) {
                Image(systemName: symbol).frame(width: Scale.Space.l).accessibilityHidden(true)
                Text(verbatim: label).lineLimit(1)
            }
            .font(.scale(.label))
        }
        .kitButton(.row(on: on), tokens)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func smart(_ list: Smart, _ symbol: String, _ label: String) -> some View {
        row(symbol, label, on: app.options.smart == list) {
            app.setOptions(app.options.with(smart: .some(app.options.smart == list ? nil : list)))
        }
    }
}

/// A folder: its trip's name (or its own), the number of photos, under them where the trip stands, and its actions over that number while the pointer is on
/// the row or one of them has the focus.
private struct FolderRow: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    let folder: Folder
    let trip: Trip?
    let rename: () -> Void
    let merge: () -> Void
    let remove: () -> Void
    @State private var hovered = false
    @FocusState private var actionFocused: Bool
    @State private var stage = LoadPhase.Stage.hidden

    private var name: String { trip?.name ?? URL(fileURLWithPath: folder.path).lastPathComponent }
    private var chips: [TripChip] { trip?.status.map { app.seen($0).chips(backingUp: app.backingUpShown) } ?? [] }
    private var scanning: Bool { app.scanning.contains(folder.id) }

    var body: some View {
        let on = app.folder == folder.id
        let showActions = hovered || actionFocused
        Button {
            app.choose(folder: folder.id)
        } label: {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: Scale.Space.s) {
                    Image(systemName: folder.offline ? "externaldrive.badge.xmark" : "folder").frame(width: Scale.Space.l)
                        .accessibilityHidden(true)
                    Text(verbatim: name).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 0)
                    ZStack(alignment: .trailing) {
                        if stage == .hidden {
                            Text(verbatim: "\(folder.photos)").monospacedDigit()
                        } else {
                            ProgressView().controlSize(.mini)
                        }
                    }
                    .opacity(showActions ? 0 : 1)
                }
                .font(.scale(.label))
                .frame(minHeight: UIPolicy.minimumTarget)
                // Always a line for a trip, so its row keeps its height.
                if trip != nil {
                    TripChips(chips: chips, on: on, tokens: tokens)
                        .frame(height: Scale.Space.l, alignment: .leading)
                        .padding(.bottom, Scale.Space.xs)
                }
            }
        }
        .kitButton(.row(on: on), tokens)
        .help(Text(verbatim: folder.offline ? "\(folder.path) (offline)" : folder.path))
        .accessibilityLabel(
            Text(verbatim: ([name, AppModel.photos(folder.photos)] + chips.map(\.label) + (folder.offline ? ["offline"] : []) + (scanning ? ["scanning"] : [])).joined(separator: ", ")))
        .accessibilityAddTraits(on ? .isSelected : [])
        // VoiceOver may skip the buttons below while they are transparent.
        .accessibilityActions { actions }
        .overlay(alignment: .topTrailing) {
            HStack(spacing: 0) {
                if let trip {
                    Menu {
                        tripActions
                    } label: {
                        Label("Trip actions for \(trip.name)", systemImage: "ellipsis")
                    }
                    .menuStyle(.button).menuIndicator(.hidden).kitButton(.icon(), tokens).fixedSize()
                    .help("Rename or merge")
                }
                Button("Scan", systemImage: "arrow.clockwise") { app.scan(folder.id) }
                    .kitButton(.icon(), tokens, busy: scanning).help("Scan for new photos")
                Button("Remove", systemImage: "xmark", action: remove)
                    .kitButton(.icon(), tokens).help("Remove from the library")
            }
            .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
            .focused($actionFocused)
            .opacity(showActions ? 1 : 0)
            .allowsHitTesting(showActions)
        }
        .motion(.fast, value: hovered)
        .onHover { hovered = $0 }
        .loadStage(scanning, $stage)
        .contextMenu { actions }
    }

    @ViewBuilder private var actions: some View {
        tripActions
        Button("Scan for new photos") { app.scan(folder.id) }.disabled(scanning)
        Button("Remove from the library…", action: remove)
    }

    @ViewBuilder private var tripActions: some View {
        if trip != nil {
            Button("Rename…", action: rename)
            Button("Merge into…", action: merge)
        }
    }
}

extension Trip: Identifiable {
    public var id: String { name }
}

/// Rename a trip: Enter saves, Esc cancels; an error keeps the field open (Tauri `RenameTrip`).
struct RenameTripSheet: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    let trip: Trip
    @State private var name = ""
    @State private var error: String?
    @State private var busy = false
    @State private var failedTries = 0
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Rename \(trip.name)", tokens)
            KitField(placeholder: "Name", text: $name, tokens: tokens).onSubmit(save)
                .shake(trigger: failedTries)
            ErrorSlot(text: error, lines: 2, tokens: tokens)
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
                Button("Rename", action: save).kitButton(.primary, tokens, busy: busy)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .sheetPage(tokens)
        .onAppear { name = trip.name }
    }

    private func save() {
        let to = name.trimmingCharacters(in: .whitespaces)
        guard !busy else { return }  // Enter in the field passes by the disabled button
        guard to != trip.name else { return dismiss() }
        guard !to.isEmpty else { return fail("Type a name.") }
        busy = true
        Task {
            let problem = await app.renameTrip(trip.name, to: to)
            busy = false
            if let problem { fail(problem) } else { dismiss() }
        }
    }

    private func fail(_ reason: String) {
        error = reason
        failedTries += 1
    }
}

/// Merge a trip into another: the core's plan first, then Merge (Tauri `MergeTrip`).
struct MergeTripSheet: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    let trip: Trip
    @State private var into = ""
    @State private var plan: Result<MergePlan, IPCError>?
    @State private var busy = false
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    private var others: [Trip] { app.trips.filter { $0.name != trip.name } }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Merge \(trip.name)", tokens)
            if others.isEmpty {
                NoticeLine(.info, "There is no other trip to merge into.", tokens)
            } else {
                Picker("Into", selection: $into) {
                    ForEach(others) { t in Text(verbatim: t.name).tag(t.name) }
                }
                .disabled(busy)
                // Its height is held, so the answer does not move the buttons.
                planText.frame(maxWidth: .infinity, minHeight: 56, alignment: .topLeading)
                    .loading(plan == nil, label: "Comparing the files…") { SkeletonText(tokens: tokens, lines: 3) }
                Text("Edits, ratings and flags go with them. Nothing is overwritten.")
                    .font(.scale(.label)).foregroundStyle(tokens(.muted))
                ErrorSlot(text: error, lines: 2, tokens: tokens)
            }
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
                    .disabled(busy)
                Button("Merge") {
                    busy = true
                    Task {
                        error = await app.merge(trip.name, into: into)
                        busy = false
                        if error == nil { dismiss() }
                    }
                }
                .kitButton(.primary, tokens, busy: busy)
                .keyboardShortcut(.defaultAction)
                .disabled((try? plan?.get()) == nil)
            }
        }
        .sheetPage(tokens)
        .onAppear { into = others.first?.name ?? "" }
        .task(id: into) {
            plan = nil
            guard !into.isEmpty else { return }
            let answer = await app.mergePlan(trip.name, into: into)
            if !Task.isCancelled { plan = answer }
        }
    }

    @ViewBuilder private var planText: some View {
        switch plan {
        case nil: Color.clear
        case .success(let p):
            Text(verbatim:
                    "\(AppModel.photos(p.photos)) (\(p.files.count) files, \(ByteCountFormatter.string(fromByteCount: Int64(p.bytes), countStyle: .file))) move from \(p.from) into \(p.into)."
                    + (p.resume ? " An earlier merge stopped part-way; this finishes it." : ""))
                .font(.scale(.body))
        case .failure(let e): NoticeLine(.error, collision(e) ?? e.message, tokens)
        }
    }

    /// `E_TRIP_COLLISION` names the files both trips have.
    private func collision(_ e: IPCError) -> String? {
        guard e.code == .eTripCollision, case .object(let d)? = e.detail, case .array(let names)? = d["names"] else {
            return nil
        }
        let list = names.compactMap { if case .string(let s) = $0 { s } else { nil } }
        return "Both trips have files named \(list.joined(separator: ", ")). Rename or move them first; nothing was changed."
    }
}

// MARK: Filter bar (Tauri `library/FilterBar.tsx`)

struct FilterBar: View {
    static let height: CGFloat = 40
    @Bindable var app: AppModel
    let tokens: Tokens

    var body: some View {
        let o = app.options
        HStack(spacing: Scale.Space.xs) {
            chip("Kept", o.kept) { o.with(kept: $0) }
            chip("Rejected", o.rejected) { o.with(rejected: $0) }
            chip("Edited", o.edited) { o.with(edited: $0) }.disabled(o.smart != nil)
            chip("Exported", o.exported) { o.with(exported: $0) }.disabled(o.smart == .unexported)
            Menu {
                Picker("Minimum rating", selection: Binding(get: { o.minRating }, set: { app.setOptions(o.with(minRating: $0)) })) {
                    Text("Any rating").tag(0)
                    ForEach(1...5, id: \.self) { n in Text(verbatim: n == 5 ? "5 stars" : "\(n) stars or more").tag(n) }
                }
                .pickerStyle(.inline).labelsHidden()
            } label: {
                HStack(spacing: Scale.Space.xs) {
                    Image(systemName: o.minRating > 0 ? "star.fill" : "star")
                    Text(verbatim: o.minRating > 0 ? "\(o.minRating)+" : "Any")
                }
            }
            .menuStyle(.button).menuIndicator(.hidden).kitButton(.chip(on: o.minRating > 0), tokens).fixedSize()
            .help("Show photos with at least this rating")
            .accessibilityLabel(Text(verbatim: o.minRating > 0 ? "Minimum rating \(o.minRating)" : "Any rating"))
            Spacer(minLength: Scale.Space.xs)
            Menu {
                Picker("Sort by", selection: Binding(get: { o.sort }, set: { app.setOptions(o.with(sort: $0)) })) {
                    Text("Capture time").tag(Sort.captureTime)
                    Text("Name").tag(Sort.name)
                    Text("Rating").tag(Sort.rating)
                }
                .pickerStyle(.inline).labelsHidden()
            } label: {
                Text(verbatim: Self.sorts[o.sort] ?? "")
            }
            .menuStyle(.button).menuIndicator(.hidden).kitButton(.chip(on: false), tokens).fixedSize()
            .help("Sort by")
            .accessibilityLabel(Text(verbatim: "Sort by \(Self.sorts[o.sort] ?? "")"))
            Button(o.descending ? "Descending" : "Ascending", systemImage: o.descending ? "arrow.down" : "arrow.up") {
                app.setOptions(o.with(descending: !o.descending))
            }
            .kitButton(.icon(), tokens)
            .help(o.descending ? "Descending. Click for ascending." : "Ascending. Click for descending.")
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: "photo").font(.scale(.caption)).accessibilityHidden(true)
                Slider(
                    value: Binding(get: { app.thumbSize.points }, set: { app.thumbSize.set($0, glides: true) }),
                    in: ThumbSize.range, step: ThumbSize.step
                ) { Text("Size") }
                .labelsHidden().controlSize(.small)
                .frame(minWidth: 50, maxWidth: 100).accessibilityLabel("Thumbnail size")
                Image(systemName: "photo").font(.scale(.heading)).accessibilityHidden(true)
            }
            .foregroundStyle(tokens(.muted))
            .help("Thumbnail size (⌘+ and ⌘−, or pinch the photos)")
        }
        .padding(.horizontal, Scale.Space.s)
        .frame(height: Self.height)
    }

    private static let sorts: [Sort: String] = [.captureTime: "Capture time", .name: "Name", .rating: "Rating"]

    private func chip(_ label: String, _ on: Bool, _ next: @escaping (Bool) -> GridOptions) -> some View {
        Button(label) { app.setOptions(next(!on)) }.kitButton(.chip(on: on), tokens).fixedSize()
            .accessibilityAddTraits(on ? .isSelected : [])
    }
}

// MARK: The grid (Tauri `library/Grid.tsx`)

struct PhotoGrid: View {
    /// Where the grid stands. Not observed: it changes with every step of a scroll, and nothing is drawn from it.
    private final class Place {
        var scrolled: CGFloat = 0
        /// The pinch under way: where it began, the size then, and the photo under the fingers.
        var pinch: (start: CGPoint, size: CGFloat, hold: StripGrid.Hold?)?
    }

    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var place = Place()
    @FocusState private var focused: Bool

    var body: some View {
        let size = app.thumbSize.points
        GeometryReader { geo in
            let grid = stripGrid(geo.size.width, size: size)
            // The first screen's tiles come in one after another, once.
            let first = app.gridSeen ? [:] : Dictionary(
                app.items.prefix(100).enumerated().map { ($1.itemId, $0) }, uniquingKeysWith: { a, _ in a })
            ScrollViewReader { scroller in
                ScrollView {
                    StripRows(grid: grid) {
                        ForEach(Array(app.items.enumerated()), id: \.element.id) { i, item in
                            PhotoTile(app: app, tokens: tokens, item: item, number: i + 1, focused: focused) { click(item) }
                                .staggerIn(first[item.itemId] ?? 0, active: !app.gridSeen)
                                .id(item.itemId)
                        }
                    }
                    // Tiles glide for the size slider and for a clicked filter, folder or sort. Not for keys, a pinch, new
                    // photos being read or a resized window.
                    .slides(app.thumbSize.glides, value: size)
                    .motion(.move, value: app.gridMoves)
                }
                .focusable()
                .focused($focused)
                .focusEffectDisabled()  // ponytail: no region ring until the accessibility pass
                .onKeyPress { key($0, cols: grid.columns) }
                .onScrollGeometryChange(for: CGFloat.self) { $0.visibleRect.minY } action: { place.scrolled = $1 }
                .simultaneousGesture(
                    MagnifyGesture()
                        .onChanged { pinch in
                            if place.pinch?.start != pinch.startLocation {
                                place.pinch = (
                                    pinch.startLocation, size,
                                    grid.hold(at: pinch.startLocation, scrolled: place.scrolled, count: app.items.count)
                                )
                            }
                            if let from = place.pinch?.size { app.thumbSize.set(from * pinch.magnification, glides: false) }
                        }
                        .onEnded { _ in place.pinch = nil }
                )
                // The photo under the fingers stays there; for a key, the one in the middle.
                .onChange(of: size) { old, _ in
                    let before = stripGrid(geo.size.width, size: old)
                    guard !app.thumbSize.glides, before.columns != grid.columns,
                        let hold = place.pinch?.hold
                            ?? before.hold(
                                at: CGPoint(x: geo.size.width / 2, y: geo.size.height / 2), scrolled: place.scrolled,
                                count: app.items.count),
                        app.items.indices.contains(hold.index)
                    else { return }
                    scroller.scrollTo(
                        app.items[hold.index].itemId, anchor: UnitPoint(x: 0, y: grid.anchor(hold, height: geo.size.height)))
                }
                .task(id: app.items) { await app.loadNoteMarks() }
                .onChange(of: app.selection.cursor) { _, id in
                    if let id { scroller.scrollTo(id) }
                }
            }
        }
        .accessibilityLabel("Photo grid")
        .onAppear { focused = true }
        .task {
            try? await Task.sleep(for: .seconds(1))
            app.gridSeen = true
        }
    }

    /// ↑ ↓ move by a row and Space toggles here; every other key goes through the key router (`keys.json`).
    private func key(_ press: KeyPress, cols: Int) -> KeyPress.Result {
        let shift = press.modifiers.contains(.shift)
        switch press.key {
        case .upArrow, .downArrow:
            let by = press.key == .upArrow ? -cols : cols
            if shift { app.selection.extend(by: by, in: app.items) } else { app.moveCursor(by) }
            return .handled
        case .space:
            if let id = app.selection.cursor { app.selection.toggle(id, in: app.items) }
            return .handled
        default:
            return app.key(press, focus: .grid)
        }
    }

    /// Click selects one, ⌘-click adds or removes, ⇧-click selects the range from the focused photo.
    private func click(_ item: Item) {
        focused = true
        let mods = NSEvent.modifierFlags
        if mods.contains(.command) {
            app.selection.toggle(item.itemId, in: app.items, follow: true)
        } else if mods.contains(.shift), app.selection.anchor != nil {
            app.selection.select(to: item.itemId, in: app.items)
        } else {
            app.selection.selectOne(item.itemId, in: app.items)
        }
    }

}

/// One photo: click selects at once, a double click opens it in Edit.
private struct PhotoTile: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    let item: Item
    /// Its place in the list, from 1.
    let number: Int
    /// The grid has the keyboard; without it the focused photo's ring goes quiet.
    let focused: Bool
    let click: () -> Void

    /// A state as a symbol, with its words for the tooltip and VoiceOver. The symbols differ in shape, not only colour.
    private struct Badge {
        let symbol: String
        let words: String
        var token = Token.text
        var count: String?
    }

    private var cull: [Badge] {
        var out: [Badge] = []
        if item.rating > 0 {
            out.append(Badge(symbol: "star.fill", words: "\(item.rating) stars", count: "\(item.rating)"))
        }
        if item.flag == .pick { out.append(Badge(symbol: "checkmark.circle.fill", words: "Kept", token: .success)) }
        if item.flag == .reject { out.append(Badge(symbol: "xmark.circle.fill", words: "Rejected", token: .danger)) }
        if item.offline { out.append(Badge(symbol: "externaldrive.badge.xmark", words: "Offline", token: .warning)) }
        return out
    }

    private var pipeline: [Badge] {
        var out: [Badge] = []
        // Only over an older image: without one `FadeImage` shows the failure itself.
        if app.failedThumbs.contains(item.key), app.lastThumbs[item.key] != nil {
            out.append(
                Badge(
                    symbol: "photo.badge.exclamationmark", words: "The new thumbnail could not be read; this is the old one",
                    token: .warning))
        }
        if item.key.hash == nil { out.append(Badge(symbol: "clock", words: "Not read yet")) }
        if item.edited { out.append(Badge(symbol: "pencil", words: "Edited")) }
        if item.exportState == .exported { out.append(Badge(symbol: "square.and.arrow.up", words: "Exported")) }
        if item.exportState == .changed {
            out.append(Badge(symbol: "arrow.triangle.2.circlepath", words: "Changed since export"))
        }
        return out
    }

    var body: some View {
        let selected = app.selection.contains(item.key)
        let cursor = app.selection.cursor == item.itemId
        let failed = app.failedThumbs.contains(item.key)
        let image = app.thumbs[item.key] ?? app.lastThumbs[item.key]
        Button(action: press) {
            FilmFrame(
                number: "\(number)  \(item.name)", chosen: selected && (cursor || app.selection.keys.count == 1),
                alsoChosen: selected, tokens: tokens
            ) {
                FadeImage(image: image, failed: failed, cornerRadius: .zero, tokens: tokens)
                    .opacity(item.flag == .reject ? 0.45 : 1)
                    .overlay { marks(selected: selected) }
                    .overlay {
                        if cursor && !selected {
                            Rectangle().strokeBorder(tokens(focused ? .text : .muted), lineWidth: 2)
                        }
                    }
            }
        }
        .kitButton(.frame, tokens)
        .focusable(false)  // the grid takes the keyboard as a whole
        .accessibilityLabel(
            Text(verbatim: ([item.name] + (selected ? ["selected"] : []) + (cull + pipeline).map(\.words)).joined(separator: ", ")))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityAction(named: "Open in Edit") { app.openEdit(item) }
        .overlay(alignment: .bottomTrailing) {
            if failed {
                Button("Try again", systemImage: "arrow.clockwise") { app.failedThumbs.remove(item.key) }
                    .kitButton(.icon(), tokens)
                    .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
                    .help("Read the thumbnail again")
                    .padding(.trailing, Film.edge + Scale.Space.xs)
                    .padding(.bottom, Film.below + Scale.Space.xs)
            }
        }
        .contextMenu {
            Button("Open in Edit") { app.openEdit(item) }
            Divider()
            Button("Keep") { app.flag(.pick, targets: acted) }
            Button("Reject") { app.flag(.reject, targets: acted) }
            Button("Unflag") { app.flag(.none, targets: acted) }
        }
        // Asks again when the key changes (the photo was read), an edit dropped the image, or "Try again" was clicked.
        .task(id: app.thumbs[item.key] == nil && !failed ? item.key : nil) { await app.thumbnail(item) }
    }

    /// The menu acts on the selection when this photo is in it, else on this photo alone.
    private var acted: [Item] { app.selection.contains(item.key) ? app.targets : [item] }

    private func press() {
        // `clickCount` may be read from a mouse event only.
        if startedByPointer, NSApp.currentEvent?.clickCount == 2, NSEvent.modifierFlags.isDisjoint(with: [.command, .shift]) {
            app.openEdit(item)
        } else {
            click()
        }
    }

    private func marks(selected: Bool) -> some View {
        let note = item.key.hash.flatMap { app.edit.noteMarks[$0] }
        return VStack {
            HStack(spacing: Scale.Space.xs) {
                if selected { badge(Badge(symbol: "checkmark.square.fill", words: "Selected", token: .accent)) }
                ForEach(cull, id: \.symbol) { badge($0) }
                Spacer(minLength: 0)
                ZStack {
                    if let note {
                        badge(
                            Badge(
                                symbol: note == .warn ? NoticeKind.warning.symbol : NoticeKind.info.symbol,
                                words: "This photo has notes. Open it in Edit to read them.",
                                token: note == .warn ? .warning : .muted))
                    }
                }
                .motion(.standard, value: note != nil)
            }
            Spacer(minLength: 0)
            HStack(spacing: Scale.Space.xs) {
                ForEach(pipeline, id: \.symbol) { badge($0) }
                Spacer(minLength: 0)
            }
        }
        .padding(Scale.Space.xs)
    }

    private func badge(_ badge: Badge) -> some View {
        HStack(spacing: Scale.Space.xs) {
            Image(systemName: badge.symbol).foregroundStyle(tokens(badge.token))
            if let count = badge.count { Text(verbatim: count).monospacedDigit().foregroundStyle(tokens(.text)) }
        }
        .font(.scale(.caption))
        .padding(.horizontal, Scale.Space.xs)
        .frame(minWidth: 20, minHeight: 18)
        .background(tokens(.bg), in: .capsule)
        .help(Text(verbatim: badge.words))
    }
}

// MARK: Rating and flag, shared by the selection panel and the Edit view's Details

struct RatingStars: View {
    /// Nil when the photos differ.
    let rating: Int?
    /// The digits rate in the Library only; elsewhere the tooltips do not name them.
    let keys: Bool
    let tokens: Tokens
    let rate: (Int) -> Void

    var body: some View {
        HStack(spacing: 0) {
            ForEach(1...5, id: \.self) { r in
                Button("Rate \(r)", systemImage: r <= rating ?? 0 ? "star.fill" : "star") { rate(r) }
                    .kitButton(.icon(), tokens)
                    .help(Text(verbatim: (r == 1 ? "1 star" : "\(r) stars") + (keys ? " (\(r))" : "")))
                    .accessibilityAddTraits(r == rating ? .isSelected : [])
            }
            Spacer()
            Button("No stars", systemImage: "star.slash") { rate(0) }
                .kitButton(.icon(), tokens).help(Text(verbatim: keys ? "No stars (0)" : "No stars"))
        }
    }
}

struct FlagChips: View {
    /// Nil when the photos differ.
    let flag: Flag?
    let tokens: Tokens
    let set: (Flag) -> Void

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            chip("Keep", "checkmark.circle", .pick, on: flag == .pick, "Keep (P)")
            chip("Reject", "xmark.circle", .reject, on: flag == .reject, "Reject (X)")
            chip("Unflag", "flag.slash", .none, on: false, "Unflag (U)")
        }
    }

    private func chip(_ label: String, _ symbol: String, _ flag: Flag, on: Bool, _ help: String) -> some View {
        Button { set(flag) } label: {
            Label(label, systemImage: symbol).labelStyle(.titleAndIcon).frame(maxWidth: .infinity)
        }
        .kitButton(.chip(on: on), tokens).help(Text(verbatim: help))
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

// MARK: Selection panel and info card (Tauri `library/SelectionPanel.tsx`, `InfoCard.tsx`)

struct SelectionPanel: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var details = false

    var body: some View {
        let n = app.selection.keys.count
        // Over an open trip the step bar has the main button.
        let first = app.folder.map { app.flow.status(TripStatusReq(folder: $0, trip: nil))?.next == .done } ?? true
        let targets = app.targets
        let none = targets.isEmpty
        // The value every photo shares, else none.
        let rating = Set(targets.map(\.rating)).count == 1 ? targets[0].rating : nil
        let flag = Set(targets.map(\.flag)).count == 1 ? targets[0].flag : nil
        ScrollView {
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                Text(verbatim: n > 0 ? "\(n) selected" : none ? "No photo selected" : "Focused photo")
                    .font(.scale(.heading))
                    .transaction { if !startedByPointer { $0.animation = nil } }  // ⇧ arrows and ⌘A do not roll it
                    .numberRoll(n)
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    SectionLabel("Rating and flag", tokens)
                    RatingStars(rating: rating, keys: true, tokens: tokens) { app.rate($0) }
                    FlagChips(flag: flag, tokens: tokens) { app.flag($0) }
                }
                .disabled(none)
                Divider()
                VStack(alignment: .leading, spacing: Scale.Space.s) {
                    SectionLabel("Apply to the selection", tokens)
                    Menu {
                        ForEach(app.presets) { p in Button(p.name) { app.applyPreset(p.id) } }
                    } label: {
                        wide("Apply preset")
                    }
                    .menuStyle(.button).menuIndicator(.hidden).kitButton(.secondary, tokens)
                    .disabled(none || app.presets.isEmpty || app.batchRunning)
                    HStack(spacing: Scale.Space.s) {
                        Button { app.paste() } label: { wide("Paste edits…") }
                            .kitButton(.secondary, tokens, busy: app.pasteOpening)
                        Button { app.autoLook() } label: { wide("Auto look") }.kitButton(.secondary, tokens)
                    }
                    .disabled(none || app.batchRunning)
                    // Held open, so what is below stays put when a batch starts and ends.
                    batchState.frame(maxWidth: .infinity, minHeight: 56, alignment: .topLeading)
                }
                Divider()
                VStack(spacing: Scale.Space.s) {
                    Button { if let item = app.cursorItem { app.openEdit(item) } } label: { wide("Open in Edit") }
                        .kitButton(first ? .primary : .secondary, tokens).disabled(app.cursorItem == nil).help("Open in Edit (Enter)")
                    Button { app.go(.export) } label: { wide("Export…") }
                        .kitButton(.secondary, tokens).disabled(app.items.isEmpty).help("Export (⌘E)")
                }
                Divider()
                InfoCard(app: app, tokens: tokens, item: app.cursorItem)
            }
            .font(.scale(.label))
            .padding(Scale.Space.m)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .sheet(isPresented: $details) { SkippedSheet(report: app.batch?.report) }
        .sheet(isPresented: $app.pasting) {
            PasteSheet(
                initial: app.pasteGroups, tokens: tokens, action: "Apply to \(AppModel.photos(app.targets.count))",
                history: app.clipboard,
                historyError: app.clipboardError,
                onTogglePin: { app.toggleClipboardPin(at: $0) },
                onRemove: { app.removeClipboardEntry(at: $0) },
                thumbnail: { await app.clipboardThumbnail($0) }
            ) { groups, doc in app.pasteInto(groups, doc: doc) }
        }
    }

    private func wide(_ text: String) -> some View { Text(verbatim: text).frame(maxWidth: .infinity) }

    /// The running batch's count with Cancel, then what came of it. Until the first count there is only its name.
    @ViewBuilder private var batchState: some View {
        let kinds: Set<JobKind> = [.pasteBatch, .applyPresetBatch, .autoBatch]
        let job = app.batchRunning ? app.jobs.values.first { kinds.contains($0.kind) } : nil
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            if let job {
                HStack {
                    Text(verbatim: app.batchDoing).lineLimit(1)
                    Spacer()
                    Text(verbatim: "\(job.done) of \(job.total)").monospacedDigit().foregroundStyle(tokens(.muted))
                    Button("Cancel", systemImage: "xmark") { app.cancel(job.job) }
                        .kitButton(.icon(), tokens).help("Cancel")
                }
                ProgressView(value: Double(job.done), total: Double(max(job.total, 1)))
                    .motion(.standard, value: job.done)
            } else if let note = app.batch, !app.batchRunning {
                NoticeLine(note.kind, note.text, tokens)
                HStack(spacing: Scale.Space.s) {
                    if let r = note.report, !r.changed.isEmpty, !note.undone {
                        Button("Undo") { app.undoBatch() }.kitButton(.secondary, tokens)
                    }
                    if let r = note.report, !r.skipped.isEmpty {
                        Button("Show details") { details = true }.kitButton(.link, tokens)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .loading(app.batchRunning && job == nil, label: app.batchDoing) { SkeletonText(tokens: tokens, lines: 2) }
        .motion(.standard, value: app.batch)
    }
}

/// Why photos were skipped in a batch (S10 §4).
struct SkippedSheet: View {
    let report: BatchReport?
    @Environment(\.windowTokens) private var tokens
    @Environment(\.dismiss) private var dismiss

    static let reasons = [
        "E_DOC_NEWER": "its edit is from a newer version",
        "E_DOC_PARSE": "its edit cannot be read",
        "E_BATCH_STALE": "changed since, so not undone",
        "E_FILE_UNREADABLE": "the file cannot be read",
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Skipped photos", tokens)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: Scale.Space.xs) {
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in Text(verbatim: line) }
                }
                .font(.scale(.label)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                Spacer()
                Button("Close") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
            }
        }
        .sheetPage(tokens, height: 300)
    }

    /// One line per skipped photo: its key and the reason.
    private var lines: [String] {
        (report?.skipped ?? []).map { pair in
            pair.map { part in
                switch part {
                case .string(let code): Self.reasons[code] ?? code
                case .itemKey(let key): key.hash.map { String($0.prefix(12)) } ?? "\(key)"
                }
            }
            .joined(separator: ": ")
        }
    }
}

struct InfoCard: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    let item: Item?
    /// The photo shown, with what was read for it. It stays until the next one is read, so the arrow keys do not
    /// blink the card.
    @State private var shown: (item: Item, meta: Meta?, look: String?)?
    @State private var stage = LoadPhase.Stage.hidden

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            SectionLabel("Info", tokens)
            ZStack(alignment: .topLeading) {
                if item == nil {
                    Text("Click a photo to see its details.").foregroundStyle(tokens(.muted))
                } else if stage != .hidden {
                    SkeletonText(tokens: tokens, lines: 6)
                } else if let shown {
                    rows(shown.item, shown.meta, shown.look)
                }
            }
            .frame(maxWidth: .infinity, minHeight: 124, alignment: .topLeading)
        }
        .loadStage(item != nil && shown?.item != item, $stage)
        .task(id: item) {
            guard let item else { return shown = nil }
            let (meta, look) = await app.info(item)
            if !Task.isCancelled { shown = (item, meta, look) }
        }
    }

    /// Always the same six rows, so the card keeps its height.
    private func rows(_ item: Item, _ meta: Meta?, _ look: String?) -> some View {
        let shot = [meta?.iso.map { "ISO \($0)" }, meta?.focalMm.map { "\(Int($0)) mm" }].compactMap { $0 }
        return Grid(alignment: .leading, horizontalSpacing: Scale.Space.m, verticalSpacing: Scale.Space.xs) {
            row("Photo", item.name)
            row("Size", Self.megapixels(meta))
            row("Taken", meta?.capturedAt ?? item.capturedAt)
            row("Shot at", shot.isEmpty ? nil : shot.joined(separator: " · "))
            row("Edit", item.edited ? look ?? "Edited" : "None")
            row("Export", Self.exportText[item.exportState.rawValue])
        }
    }

    private func row(_ label: String, _ value: String?) -> some View {
        GridRow {
            Text(verbatim: label).foregroundStyle(tokens(.muted))
            Text(verbatim: value ?? "–").lineLimit(1).truncationMode(.middle).textSelection(.enabled)
        }
    }

    private static func megapixels(_ meta: Meta?) -> String? {
        guard let m = meta, m.width > 0, m.height > 0 else { return nil }
        return String(format: "%.1f MP", Double(m.width * m.height) / 1e6)
    }

    static let exportText = ["left": "Not exported", "exported": "Exported", "changed": "Changed since export"]
}
