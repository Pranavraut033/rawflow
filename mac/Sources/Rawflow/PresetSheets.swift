// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets dialogs (Tauri `presets/SaveDialog.tsx`, `ImportDialog.tsx`, `ShareDialog.tsx`, `CreditCard.tsx`):
// Save as preset, Import with the credit shown before anything is installed, Share as code, QR image or file, and
// the credit card. Text from data uses `Text(verbatim:)`; every call is `PresetsModel`'s.
import AppKit
import CoreImage.CIFilterBuiltins
import RawflowKit
import SwiftUI
import UniformTypeIdentifiers
// Named one by one: the generated `View` (`preview::View`) and `Group` would hide SwiftUI's.
import struct RawflowProtocol.Credit
import struct RawflowProtocol.CreditLink
import enum RawflowProtocol.ExportKind
import enum RawflowProtocol.Group
import struct RawflowProtocol.ImportedReply
import struct RawflowProtocol.PresetEntry

extension View {
    /// The one size and look of the Export, Presets and Paste sheets.
    func sheetPage(_ tokens: Tokens) -> some View {
        padding(Scale.Space.xl)
            .frame(width: 440, alignment: .leading)
            .font(.scale(.body))
            .foregroundStyle(tokens(.text))
            .tint(tokens(.accent))
            .background(tokens(.surface))
    }
}

/// A place for one error line that keeps its height while empty, so the buttons under it stay still.
private struct ErrorSlot: View {
    let text: String?
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        ZStack(alignment: .leading) {
            NoticeLine(.error, " ", tokens).hidden()
            if let text { NoticeLine(.error, text, tokens).transition(policy.fade) }
        }
        .motion(text == nil ? .exit : .standard, value: text)
    }
}

/// An unknown extension has no type: the panel then takes any file.
private func fileType(_ ext: String) -> UTType? { UTType(filenameExtension: ext) }

// MARK: Credit

/// The credit view of S06 item 13: plain text only. A link is a button only when the core says it is clickable;
/// clicking asks first, and Cancel is what Return answers (S06-A44).
struct CreditCardView: View {
    let credit: Credit
    let tokens: Tokens
    let model: PresetsModel
    @State private var asked: CreditLink?
    @State private var failure: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            SectionLabel("Credit", tokens)
            if let text = credit.description, !text.isEmpty { Text(verbatim: text) }
            if credit.authors.isEmpty { Text("No author is named.") }
            ForEach(Array(credit.authors.enumerated()), id: \.offset) { _, author in
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    Text(verbatim: "By \(author.name)" + (author.role.map { " (\($0))" } ?? ""))
                    ForEach(Array(author.links.enumerated()), id: \.offset) { _, link in
                        if link.clickable {
                            Button { asked = link } label: {
                                Label { Text(verbatim: link.url) } icon: { Image(systemName: "arrow.up.right.square") }
                                    .lineLimit(1).truncationMode(.middle)
                            }
                            .kitButton(.link, tokens)
                            .help(Text(verbatim: "Open \(link.url)"))
                        } else {
                            Text(verbatim: link.url).foregroundStyle(tokens(.muted)).lineLimit(1).truncationMode(.middle)
                                .help(Text(verbatim: link.url))
                        }
                    }
                }
            }
            Text(verbatim: "Licence: " + (credit.license ?? "none stated"))
            NoticeLine(credit.verified == "Verified by rawflow" ? .success : .warning, credit.verified, tokens)
            if !credit.lineage.isEmpty {
                Text("Based on:")
                ForEach(Array(credit.lineage.enumerated()), id: \.offset) { _, l in
                    Text(verbatim: l).padding(.leading, Scale.Space.m)
                }
            }
            if let failure { NoticeLine(.error, failure, tokens) }
        }
        .font(.scale(.label))
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Scale.Space.m)
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        .alert("Open link?", isPresented: Binding(get: { asked != nil }, set: { if !$0 { asked = nil } }), presenting: asked) {
            link in
            Button("Cancel", role: .cancel) {}.keyboardShortcut(.defaultAction)
            Button("Open") { failure = model.open(link) }
        } message: { link in
            Text(verbatim: "Open \(link.url) in your browser?")
        }
    }
}

// MARK: Save

