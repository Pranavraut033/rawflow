// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets view's state and calls to serve (Tauri `views/Presets.tsx`, `presets/photo.tsx`, `presets/parts.ts` and
// the Save, Import and Share dialogs): the list read again after every change, the shelves and search over it, the
// favourite and hidden lists, and the photo the cards are drawn on. The core makes, reads, installs and shares presets;
// this file only asks. Core errors show the core's text, except the S06 §4 sentences Tauri also words itself.
import AppKit
import CoreGraphics
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class PresetsModel {
    /// A preset's credit and tags: the credit for its row and detail, the tags for search.
    struct Info: Sendable {
        let credit: Credit
        let tags: [String]
    }

    enum Shelf: Hashable {
        case all, mine, favourites, hidden
        case category(String)
    }

    /// What the view shows over itself.
    enum Sheet: Identifiable, Equatable {
        case importing, problems
        case share(PresetEntry)

        var id: String {
            switch self {
            case .importing: "import"
            case .problems: "problems"
            case .share(let p): "share:\(p.id)"
            }
        }
    }

    /// The 11 categories of S06 §3.1 with their display names.
    static let categories: [(id: String, name: String)] = [
        ("film-colour", "Film colour"), ("black-and-white", "Black & white"), ("portrait", "Portrait"),
        ("landscape", "Landscape"), ("cinematic", "Cinematic"), ("vintage", "Vintage"),
        ("travel-street", "Travel / street"), ("food-lifestyle", "Food / lifestyle"), ("night", "Night"),
        ("warm-cool", "Warm / cool"), ("utility", "Utility"),
    ]

    /// `nil` until the first read; a failed read leaves it as it was and sets `failed`.
    var list: [PresetEntry]?
    var failed: String?
    var shelf = Shelf.all
    var query = ""
    /// The "Find a preset" field takes focus (key `go.preset_search`, ⌘F).
    var searchFocus = false
    var selectedId: String?
    var sheet: Sheet?
    var deleting = false
    var favs: [String] = []
    var hidden: [String] = []
    var info: [String: Info] = [:]
    /// The credits of a list just read are on their way.
    private(set) var readingInfo = false
    var usage: Int?
    /// The author name Save shows ("change in Settings").
    var author = "Me"
    /// Preset id → its card drawn on the photo; a card keeps its old image until the new one comes.
    var thumbs: [String: NSImage] = [:]
    private(set) var thumbsFailed: Set<String> = []
    /// There is a photo to draw the cards on; without one a card shows a plain symbol.
    private(set) var drawable = false
    /// The photo the cards are drawn on, and what is known of it. `applyTitle` says why Use on photo is off.
    private(set) var photo: Item?
    private(set) var applying = false
    let app: AppModel

    /// `favs` and `hidden` are the library's. Until they are read a change is not saved: it would replace the stored list.
    private(set) var listsRead = false
    /// Changes of the two lists on their way; the saves go one after the other, as serve may answer in any order.
    @ObservationIgnored private var unsavedLists = 0
    @ObservationIgnored private var listSave: Task<Void, Never>?
    @ObservationIgnored private var reads = 0
    @ObservationIgnored private var session: SessionId?
    @ObservationIgnored private var hash: String?
    @ObservationIgnored private var doc: JSON?
    @ObservationIgnored private var photoGen = 0
    @ObservationIgnored private var lanes = LaneFilter()
    @ObservationIgnored private var thumbTask: Task<Void, Never>?
    /// The cards already drawn on this photo; the others may still show the last one.
    @ObservationIgnored private var drawn: Set<String> = []

    init(app: AppModel) { self.app = app }

    // MARK: Reading

    /// Opens the view: the lists, the settings and the photo (the open one, else the focused one).
    func load() async {
        pickPhoto()
        await read()
        await readLists()
        if let client = app.client, case .string(let name)? = try? await client.settingsGet()["author_name"] { author = name }
        pickPhoto()  // the photo list may have come later than the view
    }

    private func pickPhoto() {
        if photo == nil { choose(app.edit.current ?? app.cursorItem ?? app.items.first, select: false) }
    }

    /// The view is left: the preview session goes.
    func close() {
        thumbTask?.cancel()
        thumbTask = nil
        photoGen += 1
        if let client = app.client, let session {
            Task { try? await client.previewClose(PreviewCloseReq(session: session)) }
        }
        session = nil
        lanes.activate(nil)
        clearCards()
        photo = nil
    }

    private func clearCards() {
        drawable = false
        thumbs = [:]
        thumbsFailed = []
        drawn = []
    }

    /// The list, then the text of every usable preset once per read (credit and tags).
    func read() async {
        guard let client = app.client else { return }
        failed = nil
        reads += 1
        let n = reads
        do {
            let found = try await client.presetList()
            list = found
            readingInfo = true
            let usable = found.filter { !Self.isProblem($0) }.map(\.id)
            let got = await withTaskGroup(of: (String, Info)?.self) { group in
                for id in usable { group.addTask { await Self.readInfo(client, id) } }
                var all: [String: Info] = [:]
                for await item in group { if let item { all[item.0] = item.1 } }
                return all
            }
            if n == reads {
                info = got
                readingInfo = false
            }
            await readUsage()
        } catch {
            failed = Self.errorText(error)
            if n == reads { readingInfo = false }
        }
    }

    /// The favourite and hidden lists: at the start, when the view opens and when they change elsewhere. What is still
    /// being saved here is newer than any answer.
    func readLists() async {
        guard let settings = try? await app.client?.settingsGet(), unsavedLists == 0 else { return }
        func names(_ key: String) -> [String] {
            if case .array(let a)? = settings[key] { a.compactMap(\.string) } else { [] }
        }
        favs = names("favourite_presets")
        hidden = names("hidden_presets")
        listsRead = true
    }

    nonisolated private static func readInfo(_ client: ServeClient, _ id: String) async -> (String, Info)? {
        do {
            let text = try await client.presetGet(PresetIdReq(id: id))
            let credit = try await client.shareCredit(PresetJsonReq(presetJson: text))
            let tags: [String]
            if case .array(let a)? = (try? JSONDecoder().decode(JSON.self, from: Data(text.utf8)))?["tags"] {
                tags = a.compactMap(\.string)
            } else {
                tags = []
            }
            return (id, Info(credit: credit, tags: tags))
        } catch {
            return nil  // the row falls back to its category
        }
    }

    func readUsage() async {
        usage = nil
        guard let client = app.client, let id = selectedId else { return }
        let n = try? await client.libraryPresetUsage(PresetIdReq(id: id))
        if id == selectedId { usage = n }
    }

    func select(_ id: String?) {
        selectedId = id
        Task { await readUsage() }
    }

    // MARK: Shelves (Tauri keeps these in the view too: no core call)

    static func bareId(_ id: String) -> String { id.split(separator: "@", maxSplits: 1).first.map(String.init) ?? id }
    static func isProblem(_ p: PresetEntry) -> Bool { if case .problem = p.state { true } else { false } }
    static func categoryName(_ id: String) -> String {
        categories.first { $0.id == id }?.name ?? (id.isEmpty ? "Utility" : id)
    }
    private static func categoryOf(_ p: PresetEntry) -> String {
        categories.contains { $0.id == p.category } ? p.category : "utility"
    }

    var problems: [PresetEntry] { (list ?? []).filter(Self.isProblem) }
    private var usable: [PresetEntry] { (list ?? []).filter { !Self.isProblem($0) } }
    func isHidden(_ p: PresetEntry) -> Bool { hidden.contains(Self.bareId(p.id)) }
    func isFav(_ p: PresetEntry) -> Bool { favs.contains(Self.bareId(p.id)) }
    private var shown: [PresetEntry] { usable.filter { !isHidden($0) } }
    var mine: [PresetEntry] { shown.filter { !$0.builtin } }
    var hiddenRows: [PresetEntry] { usable.filter(isHidden) }

    var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    var rows: [PresetEntry] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        if searching {
            return shown.filter { p in
                p.name.lowercased().contains(q) || Self.categoryName(p.category).lowercased().contains(q)
                    || (info[p.id]?.tags ?? []).contains { $0.lowercased().contains(q) }
            }
        }
        switch shelf {
        case .all: return shown
        case .favourites: return shown.filter(isFav)
        case .mine: return mine
        case .hidden: return hiddenRows
        case .category(let id): return shown.filter { Self.categoryOf($0) == id }
        }
    }

    var listTitle: String {
        if searching { return "Search results (\(rows.count))" }
        return switch shelf {
        case .all: "All presets"
        case .favourites: "Favourites"
        case .mine: "Your presets"
        case .hidden: "Hidden"
        case .category(let id): Self.categoryName(id)
        }
    }

    /// Only a preset with a card on screen stays open in the detail (a shelf, search or Hide can remove it).
    var selected: PresetEntry? { rows.first { $0.id == selectedId } }

    func show(_ next: Shelf) {
        query = ""
        shelf = next
    }

    // MARK: Favourite, hide, delete

    func toggleFavourite(_ p: PresetEntry) { toggle("favourite_presets", \.favs, p) }
    func toggleHidden(_ p: PresetEntry) { toggle("hidden_presets", \.hidden, p) }

    /// Shows at once and saves in the background; a failed save takes it back and says so.
    private func toggle(_ key: String, _ ids: ReferenceWritableKeyPath<PresetsModel, [String]>, _ p: PresetEntry) {
        guard let client = app.client else { return }
        guard listsRead else {
            Task { await readLists() }
            return app.say(.error, "Your favourite and hidden presets could not be read. Try again.")
        }
        let b = Self.bareId(p.id)
        func flip() {
            let cur = self[keyPath: ids]
            self[keyPath: ids] = cur.contains(b) ? cur.filter { $0 != b } : cur + [b]
        }
        flip()
        unsavedLists += 1
        let before = listSave
        listSave = Task {
            await before?.value
            defer { unsavedLists -= 1 }
            do {
                let next = self[keyPath: ids]
                try await client.settingsSet(SettingsSetReq(key: key, value: .array(next.map { .string($0) })))
            } catch {
                flip()
                app.say(.error, Self.errorText(error))
            }
        }
    }

    func delete(_ p: PresetEntry) {
        deleting = false
        guard let client = app.client else { return }
        Task {
            do {
                try await client.presetDelete(PresetIdReq(id: p.id))
                app.say(.success, "Deleted \"\(p.name)\".")
                select(nil)
            } catch {
                app.say(.error, Self.errorText(error))
            }
            await read()
        }
    }

    /// A preset of yours takes the text `presetJson` (Tauri has no button for it yet; the Edit view's "update" asks here).
    func update(_ id: String, presetJson: String) async -> String? {
        guard let client = app.client else { return nil }
        do {
            try await client.presetUpdate(PresetUpdateReq(id: id, presetJson: presetJson))
            await read()
            return nil
        } catch {
            return Self.errorText(error)
        }
    }

    // MARK: Save, import, share (nil is done, text is the error to show)

    /// Save as preset (S06 item 7): the photo's look, by group, becomes a new user preset.
    func save(name: String, groups: [Group], docJson: String, source: String?) async -> String? {
        guard let client = app.client else { return nil }
        do {
            var sourceJson: String?
            if let source { sourceJson = try await client.presetGet(PresetIdReq(id: source)) }
            let json = try await client.presetFromEdit(
                PresetFromEditReq(docJson: docJson, groups: sourceJson == nil ? groups : [.preset] + groups, name: name, sourcePresetJson: sourceJson))
            _ = try await client.presetInstall(PresetInstallReq(lut: nil, presetJson: json))
            app.say(.success, "Saved \"\(name)\" in My presets.")
            await read()
            return nil
        } catch {
            return Self.errorText(error)
        }
    }

    /// A pasted code: its text and credit, nothing installed yet (S06-A43).
    func found(code: String) async throws -> ImportedReply {
        guard let client = app.client else { throw ServeError.stopped }
        let json = try await client.shareFromCode(ShareCodeReq(code: code))
        return ImportedReply(credit: try await client.shareCredit(PresetJsonReq(presetJson: json)), lut: nil, presetJson: json)
    }

    func found(path: String) async throws -> ImportedReply {
        guard let client = app.client else { throw ServeError.stopped }
        return try await client.shareImportPath(SharePathReq(path: path))
    }

    /// "Add preset": installs, says what happened and reads the list again.
    func install(_ found: ImportedReply) async -> String? {
        guard let client = app.client else { return nil }
        do {
            let out = try await client.presetInstall(PresetInstallReq(lut: found.lut, presetJson: found.presetJson))
            if case .alreadyInstalled = out {
                app.say(.info, "\"\(found.credit.name)\" is already installed.")
            } else {
                app.say(.success, "Added \"\(found.credit.name)\".")
            }
            await read()
            return nil
        } catch {
            return Self.errorText(error)
        }
    }

    /// The code of a preset without a LUT.
    func code(of id: String) async throws -> String {
        guard let client = app.client else { throw ServeError.stopped }
        return try await client.shareToCode(PresetJsonReq(presetJson: try await client.presetGet(PresetIdReq(id: id))))
    }

    /// Writes the file or the QR image. Throws the core's error; `Self.exists` tells "replace?" from the rest.
    func export(_ id: String, to path: String, kind: ExportKind, overwrite: Bool) async throws {
        guard let client = app.client else { throw ServeError.stopped }
        try await client.shareExportPath(ShareExportReq(id: id, kind: kind, overwrite: overwrite, path: path))
    }

    /// The link of a credit, once the person agreed (S06-A44). Serve has no opener, so the system opens it.
    func open(_ link: CreditLink) -> String? {
        guard link.clickable, let url = URL(string: link.url), ["http", "https"].contains(url.scheme?.lowercased() ?? "")
        else { return "This link cannot be opened." }
        NSWorkspace.shared.open(url)
        return nil
    }

    /// A short file name for a preset: letters and digits, dashes between.
    static func fileStem(_ name: String) -> String {
        var out = ""
        for ch in name.lowercased().unicodeScalars {
            if ch.isASCII, ch.properties.numericType != nil || ("a"..."z").contains(Character(ch)) {
                out.unicodeScalars.append(ch)
            } else if !out.hasSuffix("-") {
                out += "-"
            }
        }
        let stem = out.trimmingCharacters(in: CharacterSet(charactersIn: "-"))
        return stem.isEmpty ? "preset" : stem
    }

    // MARK: Errors (S06 §4)

    private static let texts: [ErrorCode: String] = [
        .ePresetNewer: "This preset was made by a newer rawflow. Update rawflow to use it.",
        .ePresetBuiltin: "Built-in presets cannot be changed or deleted. You can hide this one.",
        .ePresetUnknown: "No such preset.",
        .eShareCorrupt: "This code is damaged or is not a rawflow preset code. Copy it again in full.",
        .eShareNewer: "This code was made by a newer rawflow. Update rawflow to import it.",
        .eShareTooLarge: "This preset or code is too large to share or import.",
        .eShareQrTooLong: "This preset is too detailed for a QR code. Share the code or the file.",
        .eShareLut: "Share this preset as a file.",
        .eShareArchive: "This file is not a valid preset file. It was not opened.",
        .eQrNotFound: "No QR code was found in this image.",
    ]

    static let lutText = texts[.eShareLut] ?? ""

    static func errorText(_ error: Error) -> String {
        guard case ServeError.ipc(let err) = error else { return "rawflow could not finish this. Try again." }
        if err.code == .ePresetIo, let why = err.detail?["why"]?.string {
            if why == "exists" { return "A file with this name already exists." }
            if why == "protected" { return "This file cannot be replaced." }
        }
        return texts[err.code] ?? err.message
    }

    /// The target of an export is there already: ask to replace, then retry with `overwrite`.
    static func exists(_ error: Error) -> Bool {
        if case ServeError.ipc(let err) = error, err.code == .ePresetIo { return err.detail?["why"]?.string == "exists" }
        return false
    }

    /// What a "Presets with problems" row says (S06 §4).
    static func problemText(_ p: PresetEntry) -> String {
        guard case .problem(let code) = p.state else { return "" }
        if code == "E_PRESET_RESERVED_ID" {
            return "The id \(bareId(p.id)) belongs to a built-in preset, so this file was not loaded."
        }
        if code == "E_PRESET_INVALID" { return "Not a valid preset: \(p.id)." }
        return ErrorCode(rawValue: code).flatMap { texts[$0] } ?? "This preset could not be loaded."
    }

    // MARK: The photo the cards are drawn on

    var applyTitle: String? {
        if photo == nil { return "Select a photo first" }
        if doc == nil { return "This photo's edits are not loaded yet." }
        return nil
    }

    /// Draws the cards on `item`; `select` also makes it the app's selection (the strip's click).
    func choose(_ item: Item?, select: Bool = true) {
        if select, let item { app.selection.selectOne(item.itemId, in: app.items) }
        guard item?.key != photo?.key || session == nil else { return }
        thumbTask?.cancel()
        thumbTask = nil
        photoGen += 1
        let gen = photoGen
        if let client = app.client, let old = session { Task { try? await client.previewClose(PreviewCloseReq(session: old)) } }
        session = nil
        hash = nil
        doc = nil
        drawn = []
        thumbsFailed = []
        lanes.activate(nil)
        photo = item
        guard let client = app.client, let item, let path = item.path else { return clearCards() }
        drawable = true
        Task {
            do {
                var h = item.key.hash
                if h == nil, case .ensureHashed(let got)? = try await client.waitJob(
                    try await client.libraryEnsureHashed(EnsureHashedReq(path: path)))
                {
                    h = got
                }
                guard gen == photoGen else { return }
                hash = h
                if let h { doc = try await client.libraryState(HashReq(hash: h)).document.doc }
                let opened = try await client.previewOpen(PreviewOpenReq(path: path, wb: .asShot))
                guard gen == photoGen else {
                    try? await client.previewClose(PreviewCloseReq(session: opened))
                    return
                }
                session = opened
                lanes.activate(UInt64(opened))
                drawCards()
            } catch {
                if gen == photoGen { clearCards() }  // plain cards; Use on photo says why it is off
            }
        }
    }

    /// Asks for the cards of the rows on screen that have no image yet, six at a time, one batch in flight.
    func drawCards() {
        guard thumbTask == nil, let client = app.client, let session else { return }
        let gen = photoGen
        let base = DocPath.set(DocPath.set(doc ?? .object(["v": .int(2)]), "preset", nil), "strength", nil).text()
        thumbTask = Task {
            defer { if gen == photoGen { thumbTask = nil } }
            while !Task.isCancelled, gen == photoGen {
                let batch = Array(
                    rows.filter { $0.state == .ok && !drawn.contains($0.id) && !thumbsFailed.contains($0.id) }.map(\.id)
                        .prefix(LookThumbs.batchSize))
                guard !batch.isEmpty else { return }
                do {
                    let result = try await client.previewLookThumbs { id in
                        PreviewLookThumbsReq(docJson: base, longEdge: 160, presetIds: batch, requestId: id, session: session)
                    }
                    guard gen == photoGen else { return }
                    guard let copied = result.frames, let first = copied.frames.first,
                        lanes.admit(session: first.session, kind: first.kind, requestId: first.requestId)
                    else { failCards(batch); continue }
                    for (id, f) in zip(batch, copied.frames) {
                        if let image = Self.image(copied, f) {
                            thumbs[id] = NSImage(cgImage: image, size: .zero)
                            drawn.insert(id)
                        } else {
                            failCards([id])
                        }
                    }
                } catch {
                    guard gen == photoGen else { return }
                    failCards(batch)  // superseded or the preset is gone
                }
            }
        }
    }

    private func failCards(_ ids: [String]) {
        thumbsFailed.formUnion(ids)
        for id in ids { thumbs[id] = nil }
    }

    /// Commits `p` over the photo's edit (one commit in the core); the answer shows as a toast.
    func apply(_ p: PresetEntry) {
        guard let client = app.client, let hash, let photo, !applying else { return }
        applying = true
        Task {
            defer { applying = false }
            do {
                let state = try await client.libraryApplyPreset(ApplyPresetReq(hash: hash, presetId: p.id))
                doc = state.document.doc ?? doc
                app.say(.success, "Used \"\(p.name)\" on \(photo.name).")
            } catch {
                app.say(.error, Self.errorText(error))
            }
        }
    }

    /// Holds a reply's bytes for as long as an image reads them.
    private final class Pixels { let bytes: [UInt8]; init(_ bytes: [UInt8]) { self.bytes = bytes } }

    /// The frame's pixels are read in place, as `EditModel` does.
    /// ponytail: a copy of `EditModel.image` (private there); share it when one file may be edited by both.
    nonisolated private static func image(_ copied: CopiedFrames, _ f: RingFrame) -> CGImage? {
        let size = f.width * f.height * 4
        guard f.pixelOffset + size <= copied.bytes.count, let space = CGColorSpace(name: CGColorSpace.sRGB) else {
            return nil
        }
        let keep = Unmanaged.passRetained(Pixels(copied.bytes))
        guard let base = keep.takeUnretainedValue().bytes.withUnsafeBufferPointer({ $0.baseAddress }),
            let provider = CGDataProvider(
                dataInfo: keep.toOpaque(), data: base + f.pixelOffset, size: size,
                releaseData: { info, _, _ in if let info { Unmanaged<Pixels>.fromOpaque(info).release() } })
        else {
            keep.release()
            return nil
        }
        return CGImage(
            width: f.width, height: f.height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: f.width * 4,
            space: space, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
            provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}
