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
import enum RawflowProtocol.Smart
import enum RawflowProtocol.Sort
import SwiftUI

struct LibraryView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var size: CGFloat = 160

    var body: some View {
        Group {
            if app.items.isEmpty && !app.reading && app.itemsError != nil {
                StateCard(tokens: tokens) {
                    Text("The library could not be read. The reason is in the message below.")
                }
            } else if app.items.isEmpty && !app.reading && app.folders.isEmpty && !app.options.narrowed {
                WelcomeView(app: app, tokens: tokens)
            } else {
                HStack(spacing: 0) {
                    SidebarView(app: app, tokens: tokens).frame(width: 220).background(tokens(.surface))
                    Divider().overlay(Rectangle().fill(tokens(.line)))
                    VStack(spacing: 0) {
                        FilterBar(app: app, tokens: tokens, size: $size)
                        Divider().overlay(Rectangle().fill(tokens(.line)))
                        if app.items.isEmpty { empty } else { PhotoGrid(app: app, tokens: tokens, size: size) }
                    }
                    .frame(minWidth: 0)
                    .background(tokens(.bg))
                    Divider().overlay(Rectangle().fill(tokens(.line)))
                    SelectionPanel(app: app, tokens: tokens).frame(width: 260).background(tokens(.surface))
                }
            }
        }
        .alert(
            "Cannot use this folder", isPresented: Binding(get: { app.folderError != nil }, set: { _ in app.folderError = nil })
        ) {
            Button("OK") {}
        } message: {
            Text(verbatim: app.folderError ?? "")
        }
    }

    @ViewBuilder private var empty: some View {
        VStack(spacing: 10) {
            if app.options.narrowed {
                Text("No photo matches")
                Button("Show all") { app.setOptions(app.options.cleared) }.buttonStyle(.borderedProminent)
            } else if app.reading {
                Text("Looking for photos…")
            } else {
                Text("No photos here. Choose another folder.")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// First run, no folder yet: bring in a shoot from a card or a folder, and the learning-mode switch.
struct WelcomeView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var error: String?

    var body: some View {
        VStack(spacing: 16) {
            Text("Bring in a shoot").font(.system(size: 18, weight: .semibold))
            HStack(spacing: 12) {
                choice("sdcard", "From an SD card", "Import, pick, back up, free the card") { app.go(.card) }
                choice("folder.badge.plus", "From a folder", "Photos already on this Mac") { app.addFolder() }
                    .keyboardShortcut(.defaultAction)
            }
            Toggle(
                "Explain things as I go (learning mode)",
                isOn: Binding(
                    get: { app.learningMode },
                    set: { on in Task { error = await app.setLearningMode(on) } })
            )
            .toggleStyle(.switch)
            if let error {
                Label { Text(verbatim: error) } icon: { Image(systemName: "exclamationmark.triangle") }
                    .foregroundStyle(tokens(.danger))
            }
        }
        .padding(24)
        .background(tokens(.bg), in: .rect(cornerRadius: 12))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(tokens(.photoSurround))
    }

    private func choice(_ symbol: String, _ title: String, _ line: String, _ action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            VStack(spacing: 6) {
                Image(systemName: symbol).font(.system(size: 22))
                Text(verbatim: title).font(.headline)
                Text(verbatim: line).font(.caption).foregroundStyle(tokens(.muted)).multilineTextAlignment(.center)
            }
            .frame(width: 180, height: 110)
            .contentShape(.rect)
        }
        .buttonStyle(.bordered)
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
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    head(Text("Folders"))
                    Spacer()
                    Button("Add folder…", systemImage: "folder.badge.plus") { app.addFolder() }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).help("Add folder…  ⌘O")
                }
                row(Text("All folders"), on: app.folder == nil) { app.choose(folder: nil) }
                ForEach(app.folders, id: \.id) { folder in folderRow(folder) }
                head(Text("Smart lists")).padding(.top, 10)
                smart(.unedited, Text("Not yet edited"))
                smart(.unexported, Text("Edited, not exported"))
                // ponytail: "Suggested rejects" comes with Card's Cull, whose results it lists.
            }
            .padding(8)
        }
        .alert(
            Text(verbatim: "Remove \(removing?.path ?? "") from the library?"),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } })
        ) {
            Button("Cancel", role: .cancel) {}
            Button("Remove", role: .destructive) {
                guard let folder = removing else { return }
                Task { removeError = await app.removeFolder(folder.id) }
            }
        } message: {
            Text("The photos stay in the folder and their edits are kept; adding the folder again brings them back.")
        }
        .alert(
            "Could not remove the folder",
            isPresented: Binding(get: { removeError != nil }, set: { if !$0 { removeError = nil } })
        ) {
            Button("OK") {}
        } message: {
            Text(verbatim: removeError ?? "")
        }
        .sheet(item: $renaming) { trip in RenameTripSheet(app: app, trip: trip) }
        .sheet(item: $merging) { trip in MergeTripSheet(app: app, trip: trip) }
    }

    private func head(_ text: Text) -> some View {
        text.font(.system(size: 11, weight: .semibold)).foregroundStyle(tokens(.muted)).padding(.vertical, 4)
    }

    private func row(_ label: Text, on: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            label.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
                .frame(minHeight: 24)
                .background(on ? tokens(.accent) : .clear, in: .rect(cornerRadius: 5))
                .foregroundStyle(on ? tokens(.onAccent) : tokens(.text))
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func folderRow(_ folder: Folder) -> some View {
        let trip = app.trips.first { $0.folder == folder.id }
        return HStack(spacing: 2) {
            row(
                Text(verbatim: "\(folder.offline ? "⚠ " : "")\(trip?.name ?? folder.path)\(folder.offline ? " (offline)" : "")  \(folder.photos)"),
                on: app.folder == folder.id
            ) { app.choose(folder: folder.id) }
            .help(Text(verbatim: folder.path))
            if let trip {
                Menu {
                    Button("Rename…") { renaming = trip }
                    Button("Merge into…") { merging = trip }
                } label: {
                    Image(systemName: "ellipsis")
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                .accessibilityLabel(Text(verbatim: "Trip actions for \(trip.name)"))
            }
            Button("Scan", systemImage: "arrow.clockwise") { app.scan(folder.id) }
                .labelStyle(.iconOnly).buttonStyle(.borderless).help("Scan")
            Button("Remove", systemImage: "xmark") { removing = folder }
                .labelStyle(.iconOnly).buttonStyle(.borderless).help("Remove")
        }
        .contextMenu {
            if let trip {
                Button("Rename…") { renaming = trip }
                Button("Merge into…") { merging = trip }
            }
        }
    }

    private func smart(_ list: Smart, _ label: Text) -> some View {
        row(label, on: app.options.smart == list) {
            app.setOptions(app.options.with(smart: .some(app.options.smart == list ? nil : list)))
        }
    }
}

extension Trip: Identifiable {
    public var id: String { name }
}

/// Rename a trip: Enter saves, Esc cancels; an error keeps the field open (Tauri `RenameTrip`).
struct RenameTripSheet: View {
    @Bindable var app: AppModel
    let trip: Trip
    @State private var name = ""
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "Rename \(trip.name)").font(.headline)
            TextField("Name", text: $name).onSubmit(save)
            if let error {
                Label { Text(verbatim: error) } icon: { Image(systemName: "exclamationmark.triangle") }
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Rename", action: save).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 380)
        .onAppear { name = trip.name }
    }

    private func save() {
        let to = name.trimmingCharacters(in: .whitespaces)
        guard !to.isEmpty, to != trip.name else { return dismiss() }
        Task {
            error = await app.renameTrip(trip.name, to: to)
            if error == nil { dismiss() }
        }
    }
}