/// Save as preset (S06 item 7): the open photo's look, by group, becomes a new user preset. `docJson` is the edit
/// document; `activeId` the preset it uses, if any (then "Current preset and its strength" can be kept).
struct SaveSheet: View {
    let model: PresetsModel
    let tokens: Tokens
    let docJson: String
    let activeId: String?
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var withPreset: Bool
    @State private var on: Set<Group> = [.light, .colour, .detail, .effects]
    @State private var error: String?
    /// Failed tries for want of a name: the field shakes.
    @State private var tries = 0
    @State private var busy = false

    private static let groups: [(Group, String)] = [
        (.light, "Light (exposure, contrast, tone, curve)"),
        (.colour, "Colour (saturation, vibrance, colour mixer, split tone, mono)"),
        (.detail, "Detail"), (.effects, "Effects"),
    ]

    init(model: PresetsModel, tokens: Tokens, docJson: String, activeId: String?) {
        self.model = model
        self.tokens = tokens
        self.docJson = docJson
        self.activeId = activeId
        _withPreset = State(initialValue: activeId != nil)
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Save as preset", tokens)
            TextField("Name", text: $name)
                .textFieldStyle(.roundedBorder)
                .onChange(of: name) {
                    if name.count > 60 { name = String(name.prefix(60)) }
                    error = nil
                }
                .onSubmit(save)
                .shake(trigger: tries)
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                SectionLabel("Include", tokens)
                ForEach(Self.groups, id: \.0) { group, label in
                    Toggle(isOn: Binding(get: { on.contains(group) }, set: { if $0 { on.insert(group) } else { on.remove(group) } })) {
                        Text(verbatim: label)
                    }
                }
                Toggle("Current preset and its strength", isOn: $withPreset).disabled(activeId == nil)
            }
            Text(verbatim: "White balance, crop, rotate and lens are never saved in a preset. Author: \(model.author) (change in Settings).")
                .font(.scale(.label)).foregroundStyle(tokens(.muted))
                .fixedSize(horizontal: false, vertical: true)
            ErrorSlot(text: error, tokens: tokens)
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
                Button("Save", action: save).kitButton(.primary, tokens, busy: busy).keyboardShortcut(.defaultAction)
            }
        }
        .sheetPage(tokens)
    }

    private func save() {
        guard !busy else { return }
        guard !trimmed.isEmpty else {
            error = "Give the preset a name."
            tries += 1
            return
        }
        error = nil
        busy = true
        let picked = Self.groups.map(\.0).filter(on.contains)
        Task {
            error = await model.save(
                name: trimmed, groups: picked, docJson: docJson, source: withPreset ? activeId : nil)
            busy = false
            if error == nil { dismiss() }
        }
    }
}

// MARK: Import

/// Import (S06 items 10-13): a pasted code or a chosen file or QR image, then the credit, then "Add preset".
/// Nothing is installed before "Add preset" (S06-A43).
struct ImportSheet: View {
    let model: PresetsModel
    let tokens: Tokens
    @Environment(\.dismiss) private var dismiss
    @State private var fromFile = false
    @State private var code = ""
    @State private var found: ImportedReply?
    @State private var error: String?
    /// Codes that were refused: the field shakes.
    @State private var tries = 0
    @State private var busy = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            ZStack(alignment: .topLeading) {
                if let found {
                    confirm(found).transition(policy.fade)
                } else {
                    choose.transition(policy.fade)
                }
            }
            .motion(.standard, value: found != nil)
            ErrorSlot(text: error, tokens: tokens)
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
                if let found {
                    Button("Add preset") { add(found) }.kitButton(.primary, tokens, busy: busy)
                        .keyboardShortcut(.defaultAction)
                } else if fromFile {
                    Button("Choose file…", action: pick).kitButton(.primary, tokens, busy: busy)
                        .keyboardShortcut(.defaultAction)
                } else {
                    Button("Continue", action: fromCode).kitButton(.primary, tokens, busy: busy)
                        .keyboardShortcut(.defaultAction)
                }
            }
        }
        .sheetPage(tokens)
    }

    private func confirm(_ found: ImportedReply) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Add \"\(found.credit.name)\"?", tokens)
            CreditCardView(credit: found.credit, tokens: tokens, model: model)
            Text("If its id is taken by a different preset, it is added under a new id; the name stays.")
                .font(.scale(.label)).foregroundStyle(tokens(.muted))
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var choose: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Import a preset", tokens)
            SlidingTabs(
                items: [false, true], selection: Binding(get: { fromFile }, set: { fromFile = $0; error = nil }),
                look: .pill, tokens: tokens
            ) { $0 ? "File or QR image" : "Paste code" }
            .accessibilityLabel("Import from")
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                if fromFile {
                    Text("Choose a .rawflowpreset file, or a PNG or JPEG image with a preset QR code.")
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text("Paste a preset code. It begins with RF1.")
                    TextEditor(text: $code)
                        .font(.scale(.body)).monospaced()
                        .scrollContentBackground(.hidden)
                        .padding(Scale.Space.xs)
                        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
                        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
                        .accessibilityLabel("Preset code")
                        .shake(trigger: tries)
                }
            }
            // One height for both, so the sheet does not jump.
            .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120, alignment: .topLeading)
        }
    }

    private func fromCode() {
        guard !code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            error = "Paste a code first."
            tries += 1
            return
        }
        run {
            do { found = try await model.found(code: code) } catch {
                tries += 1
                throw error
            }
        }
    }

    private func pick() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [fileType("rawflowpreset"), .json, .png, .jpeg].compactMap { $0 }
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        run { found = try await model.found(path: path) }
    }

    private func run(_ work: @escaping () async throws -> Void) {
        error = nil
        busy = true
        Task {
            do { try await work() } catch { self.error = PresetsModel.errorText(error) }
            busy = false
        }
    }

    private func add(_ found: ImportedReply) {
        guard !busy else { return }
        error = nil
        busy = true
        Task {
            error = await model.install(found)
            busy = false
            if error == nil { dismiss() }
        }
    }
}