/// Merge a trip into another: the core's plan first, then Merge (Tauri `MergeTrip`).
struct MergeTripSheet: View {
    @Bindable var app: AppModel
    let trip: Trip
    @State private var into = ""
    @State private var plan: Result<MergePlan, IPCError>?
    @State private var busy = false
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    private var others: [Trip] { app.trips.filter { $0.name != trip.name } }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "Merge \(trip.name)").font(.headline)
            if others.isEmpty {
                Text("There is no other trip to merge into.")
            } else {
                Picker("Into", selection: $into) {
                    ForEach(others) { t in Text(verbatim: t.name).tag(t.name) }
                }
                switch plan {
                case nil: Text("Checking…")
                case .success(let p):
                    Text(verbatim:
                            "\(AppModel.photos(p.photos)) (\(p.files.count) files, \(ByteCountFormatter.string(fromByteCount: Int64(p.bytes), countStyle: .file))) move from \(p.from) into \(p.into)."
                            + (p.resume ? " An earlier merge stopped part-way; this finishes it." : ""))
                case .failure(let e):
                    Label { Text(verbatim: collision(e) ?? e.message) } icon: {
                        Image(systemName: "exclamationmark.triangle")
                    }
                }
                Text("Edits, ratings and flags go with them. Nothing is overwritten.").foregroundStyle(.secondary)
                if busy { Text("Merging…") }
                if let error { Text(verbatim: error) }
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).disabled(busy)
                Button("Merge") {
                    busy = true
                    Task {
                        error = await app.merge(trip.name, into: into)
                        busy = false
                        if error == nil { dismiss() }
                    }
                }
                .disabled(busy || (try? plan?.get()) == nil)
            }
        }
        .padding(20)
        .frame(width: 420)
        .onAppear { into = others.first?.name ?? "" }
        .task(id: into) {
            plan = nil
            guard !into.isEmpty else { return }
            plan = await app.mergePlan(trip.name, into: into)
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
    @Bindable var app: AppModel
    let tokens: Tokens
    @Binding var size: CGFloat
    @State private var stars = 3

    var body: some View {
        let o = app.options
        HStack(spacing: 6) {
            chip("Kept", "checkmark.circle", o.kept) { o.with(kept: $0) }
            chip("Rejected", "xmark.circle", o.rejected) { o.with(rejected: $0) }
            chip("Edited", "pencil", o.edited) { o.with(edited: $0) }.disabled(o.smart != nil)
            chip("Exported", "square.and.arrow.up", o.exported) { o.with(exported: $0) }
                .disabled(o.smart == .unexported)
            Toggle(isOn: Binding(get: { o.minRating > 0 }, set: { app.setOptions(o.with(minRating: $0 ? stars : 0)) })) {
                Text(verbatim: "★ ≥ \(stars)")
            }
            .toggleStyle(.button)
            .fixedSize()
            Picker("Minimum rating", selection: Binding(get: { stars }, set: { n in
                stars = n
                if o.minRating > 0 { app.setOptions(o.with(minRating: n)) }
            })) {
                ForEach(1...5, id: \.self) { n in Text(verbatim: "\(n)").tag(n) }
            }
            .labelsHidden().fixedSize()
            Text(verbatim: AppModel.photos(app.items.count)).foregroundStyle(tokens(.muted)).padding(.leading, 6)
            Spacer()
            Picker("Sort by", selection: Binding(get: { o.sort }, set: { app.setOptions(o.with(sort: $0)) })) {
                Text("Capture time").tag(Sort.captureTime)
                Text("Name").tag(Sort.name)
                Text("Rating").tag(Sort.rating)
            }
            .labelsHidden().fixedSize()
            Picker("Sort order", selection: Binding(get: { o.descending }, set: { app.setOptions(o.with(descending: $0)) })) {
                Text("Ascending").tag(false)
                Text("Descending").tag(true)
            }
            .labelsHidden().fixedSize()
            Slider(value: $size, in: 96...320, step: 8) { Text("Size") }.frame(minWidth: 50, maxWidth: 100).labelsHidden()
                .accessibilityLabel("Thumbnail size")
        }
        .font(.system(size: 12))
        .controlSize(.small)
        .padding(.horizontal, 8)
        .frame(height: 36)
    }

    private func chip(
        _ label: LocalizedStringKey, _ symbol: String, _ on: Bool, _ next: @escaping (Bool) -> GridOptions
    ) -> some View {
        Toggle(isOn: Binding(get: { on }, set: { app.setOptions(next($0)) })) {
            Label(label, systemImage: symbol).labelStyle(.titleOnly)
        }
        .toggleStyle(.button)
        .fixedSize()
    }
}

// MARK: The grid (Tauri `library/Grid.tsx`)

struct PhotoGrid: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    let size: CGFloat
    @FocusState private var focused: Bool

    var body: some View {
        GeometryReader { geo in
            let cols = max(1, Int((geo.size.width - 8) / (size + 8)))
            ScrollViewReader { scroller in
                ScrollView {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: cols), spacing: 8) {
                        ForEach(app.items) { item in
                            tile(item).id(item.itemId)
                        }
                    }
                    .padding(8)
                }
                .focusable()
                .focused($focused)
                .focusEffectDisabled()  // ponytail: no region ring until the accessibility pass
                .onKeyPress { key($0, cols: cols) }
                .task(id: app.items) { await app.loadNoteMarks() }
                .onChange(of: app.selection.cursor) { _, id in
                    if let id { scroller.scrollTo(id) }
                }
            }
        }
        .accessibilityLabel("Photo grid")
        .onAppear { focused = true }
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

    private func tile(_ item: Item) -> some View {
        let selected = app.selection.contains(item.key)
        let cursor = focused && app.selection.cursor == item.itemId
        let states = item.states
        return VStack(alignment: .leading, spacing: 4) {
            ZStack {
                Rectangle().fill(tokens(.photoSurround))
                if let image = app.thumbs[item.key] {
                    Image(nsImage: image).resizable().scaledToFit().opacity(item.flag == .reject ? 0.45 : 1)
                }
                VStack {
                    HStack(spacing: 3) {
                        if selected { pill("☑ Selected") }
                        ForEach(states.cull, id: \.self) { pill($0) }
                        Spacer()
                        if let mark = item.key.hash.flatMap({ app.edit.noteMarks[$0] }) {
                            Image(systemName: "exclamationmark.circle.fill")
                                .foregroundStyle(mark == .warn ? tokens(.warning) : tokens(.muted))
                                .help("This photo has notes. Open it in Edit to read them.")
                        }
                    }
                    Spacer()
                    HStack(spacing: 3) {
                        ForEach(states.pipeline, id: \.self) { pill($0) }
                        Spacer()
                    }
                }
                .padding(4)
            }
            .aspectRatio(3 / 2, contentMode: .fit)
            .clipShape(.rect(cornerRadius: 4))
            .overlay(
                RoundedRectangle(cornerRadius: 4).stroke(
                    selected ? tokens(.accent) : cursor ? tokens(.text) : .clear, lineWidth: 2))
            Text(verbatim: item.name).font(.system(size: 11)).lineLimit(1).truncationMode(.middle)
                .foregroundStyle(tokens(.muted))
        }
        .contentShape(.rect)
        .onTapGesture(count: 2) { app.openEdit(item) }
        .onTapGesture { click(item) }
        .task(id: app.thumbs[item.key] == nil) { await app.thumbnail(item) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: ([item.name] + (selected ? ["selected"] : []) + states.cull + states.pipeline).joined(separator: ", ")))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { click(item) }
        .accessibilityAction(named: "Open in Edit") { app.openEdit(item) }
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

    private func pill(_ text: String) -> some View {
        Text(verbatim: text).font(.system(size: 10)).padding(.horizontal, 4).padding(.vertical, 1)
            .background(tokens(.bg), in: .capsule).foregroundStyle(tokens(.text))
    }
}