// MARK: Share

/// Share (S06 items 10-12): one dialog, three tabs. The file and the QR image are written by the core's
/// share-export; an existing target asks to replace, then retries with `overwrite`.
struct ShareSheet: View {
    enum Tab: Hashable { case code, qr, file }

    let model: PresetsModel
    let tokens: Tokens
    let preset: PresetEntry
    @Environment(\.dismiss) private var dismiss
    @State private var tab = Tab.code
    @State private var code: String?
    @State private var codeError: String?
    @State private var qr: CGImage?
    @State private var error: String?
    @State private var saved: String?
    @State private var replace: (path: String, kind: ExportKind)?
    @State private var copied = false
    @State private var copies = 0
    @State private var busy = false
    @Environment(\.uiPolicy) private var policy

    private static let qrPx = 768
    private var stem: String { PresetsModel.fileStem(preset.name) }
    private var makingCode: Bool { !preset.hasLut && code == nil && codeError == nil }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Share \"\(preset.name)\"", tokens)
            SlidingTabs(
                items: [Tab.code, .qr, .file], selection: Binding(get: { tab }, set: { go($0) }), look: .pill, tokens: tokens
            ) {
                switch $0 {
                case .code: "Code"
                case .qr: "QR code"
                case .file: "File"
                }
            }
            .accessibilityLabel("Share as")
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                switch tab {
                case .code: codeTab
                case .qr: qrTab
                case .file: fileTab
                }
            }
            // One height for the three, so the sheet does not jump.
            .frame(maxWidth: .infinity, minHeight: 250, maxHeight: 250, alignment: .topLeading)
            outcome.frame(minHeight: 32, alignment: .leading)
            HStack {
                Spacer()
                Button("Close") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
            }
        }
        .sheetPage(tokens)
        .task { await makeCode() }
        .task(id: copies) {
            guard copied else { return }
            try? await Task.sleep(for: .seconds(2))
            if !Task.isCancelled { copied = false }
        }
    }

    /// What the last save did, or its question. One place, always there.
    @ViewBuilder private var outcome: some View {
        if let replace {
            HStack(spacing: Scale.Space.s) {
                NoticeLine(.warning, "This file already exists.", tokens)
                Spacer(minLength: 0)
                Button("Cancel") { self.replace = nil }.kitButton(.secondary, tokens)
                Button("Replace") { write(replace.path, replace.kind, overwrite: true) }
                    .kitButton(.destructive, tokens, busy: busy)
                    .help(Text(verbatim: "Replace \(replace.path)"))
            }
        } else if let error {
            NoticeLine(.error, error, tokens)
        } else if let saved {
            NoticeLine(.success, "Saved \(ExportModel.base(saved))", tokens).help(Text(verbatim: saved))
        } else {
            Color.clear.frame(height: 0)
        }
    }

    /// The code is the preset's text through the core; a preset with a LUT has none (file only).
    private func makeCode() async {
        guard !preset.hasLut else { return }
        codeError = nil
        do {
            let text = try await model.code(of: preset.id)
            code = text
            qr = Self.qr(text)
        } catch {
            codeError = PresetsModel.errorText(error)
        }
    }

    @ViewBuilder private var codeFailed: some View {
        if let codeError {
            HStack(spacing: Scale.Space.s) {
                NoticeLine(.error, codeError, tokens)
                Button("Try again") { Task { await makeCode() } }.kitButton(.link, tokens).help("Make the code again")
            }
        }
    }

    @ViewBuilder private var codeTab: some View {
        if preset.hasLut {
            NoticeLine(.info, PresetsModel.lutText, tokens)
        } else {
            Text("Anyone with rawflow can paste this code in Presets, with Import….")
            codeFailed
            if codeError == nil {
                ScrollView {
                    Text(verbatim: code ?? " ").font(.scale(.label)).monospaced().textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(Scale.Space.s)
                }
                .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
                .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
                .loading(makingCode, label: "Making the code…") { Skeleton(tokens: tokens) }
            }
            HStack(spacing: Scale.Space.s) {
                Button("Copy code", action: copy).kitButton(.primary, tokens).disabled(code == nil)
                if copied {
                    Label("Copied", systemImage: "checkmark").foregroundStyle(tokens(.success)).transition(policy.fade)
                }
            }
            .motion(copied ? .standard : .exit, value: copied)
        }
    }

    @ViewBuilder private var qrTab: some View {
        if preset.hasLut {
            NoticeLine(.info, PresetsModel.lutText, tokens)
        } else {
            Text("Save this image and send it. Import… reads the preset from it.")
            if codeError != nil {
                codeFailed
            } else if code != nil && qr == nil {
                // ponytail: drawn here from the core's code with CoreImage; serve has no `share_qr_png`
                // (NOT_IN_SERVE). The alternative is a serve form of it and showing the PNG it returns.
                NoticeLine(.warning, "This preset is too detailed for a QR code. Share the code or the file.", tokens)
            } else {
                ZStack {
                    if let qr {
                        Image(decorative: qr, scale: 1).interpolation(.none).resizable()
                            .accessibilityLabel(Text(verbatim: "QR code for \(preset.name)"))
                    }
                }
                .frame(width: 160, height: 160)
                .loading(makingCode, label: "Making the code…") {
                    Skeleton(tokens: tokens).frame(width: 160, height: 160)
                }
            }
            Button("Save image…") { choose(.qrPng(px: Self.qrPx)) }
                .kitButton(.primary, tokens, busy: busy && replace == nil)
                .disabled(busy)
        }
    }

    @ViewBuilder private var fileTab: some View {
        Text(verbatim: "Saves \(stem).rawflowpreset" + (preset.hasLut ? " (with its LUT inside)." : "."))
        Button("Save file…") { choose(.file) }
            .kitButton(.primary, tokens, busy: busy && replace == nil)
            .disabled(busy)
    }

    private func go(_ next: Tab) {
        tab = next
        error = nil
        saved = nil
        replace = nil
    }

    private func copy() {
        guard let code else { return }
        NSPasteboard.general.clearContents()
        copied = NSPasteboard.general.setString(code, forType: .string)
        copies += 1
        if !copied { error = "The code could not be copied. Select it and copy it by hand." }
    }

    private func choose(_ kind: ExportKind) {
        error = nil
        saved = nil
        replace = nil
        let isFile = kind == .file
        let panel = NSSavePanel()
        panel.nameFieldStringValue = isFile ? "\(stem).rawflowpreset" : "\(stem).png"
        panel.allowedContentTypes = [isFile ? fileType("rawflowpreset") : .png].compactMap { $0 }
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        write(path, kind, overwrite: false)
    }

    private func write(_ path: String, _ kind: ExportKind, overwrite: Bool) {
        busy = true
        Task {
            do {
                try await model.export(preset.id, to: path, kind: kind, overwrite: overwrite)
                replace = nil
                saved = path
            } catch {
                if !overwrite && PresetsModel.exists(error) {
                    replace = (path, kind)
                } else {
                    replace = nil
                    self.error = PresetsModel.errorText(error)
                }
            }
            busy = false
        }
    }

    /// The QR of the code with its quiet zone, as one crisp image; nil when the code does not fit a QR code.
    private static func qr(_ text: String) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let out = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 8, y: 8)) else { return nil }
        let page = out.extent.insetBy(dx: -32, dy: -32)
        let white = CIImage(color: .white).cropped(to: page)
        return CIContext().createCGImage(out.composited(over: white), from: page)
    }
}