// MARK: Selection panel and info card (Tauri `library/SelectionPanel.tsx`, `InfoCard.tsx`)

struct SelectionPanel: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var details = false

    var body: some View {
        let n = app.selection.keys.count
        let none = app.targets.isEmpty
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                Text(verbatim: n == 0 ? "No photo selected" : "\(n) selected").font(.headline)
                HStack(spacing: 2) {
                    ForEach(1...5, id: \.self) { r in
                        Button("Rate \(r)", systemImage: "star") { app.rate(r) }.labelStyle(.iconOnly)
                            .help(Text(verbatim: "\(r) stars  \(r)"))
                    }
                    Button("Rate 0", systemImage: "star.slash") { app.rate(0) }.labelStyle(.iconOnly).help("No stars  0")
                }
                .disabled(none)
                HStack {
                    Button("Keep") { app.flag(.pick) }.help("Keep  P")
                    Button("Reject") { app.flag(.reject) }.help("Reject  X")
                    Button("Unflag") { app.flag(.none) }.help("Unflag  U")
                }
                .disabled(none)
                Divider()
                Text("Apply to the selection").font(.system(size: 11, weight: .semibold)).foregroundStyle(tokens(.muted))
                Menu("Apply preset") {
                    ForEach(app.presets) { p in Button(p.name) { app.applyPreset(p.id) } }
                }
                .disabled(none || app.presets.isEmpty || app.batchRunning)
                HStack {
                    Button("Paste edits…") { app.paste() }
                    Button("Auto look") { app.autoLook() }
                }
                .disabled(none || app.batchRunning)
                if let note = app.batch {
                    Text(verbatim: note.text)
                    HStack {
                        if let r = note.report, !r.skipped.isEmpty { Button("Show details") { details = true } }
                        if let r = note.report, !r.changed.isEmpty, !note.undone { Button("Undo") { app.undoBatch() } }
                    }
                }
                Divider()
                Button("Open in Edit") { if let item = app.cursorItem { app.openEdit(item) } }
                    .buttonStyle(.borderedProminent).disabled(app.cursorItem == nil).help("Open in Edit  Enter")
                Button("Export…") { app.go(.export) }.disabled(app.items.isEmpty)
                Divider()
                InfoCard(app: app, tokens: tokens, item: app.cursorItem)
            }
            .font(.system(size: 12))
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .sheet(isPresented: $details) { SkippedSheet(report: app.batch?.report) }
        .sheet(isPresented: $app.pasting) {
            PasteSheet(
                initial: app.pasteGroups, tokens: tokens, action: "Apply to \(AppModel.photos(app.targets.count))",
                history: app.clipboard,
                historyError: app.clipboardError,
                onTogglePin: { app.toggleClipboardPin(at: $0) },
                onRemove: { app.removeClipboardEntry(at: $0) }
            ) { groups, doc in app.pasteInto(groups, doc: doc) }
        }
    }
}

/// Why photos were skipped in a batch (S10 §4).
struct SkippedSheet: View {
    let report: BatchReport?
    @Environment(\.dismiss) private var dismiss

    static let reasons = [
        "E_DOC_NEWER": "its edit is from a newer version",
        "E_DOC_PARSE": "its edit cannot be read",
        "E_BATCH_STALE": "Changed since; not undone.",
        "E_FILE_UNREADABLE": "the file cannot be read",
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Skipped photos").font(.headline)
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in Text(verbatim: line) }
                }
            }
            HStack {
                Spacer()
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 420, height: 300)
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
    @State private var meta: Meta?
    @State private var look: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Info").font(.headline).padding(.bottom, 2)
            if let item {
                Text(verbatim: [item.name, megapixels].compactMap { $0 }.joined(separator: " · ")).lineLimit(1)
                Text(verbatim: meta?.capturedAt ?? item.capturedAt ?? "No capture time")
                let shot = [meta?.iso.map { "ISO \($0)" }, meta?.focalMm.map { "\(Int($0)) mm" }].compactMap { $0 }
                if !shot.isEmpty { Text(verbatim: shot.joined(separator: " · ")) }
                Text(verbatim: item.edited ? "✎ Edit: \(look ?? "edited")" : "No edits")
                Text(verbatim: "⇪ \(Self.exportText[item.exportState.rawValue] ?? "")")
            } else {
                Text("No photo focused.")
            }
        }
        .foregroundStyle(tokens(.muted))
        .task(id: item) {
            meta = nil
            look = nil
            guard let item else { return }
            (meta, look) = await app.info(item)
        }
    }

    private var megapixels: String? {
        guard let m = meta, m.width > 0, m.height > 0 else { return nil }
        return String(format: "%.1f MP", Double(m.width * m.height) / 1e6)
    }

    static let exportText = ["left": "Not exported", "exported": "Exported", "changed": "Changed since export"]
}
